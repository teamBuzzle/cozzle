//! cozzle CLI가 붙는 로컬 서버.
//!
//! 앱이 켜질 때 127.0.0.1의 빈 포트와 무작위 토큰을 정하고, 그 둘을 cozzle 터미널의
//! 환경 변수로만 건넨다. 그래서 CLI는 cozzle 안에서 연 터미널에서만 쓸 수 있다.
//! 요청은 연결 하나에 JSON 한 줄, 응답도 JSON 한 줄이다.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// 요청 한 줄의 최대 크기. 이보다 크면 끊는다.
const MAX_REQUEST: u64 = 4 * 1024 * 1024;

pub struct Request {
    pub args: Vec<String>,
    /// 명령을 보낸 cozzle 탭.
    pub tab: Option<usize>,
    /// `browser login save`가 표준 입력으로 받은 비밀값. 인자(`args`)에 두지 않아
    /// 명령 줄처럼 다루는 곳(로그·오류 글)에 섞이지 않는다.
    pub secret: Option<crate::logins::Secret>,
}

pub type Reply = smol::channel::Sender<Result<Value, String>>;

pub struct Server {
    /// cozzle 터미널에 넣을 환경 변수.
    pub env: Vec<(String, String)>,
    pub requests: smol::channel::Receiver<(Request, Reply)>,
}

/// 추측하기 어려운 토큰. 운영체제 난수를 쓰고, 없으면 해시 난수로 대신한다.
pub fn token() -> String {
    let mut bytes = [0u8; 24];
    let filled = std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut bytes))
        .is_ok();
    if !filled {
        use std::hash::{BuildHasher, RandomState};
        for chunk in bytes.chunks_mut(8) {
            let n = RandomState::new().hash_one(std::time::SystemTime::now());
            chunk.copy_from_slice(&n.to_le_bytes()[..chunk.len()]);
        }
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// CLI 실행 파일. 앱 실행 파일 옆에 있다.
fn cli_path() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "cozzle-cli.exe"
    } else {
        "cozzle-cli"
    };
    let path = std::env::current_exe().ok()?.parent()?.join(name);
    path.exists().then_some(path)
}

/// `cozzle`이라는 이름으로 CLI를 부를 수 있게 앱 전용 폴더에 링크를 둔다.
/// 이 폴더는 cozzle 터미널의 PATH에만 들어간다.
fn bin_dir(cli: &Path) -> Option<PathBuf> {
    // 다른 사용자가 미리 만들어 둘 수 있는 공용 임시 폴더 대신 홈 아래 사용자 전용 폴더를 쓴다.
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let dir = PathBuf::from(home)
        .join(".cache/cozzle")
        .join(format!("bin-{}", std::process::id()));
    std::fs::create_dir_all(&dir).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).ok()?;
    }
    let link = dir.join(if cfg!(windows) {
        "cozzle.exe"
    } else {
        "cozzle"
    });
    let _ = std::fs::remove_file(&link);
    #[cfg(unix)]
    std::os::unix::fs::symlink(cli, &link).ok()?;
    #[cfg(not(unix))]
    std::fs::copy(cli, &link).ok()?;
    Some(dir)
}

pub fn start() -> std::io::Result<Server> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let addr = listener.local_addr()?.to_string();
    let token = token();
    let (sender, requests) = smol::channel::unbounded();

    let expected = token.clone();
    std::thread::Builder::new()
        .name("cozzle-ipc".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let sender = sender.clone();
                let expected = expected.clone();
                std::thread::spawn(move || serve(stream, &expected, &sender));
            }
        })?;

    let mut env = vec![
        ("COZZLE_ADDR".to_owned(), addr),
        ("COZZLE_TOKEN".to_owned(), token),
    ];
    if let Some(cli) = cli_path() {
        env.push(("COZZLE_CLI".to_owned(), cli.to_string_lossy().into_owned()));
        if let Some(dir) = bin_dir(&cli) {
            let path = std::env::var("PATH").unwrap_or_default();
            let sep = if cfg!(windows) { ';' } else { ':' };
            env.push(("PATH".to_owned(), format!("{}{sep}{path}", dir.display())));
        }
    }
    Ok(Server { env, requests })
}

fn serve(stream: TcpStream, expected: &str, sender: &smol::channel::Sender<(Request, Reply)>) {
    let mut line = String::new();
    let read = BufReader::new(stream.try_clone().expect("소켓 복제"))
        .take(MAX_REQUEST)
        .read_line(&mut line);
    let parsed = read
        .map_err(|e| e.to_string())
        .and_then(|_| parse(&line, expected));
    // 요청 줄에 비밀번호가 실려 왔을 수 있어 읽은 뒤 지운다.
    zeroize::Zeroize::zeroize(&mut line);
    let response = match parsed {
        Err(error) => Err(error),
        Ok(request) => {
            let (reply, answer) = smol::channel::bounded(1);
            if sender.send_blocking((request, reply)).is_err() {
                Err("cozzle이 닫혔습니다".to_owned())
            } else {
                answer
                    .recv_blocking()
                    .unwrap_or_else(|_| Err("cozzle이 응답하지 않았습니다".to_owned()))
            }
        }
    };
    let body = match response {
        Ok(data) => json!({ "ok": true, "data": data }),
        Err(error) => json!({ "ok": false, "error": error }),
    };
    let mut stream = stream;
    let _ = writeln!(stream, "{body}");
}

fn parse(line: &str, expected: &str) -> Result<Request, String> {
    let mut value: Value =
        serde_json::from_str(line).map_err(|e| format!("요청 형식이 잘못됐습니다: {e}"))?;
    if value["token"].as_str() != Some(expected) {
        return Err("토큰이 맞지 않습니다. cozzle 터미널 안에서만 쓸 수 있습니다".to_owned());
    }
    let args = value["args"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let tab = value["tab"].as_str().and_then(|t| t.parse().ok());
    // 글을 복사하지 않고 꺼내 와 비밀값이 한 군데에만 남게 한다.
    let mut raw = value["secret"].take();
    let secret = raw.is_object().then(|| {
        let mut take = |key: &str| match raw[key].take() {
            Value::String(text) => text,
            _ => String::new(),
        };
        crate::logins::Secret {
            password: take("password"),
            totp: take("totp"),
        }
    });
    Ok(Request { args, tab, secret })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_token() {
        assert!(parse(r#"{"token":"x","args":[]}"#, "y").is_err());
        let ok = parse(r#"{"token":"y","args":["tab","list"],"tab":"3"}"#, "y").unwrap();
        assert_eq!(ok.args, vec!["tab", "list"]);
        assert_eq!(ok.tab, Some(3));
        assert!(ok.secret.is_none());
        let saved = parse(
            r#"{"token":"y","args":["browser","login","save"],"secret":{"password":"pw"}}"#,
            "y",
        )
        .unwrap();
        assert_eq!(saved.secret.unwrap().password, "pw");
        assert!(!saved.args.iter().any(|a| a.contains("pw")));
    }

    #[test]
    fn tokens_are_long_and_differ() {
        let (a, b) = (token(), token());
        assert_eq!(a.len(), 48);
        assert_ne!(a, b);
    }
}
