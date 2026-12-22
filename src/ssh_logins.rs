//! Saved SSH logins: one list for terminals, remote folders and SFTP.
//!
//! The list (`~/.config/cozzle/ssh-logins.json`) holds no secret. A password or key passphrase goes
//! where the browser logins' secrets go (`logins`: the macOS Keychain, the vault on Linux and Windows).
//! Any program of the user can edit the list file, so nothing in it decides where a secret may go:
//! the secret is stored under the exact `user@host:port`, together with what it is (a password is
//! never sent as anything else, a passphrase never sent to a server) and the host key it belongs to.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use serde_json::{Value, json};
use zeroize::{Zeroize, Zeroizing};

use crate::i18n::tr;
use crate::logins::{Secret, in_store};
use crate::remote::{Target, word_ok};

/// Longest name shown in lists and cards, in characters.
const MAX_NAME: usize = 64;
/// ssh cuts longer names out of its password prompt, which must match whole (`ssh_auth`).
const MAX_USER: usize = 30;
const MAX_HOST: usize = 128;
/// Config files larger than this are not read for the host list.
const MAX_CONFIG: u64 = 256 * 1024;
/// A program of the system's OpenSSH, never one found on PATH: a program that gets secrets must not be
/// one that anything running as the user could have put there.
fn tool(name: &str) -> String {
    #[cfg(windows)]
    return format!(r"{}\{name}.exe", openssh_dir());
    #[cfg(not(windows))]
    format!("/usr/bin/{name}")
}

/// The OpenSSH an administrator installed, which may be newer, or the one that comes with Windows.
#[cfg(windows)]
fn openssh_dir() -> String {
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buffer = [0u16; 260];
    // SAFETY: the buffer is as long as the call is told. Asked of the system, because the user's
    // environment can name any folder.
    let len = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    let system = match buffer.get(..len).filter(|b| !b.is_empty()) {
        Some(path) => String::from_utf16_lossy(path),
        None => r"C:\Windows\System32".to_owned(),
    };
    let installed = format!(r"{}\Program Files\OpenSSH", system.get(..2).unwrap_or("C:"));
    match Path::new(&installed).join("ssh.exe").is_file() {
        true => installed,
        false => format!(r"{system}\OpenSSH"),
    }
}

pub fn ssh() -> &'static str {
    static PATH: LazyLock<String> = LazyLock::new(|| tool("ssh"));
    &PATH
}

pub fn sftp() -> &'static str {
    static PATH: LazyLock<String> = LazyLock::new(|| tool("sftp"));
    &PATH
}

pub fn keygen() -> &'static str {
    static PATH: LazyLock<String> = LazyLock::new(|| tool("ssh-keygen"));
    &PATH
}

/// A path as an ssh option may hold it: in options ssh reads a backslash as an escape, and Windows takes
/// either slash.
pub fn slashed(path: &str) -> String {
    if cfg!(windows) { path.replace('\\', "/") } else { path.to_owned() }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Method {
    #[default]
    Password,
    /// A private key file, with or without a saved passphrase.
    Key,
    /// The system's SSH agent and the user's own ssh settings.
    Agent,
}

impl Method {
    pub fn id(self) -> &'static str {
        match self {
            Method::Password => "password",
            Method::Key => "key",
            Method::Agent => "agent",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Method::Password, Method::Key, Method::Agent]
            .into_iter()
            .find(|m| m.id() == text)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SshLogin {
    pub name: String,
    pub host: String,
    pub port: u16,
    pub user: String,
    pub method: Method,
    /// Key file, for `Method::Key`. Absolute or `~/...`.
    pub key: String,
    /// A passphrase for the key is saved.
    pub passphrase: bool,
    /// Jump host, `[user@]host[:port]`, or empty.
    pub jump: String,
}

impl SshLogin {
    /// `user@host:port`, the identity of a login. Secrets are stored and released by it.
    pub fn dest(&self) -> String {
        format!("{}@{}:{}", self.user, self.host, self.port)
    }

    /// The remote home folder on this login's host.
    pub fn target(&self) -> Target {
        Target {
            user: Some(self.user.clone()),
            host: self.host.clone(),
            port: Some(self.port),
            path: "~".into(),
        }
    }

    pub fn is_same_but_name(&self, other: &SshLogin) -> bool {
        *self == SshLogin { name: self.name.clone(), ..other.clone() }
    }

    /// Whether signing in needs a secret from cozzle. Otherwise ssh runs as the user set it up.
    pub fn has_secret(&self) -> bool {
        match self.method {
            Method::Password => true,
            Method::Key => self.passphrase,
            Method::Agent => false,
        }
    }

    pub fn key_path(&self) -> PathBuf {
        match (self.key.strip_prefix("~/"), crate::sessions::home_dir()) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => PathBuf::from(&self.key),
        }
    }

    /// The key file as it is passed to ssh, which repeats it in its question about the passphrase.
    pub fn key_option(&self) -> Option<String> {
        self.key_path().to_str().map(slashed)
    }

    /// Cleans the fields and refuses what ssh or a shell could read as something else.
    pub fn checked(mut self) -> Result<Self, String> {
        let trim = |s: &mut String| *s = s.trim().to_owned();
        for field in [&mut self.name, &mut self.host, &mut self.user, &mut self.key, &mut self.jump] {
            trim(field);
        }
        self.host.make_ascii_lowercase();
        if self.host.is_empty() {
            return Err(tr("ssh.error.need_host").into());
        }
        if self.user.is_empty() {
            return Err(tr("ssh.error.need_user").into());
        }
        if !word_ok(&self.host) || self.host.len() > MAX_HOST {
            return Err(tr("ssh.error.host").into());
        }
        if !word_ok(&self.user) || self.user.len() > MAX_USER {
            return Err(tr("ssh.error.user").into());
        }
        if self.port == 0 {
            return Err(tr("ssh.error.port").into());
        }
        if !self.jump.is_empty() && Jump::parse(&self.jump).is_none() {
            return Err(tr("ssh.error.jump").into());
        }
        if self.method == Method::Key {
            let absolute = self.key.starts_with("~/") || Path::new(&self.key).is_absolute();
            // ssh expands `%` and `${}` in key paths.
            let plain = !self.key.contains(['%', '$', '"']) && !self.key.chars().any(char::is_control);
            if !absolute || !plain || !self.key_path().is_file() {
                return Err(tr("ssh.error.key").into());
            }
        } else {
            self.key.clear();
        }
        if self.name.is_empty() {
            self.name = format!("{}@{}", self.user, self.host);
        }
        if !name_ok(&self.name) {
            return Err(tr("ssh.error.name").into());
        }
        Ok(self)
    }
}

fn name_ok(name: &str) -> bool {
    !name.is_empty() && name.chars().count() <= MAX_NAME && !name.chars().any(char::is_control)
}

/// A jump host from a saved login or the ssh config's `ProxyJump` (one hop).
#[derive(Debug, PartialEq)]
pub struct Jump {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<u16>,
}

impl Jump {
    pub fn parse(text: &str) -> Option<Self> {
        let (user, rest) = match text.split_once('@') {
            Some((user, rest)) => (Some(user), rest),
            None => (None, text),
        };
        let (host, port) = match rest.split_once(':') {
            Some((host, port)) => (host, Some(port.parse().ok().filter(|p| *p > 0)?)),
            None => (rest, None),
        };
        (word_ok(host) && user.is_none_or(word_ok)).then(|| Jump {
            user: user.map(str::to_owned),
            host: host.to_owned(),
            port,
        })
    }
}

/// What is stored for one `user@host:port`.
#[derive(Default)]
pub struct Stored {
    /// `Method::Password` or `Method::Key` (a passphrase).
    pub kind: Method,
    pub secret: Zeroizing<String>,
    /// The host key (`type base64`) the user trusted for this secret, or empty before the first use.
    pub host_key: String,
}

/// Account of the stored secret. Never equal to a browser login's (`https://host user`).
fn account(dest: &str) -> String {
    format!("ssh://{dest}")
}

/// Waits for the store, so never call it on the UI thread.
pub fn stored(dest: &str) -> Result<Stored, String> {
    let dest = dest.to_owned();
    smol::block_on(in_store(true, move || stored_now(&dest)))
}

/// `stored` for commands that cozzle repeats by itself: they do not keep the vault open.
pub fn peek_stored(dest: &str) -> Result<Stored, String> {
    let dest = dest.to_owned();
    smol::block_on(in_store(true, move || parse_stored(&dest, crate::logins::ssh_secret_peek)))
}

fn stored_now(dest: &str) -> Result<Stored, String> {
    parse_stored(dest, crate::logins::ssh_secret_get)
}

fn parse_stored(dest: &str, read: fn(&str) -> Result<Secret, String>) -> Result<Stored, String> {
    if !crate::policy::current().saved_logins() {
        return Err(tr("policy.off").into());
    }
    let mut raw = read(&account(dest))?;
    let value = serde_json::from_str::<Value>(&raw.password);
    raw.wipe();
    let mut value = value.map_err(|_| tr("logins.error.keychain_shape").to_owned())?;
    let mut take = |key: &str| match value[key].take() {
        Value::String(text) => text,
        _ => String::new(),
    };
    Ok(Stored {
        kind: Method::parse(&take("kind")).ok_or(tr("logins.error.keychain_shape"))?,
        secret: take("secret").into(),
        host_key: take("hostKey"),
    })
}

/// `write` is `ssh_secret_replace` for a secret the user just gave.
fn store(dest: &str, stored: &Stored, write: fn(&str, &Secret) -> Result<(), String>) -> Result<(), String> {
    let mut value = json!({
        "kind": stored.kind.id(),
        "secret": stored.secret.as_str(),
        "hostKey": stored.host_key,
    });
    let mut secret = Secret {
        password: value.to_string(),
        totp: String::new(),
        seal: String::new(),
    };
    if let Value::String(text) = &mut value["secret"] {
        text.zeroize();
    }
    let saved = write(&account(dest), &secret);
    secret.wipe();
    saved
}

/// Remembers the host key the user trusted, so the secret goes to no other key from now on, whatever
/// `known_hosts` says later.
pub fn pin_host_key(dest: &str, host_key: &str) -> impl Future<Output = Result<(), String>> + Send + 'static {
    let (dest, host_key) = (dest.to_owned(), host_key.to_owned());
    in_store(false, move || {
        let mut stored = stored_now(&dest)?;
        stored.host_key = host_key;
        store(&dest, &stored, crate::logins::ssh_secret_set)?;
        // A connection that starts now must not go by the old key.
        crate::ssh_auth::forget(&dest);
        Ok(())
    })
}

/// `pin_host_key` when what is stored now passes `fits`, and then what is stored. One read for both, because
/// macOS may ask at every read.
pub fn pin_if(
    dest: &str,
    host_key: &str,
    fits: impl FnOnce(&Stored) -> bool + Send + 'static,
) -> impl Future<Output = Result<Option<Stored>, String>> + Send + 'static {
    let (dest, host_key) = (dest.to_owned(), host_key.to_owned());
    in_store(false, move || {
        let mut stored = stored_now(&dest)?;
        if !fits(&stored) {
            return Ok(None);
        }
        stored.host_key = host_key;
        store(&dest, &stored, crate::logins::ssh_secret_set)?;
        Ok(Some(stored))
    })
}

fn path() -> Option<PathBuf> {
    Some(crate::sessions::home_dir()?.join(".config/cozzle/ssh-logins.json"))
}

/// Saved SSH logins, or none when the organization turned saved logins off.
pub fn load() -> Vec<SshLogin> {
    if !crate::policy::current().saved_logins() {
        return Vec::new();
    }
    load_file()
}

fn load_file() -> Vec<SshLogin> {
    path()
        .and_then(|p| fs::read_to_string(p).ok())
        .map_or_else(Vec::new, |text| parse(&text))
}

/// Reads the list. An entry with a field ssh could misread is dropped, since any program may have
/// written the file.
fn parse(text: &str) -> Vec<SshLogin> {
    let value: Value = serde_json::from_str(text).unwrap_or_default();
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let text = |key: &str| item[key].as_str().unwrap_or_default().to_owned();
            let login = SshLogin {
                name: text("name"),
                host: text("host"),
                port: u16::try_from(item["port"].as_u64()?).ok().filter(|p| *p > 0)?,
                user: text("user"),
                method: Method::parse(&text("method"))?,
                key: text("key"),
                passphrase: item["passphrase"].as_bool().unwrap_or(false),
                jump: text("jump"),
            };
            let missing_key = login.method == Method::Key && !login.key_path().is_file();
            if missing_key {
                // The key may be on a disk that is not mounted now; ssh reports it when used.
                let plain = !login.key.contains(['%', '$', '"']) && !login.key.chars().any(char::is_control);
                let named = name_ok(&login.name) && word_ok(&login.host) && word_ok(&login.user);
                let jump = login.jump.is_empty() || Jump::parse(&login.jump).is_some();
                return (plain && named && jump).then_some(login);
            }
            login.checked().ok()
        })
        .collect()
}

fn to_json(login: &SshLogin) -> Value {
    json!({
        "name": login.name,
        "host": login.host,
        "port": login.port,
        "user": login.user,
        "method": login.method.id(),
        "key": login.key,
        "passphrase": login.passphrase,
        "jump": login.jump,
    })
}

fn save(list: &[SshLogin]) -> Result<(), String> {
    let path = path().ok_or(tr("logins.error.no_home"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let items: Vec<Value> = list.iter().map(to_json).collect();
    let text = serde_json::to_string_pretty(&items).map_err(|e| e.to_string())?;
    // Through a temporary file, so a crash never leaves half a list.
    let temp = path.with_extension(format!("json.{}", std::process::id()));
    fs::write(&temp, text)
        .and_then(|()| fs::rename(&temp, &path))
        .map_err(|e| e.to_string())
}

/// What happens to the stored secret when a login is saved.
#[derive(Debug, PartialEq)]
enum Change {
    /// Store the new one. The host key is trusted again at the next use.
    Replace,
    Keep,
    /// The login needs none.
    Drop,
}

/// `new` is the typed secret: None or empty keeps the saved one. A saved secret stays only with the
/// same `user@host:port` and the same kind, so changing the host never carries a password along.
fn change(old: Option<&SshLogin>, login: &SshLogin, new: Option<&str>) -> Result<Change, String> {
    if login.method == Method::Agent {
        return Ok(Change::Drop);
    }
    if new.is_some_and(|s| !s.is_empty()) {
        return Ok(Change::Replace);
    }
    let same = old.is_some_and(|o| {
        o.dest() == login.dest() && o.method == login.method && o.key == login.key && o.has_secret()
    });
    match login.method {
        _ if same => Ok(Change::Keep),
        Method::Password => Err(tr("ssh.error.need_password").into()),
        _ => Ok(Change::Drop),
    }
}

/// Adds `login`, or replaces `old`, which must still be in the list exactly so: a name may have moved to
/// another login meanwhile. `secret` is a password or a key passphrase.
pub fn upsert(
    old: Option<SshLogin>,
    login: SshLogin,
    secret: Option<Zeroizing<String>>,
) -> impl Future<Output = Result<(), String>> + Send + 'static {
    in_store(false, move || upsert_now(old.as_ref(), login, secret.as_ref().map(|s| s.as_str())))
}

fn upsert_now(old: Option<&SshLogin>, login: SshLogin, secret: Option<&str>) -> Result<(), String> {
    if !crate::policy::current().saved_logins() {
        return Err(tr("policy.off").into());
    }
    let mut login = login.checked()?;
    let mut list = load_file();
    let at = match old {
        Some(old) => Some(list.iter().position(|l| l == old).ok_or(tr("ssh.error.gone"))?),
        None => None,
    };
    let others = || list.iter().enumerate().filter(|(i, _)| Some(*i) != at).map(|(_, l)| l);
    if others().any(|l| l.name == login.name || l.dest() == login.dest()) {
        return Err(tr("ssh.error.duplicate").into());
    }
    let before = at.map(|i| list[i].clone());
    let what = change(before.as_ref(), &login, secret)?;
    let had_secret = before.as_ref().is_some_and(SshLogin::has_secret);
    // A locked vault would keep the old secret after the row changed.
    if (what != Change::Drop || had_secret) && !crate::logins::unlocked() {
        return Err(tr("logins.vault.locked").into());
    }
    login.passphrase = login.method == Method::Key && what != Change::Drop;
    if what == Change::Replace {
        let stored = Stored {
            kind: login.method,
            secret: secret.unwrap_or_default().to_owned().into(),
            host_key: String::new(),
        };
        store(&login.dest(), &stored, crate::logins::ssh_secret_replace)?;
    }
    let gone = before.filter(|b| {
        b.has_secret()
            && (what == Change::Drop || b.dest() != login.dest())
            // The file may have been edited by hand: keep a secret that another entry uses.
            && !others().any(|l| l.has_secret() && l.dest() == b.dest())
    });
    crate::ssh_auth::forget(&login.dest());
    let replaced = at.map(|i| list[i].clone()).filter(|old| !old.is_same_but_name(&login));
    match at {
        Some(i) => list[i] = login,
        None => list.push(login),
    }
    save(&list)?;
    if let Some(old) = replaced {
        crate::ssh_auth::forget(&old.dest());
        crate::remote::stop_sharing(&old.target());
    }
    // Last, so that an error here leaves no new login without its row.
    gone.map_or(Ok(()), |gone| crate::logins::ssh_secret_delete(&account(&gone.dest())))
}

/// Deletes `gone`, which must still be in the list exactly so.
pub fn remove(gone: SshLogin) -> impl Future<Output = Result<(), String>> + Send + 'static {
    in_store(false, move || remove_now(&gone))
}

fn remove_now(gone: &SshLogin) -> Result<(), String> {
    let mut list = load_file();
    let at = list.iter().position(|l| l == gone).ok_or(tr("ssh.error.gone"))?;
    let login = list.remove(at);
    if login.has_secret() && !list.iter().any(|l| l.has_secret() && l.dest() == login.dest()) {
        if !crate::logins::unlocked() {
            return Err(tr("logins.vault.locked").into());
        }
        crate::logins::ssh_secret_delete(&account(&login.dest()))?;
    }
    crate::ssh_auth::forget(&login.dest());
    save(&list)?;
    crate::remote::stop_sharing(&login.target());
    Ok(())
}

/// The list for agents: no secret, and not the key's path. `access` is null until something found it out.
pub fn list_json() -> Value {
    let item = |l: &SshLogin| {
        let access = crate::ssh_kind::known(l).map(crate::ssh_kind::Kind::id);
        json!({ "name": l.name, "host": l.host, "port": l.port, "user": l.user, "method": l.method.id(), "jump": l.jump, "access": access })
    };
    Value::Array(load().iter().map(item).collect())
}

/// `ssh` with the config file the user's ssh reads. Tests and debug builds can name another file, so tests
/// never read the real one.
pub fn config_args() -> Vec<String> {
    #[cfg(any(test, debug_assertions))]
    if let Ok(file) = std::env::var("COZZLE_SSH_CONFIG") {
        return vec!["-F".into(), file];
    }
    Vec::new()
}

fn config_path() -> Option<PathBuf> {
    match config_args().pop() {
        Some(file) => Some(file.into()),
        None => Some(crate::sessions::home_dir()?.join(".ssh/config")),
    }
}

/// `Host` names in the ssh config (and its plain `Include`s) that name one host, to choose from.
/// Read only.
pub fn config_hosts() -> Vec<String> {
    let Some(path) = config_path() else {
        return Vec::new();
    };
    let Some(text) = read_small(&path) else {
        return Vec::new();
    };
    let dir = path.parent().unwrap_or(Path::new("/"));
    let mut hosts = Vec::new();
    for line in text.lines() {
        match directive(line) {
            Some(("include", files)) => {
                for file in files.split_whitespace() {
                    for text in included(dir, file).iter().filter_map(|p| read_small(p)) {
                        add_hosts(&text, &mut hosts);
                    }
                }
            }
            _ => add_hosts(line, &mut hosts),
        }
    }
    hosts
}

fn read_small(path: &Path) -> Option<String> {
    let small = fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_CONFIG);
    small.then(|| fs::read_to_string(path).ok()).flatten()
}

/// A config line as (lowercase keyword, rest).
fn directive(line: &str) -> Option<(&'static str, &str)> {
    let line = line.trim();
    let (word, rest) = line.split_once(|c: char| c.is_whitespace() || c == '=')?;
    let word = ["host", "include"].into_iter().find(|w| word.eq_ignore_ascii_case(w))?;
    Some((word, rest.trim_start_matches(['=', ' ', '\t'])))
}

fn add_hosts(text: &str, hosts: &mut Vec<String>) {
    for (word, names) in text.lines().filter_map(directive) {
        if word == "host" {
            for name in names.split_whitespace().filter(|n| word_ok(n)) {
                if !hosts.iter().any(|h| h == name) {
                    hosts.push(name.to_owned());
                }
            }
        }
    }
}

/// Files an `Include` names: a path, or a `*` in its last part.
fn included(dir: &Path, file: &str) -> Vec<PathBuf> {
    let path = match (file.strip_prefix("~/"), crate::sessions::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => dir.join(file),
    };
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_owned();
    let Some((start, end)) = name.split_once('*') else {
        return vec![path];
    };
    let fits = |n: &str| n.len() >= start.len() + end.len() && n.starts_with(start) && n.ends_with(end);
    let mut files: Vec<PathBuf> = path
        .parent()
        .and_then(|d| fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(fits))
        .map(|e| e.path())
        .collect();
    files.sort();
    files
}

/// What the local ssh would use for a destination, from `ssh -G` (lowercase keyword, value). No network.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resolved(Vec<(String, String)>);

impl Resolved {
    pub fn parse(text: &str) -> Self {
        let pair = |l: &str| l.split_once(' ').map(|(k, v)| (k.to_owned(), v.to_owned()));
        Self(text.lines().filter_map(pair).collect())
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    pub fn all<'a>(&'a self, key: &'a str) -> impl Iterator<Item = &'a str> {
        self.0.iter().filter(move |(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// `get`, with ssh's word for "not set" left out.
    pub fn set(&self, key: &str) -> Option<&str> {
        self.get(key).filter(|v| *v != "none" && !v.is_empty())
    }

    /// (user, host, port) ssh would connect to.
    pub fn dest(&self) -> Option<(String, String, u16)> {
        Some((
            self.get("user")?.to_owned(),
            self.get("hostname")?.to_ascii_lowercase(),
            self.get("port")?.parse().ok()?,
        ))
    }
}

pub fn resolve(target: &Target) -> Option<Resolved> {
    let mut args = config_args();
    args.push("-G".into());
    if let Some(port) = target.port {
        args.extend(["-p".into(), port.to_string()]);
    }
    if let Some(user) = &target.user {
        args.extend(["-l".into(), user.clone()]);
    }
    args.extend(["--".into(), target.host.clone()]);
    let out = crate::background::command(ssh())
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())?;
    Some(Resolved::parse(&String::from_utf8_lossy(&out.stdout)))
}

/// A new login filled in from a config host: where it leads, its key and its jump host.
pub fn from_config(host: &str) -> Option<SshLogin> {
    let target = Target::parse(host).ok()?;
    let resolved = resolve(&target)?;
    let (user, hostname, port) = resolved.dest()?;
    // ssh lists its default key names too; a key the config names comes first and exists.
    let home = crate::sessions::home_dir()?;
    let key = resolved
        .all("identityfile")
        .find(|k| !DEFAULT_KEYS.contains(&k.rsplit('/').next().unwrap_or(k)))
        .filter(|k| k.strip_prefix("~/").map_or_else(|| PathBuf::from(k), |r| home.join(r)).is_file())
        .unwrap_or_default();
    Some(SshLogin {
        name: host.to_owned(),
        host: hostname,
        port,
        user,
        method: if key.is_empty() { Method::Password } else { Method::Key },
        key: key.to_owned(),
        passphrase: false,
        jump: resolved
            .set("proxyjump")
            .filter(|j| Jump::parse(j).is_some())
            .unwrap_or_default()
            .to_owned(),
    })
}

const DEFAULT_KEYS: &[&str] = &[
    "id_rsa", "id_ecdsa", "id_ecdsa_sk", "id_ed25519", "id_ed25519_sk", "id_dsa", "id_xmss",
    "id_mldsa44_ed25519",
];

#[cfg(test)]
mod tests {
    use super::*;

    proptest::proptest! {
        /// The list file, the ssh config and the answer of `ssh -G` may hold anything.
        #[test]
        fn outside_text_never_panics(text in "[a-zA-Z가é0-9{}:\"\\[\\],@=*~./ \\n\\-]{0,60}") {
            parse(&text);
            parse(&serde_json::json!([{ "name": text, "host": text, "port": 22, "user": text, "method": "key", "key": text, "jump": text }]).to_string());
            Jump::parse(&text);
            directive(&text);
            add_hosts(&format!("Host {text}"), &mut Vec::new());
            let resolved = Resolved::parse(&text);
            resolved.dest();
            let user = Resolved::parse(&format!("user {text}"));
            proptest::prop_assert_eq!(user.get("user"), text.split('\n').next());
        }
    }

    pub fn login(user: &str, host: &str, port: u16) -> SshLogin {
        SshLogin {
            name: format!("{user}-{host}"),
            host: host.into(),
            port,
            user: user.into(),
            ..Default::default()
        }
    }

    #[test]
    fn a_key_is_pinned_only_while_the_login_fits() {
        let dest = "me@pin-if.test:22";
        let stored = Stored { kind: Method::Password, secret: "s".to_owned().into(), host_key: String::new() };
        store(dest, &stored, crate::logins::ssh_secret_set).expect("writes");
        let pin = |fits: bool| smol::block_on(pin_if(dest, "ssh-ed25519 AAAA", move |_| fits)).expect("reads");
        let key = || stored_now(dest).expect("reads").host_key;
        assert!(pin(false).is_none());
        assert_eq!(key(), "");
        assert_eq!(pin(true).expect("fits").secret.as_str(), "s");
        assert_eq!(key(), "ssh-ed25519 AAAA");
    }

    #[test]
    fn refuses_fields_ssh_could_misread() {
        assert_eq!(login("me", "Box.Test", 22).checked().unwrap().host, "box.test");
        assert_eq!(
            SshLogin { name: " ".into(), ..login("me", "box", 22) }.checked().unwrap().name,
            "me@box"
        );
        for (user, host, port) in [
            ("me", "-oProxyCommand=x", 22),
            ("-l", "box", 22),
            ("me", "box;id", 22),
            ("me", "a b", 22),
            ("me", "", 22),
            ("", "box", 22),
            ("me", "box", 0),
            ("a-user-name-longer-than-thirty-letters", "box", 22),
        ] {
            assert!(login(user, host, port).checked().is_err(), "{user} {host} {port}");
        }
        for jump in ["a b", "-J x", "a,b", "me@bad host", "h:0", "h:x"] {
            let l = SshLogin { jump: jump.into(), ..login("me", "box", 22) };
            assert!(l.checked().is_err(), "{jump}");
        }
        let key = |key: &str| SshLogin { method: Method::Key, key: key.into(), ..login("me", "box", 22) };
        for bad in ["", "relative", "/no/such/key", "/tmp/%h", "/tmp/${X}"] {
            assert!(key(bad).checked().is_err(), "{bad}");
        }
    }

    #[test]
    fn the_list_file_cannot_smuggle_options() {
        let text = r#"[
            {"name":"ok","host":"box","port":22,"user":"me","method":"password"},
            {"name":"opt","host":"-oProxyCommand=x","port":22,"user":"me","method":"agent"},
            {"name":"key","host":"box2","port":22,"user":"me","method":"key","key":"/gone/%h"},
            {"name":"port","host":"box","port":99999,"user":"me","method":"password"},
            {"name":"two\nlines","host":"box3","port":22,"user":"me","method":"key","key":"/gone/key"},
            {"name":"odd","host":"box","port":22,"user":"me","method":"telnet"}
        ]"#;
        let names: Vec<String> = parse(text).into_iter().map(|l| l.name).collect();
        assert_eq!(names, ["ok"]);
    }

    #[test]
    fn a_secret_never_follows_a_changed_destination() {
        let old = login("me", "box", 22);
        // The same destination keeps the secret; a typed one replaces it.
        assert_eq!(change(Some(&old), &old, None), Ok(Change::Keep));
        assert_eq!(change(Some(&old), &old, Some("")), Ok(Change::Keep));
        assert_eq!(change(Some(&old), &old, Some("pw")), Ok(Change::Replace));
        // Another host, port or user needs the password again.
        for moved in [login("me", "evil", 22), login("me", "box", 2222), login("you", "box", 22)] {
            assert!(change(Some(&old), &moved, None).is_err(), "{}", moved.dest());
        }
        assert!(change(None, &old, None).is_err());
        // A password does not turn into a passphrase, or a passphrase into a password.
        let key = SshLogin { method: Method::Key, key: "/k".into(), passphrase: true, ..old.clone() };
        assert_eq!(change(Some(&old), &key, None), Ok(Change::Drop));
        assert!(change(Some(&key), &old, None).is_err());
        let other_key = SshLogin { key: "/other".into(), ..key.clone() };
        assert_eq!(change(Some(&key), &key, None), Ok(Change::Keep));
        assert_eq!(change(Some(&key), &other_key, None), Ok(Change::Drop));
        assert_eq!(
            change(Some(&old), &SshLogin { method: Method::Agent, ..old.clone() }, Some("x")),
            Ok(Change::Drop)
        );
    }

    #[test]
    fn lists_config_hosts_without_patterns() {
        let mut hosts = Vec::new();
        add_hosts("Host prod *.lan !bad\n  HostName 10.0.0.1\nhost=dev\nMatch host x\nHost prod\n", &mut hosts);
        assert_eq!(hosts, ["prod", "dev"]);
        assert_eq!(directive("Include ~/.ssh/conf.d/*"), Some(("include", "~/.ssh/conf.d/*")));
    }

    #[test]
    fn reads_resolved_options() {
        let r = Resolved::parse("user me\nhostname Box.Test\nport 2222\nproxycommand none\nidentityfile ~/.ssh/a\nidentityfile ~/.ssh/b\n");
        assert_eq!(r.dest(), Some(("me".into(), "box.test".into(), 2222)));
        assert_eq!(r.set("proxycommand"), None);
        assert_eq!(r.all("identityfile").count(), 2);
        assert_eq!(Jump::parse("j@hop:22").unwrap().port, Some(22));
    }
}
