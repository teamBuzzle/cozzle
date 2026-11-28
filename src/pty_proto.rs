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

use std::io::{self, Read, Write};
use std::path::PathBuf;

use serde_json::Value;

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

/// 소켓과 토큰을 두는 사용자 폴더(`$XDG_RUNTIME_DIR/cozzle`, 아니면 `~/Library/Caches/cozzle/pty`·`~/.cache/cozzle/pty`).
/// 소켓 경로가 너무 길면 None이다. 그때는 다른(남이 쓸 수 있는) 폴더로 가지 않고 터미널을 앱 안에서 돌린다.
pub fn dir() -> Option<PathBuf> {
    let dir = match std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
        Some(runtime) => PathBuf::from(runtime).join("cozzle"),
        None => {
            let home = PathBuf::from(std::env::var_os("HOME").filter(|h| !h.is_empty())?);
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
#[cfg(unix)]
pub fn private_dir() -> io::Result<PathBuf> {
    use std::os::unix::fs::DirBuilderExt;
    let dir = dir().ok_or(io::ErrorKind::NotFound)?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    check_dir(&dir, my_uid())?;
    Ok(dir)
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
}
