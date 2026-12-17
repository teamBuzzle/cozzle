//! The saved-login vault on Linux and Windows.
//!
//! Their system password stores (Secret Service, Credential Manager) let every program of the same
//! user read every item, agents included. So cozzle keeps passwords and two-factor secrets in its own
//! file, `~/.config/cozzle/logins.vault`, encrypted with ChaCha20-Poly1305 under a key derived from a
//! master password with Argon2id. Only the master password opens it; the key lives only in this
//! process's memory while unlocked, and is wiped on lock, after the time in `VaultLock` without use, when
//! the screen locks and when the computer wakes from sleep. macOS keeps the Keychain (`logins::keychain`).

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Map, Value, json};
use zeroize::{Zeroize, Zeroizing};

use crate::i18n::tr;
use crate::logins::Secret;
use crate::settings::VaultLock;

/// How often `watch` looks. A tick that comes much later than this means the computer slept.
const TICK: Duration = Duration::from_secs(20);
const SLEPT: Duration = Duration::from_secs(90);
/// Shortest master password accepted.
pub const MIN_PASSWORD: usize = 8;

/// Argon2id cost: 64 MiB, 3 passes, one lane. Stored in the file so it can grow later.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Cost {
    m: u32,
    t: u32,
    p: u32,
}

const COST: Cost = Cost {
    m: 64 * 1024,
    t: 3,
    p: 1,
};

/// The parts of the file around the ciphertext. All of it is bound into the ciphertext (`aad`),
/// so changing the cost or salt fails like a wrong password.
#[derive(Clone, Debug, PartialEq)]
struct Header {
    cost: Cost,
    salt: [u8; 16],
    /// The longest auto-lock the user chose in Settings. Readable without the key, but only the key can
    /// change it: any program of the user can write a longer time into `settings.json`.
    lock: VaultLock,
}

impl Header {
    fn aad(&self) -> Vec<u8> {
        let mut text = format!(
            "cozzle-vault-1 argon2id m={} t={} p={} salt={}",
            self.cost.m,
            self.cost.t,
            self.cost.p,
            hex(&self.salt)
        );
        // Left out at the default, so vaults from before this field still open.
        if self.lock != VaultLock::default() {
            text.push_str(" lock=");
            text.push_str(self.lock.name());
        }
        text.into_bytes()
    }
}

struct Open {
    key: Zeroizing<[u8; 32]>,
    header: Header,
    used: Instant,
}

pub struct Vault {
    path: PathBuf,
    open: Mutex<Option<Open>>,
    tick: Mutex<SystemTime>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

fn derive(password: &str, header: &Header) -> Result<Zeroizing<[u8; 32]>, String> {
    let params = argon2::Params::new(header.cost.m, header.cost.t, header.cost.p, Some(32))
        .map_err(|_| tr("logins.vault.damaged").to_owned())?;
    let argon = argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let mut key = Zeroizing::new([0u8; 32]);
    argon
        .hash_password_into(password.as_bytes(), &header.salt, key.as_mut())
        .map_err(|_| tr("logins.vault.damaged").to_owned())?;
    Ok(key)
}

fn sealing_key(key: &[u8; 32]) -> LessSafeKey {
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).expect("32-byte key"))
}

/// The file's JSON: header, nonce and ciphertext.
fn read_file(path: &Path) -> Result<(Header, [u8; 12], Vec<u8>), String> {
    let damaged = || tr("logins.vault.damaged").to_owned();
    let text = std::fs::read_to_string(path).map_err(|_| tr("logins.vault.missing").to_owned())?;
    let value: Value = serde_json::from_str(&text).map_err(|_| damaged())?;
    if value["version"] != 1 || value["kdf"] != "argon2id" {
        return Err(damaged());
    }
    let num = |k: &str| value[k].as_u64().and_then(|n| u32::try_from(n).ok()).ok_or_else(damaged);
    let bytes = |k: &str| value[k].as_str().and_then(unhex).ok_or_else(damaged);
    let cost = Cost {
        m: num("m")?,
        t: num("t")?,
        p: num("p")?,
    };
    let salt = bytes("salt")?.try_into().map_err(|_| damaged())?;
    let nonce = bytes("nonce")?.try_into().map_err(|_| damaged())?;
    let lock = match &value["lock"] {
        Value::Null => VaultLock::default(),
        lock => VaultLock::parse(lock).ok_or_else(damaged)?,
    };
    Ok((Header { cost, salt, lock }, nonce, bytes("data")?))
}

fn decrypt(key: &[u8; 32], header: &Header, nonce: [u8; 12], mut data: Vec<u8>) -> Result<Map<String, Value>, String> {
    // A wrong password and a changed file look the same to the cipher.
    let wrong = || tr("logins.vault.wrong").to_owned();
    let plain = sealing_key(key)
        .open_in_place(Nonce::assume_unique_for_key(nonce), Aad::from(header.aad()), &mut data)
        .map_err(|_| wrong())?;
    let parsed = serde_json::from_slice::<Value>(plain);
    plain.zeroize();
    match parsed {
        Ok(Value::Object(map)) => Ok(map),
        _ => Err(wrong()),
    }
}

impl Vault {
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            open: Mutex::new(None),
            tick: Mutex::new(SystemTime::now()),
        }
    }

    pub fn exists(&self) -> bool {
        self.path.is_file()
    }

    pub fn is_unlocked(&self) -> bool {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// Makes a new empty vault and leaves it unlocked. Refuses when one exists.
    pub fn create(&self, password: &str) -> Result<(), String> {
        self.create_with(password, COST)
    }

    fn create_with(&self, password: &str, cost: Cost) -> Result<(), String> {
        if self.exists() {
            return Err(tr("logins.vault.exists").into());
        }
        if password.chars().count() < MIN_PASSWORD {
            return Err(tr("logins.vault.too_short").into());
        }
        let mut salt = [0u8; 16];
        SystemRandom::new().fill(&mut salt).map_err(|_| tr("logins.vault.damaged").to_owned())?;
        let header = Header { cost, salt, lock: VaultLock::default() };
        harden_process();
        let key = derive(password, &header)?;
        self.write(&key, &header, &Map::new())?;
        *self.open.lock().unwrap_or_else(|e| e.into_inner()) = Some(Open {
            key,
            header,
            used: Instant::now(),
        });
        Ok(())
    }

    /// Opens the vault with the master password. Wrong password or a changed file: error, still locked.
    pub fn unlock(&self, password: &str) -> Result<(), String> {
        let (header, nonce, data) = read_file(&self.path)?;
        harden_process();
        let key = derive(password, &header)?;
        wipe(&mut decrypt(&key, &header, nonce, data)?);
        *self.open.lock().unwrap_or_else(|e| e.into_inner()) = Some(Open {
            key,
            header,
            used: Instant::now(),
        });
        Ok(())
    }

    /// Forgets the key (its memory is zeroed when dropped).
    pub fn lock(&self) {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).take();
    }

    /// The longest auto-lock the user chose, or None while locked.
    pub fn approved(&self) -> Option<VaultLock> {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|o| o.header.lock)
    }

    /// The user chose `lock` in the app. Only call this for the user's own choice or approval.
    pub fn approve(&self, lock: VaultLock) -> Result<(), String> {
        self.with_file(Access::Write, |header, _| {
            header.lock = lock;
            Ok(())
        })
    }

    /// Runs `f` on the decrypted entries with the open key.
    fn with_entries<T>(
        &self,
        access: Access,
        f: impl FnOnce(&mut Map<String, Value>) -> Result<T, String>,
    ) -> Result<T, String> {
        self.with_file(access, |_, entries| f(entries))
    }

    fn with_file<T>(
        &self,
        access: Access,
        f: impl FnOnce(&mut Header, &mut Map<String, Value>) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        let Some(state) = open.as_mut() else {
            return Err(tr("logins.vault.locked").into());
        };
        let (mut header, nonce, data) = read_file(&self.path)?;
        if (header.cost, header.salt) != (state.header.cost, state.header.salt) {
            return Err(tr("logins.vault.wrong").into());
        }
        let mut entries = decrypt(&state.key, &header, nonce, data)?;
        // An older copy of the file may hold a longer time. Only `approve` makes it longer.
        header.lock = header.lock.min(state.header.lock);
        if access != Access::Peek {
            state.used = Instant::now();
        }
        let mut result = f(&mut header, &mut entries);
        if access == Access::Write && result.is_ok() {
            result = self.write(&state.key, &header, &entries).and(result);
        }
        wipe(&mut entries);
        if result.is_ok() {
            state.header = header;
        }
        result
    }

    pub fn get(&self, account: &str) -> Result<Secret, String> {
        self.read(Access::Read, account)
    }

    /// `get` for work that cozzle repeats by itself. It does not put off the auto-lock, which would
    /// otherwise never come while such work goes on.
    pub fn peek(&self, account: &str) -> Result<Secret, String> {
        self.read(Access::Peek, account)
    }

    fn read(&self, access: Access, account: &str) -> Result<Secret, String> {
        self.with_entries(access, |entries| {
            let entry = entries.get(account).ok_or(tr("logins.vault.no_entry"))?;
            let text = |k: &str| entry[k].as_str().unwrap_or_default().to_owned();
            Ok(Secret {
                password: text("password"),
                totp: text("totp"),
                seal: text("seal"),
            })
        })
    }

    /// The account of every entry.
    pub fn accounts(&self) -> Result<Vec<String>, String> {
        self.with_entries(Access::Read, |entries| Ok(entries.keys().cloned().collect()))
    }

    pub fn set(&self, account: &str, secret: &Secret) -> Result<(), String> {
        self.with_entries(Access::Write, |entries| {
            if let Some(mut old) = entries.insert(
                account.to_owned(),
                json!({ "password": secret.password, "totp": secret.totp, "seal": secret.seal }),
            ) {
                wipe_value(&mut old);
            }
            Ok(())
        })
    }

    pub fn delete(&self, account: &str) -> Result<(), String> {
        self.with_entries(Access::Write, |entries| {
            if let Some(mut old) = entries.remove(account) {
                wipe_value(&mut old);
            }
            Ok(())
        })
    }

    /// Encrypts `entries` with a fresh nonce and replaces the file through a temporary file.
    fn write(&self, key: &[u8; 32], header: &Header, entries: &Map<String, Value>) -> Result<(), String> {
        let failed = |e: std::io::Error| e.to_string();
        let mut nonce = [0u8; 12];
        SystemRandom::new().fill(&mut nonce).map_err(|_| tr("logins.vault.damaged").to_owned())?;
        let mut data = serde_json::to_vec(entries).map_err(|e| e.to_string())?;
        let sealed = sealing_key(key).seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(header.aad()),
            &mut data,
        );
        if sealed.is_err() {
            data.zeroize();
            return Err(tr("logins.vault.damaged").into());
        }
        let mut file = json!({
            "version": 1,
            "kdf": "argon2id",
            "m": header.cost.m,
            "t": header.cost.t,
            "p": header.cost.p,
            "salt": hex(&header.salt),
            "nonce": hex(&nonce),
            "data": hex(&data),
        });
        if header.lock != VaultLock::default() {
            file["lock"] = header.lock.name().into();
        }
        let text = file.to_string();
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(failed)?;
        }
        let temp = self.path.with_extension(format!("vault.{}", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let written = options
            .open(&temp)
            .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()))
            .and_then(|()| std::fs::rename(&temp, &self.path));
        if written.is_err() {
            let _ = std::fs::remove_file(&temp);
        }
        written.map_err(failed)
    }

    /// Locks when unused for the shorter of `wanted` (the setting) and the time the user approved, or
    /// when this tick comes long after the last (the computer slept).
    pub fn tick(&self, now: SystemTime, wanted: VaultLock) {
        let mut last = self.tick.lock().unwrap_or_else(|e| e.into_inner());
        let gap = now.duration_since(*last).unwrap_or_default();
        *last = now;
        let idle = self
            .open
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|o| (o.used.elapsed(), o.header.lock.min(wanted)));
        if idle.is_some_and(|(idle, lock)| should_lock(idle, lock, gap)) {
            self.lock();
        }
    }
}

/// What a visit to the open vault does besides reading it.
#[derive(Clone, Copy, PartialEq)]
enum Access {
    /// Starts the auto-lock time again.
    Read,
    /// Also writes the entries back.
    Write,
    /// Nothing.
    Peek,
}

fn should_lock(idle: Duration, lock: VaultLock, tick_gap: Duration) -> bool {
    lock.idle().is_some_and(|limit| idle >= limit) || tick_gap >= SLEPT
}

/// Whether the screen is locked now. Windows: the session's lock state. Linux: logind's `LockedHint`,
/// which GNOME and KDE Plasma set; a desktop or screen locker that does not set it goes unnoticed.
#[cfg(windows)]
fn screen_locked() -> bool {
    use windows_sys::Win32::System::RemoteDesktop::{
        WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSFreeMemory, WTSINFOEXW,
        WTSQuerySessionInformationW, WTSSessionInfoEx,
    };
    let mut buffer: windows_sys::core::PWSTR = std::ptr::null_mut();
    let mut size = 0u32;
    // SAFETY: the call fills `buffer` with `size` bytes, read as WTSINFOEXW only when that many came,
    // and the buffer is freed once. Level 1 is the only level and names the union's only member.
    unsafe {
        let ok = WTSQuerySessionInformationW(
            WTS_CURRENT_SERVER_HANDLE,
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &mut buffer,
            &mut size,
        );
        if ok == 0 || buffer.is_null() {
            return false;
        }
        let mut locked = false;
        if size as usize >= size_of::<WTSINFOEXW>() {
            let info = std::ptr::read_unaligned(buffer.cast::<WTSINFOEXW>());
            locked = info.Level == 1 && info.Data.WTSInfoExLevel1.SessionFlags as u32 == WTS_SESSIONSTATE_LOCK;
        }
        WTSFreeMemory(buffer.cast());
        locked
    }
}

#[cfg(target_os = "linux")]
fn screen_locked() -> bool {
    let session = std::env::var("XDG_SESSION_ID").unwrap_or_else(|_| "auto".into());
    let mut command = crate::background::command("loginctl");
    command.args(["show-session", &session, "--property=LockedHint", "--value"]);
    command.output().is_ok_and(|out| out.status.success() && out.stdout.trim_ascii() == b"yes")
}

/// macOS keeps the secrets in the Keychain, not here.
#[cfg(not(any(windows, target_os = "linux")))]
fn screen_locked() -> bool {
    false
}

fn wipe_value(value: &mut Value) {
    if let Value::Object(map) = value {
        wipe(map);
    }
}

fn wipe(entries: &mut Map<String, Value>) {
    for value in entries.values_mut() {
        match value {
            Value::String(text) => text.zeroize(),
            Value::Object(map) => wipe(map),
            _ => {}
        }
    }
}

/// Keeps other programs of the same user from reading this process's memory where the system allows.
///
/// Linux: `prctl(PR_SET_DUMPABLE, 0)`. A non-dumpable process cannot be attached with ptrace or have
/// `/proc/<pid>/mem` read by other processes of the same user, whatever the Yama `ptrace_scope`
/// setting; Yama (1 or higher) separately stops non-descendants from attaching. Neither stops root
/// or a process with `CAP_SYS_PTRACE`. It also turns off core dumps of cozzle. `main` calls this at
/// startup, before any secret is in memory; create and unlock call it again in case that was skipped.
///
/// Windows has no matching switch: a normal process cannot stop another process of the same user
/// from opening it for reading, because the owner may always rewrite its access list. The wiki says
/// so (Security and privacy).
pub fn harden_process() {
    #[cfg(target_os = "linux")]
    // SAFETY: plain prctl call with constant arguments.
    unsafe {
        libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0);
    }
}

/// The app's vault in `~/.config/cozzle/logins.vault`.
pub fn shared() -> &'static Vault {
    static VAULT: std::sync::OnceLock<Vault> = std::sync::OnceLock::new();
    VAULT.get_or_init(|| {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .unwrap_or_default();
        Vault::new(home.join(".config/cozzle/logins.vault"))
    })
}

/// Starts the idle, sleep and screen lock. Call once.
pub fn watch() {
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(TICK);
            let wanted = match shared().is_unlocked() {
                true => crate::settings::Settings::load().managed().browser.login_vault_lock,
                false => VaultLock::default(),
            };
            shared().tick(SystemTime::now(), wanted);
        }
    });
    // Its own thread: a system service that does not answer must not stop the lock above.
    std::thread::spawn(|| {
        loop {
            std::thread::sleep(TICK);
            if shared().is_unlocked() && screen_locked() {
                shared().lock();
            }
        }
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// Cheap Argon2 cost so tests run fast; the file records it like the real one.
    const TEST_COST: Cost = Cost { m: 64, t: 1, p: 1 };

    fn vault(name: &str) -> Vault {
        let path = std::env::temp_dir()
            .join(format!("cozzle-vault-{name}-{}", std::process::id()))
            .join("logins.vault");
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
        Vault::new(path)
    }

    /// Another master password at each call.
    pub(crate) fn new_password() -> String {
        let mut bytes = [0; 16];
        SystemRandom::new().fill(&mut bytes).unwrap();
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    fn secret(password: &str) -> Secret {
        Secret {
            password: password.into(),
            totp: String::new(),
            seal: "key".into(),
        }
    }

    #[test]
    fn round_trip_and_wrong_password() {
        let v = vault("round");
        let (password, saved) = (new_password(), new_password());
        assert!(v.create_with(&password[..5], TEST_COST).is_err());
        v.create_with(&password, TEST_COST).unwrap();
        assert!(v.create_with(&password, TEST_COST).is_err());
        v.set("https://a.test me", &secret(&saved)).unwrap();
        // The file holds no plain secret.
        let text = std::fs::read_to_string(&v.path).unwrap();
        assert!(!text.contains(&saved) && !text.contains("a.test"));
        v.lock();
        assert!(v.unlock(&new_password()).is_err());
        assert!(!v.is_unlocked());
        v.unlock(&password).unwrap();
        assert_eq!(v.get("https://a.test me").unwrap(), secret(&saved));
        v.delete("https://a.test me").unwrap();
        assert!(v.get("https://a.test me").is_err());
        let _ = std::fs::remove_dir_all(v.path.parent().unwrap());
    }

    #[test]
    fn tampering_is_detected() {
        let v = vault("tamper");
        let (password, saved) = (new_password(), new_password());
        v.create_with(&password, TEST_COST).unwrap();
        v.set("https://a.test me", &secret(&saved)).unwrap();
        v.lock();
        let original = std::fs::read_to_string(&v.path).unwrap();
        let mut value: Value = serde_json::from_str(&original).unwrap();
        // Flip one ciphertext byte.
        let data = value["data"].as_str().unwrap().to_owned();
        let flipped = format!("{}{}", if data.starts_with('0') { '1' } else { '0' }, &data[1..]);
        value["data"] = flipped.into();
        std::fs::write(&v.path, value.to_string()).unwrap();
        assert!(v.unlock(&password).is_err());
        // Lowering the stored cost (to make guessing cheaper) also fails.
        let mut value: Value = serde_json::from_str(&original).unwrap();
        value["t"] = 2.into();
        std::fs::write(&v.path, value.to_string()).unwrap();
        assert!(v.unlock(&password).is_err());
        // The untouched file still opens.
        std::fs::write(&v.path, &original).unwrap();
        v.unlock(&password).unwrap();
        let _ = std::fs::remove_dir_all(v.path.parent().unwrap());
    }

    #[test]
    fn lock_clears_the_key() {
        let v = vault("lock");
        let (password, saved) = (new_password(), new_password());
        v.create_with(&password, TEST_COST).unwrap();
        v.set("https://a.test me", &secret(&saved)).unwrap();
        v.lock();
        assert!(!v.is_unlocked());
        assert!(v.open.lock().unwrap().is_none());
        assert_eq!(v.get("https://a.test me").unwrap_err(), tr("logins.vault.locked"));
        assert!(v.set("https://a.test me", &secret(&new_password())).is_err());
        let _ = std::fs::remove_dir_all(v.path.parent().unwrap());
    }

    #[test]
    fn an_old_file_does_not_bring_back_a_longer_time() {
        let v = vault("old-copy");
        let (password, saved) = (new_password(), new_password());
        v.create_with(&password, TEST_COST).unwrap();
        v.approve(VaultLock::Quit).unwrap();
        let old = std::fs::read(&v.path).unwrap();
        v.approve(VaultLock::Min15).unwrap();
        std::fs::write(&v.path, old).unwrap();
        v.set("https://a.test me", &secret(&saved)).unwrap();
        assert_eq!(v.approved(), Some(VaultLock::Min15));
        v.lock();
        v.unlock(&password).unwrap();
        assert_eq!(v.approved(), Some(VaultLock::Min15), "also written back");
        let _ = std::fs::remove_dir_all(v.path.parent().unwrap());
    }

    #[test]
    fn only_a_use_by_the_user_puts_off_the_lock() {
        let v = vault("peek");
        let (password, saved) = (new_password(), new_password());
        v.create_with(&password, TEST_COST).unwrap();
        v.set("https://a.test me", &secret(&saved)).unwrap();
        let used = || v.open.lock().unwrap().as_ref().unwrap().used;
        let before = used();
        assert_eq!(v.peek("https://a.test me").unwrap(), secret(&saved));
        assert_eq!(used(), before);
        v.get("https://a.test me").unwrap();
        assert!(used() > before);
        v.lock();
        assert_eq!(v.peek("https://a.test me").unwrap_err(), tr("logins.vault.locked"));
        let _ = std::fs::remove_dir_all(v.path.parent().unwrap());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn creating_hardens_the_process() {
        let v = vault("harden");
        let password = new_password();
        v.create_with(&password, TEST_COST).unwrap();
        // SAFETY: reads this process's dumpable flag.
        assert_eq!(unsafe { libc::prctl(libc::PR_GET_DUMPABLE, 0, 0, 0, 0) }, 0);
        let _ = std::fs::remove_dir_all(v.path.parent().unwrap());
    }

    #[test]
    fn locks_when_idle_or_after_sleep() {
        let minutes = |n: u64| Duration::from_secs(n * 60);
        for (lock, limit) in [(VaultLock::Min15, 15), (VaultLock::Hour1, 60), (VaultLock::Hour4, 240)] {
            assert!(!should_lock(minutes(limit - 1), lock, TICK));
            assert!(should_lock(minutes(limit), lock, TICK));
        }
        assert!(!should_lock(minutes(60 * 24 * 7), VaultLock::Quit, TICK));
        assert!(VaultLock::ALL.iter().all(|lock| should_lock(Duration::ZERO, *lock, SLEPT)));
        let v = vault("tick");
        let password = new_password();
        v.create_with(&password, TEST_COST).unwrap();
        let start = *v.tick.lock().unwrap();
        v.tick(start + TICK, VaultLock::Quit);
        assert!(v.is_unlocked());
        // The next tick comes ten minutes late: the computer slept.
        v.tick(start + TICK + Duration::from_secs(600), VaultLock::Quit);
        assert!(!v.is_unlocked());
        let _ = std::fs::remove_dir_all(v.path.parent().unwrap());
    }

    /// A longer time in `settings.json` counts only after the user chose it in the app.
    #[test]
    fn a_longer_auto_lock_needs_the_user() {
        let v = vault("approve");
        let password = new_password();
        v.create_with(&password, TEST_COST).unwrap();
        let unused = |v: &Vault, minutes: u64| {
            let past = Instant::now().checked_sub(Duration::from_secs(minutes * 60)).expect("uptime");
            v.open.lock().unwrap().as_mut().unwrap().used = past;
            *v.tick.lock().unwrap() + TICK
        };
        let now = unused(&v, 20);
        v.tick(now, VaultLock::Quit);
        assert!(!v.is_unlocked(), "the file alone does not lengthen it");
        assert!(v.approve(VaultLock::Quit).is_err(), "not while locked");

        v.unlock(&password).unwrap();
        v.approve(VaultLock::Hour1).unwrap();
        v.lock();
        v.unlock(&password).unwrap();
        assert_eq!(v.approved(), Some(VaultLock::Hour1), "kept in the vault");
        let now = unused(&v, 20);
        v.tick(now, VaultLock::Quit);
        assert!(v.is_unlocked());
        // The time is readable in the file, and a changed one does not open.
        let text = std::fs::read_to_string(&v.path).unwrap();
        assert!(text.contains(r#""lock":"1h""#));
        let forged = Vault::new(v.path.with_file_name("forged.vault"));
        std::fs::write(&forged.path, text.replace(r#""lock":"1h""#, r#""lock":"quit""#)).unwrap();
        assert!(forged.unlock(&password).is_err());
        // Shorter needs nobody's approval.
        let now = unused(&v, 20);
        v.tick(now, VaultLock::Min15);
        assert!(!v.is_unlocked());
        let _ = std::fs::remove_dir_all(v.path.parent().unwrap());
    }
}
