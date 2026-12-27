//! What seals the saved session cookies on Windows and Linux (`session_cookies`).
//!
//! Windows encrypts them for the signed-in account (DPAPI). On Linux a random key in the user's keyring
//! (Secret Service) seals them with ChaCha20-Poly1305, and only a keyring that is already open is used:
//! cozzle never unlocks one and never makes it ask. Without either, nothing is saved.
//!
//! This keeps the cookies from who copies the files. It does not stop another program of the same user, which
//! can use both stores too; only the login vault (`login_vault`), with its master password, does.

use crate::browser_data::NotKept;

/// The key of this run. Asked for once it is needed, and again after each time there was none. The lock
/// stays taken meanwhile, so that two saves never make two keys.
pub async fn current() -> Result<std::sync::Arc<Key>, NotKept> {
    static KEY: smol::lock::Mutex<Option<std::sync::Arc<Key>>> = smol::lock::Mutex::new(None);
    let mut kept = KEY.lock().await;
    if let Some(key) = &*kept {
        return Ok(key.clone());
    }
    let key = std::sync::Arc::new(Key::ask().await?);
    *kept = Some(key.clone());
    Ok(key)
}

#[cfg(not(windows))]
pub use keyring::Key;
#[cfg(windows)]
pub use windows_account::Key;

#[cfg(windows)]
mod windows_account {
    use windows_sys::Win32::Foundation::{GetLastError, LocalFree};
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use zeroize::{Zeroize as _, Zeroizing};

    /// Windows keeps the key itself.
    pub struct Key;

    impl Key {
        pub async fn ask() -> Result<Self, crate::browser_data::NotKept> {
            Ok(Self)
        }

        #[cfg(test)]
        pub fn for_test() -> Self {
            Self
        }

        /// Encrypts `plain` for this account. Only the same `label` opens it.
        pub fn seal(&self, label: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
            // SAFETY: the inputs outlive the call, and the output is a blob that Windows made.
            convert(plain, label, |data, label, out| unsafe {
                CryptProtectData(
                    data,
                    std::ptr::null(),
                    label,
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    out,
                )
            })
            .map(|sealed| sealed.to_vec())
        }

        pub fn open(&self, label: &str, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
            // SAFETY: as in `seal`.
            convert(sealed, label, |data, label, out| unsafe {
                CryptUnprotectData(
                    data,
                    std::ptr::null_mut(),
                    label,
                    std::ptr::null(),
                    std::ptr::null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    out,
                )
            })
            .ok()
        }
    }

    type Blob = CRYPT_INTEGER_BLOB;

    /// Runs `call` on `data` and takes over the memory it answers with.
    fn convert(
        data: &[u8],
        label: &str,
        call: impl FnOnce(*const Blob, *const Blob, *mut Blob) -> windows_sys::core::BOOL,
    ) -> Result<Zeroizing<Vec<u8>>, String> {
        let blob = |bytes: &[u8]| -> Result<Blob, String> {
            let size = u32::try_from(bytes.len()).map_err(|_| "too much data".to_owned())?;
            // The calls only read their inputs.
            Ok(Blob { cbData: size, pbData: bytes.as_ptr().cast_mut() })
        };
        let (data, label) = (blob(data)?, blob(label.as_bytes())?);
        let mut out = Blob { cbData: 0, pbData: std::ptr::null_mut() };
        if call(&data, &label, &mut out) == 0 {
            // SAFETY: reads this thread's last error.
            return Err(format!("Windows error {}", unsafe { GetLastError() }));
        }
        if out.pbData.is_null() {
            return Err("Windows gave no data".to_owned());
        }
        // SAFETY: the call succeeded, so `out` names `cbData` bytes, freed once with `LocalFree`.
        unsafe {
            let bytes = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
            let copy = Zeroizing::new(bytes.to_vec());
            bytes.zeroize();
            LocalFree(out.pbData.cast());
            Ok(copy)
        }
    }
}

#[cfg(not(windows))]
mod keyring {
    use ring::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
    use ring::rand::{SecureRandom as _, SystemRandom};
    use zeroize::Zeroizing;

    pub struct Key(LessSafeKey);

    impl Key {
        fn new(bytes: &[u8; 32]) -> Self {
            Self(LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, bytes).expect("32-byte key")))
        }

        #[cfg(target_os = "linux")]
        pub async fn ask() -> Result<Self, crate::browser_data::NotKept> {
            super::secret_service::key().await.map(|bytes| Self::new(&bytes))
        }

        /// macOS keeps session cookies its own way (`browser_data::mac`) and never asks.
        #[cfg(not(target_os = "linux"))]
        #[allow(dead_code)]
        pub async fn ask() -> Result<Self, crate::browser_data::NotKept> {
            Err(crate::browser_data::NotKept::NoKeyring)
        }

        #[cfg(test)]
        pub fn for_test() -> Self {
            Self::new(&random().expect("the system has random bytes"))
        }

        /// Encrypts `plain`. Only the same `label` opens it.
        pub fn seal(&self, label: &str, plain: &[u8]) -> Result<Vec<u8>, String> {
            let failed = || "no random bytes or too much data".to_owned();
            let nonce: [u8; NONCE_LEN] = random().ok_or_else(failed)?;
            let mut data = Zeroizing::new(plain.to_vec());
            let tag = self
                .0
                .seal_in_place_separate_tag(Nonce::assume_unique_for_key(nonce), Aad::from(label), &mut data)
                .map_err(|_| failed())?;
            Ok([&nonce[..], &data[..], tag.as_ref()].concat())
        }

        pub fn open(&self, label: &str, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
            let (nonce, data) = sealed.split_first_chunk::<NONCE_LEN>()?;
            let mut data = Zeroizing::new(data.to_vec());
            let nonce = Nonce::assume_unique_for_key(*nonce);
            let size = self.0.open_in_place(nonce, Aad::from(label), &mut data).ok()?.len();
            data.truncate(size);
            Some(data)
        }
    }

    pub(super) fn random<const N: usize>() -> Option<[u8; N]> {
        let mut bytes = [0; N];
        SystemRandom::new().fill(&mut bytes).ok()?;
        Some(bytes)
    }
}

/// The key in the user's keyring, over D-Bus. Written out here because the library in the tree runs any
/// question the keyring wants to ask, and because its encrypted session uses a 1024-bit exchange. The bus is
/// a socket of this user, and who can listen on it can ask the keyring for the key as well.
#[cfg(target_os = "linux")]
mod secret_service {
    use std::collections::HashMap;

    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};
    use zbus::{Connection, Proxy};
    use zeroize::Zeroizing;

    use crate::browser_data::NotKept;

    /// A keyring that does not answer must not hold the first page back.
    const LIMIT: std::time::Duration = std::time::Duration::from_secs(3);
    const LABEL: &str = "cozzle browser session cookies";
    /// "No object" in the Secret Service.
    const NONE: &str = "/";

    type Bytes = Zeroizing<[u8; 32]>;

    pub async fn key() -> Result<Bytes, NotKept> {
        let late = async {
            smol::Timer::after(LIMIT).await;
            Ok(Err(NotKept::NoKeyring))
        };
        // An error of the bus: no session bus, or no keyring on it.
        smol::future::or(ask(), late).await.unwrap_or(Err(NotKept::NoKeyring))
    }

    async fn proxy(
        bus: &Connection,
        path: impl Into<ObjectPath<'static>>,
        name: &'static str,
    ) -> zbus::Result<Proxy<'static>> {
        Proxy::new(bus, "org.freedesktop.secrets", path.into(), name).await
    }

    async fn ask() -> zbus::Result<Result<Bytes, NotKept>> {
        let bus = Connection::session().await?;
        let root = ObjectPath::from_static_str("/org/freedesktop/secrets")?;
        let service = proxy(&bus, root, "org.freedesktop.Secret.Service").await?;
        let found: OwnedObjectPath = service.call("ReadAlias", &("default",)).await?;
        if found.as_str() == NONE {
            return Ok(Err(NotKept::NoKeyring));
        }
        let keyring = proxy(&bus, found, "org.freedesktop.Secret.Collection").await?;
        if keyring.get_property::<bool>("Locked").await? {
            return Ok(Err(NotKept::Locked));
        }
        let (_, session): (OwnedValue, OwnedObjectPath) =
            service.call("OpenSession", &("plain", Value::from(""))).await?;
        let attributes = HashMap::from([("application", "cozzle"), ("purpose", "browser-session-cookies")]);
        let items: Vec<OwnedObjectPath> = keyring.call("SearchItems", &(&attributes,)).await?;
        if let Some(item) = items.into_iter().next() {
            let item = proxy(&bus, item, "org.freedesktop.Secret.Item").await?;
            if item.get_property::<bool>("Locked").await? {
                return Ok(Err(NotKept::Locked));
            }
            let (_, _, bytes, _): (OwnedObjectPath, Vec<u8>, Vec<u8>, String) =
                item.call("GetSecret", &(&session,)).await?;
            if let Ok(key) = <[u8; 32]>::try_from(&Zeroizing::new(bytes)[..]) {
                return Ok(Ok(Zeroizing::new(key)));
            }
        }
        let Some(key) = super::keyring::random::<32>().map(Zeroizing::new) else {
            return Ok(Err(NotKept::Failed));
        };
        let properties = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Value::from(LABEL)),
            ("org.freedesktop.Secret.Item.Attributes", Value::from(attributes)),
        ]);
        let secret = (&session, Vec::<u8>::new(), key.to_vec(), "application/octet-stream");
        // The second path is a question the keyring wants to show the user. It appears only when called.
        let (made, _question): (OwnedObjectPath, OwnedObjectPath) =
            keyring.call("CreateItem", &(properties, secret, true)).await?;
        Ok(if made.as_str() == NONE { Err(NotKept::Locked) } else { Ok(key) })
    }
}

#[cfg(test)]
mod tests {
    use super::Key;

    #[test]
    fn only_the_same_label_opens_what_was_sealed() {
        let key = Key::for_test();
        let sealed = key.seal("a", b"sid=1").expect("seals");
        assert!(!sealed.windows(5).any(|part| part == b"sid=1"));
        assert_eq!(key.open("a", &sealed).as_deref().map(Vec::as_slice), Some(&b"sid=1"[..]));
        assert!(key.open("b", &sealed).is_none(), "another session's file");
        let mut changed = sealed.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        assert!(key.open("a", &changed).is_none(), "a changed file");
        assert!(key.open("a", b"").is_none() && key.open("a", b"short").is_none());
    }

    /// `vendor/zbus` carries the fix for RUSTSEC-2026-0724: such a message cut the app off from the bus.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_message_with_unknown_header_fields_and_flags_is_read() {
        use zbus::zvariant::{LE, serialized::{Context, Data}};
        let signal = zbus::Message::signal("/", "com.example.Test", "Changed").expect("valid names");
        let mut bytes = signal.endian(LE).build(&()).expect("a message").data().to_vec();
        let mut end = 16 + u32::from_le_bytes(bytes[12..16].try_into().expect("4 bytes")) as usize;
        // Each names a file descriptor that did not come with the message: `h`, then `(sah)`, then `a{sv}` with one.
        let array = b"\x01\0\0\0a\0\0\0\x04\0\0\0\x07\0\0\0";
        let dict = b"\x10\0\0\0\0\0\0\0\x01\0\0\0a\0\x01h\0\0\0\0\x07\0\0\0";
        for (signature, value) in [("h", &b"\x07\0\0\0"[..]), ("(sah)", array), ("a{sv}", dict)] {
            bytes.resize(end.next_multiple_of(8), 0);
            bytes.extend([200, signature.len() as u8]);
            bytes.extend(signature.as_bytes());
            bytes.push(0);
            let alignment = if signature.starts_with('(') { 8 } else { 4 };
            bytes.resize(bytes.len().next_multiple_of(alignment), 0);
            bytes.extend(value);
            end = bytes.len();
        }
        bytes[12..16].copy_from_slice(&((end - 16) as u32).to_le_bytes());
        bytes.resize(end.next_multiple_of(8), 0);
        bytes[2] |= 0x80;
        // SAFETY: a mistake in the bytes only makes reading them fail.
        let read = unsafe { zbus::Message::from_bytes(Data::new(bytes, Context::new_dbus(LE, 0))) }.expect("it is read");
        assert_eq!(read.header().member().map(|name| name.as_str()), Some("Changed"));
    }
}
