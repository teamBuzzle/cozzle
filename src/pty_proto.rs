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

/// 지금 켜진 앱의 CLI 통로(주소·토큰). 앱을 다시 켜면 포트와 토큰이 바뀌는데, 호스트에 살아 있던 셸은
/// 옛 값을 환경 변수로 쥐고 있다. 그래서 앱이 켤 때마다 이 파일에 적고, CLI는 옛 값이 안 통하면 여기서 다시 찾는다.
#[derive(Clone, Debug, PartialEq)]
pub struct Endpoint {
    pub addr: String,
    pub token: String,
    pub pid: u32,
    /// 앱이 켜진 때(유닉스 초).
    pub started: u64,
}

const ENDPOINT: &str = "app.json";
/// 앱 파일의 크기 상한. 이보다 크면 읽지 않는다.
const MAX_ENDPOINT: u64 = 4096;

/// 앱 파일을 사용자 폴더(0700)에 0600으로 원자적으로 쓴다.
pub fn write_endpoint(endpoint: &Endpoint) -> io::Result<()> {
    write_endpoint_in(&private_dir()?, endpoint)
}

pub fn write_endpoint_in(dir: &std::path::Path, endpoint: &Endpoint) -> io::Result<()> {
    check_private(dir)?;
    let part = dir.join(format!("{ENDPOINT}.{}.part", std::process::id()));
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
        .and_then(|()| std::fs::rename(&part, dir.join(ENDPOINT)));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

/// 지금 켜진 앱. 폴더·파일이 내 것이고 남이 못 열며(0700·0600) 링크가 아니고, 주소가 이 컴퓨터(루프백)이며,
/// 적힌 앱이 살아 있을 때만 믿는다. 하나라도 어긋나면 None(고쳐 쓰지 않는다).
pub fn read_endpoint() -> Option<Endpoint> {
    read_endpoint_file(&dir()?).filter(|e| alive(e.pid))
}

#[cfg(unix)]
fn read_endpoint_file(dir: &std::path::Path) -> Option<Endpoint> {
    read_endpoint_in(dir, my_uid())
}

#[cfg(windows)]
fn read_endpoint_file(dir: &std::path::Path) -> Option<Endpoint> {
    check_private(dir).ok()?;
    let path = dir.join(ENDPOINT);
    let meta = std::fs::symlink_metadata(&path).ok()?;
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

/// 검사만 하고 앱이 살아 있는지는 보지 않는다.
#[cfg(unix)]
pub fn read_endpoint_in(dir: &std::path::Path, uid: u32) -> Option<Endpoint> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    check_dir(dir, uid).ok()?;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(dir.join(ENDPOINT))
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

/// 끝날 때 앱 파일을 지운다. 그새 다른(새로 켠) 앱이 적었으면 두고 간다.
pub fn remove_endpoint(pid: u32) {
    let Some(dir) = dir() else { return };
    // ponytail: 읽고 지우는 사이에 새 앱이 쓰면 그 파일을 지울 수 있다. 새 앱은 켜는 데 그보다 훨씬 오래 걸린다.
    if read_endpoint_file(&dir).is_some_and(|e| e.pid == pid) {
        let _ = std::fs::remove_file(dir.join(ENDPOINT));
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
        assert_eq!(read_endpoint_file(&dir), Some(ep));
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
        let file = dir.join(ENDPOINT);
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
            std::fs::write(&file, body).unwrap();
            set(&file, 0o600);
            assert_eq!(read_endpoint_in(&dir, me), None, "{body}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
