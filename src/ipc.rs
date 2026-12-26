//! cozzle CLI가 붙는 로컬 서버.
//!
//! 앱이 켜질 때 127.0.0.1의 빈 포트와 무작위 토큰을 정하고, 그 둘을 cozzle 터미널의
//! 환경 변수로 건넨다. 그래서 CLI는 cozzle 안에서 연 터미널에서만 쓸 수 있다.
//! 앱을 다시 켜도 살아 있는 셸이 새 값을 찾도록 사용자 전용 파일(`pty_proto::write_endpoint`)에도 적는다.
//! 요청은 연결 하나에 JSON 한 줄, 응답도 JSON 한 줄이다.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

/// 요청 한 줄의 최대 크기. 이보다 크면 끊는다.
const MAX_REQUEST: u64 = 4 * 1024 * 1024;
/// How long a connection may take to send its request line.
const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
/// Connections that have not sent a request yet; more are closed at once.
const MAX_UNCHECKED: usize = 64;

#[cfg(unix)]
use crate::pty_proto::same_token;
/// Constant-time compare; `pty_proto` is unix-only.
#[cfg(not(unix))]
fn same_token(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
/// 토큰이 틀렸다는 답. CLI는 이 답(`code: token`)을 받으면 앱 파일에서 새 토큰을 찾아 다시 보낸다.
const TOKEN_ERROR: &str = "토큰이 맞지 않습니다. cozzle 터미널 안에서만 쓸 수 있습니다";

pub struct Request {
    pub args: Vec<String>,
    /// 명령을 보낸 cozzle 탭(터미널을 띄울 때의 탭 번호라 앱을 다시 켜면 틀릴 수 있다).
    pub tab: Option<usize>,
    /// 명령을 보낸 터미널의 호스트 번호(`COZZLE_TERM`). 앱을 다시 켜도 같아 `tab`보다 앞선다.
    pub term: Option<u64>,
    /// `browser login save`가 표준 입력으로 받은 비밀값. 인자(`args`)에 두지 않아
    /// 명령 줄처럼 다루는 곳(로그·오류 글)에 섞이지 않는다.
    pub secret: Option<crate::logins::Secret>,
    /// Set when a container tab's scoped token sent it: that tab, which `tab` then also names.
    pub scope: Option<usize>,
    /// The sending shell's `COZZLE_TAB_KEY`, checked against the tab's `input_key` (`key_matches`).
    pub tab_key: Option<String>,
    /// The agent that sent it, told by the system. Only on Windows (`agent_sender`).
    pub sender: Option<crate::agent_sender::Sender>,
}

/// Whether `sent` is the tab's input key. An empty key never matches.
pub fn key_matches(sent: Option<&str>, expected: &str) -> bool {
    sent.is_some_and(|s| !expected.is_empty() && same_token(s, expected))
}

/// Tokens handed to container tabs: each may only send that tab's hook and notify requests.
static SCOPED: std::sync::Mutex<Vec<(String, usize)>> = std::sync::Mutex::new(Vec::new());

/// A new token for `tab` alone. Ends with `revoke`.
pub fn scoped_token(tab: usize) -> String {
    let token = token();
    SCOPED.lock().unwrap_or_else(|e| e.into_inner()).push((token.clone(), tab));
    token
}

pub fn revoke(token: &str) {
    SCOPED.lock().unwrap_or_else(|e| e.into_inner()).retain(|(t, _)| t != token);
}

fn scope_of(token: &str) -> Option<usize> {
    SCOPED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(t, _)| same_token(t, token))
        .map(|(_, tab)| *tab)
}

/// The only commands a scoped token may send.
pub fn scoped_allows(command: Option<&str>) -> bool {
    matches!(command, Some("hook" | "notify"))
}

/// A container tab's app socket (Linux): a 0600 Unix socket, bind-mounted into that container only.
/// Each connection is relayed to the app's loopback port, where the tab's scoped token is still
/// checked, so the app is never exposed on a network. Ends when `stop` is set.
#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))] // macOS uses the loopback port
pub fn tab_socket(
    path: &Path,
    addr: String,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::remove_file(path);
    let listener = std::os::unix::net::UnixListener::bind(path)?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    std::thread::Builder::new()
        .name("cozzle-tab-socket".into())
        .spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((unix, _)) => {
                        let addr = addr.clone();
                        std::thread::spawn(move || relay(unix, &addr));
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(std::time::Duration::from_millis(200));
                    }
                    Err(_) => break,
                }
            }
        })?;
    Ok(())
}

/// Copies both ways; when one side ends, the other's writing half is shut so the app sees it close.
#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn relay(unix: std::os::unix::net::UnixStream, addr: &str) {
    use std::net::Shutdown;
    let _ = unix.set_nonblocking(false);
    let Ok(tcp) = TcpStream::connect(addr) else {
        return;
    };
    let (Ok(mut unix_in), Ok(mut tcp_out)) = (unix.try_clone(), tcp.try_clone()) else {
        return;
    };
    let up = std::thread::spawn(move || {
        let _ = std::io::copy(&mut unix_in, &mut tcp_out);
        let _ = tcp_out.shutdown(Shutdown::Write);
    });
    let (mut tcp_in, mut unix_out) = (tcp, unix);
    let _ = std::io::copy(&mut tcp_in, &mut unix_out);
    let _ = unix_out.shutdown(Shutdown::Write);
    let _ = up.join();
}

pub type Reply = smol::channel::Sender<Result<Value, String>>;

pub struct Server {
    /// cozzle 터미널에 넣을 환경 변수.
    pub env: Vec<(String, String)>,
    pub requests: smol::channel::Receiver<(Request, Reply)>,
}

/// A key nobody can guess, from the random numbers of the system. Without those there is no safe key, so it panics.
pub fn token() -> String {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).expect("the system gives random bytes");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// CLI 실행 파일. 앱 실행 파일 옆에 있다.
pub fn cli_path() -> Option<PathBuf> {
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
    let base = PathBuf::from(home).join(".cache/cozzle");
    // Shells in a running terminal host outlive their app and keep its folder on PATH, so an ended
    // app's folder goes only when no host could still hold such a shell.
    #[cfg(unix)]
    if !host_running() {
        remove_stale_bins(&base);
    }
    let dir = base.join(format!("bin-{}", std::process::id()));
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
    // 에이전트 팀의 tmux 칸을 cozzle 탭으로 띄우는 흉내(tmux_shim). 표시가 없으면 진짜 tmux를 돌린다.
    #[cfg(unix)]
    {
        let tmux = dir.join("tmux");
        let _ = std::fs::remove_file(&tmux);
        let _ = std::os::unix::fs::symlink(cli, &tmux);
    }
    // `$BROWSER`로 부를 이름. CLI가 이 이름으로 불리면 주소를 앱에 넘긴다(`BROWSER_LINK`).
    #[cfg(unix)]
    {
        let browser = dir.join(BROWSER_LINK);
        let _ = std::fs::remove_file(&browser);
        std::os::unix::fs::symlink(cli, &browser).ok()?;
    }
    Some(dir)
}

/// 터미널 프로그램이 링크를 열 때 부르는 `$BROWSER` 이름. Claude Code 등이 `$BROWSER <주소>`로 연다.
pub const BROWSER_LINK: &str = "cozzle-browser";

/// Whether a terminal host listens on this user's socket. A bare connection says nothing to it; the host
/// drops a connection that sends no greeting.
#[cfg(unix)]
fn host_running() -> bool {
    crate::pty_proto::socket_path()
        .is_some_and(|socket| std::os::unix::net::UnixStream::connect(socket).is_ok())
}

/// 끝난 앱이 남긴 `bin-<pid>` 폴더를 지운다. 끝날 때 지우는 것과 달리 충돌·강제 종료 뒤에도 치워진다.
#[cfg(unix)]
fn remove_stale_bins(base: &Path) {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let Ok(entries) = std::fs::read_dir(base) else {
        return;
    };
    let uid = crate::pty_proto::my_uid();
    for entry in entries.flatten() {
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        // 링크는 따라가지 않는다.
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let mode = meta.permissions().mode() & 0o777;
        if stale_bin(
            &name,
            meta.is_dir(),
            meta.uid() == uid,
            mode,
            crate::pty_proto::alive,
        ) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// 지워도 되는 `bin-<pid>` 폴더인지. 이름이 정확히 `bin-<숫자>`이고, 링크가 아닌 내 0700 폴더이며,
/// 그 pid가 끝났을 때만 그렇다.
#[cfg_attr(not(unix), allow(dead_code))]
fn stale_bin(
    name: &str,
    is_dir: bool,
    owned: bool,
    mode: u32,
    alive: impl Fn(u32) -> bool,
) -> bool {
    let Some(digits) = name.strip_prefix("bin-") else {
        return false;
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let Ok(pid) = digits.parse::<u32>() else {
        return false;
    };
    is_dir && owned && mode == 0o700 && pid != std::process::id() && !alive(pid)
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
            let unchecked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            for stream in listener.incoming().flatten() {
                // Any local user can connect, so cap the threads still waiting for a token.
                if unchecked.fetch_add(1, Ordering::Relaxed) >= MAX_UNCHECKED {
                    unchecked.fetch_sub(1, Ordering::Relaxed);
                    continue;
                }
                let sender = sender.clone();
                let expected = expected.clone();
                let unchecked = unchecked.clone();
                std::thread::spawn(move || serve(stream, &expected, &sender, &unchecked));
            }
        })?;

    {
        let started = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let endpoint = crate::pty_proto::Endpoint {
            addr: addr.clone(),
            token: token.clone(),
            pid: std::process::id(),
            started,
        };
        if let Err(error) = crate::pty_proto::write_endpoint(&endpoint) {
            eprintln!("cozzle: CLI 통로 파일을 쓰지 못했습니다: {error}");
        }
    }
    let mut env = vec![
        ("COZZLE_ADDR".to_owned(), addr),
        ("COZZLE_TOKEN".to_owned(), token),
        // 이 앱이 끝났으면 CLI가 옛 주소에 보내지 않고 바로 앱 파일을 본다.
        ("COZZLE_PID".to_owned(), std::process::id().to_string()),
    ];
    if let Some(cli) = cli_path() {
        env.push(("COZZLE_CLI".to_owned(), cli.to_string_lossy().into_owned()));
        if let Some(dir) = bin_dir(&cli) {
            let path = std::env::var("PATH").unwrap_or_default();
            let sep = if cfg!(windows) { ';' } else { ':' };
            env.push(("PATH".to_owned(), format!("{}{sep}{path}", dir.display())));
            // 사용자 rc가 PATH 앞에 다른 폴더를 붙여도 셸 시작 뒤 이 폴더를 다시 맨 앞에 둔다(agent_functions).
            env.push(("COZZLE_BIN".to_owned(), dir.to_string_lossy().into_owned()));
            // 링크를 운영체제 브라우저로 바로 열지 않고 cozzle의 링크 메뉴로 받는다.
            #[cfg(unix)]
            env.push((
                "BROWSER".to_owned(),
                dir.join(BROWSER_LINK).to_string_lossy().into_owned(),
            ));
        }
    }
    Ok(Server { env, requests })
}

fn serve(
    stream: TcpStream,
    expected: &str,
    sender: &smol::channel::Sender<(Request, Reply)>,
    unchecked: &AtomicUsize,
) {
    let mut waiting = true;
    let read = read_request(&stream, expected, REQUEST_TIMEOUT, || {
        unchecked.fetch_sub(1, Ordering::Relaxed);
        waiting = false;
    });
    if waiting {
        unchecked.fetch_sub(1, Ordering::Relaxed);
    }
    let mut line = String::new();
    let parsed = read.and_then(|text| {
        line = text;
        parse(&line, expected)
    });
    // 요청 줄에 비밀번호가 실려 왔을 수 있어 읽은 뒤 지운다.
    zeroize::Zeroize::zeroize(&mut line);
    let response = match parsed {
        Err(error) => Err(error),
        #[cfg_attr(not(windows), allow(unused_mut))]
        Ok(mut request) => {
            #[cfg(windows)]
            {
                request.sender = crate::agent_sender::of(&stream);
            }
            let (reply, answer) = smol::channel::bounded(1);
            if sender.send_blocking((request, reply)).is_err() {
                Err("cozzle이 닫혔습니다".to_owned())
            } else {
                match wait_answer(&stream, &answer) {
                    Some(answer) => answer,
                    // 묻던 쪽이 끊었다(권한 훅을 Claude Code가 끝냄). 받는 쪽을 버려 앱이 알아채게 한다.
                    None => return,
                }
            }
        }
    };
    let body = match response {
        Ok(data) => json!({ "ok": true, "data": data }),
        Err(error) if error == TOKEN_ERROR => {
            json!({ "ok": false, "error": error, "code": "token" })
        }
        Err(error) => json!({ "ok": false, "error": error }),
    };
    let mut stream = stream;
    let _ = writeln!(stream, "{body}");
}

/// Reads one request line. The token must come first (`{"token":"…"`, as cozzle-cli writes it) and arrive
/// within `limit` in total, so a connection without it is dropped after a few bytes or at the deadline,
/// however slowly it sends. `authed` runs once the token matched; the rest of the line has no deadline.
fn read_request(
    stream: &TcpStream,
    expected: &str,
    limit: std::time::Duration,
    authed: impl FnOnce(),
) -> Result<String, String> {
    let mut reader = BufReader::new(Deadline {
        stream,
        until: Some(std::time::Instant::now() + limit),
    });
    let prefix = format!("{{\"token\":\"{expected}\"");
    let mut head = vec![0u8; prefix.len()];
    reader.read_exact(&mut head).map_err(|e| e.to_string())?;
    let token = head
        .strip_prefix(b"{\"token\":\"".as_slice())
        .and_then(|t| t.strip_suffix(b"\"".as_slice()))
        .and_then(|t| std::str::from_utf8(t).ok());
    if !token.is_some_and(|t| same_token(t, expected) || scope_of(t).is_some()) {
        return Err(TOKEN_ERROR.to_owned());
    }
    authed();
    reader.get_mut().until = None;
    let mut line = prefix;
    reader
        .take(MAX_REQUEST)
        .read_line(&mut line)
        .map_err(|e| e.to_string())?;
    Ok(line)
}

/// A socket reader that fails once `until` has passed, whatever the size of each read.
struct Deadline<'a> {
    stream: &'a TcpStream,
    until: Option<std::time::Instant>,
}

impl Read for Deadline<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = match self.until {
            Some(until) => Some(
                until
                    .checked_duration_since(std::time::Instant::now())
                    .filter(|left| !left.is_zero())
                    .ok_or(std::io::ErrorKind::TimedOut)?,
            ),
            None => None,
        };
        self.stream.set_read_timeout(left)?;
        let mut stream = self.stream;
        stream.read(buf)
    }
}

/// 답을 기다리는 동안 0.25초마다 묻던 쪽이 끊었는지 본다. 끊었으면 None.
fn wait_answer(
    stream: &TcpStream,
    answer: &smol::channel::Receiver<Result<Value, String>>,
) -> Option<Result<Value, String>> {
    loop {
        let got = smol::block_on(smol::future::or(
            async { Some(answer.recv().await) },
            async {
                smol::Timer::after(std::time::Duration::from_millis(250)).await;
                None
            },
        ));
        match got {
            Some(Ok(answer)) => return Some(answer),
            Some(Err(_)) => return Some(Err("cozzle이 응답하지 않았습니다".to_owned())),
            None if peer_closed(stream) => return None,
            None => {}
        }
    }
}

/// Peeks, without reading, whether the peer is gone: closed (0 bytes) or reset (any error but "no data yet").
fn peer_closed(stream: &TcpStream) -> bool {
    if stream.set_nonblocking(true).is_err() {
        return true;
    }
    let closed = match stream.peek(&mut [0u8; 1]) {
        Ok(n) => n == 0,
        Err(e) => !matches!(
            e.kind(),
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::Interrupted
        ),
    };
    let _ = stream.set_nonblocking(false);
    closed
}

fn parse(line: &str, expected: &str) -> Result<Request, String> {
    let mut value: Value =
        serde_json::from_str(line).map_err(|e| format!("요청 형식이 잘못됐습니다: {e}"))?;
    let sent = value["token"].as_str().unwrap_or("");
    let scope = if same_token(sent, expected) {
        None
    } else {
        Some(scope_of(sent).ok_or_else(|| TOKEN_ERROR.to_owned())?)
    };
    let args = value["args"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    // A scoped request always speaks for its own tab.
    let tab = scope.or_else(|| value["tab"].as_str().and_then(|t| t.parse().ok()));
    let term = value["term"].as_str().and_then(|t| t.parse().ok()).filter(|_| scope.is_none());
    let tab_key = value["tab_key"].as_str().map(str::to_owned).filter(|_| scope.is_none());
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
            seal: String::new(),
        }
    });
    Ok(Request {
        args,
        tab,
        term,
        secret,
        scope,
        tab_key,
        sender: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sends `chunks` from a client, pausing `gap` between them, and reads the request on the server side.
    fn read_from(chunks: Vec<&'static [u8]>, gap: std::time::Duration) -> (Result<String, String>, bool, std::time::Duration) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let client = std::thread::spawn(move || {
            let mut s = TcpStream::connect(addr).unwrap();
            for chunk in chunks {
                if s.write_all(chunk).is_err() {
                    return;
                }
                std::thread::sleep(gap);
            }
        });
        let (stream, _) = listener.accept().unwrap();
        let started = std::time::Instant::now();
        let mut authed = false;
        let read = read_request(&stream, "ab12", std::time::Duration::from_millis(300), || authed = true);
        let took = started.elapsed();
        drop(stream);
        client.join().unwrap();
        (read, authed, took)
    }

    #[test]
    fn request_needs_the_token_first_and_in_time() {
        use std::time::Duration;
        let (read, authed, _) = read_from(
            vec![b"{\"token\":\"ab12\",\"args\":[\"status\"],\"token\":\"ab12\"}\n"],
            Duration::ZERO,
        );
        assert!(authed);
        assert_eq!(parse(&read.unwrap(), "ab12").unwrap().args, vec!["status"]);
        // Wrong token: refused after the prefix, without waiting for the rest.
        let (read, authed, took) = read_from(vec![b"{\"token\":\"ffff\""], Duration::from_millis(700));
        assert_eq!(read.unwrap_err(), TOKEN_ERROR);
        assert!(!authed && took < Duration::from_millis(250), "{took:?}");
        // A slow writer is cut at the total deadline, not kept alive by each byte.
        let slow: Vec<&[u8]> = vec![b"{", b"\"", b"t", b"o", b"k", b"e", b"n", b"\"", b":"];
        let (read, authed, took) = read_from(slow, Duration::from_millis(100));
        assert!(read.is_err() && !authed);
        assert!(took < Duration::from_millis(600), "{took:?}");
    }

    #[test]
    fn scoped_token_speaks_only_for_its_tab() {
        let token = scoped_token(41);
        let line = format!(r#"{{"token":"{token}","args":["ask","{{}}"],"tab":"3","term":"12"}}"#);
        let request = parse(&line, "main").unwrap();
        assert_eq!((request.scope, request.tab, request.term), (Some(41), Some(41), None));
        assert!(scoped_allows(Some("hook")) && scoped_allows(Some("notify")));
        for other in ["ask", "ask-done", "browser", "tab", "settings", "open", "worktree", "status"] {
            assert!(!scoped_allows(Some(other)), "{other}");
        }
        assert_eq!(parse(r#"{"token":"main","args":[]}"#, "main").unwrap().scope, None);
        // A scoped request cannot claim another tab's input key either.
        let keyed = format!(r#"{{"token":"{token}","args":["hook"],"tab_key":"k"}}"#);
        assert_eq!(parse(&keyed, "main").unwrap().tab_key, None);
        let keyed = parse(r#"{"token":"main","args":[],"tab":"3","tab_key":"k3"}"#, "main").unwrap();
        assert_eq!(keyed.tab_key.as_deref(), Some("k3"));
        assert!(key_matches(Some("k3"), "k3"));
        assert!(!key_matches(Some("k4"), "k3") && !key_matches(None, "k3") && !key_matches(Some(""), ""));
        revoke(&token);
        assert!(parse(&line, "main").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn tab_socket_relays_to_the_app_port_and_stops() {
        use std::os::unix::fs::PermissionsExt;
        let app = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = app.local_addr().unwrap().to_string();
        std::thread::spawn(move || {
            let (stream, _) = app.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let mut stream = stream;
            write!(stream, "got {line}").unwrap();
        });
        let dir = std::env::temp_dir().join(format!("cozzle-ts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("ct-1.sock");
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        tab_socket(&path, addr, stop.clone()).unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let mut client = std::os::unix::net::UnixStream::connect(&path).unwrap();
        writeln!(client, "{{\"token\":\"x\"}}").unwrap();
        let mut reply = String::new();
        BufReader::new(&client).read_line(&mut reply).unwrap();
        assert_eq!(reply, "got {\"token\":\"x\"}\n");
        stop.store(true, Ordering::Relaxed);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rejects_wrong_token() {
        assert!(parse(r#"{"token":"x","args":[]}"#, "y").is_err());
        let ok = parse(r#"{"token":"y","args":["tab","list"],"tab":"3"}"#, "y").unwrap();
        assert_eq!(ok.args, vec!["tab", "list"]);
        assert_eq!(ok.tab, Some(3));
        assert_eq!(ok.term, None);
        let term = parse(r#"{"token":"y","args":[],"tab":"3","term":"12"}"#, "y").unwrap();
        assert_eq!(term.term, Some(12));
        assert_eq!(
            parse(r#"{"token":"x"}"#, "y").err().as_deref(),
            Some(TOKEN_ERROR)
        );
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
    fn removes_only_dead_bin_dirs() {
        let dead = |_| false;
        assert!(stale_bin("bin-123", true, true, 0o700, dead));
        assert!(!stale_bin("bin-123", true, true, 0o700, |_| true));
        assert!(!stale_bin("bin-123", false, true, 0o700, dead));
        assert!(!stale_bin("bin-123", true, false, 0o700, dead));
        assert!(!stale_bin("bin-123", true, true, 0o755, dead));
        for name in [
            "bin-",
            "bin-12a",
            "bin-+1",
            "bin-1 ",
            "xbin-1",
            "avatars-v2",
            "bin-99999999999",
        ] {
            assert!(!stale_bin(name, true, true, 0o700, dead), "{name}");
        }
        let me = format!("bin-{}", std::process::id());
        assert!(!stale_bin(&me, true, true, 0o700, dead));
    }

    /// Serves one connection like the app's listener thread. `app` answers each request it gets.
    fn serve_one(
        line: String,
        app: impl FnOnce(Request, Reply) + Send + 'static,
    ) -> (String, usize) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let (sender, requests) = smol::channel::unbounded();
        let app = std::thread::spawn(move || {
            if let Ok((request, reply)) = requests.recv_blocking() {
                app(request, reply);
            }
        });
        let client = std::thread::spawn(move || {
            let mut s = TcpStream::connect(addr).unwrap();
            s.write_all(line.as_bytes()).unwrap();
            let mut reply = String::new();
            BufReader::new(s).read_line(&mut reply).unwrap();
            reply
        });
        let (stream, _) = listener.accept().unwrap();
        let unchecked = AtomicUsize::new(1);
        serve(stream, "ab12", &sender, &unchecked);
        drop(sender);
        app.join().unwrap();
        (client.join().unwrap(), unchecked.load(Ordering::Relaxed))
    }

    fn reply_of(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn served_request_gets_the_app_answer() {
        let line = "{\"token\":\"ab12\",\"args\":[\"status\"],\"tab\":\"2\"}\n".to_owned();
        let (reply, unchecked) = serve_one(line, |request, reply| {
            assert_eq!((request.args, request.tab), (vec!["status".to_owned()], Some(2)));
            reply.send_blocking(Ok(json!({"tabs": 1}))).unwrap();
        });
        assert_eq!(reply_of(&reply), json!({"ok": true, "data": {"tabs": 1}}));
        assert_eq!(unchecked, 0);
    }

    #[test]
    fn served_error_is_passed_on_without_a_token_code() {
        let line = "{\"token\":\"ab12\",\"args\":[\"tab\",\"9\"]}\n".to_owned();
        let (reply, _) = serve_one(line, |_, reply| {
            reply.send_blocking(Err("no such tab".into())).unwrap();
        });
        assert_eq!(reply_of(&reply), json!({"ok": false, "error": "no such tab"}));
    }

    #[test]
    fn wrong_token_answers_with_the_token_code() {
        let line = "{\"token\":\"ffff\",\"args\":[]}\n".to_owned();
        let (reply, unchecked) = serve_one(line, |_, _| panic!("the app never sees it"));
        let reply = reply_of(&reply);
        assert_eq!((reply["ok"].clone(), reply["code"].clone()), (json!(false), json!("token")));
        // A refused connection is no longer counted as waiting either.
        assert_eq!(unchecked, 0);
    }

    #[test]
    fn malformed_request_is_refused() {
        let line = "{\"token\":\"ab12\", nope}\n".to_owned();
        let (reply, _) = serve_one(line, |_, _| panic!("the app never sees it"));
        let reply = reply_of(&reply);
        assert_eq!(reply["ok"], false);
        assert!(reply["code"].is_null() && reply["error"].is_string(), "{reply}");
    }

    #[test]
    fn app_dropping_the_reply_is_an_error_answer() {
        let line = "{\"token\":\"ab12\",\"args\":[\"x\"]}\n".to_owned();
        let (reply, _) = serve_one(line, |_, reply| drop(reply));
        let reply = reply_of(&reply);
        assert_eq!(reply["ok"], false);
        assert!(reply["error"].is_string());
    }

    #[test]
    fn closed_app_channel_is_an_error_answer() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let client = std::thread::spawn(move || {
            let mut s = TcpStream::connect(addr).unwrap();
            s.write_all(b"{\"token\":\"ab12\",\"args\":[]}\n").unwrap();
            let mut reply = String::new();
            BufReader::new(s).read_line(&mut reply).unwrap();
            reply
        });
        let (stream, _) = listener.accept().unwrap();
        let (sender, requests) = smol::channel::unbounded();
        drop(requests);
        serve(stream, "ab12", &sender, &AtomicUsize::new(1));
        let reply = reply_of(&client.join().unwrap());
        assert_eq!(reply["ok"], false);
    }

    #[test]
    fn caller_hanging_up_while_waiting_is_noticed() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let client = TcpStream::connect(addr).unwrap();
        let (stream, _) = listener.accept().unwrap();
        assert!(!peer_closed(&stream));
        drop(client);
        // The app still holds the reply, so only the hang-up ends the wait.
        let (reply, answer) = smol::channel::bounded::<Result<Value, String>>(1);
        assert!(wait_answer(&stream, &answer).is_none());
        drop(reply);
    }

    #[test]
    fn tokens_are_long_and_differ() {
        let (a, b) = (token(), token());
        assert_eq!(a.len(), 48);
        assert_ne!(a, b);
    }
}
