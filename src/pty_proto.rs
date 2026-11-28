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

/// 소켓과 토큰을 두는 폴더. 소켓 경로가 너무 길면(유닉스 소켓은 104바이트까지) 임시 폴더의 `cozzle-<uid>`를 쓴다.
pub fn dir() -> Option<PathBuf> {
    let preferred = match std::env::var_os("XDG_RUNTIME_DIR").filter(|d| !d.is_empty()) {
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
    if preferred.as_os_str().len() + 16 <= 100 {
        return Some(preferred);
    }
    #[cfg(unix)]
    // SAFETY: getuid는 실패하지 않는다.
    let uid = unsafe { libc::getuid() };
    #[cfg(not(unix))]
    let uid = 0;
    Some(std::env::temp_dir().join(format!("cozzle-{uid}")))
}

pub fn socket_path() -> Option<PathBuf> {
    Some(dir()?.join(format!("pty-v{VERSION}.sock")))
}

pub fn token_path() -> Option<PathBuf> {
    Some(dir()?.join(format!("pty-v{VERSION}.token")))
}

/// 폴더를 0700으로 만들고, 내 것이 아니거나 남이 쓸 수 있으면 거절한다.
#[cfg(unix)]
pub fn private_dir() -> io::Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
    let dir = dir().ok_or(io::ErrorKind::NotFound)?;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    let meta = std::fs::symlink_metadata(&dir)?;
    // SAFETY: getuid는 실패하지 않는다.
    let me = unsafe { libc::getuid() };
    if !meta.is_dir() || meta.uid() != me {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "pty dir owner",
        ));
    }
    if meta.mode() & 0o077 != 0 {
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(dir)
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
}
