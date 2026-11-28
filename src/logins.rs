//! 브라우저 탭의 사이트별 로그인 정보.
//!
//! 목록(사이트 origin·아이디·메모·2단계 인증 여부)만 `~/.config/cozzle/logins.json`에 평문으로 둔다.
//! 비밀번호와 2단계 인증(TOTP) 비밀값은 macOS 키체인에만 넣는다(generic password,
//! service "Cozzle Browser Login", account = "origin 아이디"). 비밀값은 파일·로그·CLI 출력에 남기지 않는다.
//! 채우기는 origin이 정확히 같을 때만 한다(하위 도메인·http/https가 다르면 다른 사이트다).

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

/// 키체인 항목의 service 이름. 디버그 빌드는 시험용 이름으로 바꿀 수 있다(사용자 키체인 항목을 건드리지 않게).
fn service() -> String {
    #[cfg(debug_assertions)]
    if let Ok(name) = std::env::var("COZZLE_KEYCHAIN_SERVICE") {
        return name;
    }
    "Cozzle Browser Login".into()
}

/// 저장한 로그인 한 건. 비밀값은 담지 않는다.
#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    pub origin: String,
    pub username: String,
    pub note: String,
    /// 2단계 인증 비밀값도 키체인에 있는지.
    pub totp: bool,
}

/// 키체인에 넣는 비밀값.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Secret {
    pub password: String,
    pub totp: String,
}

fn path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(PathBuf::from(home).join(".config/cozzle/logins.json"))
}

/// 사이트 주소를 origin(`scheme://host[:port]`)으로 바꾼다. 스킴이 없으면 https다.
/// 기본 포트는 지우고 호스트는 소문자로 둔다. http·https가 아니거나 호스트가 없으면 None.
pub fn origin_of(url: &str) -> Option<String> {
    let url = url.trim();
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
        None => ("https".to_owned(), url),
    };
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    // `user@host`는 받지 않는다. 보이는 이름과 실제 호스트가 달라 속기 쉽다.
    if host.is_empty() || host.contains('@') || host.contains(char::is_whitespace) {
        return None;
    }
    let host = match host.rsplit_once(':') {
        // 포트 없는 IPv6 `[::1]`
        _ if host.starts_with('[') && host.ends_with(']') => host,
        Some((name, port)) => {
            if name.is_empty() || port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let default =
                (scheme == "https" && port == "443") || (scheme == "http" && port == "80");
            if default { name.to_owned() } else { host }
        }
        None => host,
    };
    Some(format!("{scheme}://{host}"))
}

pub fn load() -> Vec<Login> {
    path()
        .and_then(|p| fs::read_to_string(p).ok())
        .map_or_else(Vec::new, |text| parse(&text))
}

/// 목록 파일을 읽는다. 아는 칸만 받는다(에이전트 허락 같은 값이 적혀 있어도 버린다).
fn parse(text: &str) -> Vec<Login> {
    let value: Value = serde_json::from_str(text).unwrap_or_default();
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some(Login {
                origin: origin_of(item["origin"].as_str()?)?,
                username: item["username"].as_str()?.to_owned(),
                note: item["note"].as_str().unwrap_or_default().to_owned(),
                totp: item["totp"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

fn save(list: &[Login]) -> Result<(), String> {
    let path = path().ok_or(crate::i18n::tr("logins.error.no_home"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let items: Vec<Value> = list
        .iter()
        .map(|l| {
            json!({
                "origin": l.origin,
                "username": l.username,
                "note": l.note,
                "totp": l.totp,
            })
        })
        .collect();
    let text = serde_json::to_string_pretty(&items).map_err(|e| e.to_string())?;
    fs::write(&path, text).map_err(|e| e.to_string())
}

/// 그 origin에 정확히 맞는 로그인들.
pub fn for_origin(origin: &str) -> Vec<Login> {
    load().into_iter().filter(|l| l.origin == origin).collect()
}

fn account(origin: &str, username: &str) -> String {
    format!("{origin} {username}")
}

/// 로그인을 더하거나 고친다. `old`는 고치기 전 (origin, 아이디)이다.
/// `secret`이 None이면 키체인의 비밀값을 그대로 둔다(사이트·아이디가 바뀌면 옮긴다).
pub fn upsert(
    old: Option<(&str, &str)>,
    login: Login,
    secret: Option<Secret>,
) -> Result<(), String> {
    let mut list = load();
    let clash = list.iter().any(|l| {
        l.origin == login.origin
            && l.username == login.username
            && old != Some((l.origin.as_str(), l.username.as_str()))
    });
    if clash {
        return Err(crate::i18n::tr("logins.error.duplicate").into());
    }
    let moved = old.filter(|(o, u)| (*o, *u) != (login.origin.as_str(), login.username.as_str()));
    let secret = match (secret, old) {
        (Some(secret), _) => Some(secret),
        (None, Some((o, u))) if moved.is_some() => Some(keychain::get(&service(), &account(o, u))?),
        _ => None,
    };
    let mut login = login;
    if let Some(secret) = &secret {
        login.totp = !secret.totp.trim().is_empty();
        keychain::set(&service(), &account(&login.origin, &login.username), secret)?;
    }
    if let Some((o, u)) = moved {
        keychain::delete(&service(), &account(o, u)).ok();
    }
    match old.and_then(|(o, u)| list.iter().position(|l| l.origin == o && l.username == u)) {
        Some(i) => list[i] = login,
        None => list.push(login),
    }
    save(&list)
}

pub fn remove(origin: &str, username: &str) -> Result<(), String> {
    let mut list = load();
    list.retain(|l| !(l.origin == origin && l.username == username));
    keychain::delete(&service(), &account(origin, username)).ok();
    save(&list)
}

/// 이번 실행 동안 사용자가 에이전트에게 쓰도록 허락한 (origin, 아이디).
/// 파일에 두지 않는다. 목록 파일은 에이전트도 고칠 수 있어 허락을 꾸며 넣을 수 있기 때문이다.
/// 그래서 앱 시트로 받은 허락만 메모리에 두고, 파일에 적힌 값은 읽지 않는다.
static AGENT_ALLOWED: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// 사용자가 앱 안 확인 시트에서 허락했을 때만 부른다.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn allow_agent(origin: &str, username: &str) {
    let mut allowed = AGENT_ALLOWED.lock().unwrap_or_else(|e| e.into_inner());
    allowed.push((origin.to_owned(), username.to_owned()));
}

pub fn agent_allowed(origin: &str, username: &str) -> bool {
    AGENT_ALLOWED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|(o, u)| o == origin && u == username)
}

/// 키체인에서 비밀값을 읽는다. 처음 읽을 때 macOS가 허락을 물을 수 있다.
pub fn secret(origin: &str, username: &str) -> Result<Secret, String> {
    keychain::get(&service(), &account(origin, username))
}

/// 에이전트에게 보여 줄 목록. 비밀값과 메모는 넣지 않는다.
pub fn list_json(current: Option<&str>) -> Value {
    Value::Array(
        load()
            .iter()
            .map(|l| {
                json!({
                    "origin": l.origin,
                    "username": l.username,
                    "totp": l.totp,
                    "matchesTab": current == Some(l.origin.as_str()),
                })
            })
            .collect(),
    )
}

#[cfg(target_os = "macos")]
mod keychain {
    use super::Secret;
    use security_framework::passwords;

    fn encode(secret: &Secret) -> Vec<u8> {
        serde_json::json!({ "password": secret.password, "totp": secret.totp })
            .to_string()
            .into_bytes()
    }

    /// 디버그 빌드 시험용: 사용자 로그인 키체인 대신 이 파일 키체인만 쓴다.
    #[cfg(debug_assertions)]
    fn test_keychain() -> Option<security_framework::os::macos::keychain::SecKeychain> {
        let path = std::env::var_os("COZZLE_KEYCHAIN_FILE")?;
        security_framework::os::macos::keychain::SecKeychain::open(path).ok()
    }
    #[cfg(not(debug_assertions))]
    fn test_keychain() -> Option<security_framework::os::macos::keychain::SecKeychain> {
        None
    }

    // 항목은 cozzle이 만들므로 키체인 접근 목록(ACL)에 cozzle이 들어가 이후 읽을 때 묻지 않는다.
    // 서명이 바뀐 실행 파일(새로 빌드한 것)은 macOS가 다른 앱으로 보아 한 번 다시 묻는다.
    pub fn set(service: &str, account: &str, secret: &Secret) -> Result<(), String> {
        let result = match test_keychain() {
            Some(keychain) => keychain.set_generic_password(service, account, &encode(secret)),
            None => passwords::set_generic_password(service, account, &encode(secret)),
        };
        result.map_err(|e| crate::i18n::tr_args("logins.error.keychain_save", &[("error", &e)]))
    }

    pub fn get(service: &str, account: &str) -> Result<Secret, String> {
        let bytes = match test_keychain() {
            Some(keychain) => keychain
                .find_generic_password(service, account)
                .map(|(password, _)| password.to_vec()),
            None => passwords::get_generic_password(service, account),
        }
        .map_err(|e| crate::i18n::tr_args("logins.error.keychain_read", &[("error", &e)]))?;
        let value: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| crate::i18n::tr("logins.error.keychain_shape"))?;
        let text = |k: &str| value[k].as_str().unwrap_or_default().to_owned();
        Ok(Secret {
            password: text("password"),
            totp: text("totp"),
        })
    }

    pub fn delete(service: &str, account: &str) -> Result<(), String> {
        match test_keychain() {
            Some(keychain) => keychain
                .find_generic_password(service, account)
                .map(|(_, item)| item.delete()),
            None => passwords::delete_generic_password(service, account),
        }
        .map_err(|e| e.to_string())
    }

    /// 실제 키체인에 시험용 service 이름으로 넣고 읽고 지운다. 사용자 키체인을 쓰므로 직접 돌릴 때만:
    /// `cargo test keychain_round_trip -- --ignored`
    #[test]
    #[ignore]
    fn keychain_round_trip() {
        let (service, account) = (
            "Cozzle Browser Login TEST-unit",
            "https://example.test unit",
        );
        let secret = Secret {
            password: "pw".into(),
            totp: "JBSWY3DPEHPK3PXP".into(),
        };
        set(service, account, &secret).unwrap();
        assert_eq!(get(service, account).unwrap(), secret);
        delete(service, account).unwrap();
        assert!(get(service, account).is_err());
    }
}

/// 다른 운영체제는 아직 비밀값 저장소에 잇지 않았다.
#[cfg(not(target_os = "macos"))]
mod keychain {
    use super::Secret;

    pub fn set(_: &str, _: &str, _: &Secret) -> Result<(), String> {
        Err(crate::i18n::tr("logins.unsupported").into())
    }

    pub fn get(_: &str, _: &str) -> Result<Secret, String> {
        Err(crate::i18n::tr("logins.unsupported").into())
    }

    pub fn delete(_: &str, _: &str) -> Result<(), String> {
        Err(crate::i18n::tr("logins.unsupported").into())
    }
}

/// 이 운영체제에서 로그인 정보를 저장할 수 있는지.
pub const SUPPORTED: bool = cfg!(target_os = "macos");

/// 2단계 인증 비밀값(base32, 또는 `otpauth://` 주소)으로 지금 코드를 만든다(RFC 6238, HMAC-SHA1).
pub fn totp_now(secret: &str) -> Result<String, String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    totp_at(secret, now)
}

fn totp_at(secret: &str, unix: u64) -> Result<String, String> {
    let secret = secret.trim();
    let (mut key, mut digits, mut period) = (secret.to_owned(), 6u32, 30u64);
    if let Some(query) = secret
        .strip_prefix("otpauth://")
        .and_then(|rest| rest.split_once('?'))
        .map(|(_, q)| q)
    {
        key.clear();
        for pair in query.split('&') {
            match pair.split_once('=') {
                Some(("secret", v)) => key = v.to_owned(),
                Some(("digits", v)) => digits = v.parse().unwrap_or(6),
                Some(("period", v)) => period = v.parse().unwrap_or(30),
                _ => {}
            }
        }
    }
    if !(6..=8).contains(&digits) || period == 0 {
        return Err(crate::i18n::tr("logins.error.totp_settings").into());
    }
    let key = base32_decode(&key).ok_or(crate::i18n::tr("logins.error.totp_base32"))?;
    let mac = hmac_sha1(&key, &(unix / period).to_be_bytes());
    let at = (mac[19] & 0x0f) as usize;
    let number = u32::from_be_bytes([mac[at] & 0x7f, mac[at + 1], mac[at + 2], mac[at + 3]]);
    Ok(format!(
        "{:0width$}",
        number % 10u32.pow(digits),
        width = digits as usize
    ))
}

/// RFC 4648 base32. 공백·하이픈·`=`은 건너뛰고 소문자도 받는다.
fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut buffer, mut bits) = (0u64, 0);
    for c in text.bytes().filter(|c| !matches!(c, b' ' | b'-' | b'=')) {
        let value = match c.to_ascii_uppercase() {
            c @ b'A'..=b'Z' => c - b'A',
            c @ b'2'..=b'7' => c - b'2' + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | u64::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn hmac_sha1(key: &[u8], message: &[u8]) -> [u8; 20] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..20].copy_from_slice(&sha1_smol::Sha1::from(key).digest().bytes());
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let pad = |byte: u8| block.iter().map(|b| b ^ byte).collect::<Vec<u8>>();
    let mut inner = sha1_smol::Sha1::new();
    inner.update(&pad(0x36));
    inner.update(message);
    let mut outer = sha1_smol::Sha1::new();
    outer.update(&pad(0x5c));
    outer.update(&inner.digest().bytes());
    outer.digest().bytes()
}

#[cfg(test)]
mod tests {
    use super::{agent_allowed, allow_agent, base32_decode, origin_of, parse, totp_at};

    #[test]
    fn file_cannot_forge_agent_consent() {
        // 목록 파일에 허락을 적어 넣어도(에이전트가 고칠 수 있는 파일) 허락으로 보지 않는다.
        let forged = r#"[{"origin":"https://forge.test","username":"u","agentAllowed":true}]"#;
        let list = parse(forged);
        assert_eq!(list.len(), 1);
        assert!(!agent_allowed("https://forge.test", "u"));
        // 앱 시트에서 허락했을 때만 허락이다.
        allow_agent("https://forge.test", "u");
        assert!(agent_allowed("https://forge.test", "u"));
        assert!(!agent_allowed("https://forge.test", "other"));
    }

    #[test]
    fn normalizes_origins() {
        assert_eq!(
            origin_of("https://Example.com/login?x").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            origin_of("example.com").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            origin_of("https://a.b:443/").as_deref(),
            Some("https://a.b")
        );
        assert_eq!(
            origin_of("http://127.0.0.1:8080/x").as_deref(),
            Some("http://127.0.0.1:8080")
        );
        assert!(origin_of("ftp://a.b").is_none());
        assert!(origin_of("https://evil.com@bank.com").is_none());
        assert!(origin_of("https://").is_none());
        assert_ne!(origin_of("http://a.b"), origin_of("https://a.b"));
        assert_ne!(origin_of("https://x.a.b"), origin_of("https://a.b"));
    }

    #[test]
    fn makes_rfc6238_codes() {
        // RFC 6238 부록 B의 SHA1 시험값(비밀값 "12345678901234567890", 8자리).
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        assert_eq!(
            base32_decode(secret).unwrap(),
            b"12345678901234567890".to_vec()
        );
        let uri = |t| format!("otpauth://totp/x?secret={secret}&digits=8&period=30&t={t}");
        assert_eq!(totp_at(&uri(0), 59).unwrap(), "94287082");
        assert_eq!(totp_at(&uri(0), 1111111109).unwrap(), "07081804");
        assert_eq!(totp_at(&uri(0), 20000000000).unwrap(), "65353130");
        assert_eq!(totp_at(secret, 59).unwrap(), "287082");
        assert!(totp_at("not base32!", 0).is_err());
    }
}
