//! 터미널 호스트(`cozzle-cli pty-host`)와 앱이 주고받는 말. 앱과 CLI가 함께 쓴다.
//!
//! 연결 하나가 터미널 하나다. 한 토막은 `[길이 u32 BE][종류 u8][내용]`이고, 종류 0은 JSON 제어 말,
//! 1은 터미널 바이트(호스트→앱은 출력, 앱→호스트는 입력)다. 모르는 JSON 말과 필드는 넘긴다.
//!
//! 판: 큰 판(`VERSION`)이 다르면 말이 통하지 않으니 소켓 이름에 넣어 따로 둔다(`pty-v1.sock`).
//! 새 앱은 옛 큰 판 호스트를 건드리지 않고 새 호스트를 띄운다. 옛 호스트는 제 터미널이 다 닫히면 끝난다.
//! 같은 큰 판 안에서는 말과 필드를 더하기만 한다.
//!
//! 보안: 소켓과 토큰은 0700 폴더(`$XDG_RUNTIME_DIR/cozzle` 또는 `~/Library/Caches/cozzle/pty`)에 두고,
//! 토큰 파일은 0600이다. 같은 사용자만 닿고, 호스트는 첫 말로 토큰을 받아야 연결을 받는다. 네트워크는 쓰지 않는다.
//! Windows uses an AF_UNIX socket (Windows 10 1803+) in `%LOCALAPPDATA%\cozzle\pty`, which the profile's
//! access list keeps to the user (and administrators). The shells and their ConPTYs live in the host, so
//! nothing is handed between processes on any system.

use std::io::{self, Read, Write};
use std::path::PathBuf;

use serde_json::Value;

// The app only connects; the listener is the host's.
#[cfg(unix)]
#[allow(unused_imports)]
pub use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(windows)]
#[allow(unused_imports)]
pub use uds_windows::{UnixListener, UnixStream};

pub const VERSION: u64 = 1;
/// 한 토막의 크기 상한.
pub const MAX_FRAME: usize = 4 * 1024 * 1024;

pub const KIND_JSON: u8 = 0;
pub const KIND_DATA: u8 = 1;

#[derive(Debug, PartialEq)]
pub enum Frame {
    Json(Value),
    Data(Vec<u8>),
}

pub fn encode(frame: &Frame) -> Vec<u8> {
    let (kind, body) = match frame {
        Frame::Json(value) => (KIND_JSON, value.to_string().into_bytes()),
        Frame::Data(bytes) => (KIND_DATA, bytes.clone()),
    };
    let mut out = Vec::with_capacity(body.len() + 5);
    out.extend_from_slice(&((body.len() + 1) as u32).to_be_bytes());
    out.push(kind);
    out.extend_from_slice(&body);
    out
}

pub fn write_frame(w: &mut impl Write, frame: &Frame) -> io::Result<()> {
    w.write_all(&encode(frame))
}

/// 한 토막을 읽는다. 연결이 끝났으면 `Ok(None)`. 모르는 종류는 넘기고 다음 토막을 읽는다.
pub fn read_frame(r: &mut impl Read) -> io::Result<Option<Frame>> {
    loop {
        let mut len = [0u8; 4];
        match r.read_exact(&mut len) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }
        let len = u32::from_be_bytes(len) as usize;
        if len == 0 || len > MAX_FRAME {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "frame size"));
        }
        let mut body = vec![0u8; len];
        r.read_exact(&mut body)?;
        let kind = body.remove(0);
        match kind {
            KIND_JSON => {
                let value = serde_json::from_slice(&body)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
                return Ok(Some(Frame::Json(value)));
            }
            KIND_DATA => return Ok(Some(Frame::Data(body))),
            _ => continue,
        }
    }
}

/// 유닉스 소켓 경로 길이 상한(macOS `sun_path`는 104바이트, 끝 0 포함).
const MAX_SOCKET_PATH: usize = 100;

/// 소켓과 토큰을 두는 사용자 폴더(`$XDG_RUNTIME_DIR/cozzle`, 아니면 `~/Library/Caches/cozzle/pty`·`~/.cache/cozzle/pty`,
/// Windows `%LOCALAPPDATA%\cozzle\pty`).
/// 소켓 경로가 너무 길면 None이다. 그때는 다른(남이 쓸 수 있는) 폴더로 가지 않고 터미널을 앱 안에서 돌린다.
pub fn dir() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|v: &std::ffi::OsString| !v.is_empty());
    let dir = match var("XDG_RUNTIME_DIR") {
        Some(runtime) => PathBuf::from(runtime).join("cozzle"),
        None if cfg!(windows) => PathBuf::from(var("LOCALAPPDATA")?).join("cozzle").join("pty"),
        None => {
            let home = PathBuf::from(var("HOME")?);
            if cfg!(target_os = "macos") {
                home.join("Library/Caches/cozzle/pty")
            } else {
                home.join(".cache/cozzle/pty")
            }
        }
    };
    fits(&dir).then_some(dir)
}

fn fits(dir: &std::path::Path) -> bool {
    dir.is_absolute()
        && dir.join(format!("pty-v{VERSION}.sock")).as_os_str().len() <= MAX_SOCKET_PATH
}

pub fn socket_path() -> Option<PathBuf> {
    Some(dir()?.join(format!("pty-v{VERSION}.sock")))
}

pub fn token_path() -> Option<PathBuf> {
    Some(dir()?.join(format!("pty-v{VERSION}.token")))
}

/// 폴더를 0700으로 만들고 확인한다. 연결하거나 토큰을 읽기 전마다 부른다.
pub fn private_dir() -> io::Result<PathBuf> {
    let dir = dir().ok_or(io::ErrorKind::NotFound)?;
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(&dir)?;
    check_private(&dir)?;
    Ok(dir)
}

#[cfg(unix)]
fn check_private(dir: &std::path::Path) -> io::Result<()> {
    check_dir(dir, my_uid())
}

/// Windows: the folder is under the user's profile, whose access list admits only the user, SYSTEM and
/// administrators, and what is made in it inherits that. A link or junction could lead elsewhere, so refuse it.
#[cfg(windows)]
fn check_private(dir: &std::path::Path) -> io::Result<()> {
    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() || is_reparse(&meta) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "pty dir is not private",
        ));
    }
    Ok(())
}

#[cfg(windows)]
fn is_reparse(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
}

/// `dir`이 `uid`의 진짜 폴더(링크가 아님)이고 남이 열 수 없는지(0700). 아니면 거절한다(고쳐 쓰지 않는다).
#[cfg(unix)]
pub fn check_dir(dir: &std::path::Path, uid: u32) -> io::Result<()> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(dir)?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "pty dir is not private",
        ));
    }
    Ok(())
}

#[cfg(unix)]
pub fn my_uid() -> u32 {
    // SAFETY: getuid는 실패하지 않는다.
    unsafe { libc::getuid() }
}

/// 소켓 건너편 프로세스의 사용자.
#[cfg(unix)]
pub fn peer_uid(stream: &std::os::unix::net::UnixStream) -> Option<u32> {
    use std::os::fd::AsRawFd;
    let fd = stream.as_raw_fd();
    // SAFETY: 열린 소켓 기술자와 값을 받을 자리만 넘긴다.
    unsafe {
        #[cfg(target_os = "linux")]
        {
            let mut cred: libc::ucred = std::mem::zeroed();
            let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
            let ok = libc::getsockopt(
                fd,
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&raw mut cred).cast(),
                &mut len,
            ) == 0;
            ok.then_some(cred.uid)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let (mut uid, mut gid) = (0, 0);
            (libc::getpeereid(fd, &mut uid, &mut gid) == 0).then_some(uid)
        }
    }
}

/// 건너편이 나(같은 사용자)인지. 알 수 없으면 아니다.
pub fn peer_ok(peer: Option<u32>, me: u32) -> bool {
    peer == Some(me)
}

/// 토큰을 읽는다.
pub fn read_token() -> Option<String> {
    let text = std::fs::read_to_string(token_path()?).ok()?;
    let token = text.trim().to_owned();
    (token.len() == 64).then_some(token)
}

/// The running app's CLI channel (address and token). A restart changes both, while shells kept by the
/// host still hold the old values in their environment, so each app writes its own file here
/// (`app-<pid>.json`) and the CLI looks the app up when the old values fail. One file per app, so a
/// second app (a source build, a test) neither overwrites another's nor deletes it when it quits.
#[derive(Clone, Debug, PartialEq)]
pub struct Endpoint {
    pub addr: String,
    pub token: String,
    pub pid: u32,
    /// When the app started (Unix seconds).
    pub started: u64,
}

/// The one shared file older versions wrote; removed when an app writes its own.
const LEGACY_ENDPOINT: &str = "app.json";
/// Files larger than this are not read.
const MAX_ENDPOINT: u64 = 4096;

fn endpoint_name(pid: u32) -> String {
    format!("app-{pid}.json")
}

/// The pid in an app file name, which is exactly `app-<digits>.json`.
fn endpoint_pid(name: &str) -> Option<u32> {
    let digits = name.strip_prefix("app-")?.strip_suffix(".json")?;
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Writes this app's file atomically, mode 0600, in the user folder (0700).
pub fn write_endpoint(endpoint: &Endpoint) -> io::Result<()> {
    write_endpoint_in(&private_dir()?, endpoint)
}

pub fn write_endpoint_in(dir: &std::path::Path, endpoint: &Endpoint) -> io::Result<()> {
    check_private(dir)?;
    let name = endpoint_name(endpoint.pid);
    let part = dir.join(format!("{name}.part"));
    let _ = std::fs::remove_file(&part);
    let body = serde_json::json!({
        "addr": endpoint.addr,
        "token": endpoint.token,
        "pid": endpoint.pid,
        "started": endpoint.started,
    });
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    let written = options
        .open(&part)
        .and_then(|mut file| file.write_all(body.to_string().as_bytes()))
        .and_then(|()| std::fs::rename(&part, dir.join(&name)));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
        return written;
    }
    remove_ended_endpoints(dir, endpoint.pid);
    Ok(())
}

/// Removes the files of apps that ended without removing theirs (crash, kill), and the legacy file.
fn remove_ended_endpoints(dir: &std::path::Path, mine: u32) {
    let _ = std::fs::remove_file(dir.join(LEGACY_ENDPOINT));
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let pid = entry.file_name().to_str().and_then(endpoint_pid);
        if pid.is_some_and(|pid| pid != mine && !alive(pid)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The running app: of the app files that pass the checks (folder and file are mine, nobody else can
/// open them (0700, 0600), neither is a link, the address is loopback, the name's pid is the file's),
/// the newest-started one whose process is alive. None if there is none (nothing is repaired).
pub fn read_endpoint() -> Option<Endpoint> {
    let dir = dir()?;
    check_private(&dir).ok()?;
    newest_endpoint(&dir, read_endpoint_file, alive)
}

fn newest_endpoint(
    dir: &std::path::Path,
    read: impl Fn(&std::path::Path) -> Option<Endpoint>,
    alive: impl Fn(u32) -> bool,
) -> Option<Endpoint> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let pid = entry.file_name().to_str().and_then(endpoint_pid)?;
            read(&entry.path()).filter(|e| e.pid == pid && alive(pid))
        })
        .max_by_key(|e| (e.started, e.pid))
}

#[cfg(unix)]
fn read_endpoint_file(path: &std::path::Path) -> Option<Endpoint> {
    read_endpoint_at(path, my_uid())
}

#[cfg(windows)]
fn read_endpoint_file(path: &std::path::Path) -> Option<Endpoint> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || is_reparse(&meta) {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_ENDPOINT)
        .read_to_string(&mut text)
        .ok()?;
    parse_endpoint(&text)
}

/// Checks the folder for `uid` and returns its newest app file, without asking whether the app is alive.
#[cfg(unix)]
pub fn read_endpoint_in(dir: &std::path::Path, uid: u32) -> Option<Endpoint> {
    check_dir(dir, uid).ok()?;
    newest_endpoint(dir, |path| read_endpoint_at(path, uid), |_| true)
}

/// One app file, if it is a regular file (not a link) owned by `uid` that nobody else can open.
#[cfg(unix)]
fn read_endpoint_at(path: &std::path::Path, uid: u32) -> Option<Endpoint> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
        .ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return None;
    }
    let mut text = String::new();
    file.take(MAX_ENDPOINT).read_to_string(&mut text).ok()?;
    parse_endpoint(&text)
}

/// The app file's fields, if the address is on this computer (loopback) and the token is hex.
fn parse_endpoint(text: &str) -> Option<Endpoint> {
    let value: Value = serde_json::from_str(text).ok()?;
    let addr = value["addr"].as_str()?;
    let loopback = addr
        .parse::<std::net::SocketAddr>()
        .is_ok_and(|a| a.ip().is_loopback());
    let token = value["token"].as_str()?;
    if !loopback || token.is_empty() || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    Some(Endpoint {
        addr: addr.to_owned(),
        token: token.to_owned(),
        pid: u32::try_from(value["pid"].as_u64()?).ok()?,
        started: value["started"].as_u64().unwrap_or(0),
    })
}

/// Removes this app's file when it quits. Other apps' files stay.
pub fn remove_endpoint(pid: u32) {
    if let Some(dir) = dir() {
        let _ = std::fs::remove_file(dir.join(endpoint_name(pid)));
    }
}

/// 이 번호의 프로세스가 살아 있는지. 다른 사용자 것이면(EPERM) 우리 앱이 아니니 아니다.
#[cfg(unix)]
pub fn alive(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else {
        return false;
    };
    // SAFETY: 신호 0은 보내지 않고 있는지만 본다.
    pid > 0 && unsafe { libc::kill(pid, 0) } == 0
}

/// Whether this process is running. Another user's process cannot be opened, so it is not our app.
#[cfg(windows)]
pub fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    const STILL_ACTIVE: u32 = 259;
    if pid == 0 {
        return false;
    }
    // SAFETY: the handle is checked before use and closed here.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return false;
        }
        let mut code = 0u32;
        let running = GetExitCodeProcess(process, &raw mut code) != 0 && code == STILL_ACTIVE;
        CloseHandle(process);
        running
    }
}

/// 길이를 보지 않고 같은지 견준다(토큰).
pub fn same_token(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn frames_round_trip() {
        let frames = [
            Frame::Json(json!({"t": "hello", "v": VERSION, "token": "x"})),
            Frame::Data(b"\x1b[31mred\x1b[0m\r\n".to_vec()),
            Frame::Data(Vec::new()),
        ];
        let mut wire = Vec::new();
        for frame in &frames {
            write_frame(&mut wire, frame).unwrap();
        }
        // 뒤 판이 더한 모르는 종류는 넘긴다.
        let mut unknown = vec![0, 0, 0, 3, 9, 1, 2];
        unknown.extend(encode(&Frame::Data(b"after".to_vec())));
        wire.extend(unknown);
        let mut r = wire.as_slice();
        for frame in &frames {
            assert_eq!(read_frame(&mut r).unwrap().as_ref(), Some(frame));
        }
        assert_eq!(
            read_frame(&mut r).unwrap(),
            Some(Frame::Data(b"after".to_vec()))
        );
        assert_eq!(read_frame(&mut r).unwrap(), None);
        // 크기가 틀린 토막은 거절한다.
        assert!(read_frame(&mut [0u8, 0, 0, 0].as_slice()).is_err());
        assert!(read_frame(&mut [0xffu8, 0, 0, 0, 1].as_slice()).is_err());
        assert!(same_token("ab", "ab") && !same_token("ab", "ac") && !same_token("a", "ab"));
    }

    #[test]
    fn endpoint_round_trips_and_needs_loopback_and_hex_token() {
        let dir = std::env::temp_dir().join(format!("cozzle-endpoint-rt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        let ep = Endpoint {
            addr: "127.0.0.1:4567".into(),
            token: "ab12".into(),
            pid: std::process::id(),
            started: 9,
        };
        write_endpoint_in(&dir, &ep).unwrap();
        assert_eq!(read_endpoint_file(&dir.join(endpoint_name(ep.pid))), Some(ep));
        assert!(alive(std::process::id()) && !alive(0) && !alive(u32::MAX));
        assert_eq!(parse_endpoint(r#"{"addr":"10.0.0.1:80","token":"ab","pid":1}"#), None);
        assert_eq!(parse_endpoint(r#"{"addr":"127.0.0.1:80","token":"a b","pid":1}"#), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A junction or link in place of the folder could lead to a folder others can write.
    #[cfg(windows)]
    #[test]
    fn windows_refuses_a_linked_folder() {
        let root = std::env::temp_dir().join(format!("cozzle-proto-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let real = root.join("real");
        std::fs::create_dir_all(&real).unwrap();
        assert!(check_private(&real).is_ok());
        assert!(check_private(&root.join("none")).is_err());
        let link = root.join("link");
        // Making a link can need a privilege the runner lacks; check it only when it was made.
        if std::os::windows::fs::symlink_dir(&real, &link).is_ok() {
            assert!(check_private(&link).is_err());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn private_dir_and_peer_checks() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!("cozzle-proto-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("ok");
        std::fs::create_dir_all(&dir).unwrap();
        let me = my_uid();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(check_dir(&dir, me).is_ok());
        // 남이 열 수 있거나, 다른 사용자 것이거나, 링크면 거절한다.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(check_dir(&dir, me).is_err());
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(check_dir(&dir, me + 1).is_err());
        let link = root.join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(check_dir(&link, me).is_err());
        assert!(check_dir(&root.join("none"), me).is_err());
        std::fs::remove_dir_all(&root).unwrap();
        // 너무 긴 소켓 경로와 상대 경로는 쓰지 않는다.
        assert!(fits(std::path::Path::new(
            "/Users/a/Library/Caches/cozzle/pty"
        )));
        assert!(!fits(&std::path::Path::new("/").join("x".repeat(100))));
        assert!(!fits(std::path::Path::new("rel/dir")));
        // 같은 프로세스의 소켓 쌍은 나, 다른 사용자나 알 수 없음은 거절.
        let (a, _b) = std::os::unix::net::UnixStream::pair().unwrap();
        assert_eq!(peer_uid(&a), Some(me));
        assert!(peer_ok(peer_uid(&a), me));
        assert!(!peer_ok(Some(me + 1), me) && !peer_ok(None, me));
    }

    #[cfg(unix)]
    #[test]
    fn endpoint_file_is_private_and_checked() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("cozzle-endpoint-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mode = |p: &std::path::Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        let set = |p: &std::path::Path, m: u32| {
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap()
        };
        let me = my_uid();
        let ep = Endpoint {
            addr: "127.0.0.1:4567".into(),
            token: "ab12".into(),
            pid: std::process::id(),
            started: 9,
        };
        // 남이 열 수 있는 폴더에는 쓰지 않는다.
        assert!(write_endpoint_in(&dir, &ep).is_err());
        set(&dir, 0o700);
        write_endpoint_in(&dir, &ep).unwrap();
        let file = dir.join(endpoint_name(ep.pid));
        assert_eq!(mode(&file), 0o600);
        assert_eq!(read_endpoint_in(&dir, me), Some(ep.clone()));
        assert!(alive(std::process::id()) && !alive(0) && !alive(u32::MAX));
        // 다시 써도 원자적으로 바뀌고 쓰던 조각이 남지 않는다.
        let newer = Endpoint {
            addr: "127.0.0.1:4568".into(),
            ..ep.clone()
        };
        write_endpoint_in(&dir, &newer).unwrap();
        assert_eq!(read_endpoint_in(&dir, me), Some(newer));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        // 파일·폴더 권한이 넓거나, 다른 사용자 것이거나, 링크면 믿지 않는다.
        set(&file, 0o644);
        assert_eq!(read_endpoint_in(&dir, me), None);
        set(&file, 0o600);
        assert_eq!(read_endpoint_in(&dir, me + 1), None);
        set(&dir, 0o755);
        assert_eq!(read_endpoint_in(&dir, me), None);
        set(&dir, 0o700);
        let real = dir.join("real.json");
        std::fs::rename(&file, &real).unwrap();
        std::os::unix::fs::symlink(&real, &file).unwrap();
        assert_eq!(read_endpoint_in(&dir, me), None);
        std::fs::remove_file(&file).unwrap();
        // 이 컴퓨터 밖 주소나 이상한 토큰은 받지 않는다.
        for body in [
            r#"{"addr":"10.0.0.1:80","token":"ab","pid":1}"#,
            r#"{"addr":"127.0.0.1:80","token":"a b","pid":1}"#,
            r#"{"addr":"127.0.0.1:80","token":"","pid":1}"#,
        ] {
            // Named for the pid it holds, so only the address or token can be what refuses it.
            let file = dir.join(endpoint_name(1));
            std::fs::write(&file, body).unwrap();
            set(&file, 0o600);
            assert_eq!(read_endpoint_in(&dir, me), None, "{body}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Two apps at once (a source build next to the installed one): each has its own file, so the
    /// second neither hides the first once it ends nor deletes the first's file when it quits.
    #[cfg(unix)]
    #[test]
    fn each_app_has_its_own_file_and_the_newest_live_one_wins() {
        let dir = std::env::temp_dir().join(format!("cozzle-endpoints-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        let app = |pid, started, port| Endpoint {
            addr: format!("127.0.0.1:{port}"),
            token: "ab12".into(),
            pid,
            started,
        };
        let read = |alive: &dyn Fn(u32) -> bool| {
            newest_endpoint(&dir, |p| read_endpoint_at(p, my_uid()), alive)
        };
        // Two live processes of this user stand for the two apps.
        let (me, parent) = (std::process::id(), std::os::unix::process::parent_id());
        let (first, second) = (app(parent, 1, 4001), app(me, 2, 4002));
        // An older version's single file goes once an app writes its own.
        std::fs::write(dir.join(LEGACY_ENDPOINT), "{}").unwrap();
        write_endpoint_in(&dir, &first).unwrap();
        assert!(!dir.join(LEGACY_ENDPOINT).exists());
        write_endpoint_in(&dir, &second).unwrap();
        assert!(dir.join(endpoint_name(parent)).exists(), "a live app's file stays");
        assert_eq!(read(&|_| true), Some(second.clone()), "the newest app");
        // The second app ended (killed, so its file stayed): the first is found, not nothing.
        assert_eq!(read(&|pid| pid == parent), Some(first.clone()));
        assert_eq!(read(&|_| false), None);
        // Writing tidies files of ended apps (`u32::MAX` is never a live pid).
        std::fs::write(dir.join(endpoint_name(u32::MAX)), "{}").unwrap();
        write_endpoint_in(&dir, &second).unwrap();
        assert!(!dir.join(endpoint_name(u32::MAX)).exists());
        // The second app quits: only its own file goes.
        std::fs::remove_file(dir.join(endpoint_name(me))).unwrap();
        assert_eq!(read(&|_| true), Some(first.clone()));
        // A file whose name names another pid is not trusted.
        std::fs::rename(dir.join(endpoint_name(parent)), dir.join(endpoint_name(me))).unwrap();
        assert_eq!(read(&|_| true), None);
        assert_eq!(endpoint_pid("app-12.json"), Some(12));
        for name in ["app.json", "app-.json", "app-1a.json", "app-1.json.part", "xapp-1.json"] {
            assert_eq!(endpoint_pid(name), None, "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
