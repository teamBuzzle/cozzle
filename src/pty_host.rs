//! 터미널 호스트: `cozzle-cli pty-host`. 앱과 따로 돌며 셸을 쥐고 있어 앱을 다시 켜도(업데이트·충돌) 셸과 그 안의
//! 프로그램이 살아 있다. 다시 켠 앱은 같은 터미널에 다시 붙어 쌓아 둔 출력을 받아 화면을 되살린 뒤 이어서 받는다.
//!
//! - 말은 `pty_proto`. 연결 하나가 터미널 하나다. 연결이 끊겨도 터미널은 닫지 않는다(`kill`을 받아야 닫는다).
//! - 출력은 터미널마다 메모리에만 끝 `RING`바이트를 쌓는다. 디스크에는 쓰지 않는다.
//! - 마지막 터미널이 닫히면 끝난다. 앱이 보통으로 끝나면 `shutdown`으로 모두 닫고 끝난다.
//!   종료 때 "백그라운드에서 계속"을 고르면 업데이트 때처럼 연결만 끊긴다.
//! - 붙은 앱이 없는데 일하는 에이전트가 있으면 호스트가 잠자기를 막는다(앱의 잠자기 막기는 앱과 함께 사라진다).
//! - Windows: the same host holds each shell's ConPTY. Closing a terminal closes its ConPTY, which ends
//!   the programs still attached to that console.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};
use serde_json::{Value, json};

use crate::kept_pictures::KeptPictures;
use crate::program_status;
use crate::pty_proto::{self, Frame, UnixListener, UnixStream, VERSION, read_frame, replayable, write_frame};

/// 터미널마다 쌓는 출력. 다시 붙을 때 이만큼 다시 보낸다.
const RING: usize = 2 * 1024 * 1024;
/// 터미널을 하나도 띄우지 않은 채 기다리는 시간.
const IDLE: Duration = Duration::from_secs(30);
/// 앞 프로그램을 보는 주기(300ms)의 몇 번마다 일하는지 볼지. 앱이 에이전트 상태를 읽는 주기와 비슷하게.
const WORK_EVERY: u32 = 6;

type Conn = Arc<Mutex<UnixStream>>;

struct Out {
    ring: VecDeque<u8>,
    pictures: KeptPictures,
    client: Option<Conn>,
    /// Goes up with each attach. A connection that holds an older number handed the terminal over.
    turn: u64,
}

struct Session {
    pid: u32,
    /// Taken when the terminal ends: on Windows the ConPTY stays open, and its output unfinished,
    /// until the master is dropped.
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    writer: Mutex<Box<dyn Write + Send>>,
    child: Mutex<Box<dyn Child + Send + Sync>>,
    out: Mutex<Out>,
    /// 마지막으로 알린 앞 프로그램.
    fg: Mutex<Option<Value>>,
    /// Claude Code가 OSC 7501로 마지막으로 알린 세션 상태(`program_status`). 다시 붙는 앱에도 보낸다.
    status: Mutex<Option<Value>>,
    /// 마지막 출력·입력 때와 출력 흐름. 일하는지 앱과 같은 방법(`agent_state::decide`)으로 가늠한다.
    seen: Mutex<Seen>,
    /// The monitor saw the shell exit; it closes the terminal on the next tick if output has not ended it.
    exited: AtomicBool,
    /// The shell's `COZZLE_TAB_KEY`. The shell keeps it after the app restarts, so a reattaching app
    /// takes it back (`attached`) and the shell's `cozzle` calls still prove their tab.
    tab_key: Option<String>,
}

#[derive(Default)]
struct Seen {
    output: Option<Instant>,
    input: Option<Instant>,
    stream: crate::agent_state::Streaming,
}

#[derive(Default)]
struct Host {
    sessions: Mutex<HashMap<u64, Arc<Session>>>,
    next: AtomicU64,
    ever: AtomicBool,
    /// Spawns not yet in `sessions` (changed with `sessions` locked) and hang-ups still under way;
    /// the host must not exit under them.
    busy: AtomicUsize,
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn send(conn: &Conn, frame: &Frame) -> bool {
    write_frame(&mut *lock(conn), frame).is_ok()
}

/// Like `send`, but `None` instead of waiting while another thread writes to a slow client,
/// so the monitor never stalls all terminals behind one.
fn send_now(conn: &Conn, frame: &Frame) -> Option<bool> {
    let mut stream = match conn.try_lock() {
        Ok(stream) => stream,
        Err(std::sync::TryLockError::Poisoned(e)) => e.into_inner(),
        Err(std::sync::TryLockError::WouldBlock) => return None,
    };
    Some(write_frame(&mut *stream, frame).is_ok())
}

/// Ends a terminal: tells the attached app and forgets it. Safe to call twice.
fn finish(host: &Host, id: u64, s: &Session, status: Option<portable_pty::ExitStatus>) {
    let exit = json!({
        "t": "exit",
        "code": status.as_ref().map(|s| s.exit_code()),
        "signal": status.as_ref().and_then(|s| s.signal().map(str::to_owned)),
    });
    // Forget it first: an app that hears "exit" must not find the terminal still listed.
    lock(&host.sessions).remove(&id);
    let client = lock(&s.out).client.take();
    if let Some(c) = client {
        send(&c, &Frame::Json(exit));
    }
    // Closing a ConPTY waits for its output to drain, so do it off the monitor thread.
    if let Some(master) = lock(&s.master).take() {
        std::thread::spawn(move || drop(master));
    }
}

/// How long hung up programs may take to finish before `behind_login::hang_up` kills them.
#[cfg(target_os = "macos")]
const HANG_UP_GRACE: Duration = Duration::from_secs(5);

/// Hangs up the shell's process group like a closed terminal, then makes sure the shell ends.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
fn hang_up(host: &Arc<Host>, s: &Session) {
    // Once the shell was waited for, its pid may belong to another program. A held lock means it is
    // still being waited for.
    if let Ok(mut child) = s.child.try_lock()
        && matches!(child.try_wait(), Ok(Some(_)))
    {
        return;
    }
    #[cfg(target_os = "macos")]
    behind_login::hang_up(host, s);
    // Windows has no process groups; closing the ConPTY in `finish` ends the console's programs.
    #[cfg(unix)]
    if let Ok(pgid) = libc::pid_t::try_from(s.pid)
        && pgid > 0
    {
        // SAFETY: a plain signal to the group the shell leads (it called setsid).
        unsafe { libc::killpg(pgid, libc::SIGHUP) };
    }
    let _ = lock(&s.child).kill();
}

/// The macOS login shell runs as a child of `/usr/bin/login`, in its own process group, so a signal to
/// the group the host started reaches only `login`. This hangs up the shell (which hangs up its jobs)
/// and the terminal's foreground program, and kills what is left of those after `HANG_UP_GRACE`.
#[cfg(target_os = "macos")]
mod behind_login {
    use super::{Arc, HANG_UP_GRACE, Host, Instant, Ordering, Session, lock};
    use crate::process_info::describe;
    use std::time::Duration;

    const MAX_PIDS: usize = 1024;

    pub(super) fn hang_up(host: &Arc<Host>, s: &Session) {
        let Some(leader) = libc::pid_t::try_from(s.pid).ok().filter(|pid| *pid > 0) else {
            return;
        };
        let groups = groups(s, leader);
        for pid in members(&groups, leader) {
            signal(pid, libc::SIGHUP);
        }
        host.busy.fetch_add(1, Ordering::Relaxed);
        let host = host.clone();
        std::thread::spawn(move || {
            end_stragglers(&groups, leader);
            host.busy.fetch_sub(1, Ordering::Relaxed);
        });
    }

    fn end_stragglers(groups: &[libc::pid_t], leader: libc::pid_t) {
        let deadline = Instant::now() + HANG_UP_GRACE;
        while Instant::now() < deadline {
            if members(groups, leader).is_empty() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        // A program that ignores the hang-up (`nohup`) was meant to outlive the terminal.
        for pid in members(groups, leader).into_iter().filter(|pid| !ignores_hang_up(*pid)) {
            signal(pid, libc::SIGKILL);
        }
    }

    /// The foreground group, and the shell's when `login` started it.
    fn groups(s: &Session, leader: libc::pid_t) -> Vec<libc::pid_t> {
        let mut groups: Vec<_> = lock(&s.master).as_ref().and_then(|m| m.process_group_leader()).into_iter().collect();
        if describe(leader).is_some_and(|(name, ..)| name == "login") {
            // SAFETY: the buffer and its size in bytes match; getpgid only reads.
            let shells = pids(|buf, size| unsafe { libc::proc_listchildpids(leader, buf, size) });
            groups.extend(shells.into_iter().map(|pid| unsafe { libc::getpgid(pid) }));
        }
        groups.retain(|group| *group > 0 && *group != leader);
        groups.sort_unstable();
        groups.dedup();
        groups
    }

    /// Processes of `groups` that are in this terminal's session now, so a reused number is never hit.
    fn members(groups: &[libc::pid_t], leader: libc::pid_t) -> Vec<libc::pid_t> {
        groups
            .iter()
            // SAFETY: the buffer and its size in bytes match; getsid only reads.
            .flat_map(|group| pids(|buf, size| unsafe { libc::proc_listpgrppids(*group, buf, size) }))
            .filter(|pid| unsafe { libc::getsid(*pid) } == leader)
            .collect()
    }

    fn pids(list: impl FnOnce(*mut libc::c_void, libc::c_int) -> libc::c_int) -> Vec<libc::pid_t> {
        let mut pids: Vec<libc::pid_t> = vec![0; MAX_PIDS];
        list(pids.as_mut_ptr().cast(), size_of_val(pids.as_slice()) as libc::c_int);
        pids.retain(|pid| *pid > 0);
        pids
    }

    fn signal(pid: libc::pid_t, signal: libc::c_int) {
        // SAFETY: a plain signal; `members` just found the process in this terminal's session.
        unsafe { libc::kill(pid, signal) };
    }

    /// Whether the process ignores SIGHUP. One that cannot be read counts as ignoring it.
    fn ignores_hang_up(pid: libc::pid_t) -> bool {
        // `struct kinfo_proc` (sys/sysctl.h), which the libc crate does not define: its size and the
        // offsets of `p_pid` and `p_sigignore`.
        const SIZE: usize = 648;
        const PID: usize = 40;
        const IGNORED: usize = 232;
        let mut info = [0u8; SIZE];
        let mut len = SIZE;
        let mut mib = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
        // SAFETY: the kernel writes at most `len` bytes, the size of the buffer.
        let result = unsafe {
            libc::sysctl(mib.as_mut_ptr(), 4, info.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0)
        };
        let word = |at: usize| u32::from_ne_bytes([info[at], info[at + 1], info[at + 2], info[at + 3]]);
        let is_read = result == 0 && len == SIZE && i64::from(word(PID)) == i64::from(pid);
        !is_read || word(IGNORED) & (1 << (libc::SIGHUP - 1)) != 0
    }
}

pub fn run() -> ExitCode {
    match serve() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("cozzle pty-host: {error}");
            ExitCode::FAILURE
        }
    }
}

fn random_token() -> std::io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(std::io::Error::other)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// Options for a file only this user may open (0600 on Unix; the folder's access list on Windows).
fn private_file() -> std::fs::OpenOptions {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
}

/// How long a host may hold the lock without a socket. One that runs this version makes its socket again at
/// its next tick.
#[cfg(unix)]
const LOST_AFTER: Duration = Duration::from_millis(1500);

/// The files by which apps find this host.
struct Place {
    socket: PathBuf,
    token_file: PathBuf,
    token: String,
    /// Locked for as long as it is open.
    lock_file: std::fs::File,
}

impl Place {
    fn open_lock(socket: &std::path::Path) -> std::io::Result<std::fs::File> {
        private_file().create(true).truncate(false).open(socket.with_extension("lock"))
    }

    /// Writes the token and opens the socket. Only for the holder of the lock.
    fn listen(&self) -> std::io::Result<UnixListener> {
        let _ = std::fs::remove_file(&self.socket);
        let _ = std::fs::remove_file(&self.token_file);
        private_file().create_new(true).open(&self.token_file)?.write_all(self.token.as_bytes())?;
        let listener = UnixListener::bind(&self.socket)?;
        #[cfg(unix)]
        std::fs::set_permissions(&self.socket, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        Ok(listener)
    }

    fn is_ours(&self) -> bool {
        is_lock_there(&self.socket, &self.lock_file)
    }

    /// Makes the files again when something, such as a cache cleaner, deleted them: without them an app that
    /// starts again cannot find its terminals. None when nothing is missing or another host took over.
    fn restore(&mut self) -> std::io::Result<Option<UnixListener>> {
        // Windows cannot follow a socket file, so do not follow it.
        let is_there = |file| std::fs::symlink_metadata(file).is_ok();
        if is_there(&self.socket) && is_there(&self.token_file) {
            return Ok(None);
        }
        pty_proto::private_dir()?;
        if !self.is_ours() {
            let lock_file = Self::open_lock(&self.socket)?;
            if lock_file.try_lock().is_err() {
                return Ok(None);
            }
            self.lock_file = lock_file;
        }
        self.listen().map(Some)
    }

    /// Leaves the files of a host that took over.
    fn remove(&self) {
        if self.is_ours() {
            let _ = std::fs::remove_file(&self.socket);
            let _ = std::fs::remove_file(&self.token_file);
        }
    }
}

/// Whether the lock file in the folder is this open one. After it was deleted, another host may have made its
/// own.
#[cfg(unix)]
fn is_lock_there(socket: &std::path::Path, lock_file: &std::fs::File) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let id = |m: std::fs::Metadata| (m.dev(), m.ino());
    let there = std::fs::symlink_metadata(socket.with_extension("lock")).map(id);
    there.is_ok_and(|there| lock_file.metadata().map(id).is_ok_and(|open| open == there))
}

#[cfg(windows)]
fn is_lock_there(_: &std::path::Path, _: &std::fs::File) -> bool {
    true
}

fn serve() -> std::io::Result<()> {
    pty_proto::private_dir()?;
    let socket = pty_proto::socket_path().ok_or(std::io::ErrorKind::NotFound)?;
    let token_file = pty_proto::token_path().ok_or(std::io::ErrorKind::NotFound)?;
    // One host per socket: a second one starting at the same time would replace the first one's socket and token.
    // Held from taking over until the socket is there: one host at a time.
    #[cfg(unix)]
    let mut takeover = None;
    let mut lock_file = Place::open_lock(&socket)?;
    let begun = Instant::now();
    loop {
        // 이미 도는 호스트가 있으면 그쪽을 쓴다.
        if UnixStream::connect(&socket).is_ok() {
            return Ok(());
        }
        // The lock lasts while `Place` keeps the file open.
        if lock_file.try_lock().is_ok() {
            if is_lock_there(&socket, &lock_file) {
                break;
            }
            lock_file = Place::open_lock(&socket)?;
            continue;
        }
        // The holder is starting (socket soon) or exiting (lock soon free).
        if begun.elapsed() > Duration::from_secs(3) {
            return Err(std::io::ErrorKind::WouldBlock.into());
        }
        // Or it is a host of 0.31.1 or earlier that lost its socket. No app can reach it, and waiting for it
        // would keep every new terminal from starting. Apps wait 3 seconds, so this comes before.
        #[cfg(unix)]
        if takeover.is_none() && begun.elapsed() > LOST_AFTER && std::fs::symlink_metadata(&socket).is_err() {
            let guard = private_file().create(true).truncate(false).open(socket.with_extension("takeover"))?;
            guard.lock()?;
            takeover = Some(guard);
            // Another host may have taken over meanwhile.
            if std::fs::symlink_metadata(&socket).is_err() && is_lock_there(&socket, &lock_file) {
                let _ = std::fs::remove_file(socket.with_extension("lock"));
            }
            lock_file = Place::open_lock(&socket)?;
            continue;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let token = random_token()?;
    let mut place = Place { socket, token_file, token: token.clone(), lock_file };
    let listener = place.listen()?;
    #[cfg(unix)]
    drop(takeover);
    let host = Arc::new(Host::default());
    let started = Instant::now();
    {
        let host = host.clone();
        let token = token.clone();
        std::thread::spawn(move || {
            let mut awake = Awake::default();
            let mut tick = 0u32;
            loop {
                std::thread::sleep(Duration::from_millis(300));
                let sessions: Vec<_> = lock(&host.sessions)
                    .iter()
                    .map(|(id, s)| (*id, s.clone()))
                    .collect();
                for (id, session) in &sessions {
                    watch_foreground(session);
                    // A job that keeps the terminal open (for example one that left the session) keeps
                    // output from ending, so also watch the shell itself. Wait one tick for its last output.
                    let status = session.child.try_lock().ok().and_then(|mut c| c.try_wait().ok()?);
                    if status.is_some() && session.exited.swap(true, Ordering::Relaxed) {
                        finish(&host, *id, session, status);
                    }
                }
                let sessions: Vec<_> = sessions.into_iter().map(|(_, s)| s).collect();
                tick = tick.wrapping_add(1);
                if tick.is_multiple_of(WORK_EVERY) {
                    awake.update(&sessions);
                }
                // An error (such as a full disk) is tried again on the next tick.
                if let Ok(Some(listener)) = place.restore() {
                    let (host, token) = (host.clone(), token.clone());
                    std::thread::spawn(move || accept(&host, &listener, &token));
                }
                let ever = host.ever.load(Ordering::Relaxed);
                let live = lock(&host.sessions);
                if live.is_empty()
                    && host.busy.load(Ordering::Relaxed) == 0
                    && (ever || started.elapsed() > IDLE)
                {
                    place.remove();
                    std::process::exit(0);
                }
            }
        });
    }
    accept(&host, &listener, &token);
    Ok(())
}

/// Serves the apps that connect, for as long as the host runs.
fn accept(host: &Arc<Host>, listener: &UnixListener, token: &str) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let (host, token) = (host.clone(), token.to_owned());
        std::thread::spawn(move || {
            let _ = handle(&host, stream, &token);
        });
    }
}

fn size(value: &Value) -> PtySize {
    let n = |k: &str, d: u16| value[k].as_u64().map_or(d, |v| v.clamp(1, 1000) as u16);
    PtySize {
        rows: n("rows", 24),
        cols: n("cols", 80),
        pixel_width: 0,
        pixel_height: 0,
    }
}

/// Whether macOS lets this process, and so what runs in its terminals, use other apps. The app asks, because the host can
/// be older than the app and have a permission of its own (`computer_link`).
fn has_accessibility() -> bool {
    #[cfg(target_os = "macos")]
    {
        // Loaded here: linked in, it would slow down every start of `cozzle-cli`.
        const PATH: &std::ffi::CStr = c"/System/Library/Frameworks/ApplicationServices.framework/ApplicationServices";
        // SAFETY: a library of the system and a function in it that takes nothing and returns a `Boolean`.
        unsafe {
            let library = libc::dlopen(PATH.as_ptr(), libc::RTLD_LAZY);
            let ask = if library.is_null() { library } else { libc::dlsym(library, c"AXIsProcessTrusted".as_ptr()) };
            !ask.is_null() && std::mem::transmute::<*mut libc::c_void, extern "C" fn() -> u8>(ask)() != 0
        }
    }
    #[cfg(not(target_os = "macos"))]
    false
}

fn handle(host: &Arc<Host>, stream: UnixStream, token: &str) -> std::io::Result<()> {
    // Windows: only the user (and administrators) can open the socket's folder; the token is checked below.
    #[cfg(unix)]
    if !pty_proto::peer_ok(pty_proto::peer_uid(&stream), pty_proto::my_uid()) {
        return Ok(());
    }
    let mut reader = stream.try_clone()?;
    let conn: Conn = Arc::new(Mutex::new(stream));
    let hello = match read_frame(&mut reader)? {
        Some(Frame::Json(v)) if v["t"] == "hello" => v,
        _ => return Ok(()),
    };
    if !pty_proto::same_token(hello["token"].as_str().unwrap_or(""), token) {
        send(&conn, &Frame::Json(json!({"t": "error", "error": "token"})));
        return Ok(());
    }
    send(&conn, &Frame::Json(json!({"t": "welcome", "v": VERSION, "turns": true, "accessibility": has_accessibility()})));
    let mut session: Option<(Arc<Session>, u64)> = None;
    // The terminal, unless another app took it over: that app's program must not get this one's input.
    let held = |session: &Option<(Arc<Session>, u64)>| {
        let (s, turn) = session.as_ref()?;
        (lock(&s.out).turn == *turn).then(|| s.clone())
    };
    while let Some(frame) = read_frame(&mut reader)? {
        match frame {
            Frame::Data(bytes) => {
                if let Some(s) = held(&session) {
                    lock(&s.seen).input = Some(Instant::now());
                    let mut writer = lock(&s.writer);
                    let _ = writer.write_all(&bytes);
                    let _ = writer.flush();
                }
            }
            Frame::Json(m) => match m["t"].as_str().unwrap_or("") {
                "spawn" if session.is_none() => match spawning(host, || spawn(host, &m)) {
                    Ok((id, s)) => {
                        let turn = attach(&s, &conn, &m, false);
                        send(
                            &conn,
                            &Frame::Json(json!({"t": "spawned", "id": id, "pid": s.pid})),
                        );
                        session = Some((s, turn));
                    }
                    Err(error) => {
                        send(
                            &conn,
                            &Frame::Json(json!({"t": "error", "error": error.to_string()})),
                        );
                    }
                },
                "attach" if session.is_none() => {
                    let found = m["id"]
                        .as_u64()
                        .and_then(|id| lock(&host.sessions).get(&id).cloned());
                    match found {
                        Some(s) => {
                            let turn = attach(&s, &conn, &m, true);
                            session = Some((s, turn));
                        }
                        None => {
                            send(&conn, &Frame::Json(json!({"t": "gone"})));
                        }
                    }
                }
                "resize" => {
                    if let Some(s) = held(&session) {
                        lock(&s.seen).input = Some(Instant::now());
                        if let Some(master) = lock(&s.master).as_ref() {
                            let _ = master.resize(size(&m));
                        }
                    }
                }
                "kill" => {
                    if let Some(s) = held(&session) {
                        hang_up(host, &s);
                    }
                }
                "list" => {
                    let ids: Vec<u64> = lock(&host.sessions).keys().copied().collect();
                    send(&conn, &Frame::Json(json!({"t": "sessions", "ids": ids})));
                }
                "shutdown" => {
                    let all: Vec<_> = lock(&host.sessions).values().cloned().collect();
                    for s in all {
                        hang_up(host, &s);
                    }
                }
                _ => {}
            },
        }
    }
    // 연결이 끊겼다: 터미널은 두고 떨어지기만 한다.
    if let Some((s, _)) = session {
        let mut out = lock(&s.out);
        if out.client.as_ref().is_some_and(|c| Arc::ptr_eq(c, &conn)) {
            out.client = None;
        }
    }
    Ok(())
}

/// OSC 7501: 물음에는 답해 Claude Code가 상태를 알리게 하고, 알린 상태는 앱에 넘긴다.
/// 터미널 엔진은 이 물음에 답하지 않는다. 앱이 떨어져 있어도 호스트가 답한다.
fn program_status_events(s: &Session, events: Vec<program_status::Event>) {
    if events.is_empty() {
        return;
    }
    // `clear` arrives as the agent exits, when the shell may already be in front; it only resets.
    let trusted = status_agent_in_front(s);
    for event in events {
        let clear = matches!(&event, program_status::Event::Status { state, .. } if state == "clear");
        if !trusted && !clear {
            continue;
        }
        match event {
            program_status::Event::Query => {
                // An agent asks once, at its start. One that was killed before it left its state and its list here.
                let old = lock(&s.status).take();
                if old.is_some() {
                    tell_status(s, json!({"t": "status", "state": "clear", "kind": null, "tasks": null}));
                }
                let mut writer = lock(&s.writer);
                let _ = writer.write_all(program_status::REPLY);
                let _ = writer.flush();
            }
            program_status::Event::Status { state, kind } => {
                let mut status = lock(&s.status);
                // The work goes on after a report about the session, but not after the agent.
                let tasks = status.as_ref().filter(|_| !clear).map_or(Value::Null, |old| old["tasks"].clone());
                let message = json!({"t": "status", "state": state, "kind": kind, "tasks": tasks});
                *status = Some(message.clone());
                drop(status);
                tell_status(s, message);
            }
            program_status::Event::Task { id, title, is_live } => {
                let mut status = lock(&s.status);
                let Some(message) = status.as_mut() else {
                    continue;
                };
                if !change_task(&mut message["tasks"], id, title, is_live) {
                    continue;
                }
                let message = message.clone();
                drop(status);
                tell_status(s, message);
            }
        }
    }
}

fn tell_status(s: &Session, message: Value) {
    let client = lock(&s.out).client.clone();
    if let Some(c) = client {
        send(&c, &Frame::Json(message));
    }
}

/// Adds or removes one piece of background work in the list of a status message. False: nothing changed. The list is
/// null until the first piece: an agent that lists none (Claude Code before 2.1.326) says nothing about its work.
fn change_task(tasks: &mut Value, id: String, title: String, is_live: bool) -> bool {
    if tasks.is_null() {
        *tasks = json!([]);
    }
    let Some(tasks) = tasks.as_array_mut() else {
        return false;
    };
    let at = tasks.iter().position(|t| t["id"] == id);
    match (at, is_live) {
        (None, true) if tasks.len() < crate::agent_state::TASKS_MAX => {
            tasks.push(json!({"id": id, "title": title, "since": crate::agent_state::now_ms()}));
        }
        (Some(at), false) => {
            tasks.remove(at);
        }
        _ => return false,
    }
    true
}

/// 이 연결을 터미널에 붙인다. 다시 붙을 때는 쌓아 둔 출력과 앞 프로그램을 먼저 보내고,
/// 크기를 한 번 흔들어 전체 화면 프로그램이 다시 그리게 한다.
/// Returns the connection's `Out::turn`.
fn attach(s: &Arc<Session>, conn: &Conn, m: &Value, replay: bool) -> u64 {
    let (turn, before) = {
        let mut out = lock(&s.out);
        let (a, b) = out.ring.as_slices();
        let mut all = a.to_vec();
        all.extend_from_slice(b);
        if replay {
            let is_cut = all.len() == RING;
            let pictures = if is_cut { out.pictures.replay() } else { Vec::new() };
            // The app filters the replay again, so it has to know how many frames that is.
            let attached = json!({"t": "attached", "pid": s.pid, "key": s.tab_key, "pictures": pictures.len()});
            send(conn, &Frame::Json(attached));
            for piece in pictures {
                send(conn, &Frame::Data(replayable(&piece, false)));
            }
            send(conn, &Frame::Data(replayable(&all, is_cut)));
            if let Some(fg) = lock(&s.fg).as_ref() {
                send(conn, &Frame::Json(fg.clone()));
            }
            if let Some(status) = lock(&s.status).as_ref() {
                send(conn, &Frame::Json(status.clone()));
            }
        } else if !all.is_empty() {
            // A new shell's first output came before this attach: pass it on as is. ConPTY's opening
            // cursor query is among it, and ConPTY waits for the answer.
            send(conn, &Frame::Data(all));
        }
        let before = out.client.replace(conn.clone());
        out.turn += 1;
        (out.turn, before)
    };
    if let Some(before) = before {
        // On a thread: an app that reads nothing must not hold up this one.
        std::thread::spawn(move || send(&before, &Frame::Json(json!({"t": "taken"}))));
    }
    let want = size(m);
    let master = lock(&s.master);
    let Some(master) = master.as_ref() else {
        return turn;
    };
    if replay {
        let mut nudge = want;
        nudge.rows = want.rows.saturating_sub(1).max(1);
        let _ = master.resize(nudge);
        std::thread::sleep(Duration::from_millis(30));
    }
    let _ = master.resize(want);
    turn
}

fn tab_key_of(m: &Value) -> Option<String> {
    m["env"]
        .as_array()?
        .iter()
        .find(|pair| pair[0].as_str() == Some("COZZLE_TAB_KEY"))?[1]
        .as_str()
        .map(str::to_owned)
}

/// Runs a spawn counted in `busy`, so the monitor does not exit while the shell is being started
/// (the session is listed only after it runs).
fn spawning<T>(host: &Host, f: impl FnOnce() -> T) -> T {
    {
        let _sessions = lock(&host.sessions);
        host.busy.fetch_add(1, Ordering::Relaxed);
    }
    let result = f();
    let _sessions = lock(&host.sessions);
    host.busy.fetch_sub(1, Ordering::Relaxed);
    result
}

fn spawn(host: &Arc<Host>, m: &Value) -> std::io::Result<(u64, Arc<Session>)> {
    let program = m["program"]
        .as_str()
        .ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut argv: Vec<std::ffi::OsString> = m["argv"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(Into::into)
        .collect();
    if argv.is_empty() {
        argv.push(program.into());
    }
    let mut cmd = CommandBuilder::from_argv(argv);
    cmd.env_clear();
    for pair in m["env"].as_array().into_iter().flatten() {
        if let (Some(k), Some(v)) = (pair[0].as_str(), pair[1].as_str()) {
            cmd.env(k, v);
        }
    }
    if let Some(cwd) = m["cwd"].as_str() {
        cmd.cwd(cwd);
    }
    // 셸이 앱을 다시 켜도 같은 제 터미널 번호를 안다. `cozzle` 명령이 이 번호로 지금 탭을 찾는다.
    let id = host.next.fetch_add(1, Ordering::Relaxed) + 1;
    cmd.env("COZZLE_TERM", id.to_string());
    let pty = native_pty_system()
        .openpty(size(m))
        .map_err(std::io::Error::other)?;
    let child = pty
        .slave
        .spawn_command(cmd)
        .map_err(std::io::Error::other)?;
    drop(pty.slave);
    let mut reader = pty
        .master
        .try_clone_reader()
        .map_err(std::io::Error::other)?;
    let mut writer = pty.master.take_writer().map_err(std::io::Error::other)?;
    if let Some(input) = m["input"].as_str() {
        let _ = writer.write_all(input.as_bytes());
    }
    let session = Arc::new(Session {
        pid: child.process_id().unwrap_or(0),
        master: Mutex::new(Some(pty.master)),
        writer: Mutex::new(writer),
        child: Mutex::new(child),
        out: Mutex::new(Out {
            ring: VecDeque::new(),
            pictures: KeptPictures::default(),
            client: None,
            turn: 0,
        }),
        fg: Mutex::new(None),
        status: Mutex::new(None),
        seen: Mutex::default(),
        exited: AtomicBool::new(false),
        tab_key: tab_key_of(m),
    });
    lock(&host.sessions).insert(id, session.clone());
    host.ever.store(true, Ordering::Relaxed);
    let (host, s) = (host.clone(), session.clone());
    std::thread::spawn(move || {
        let mut buf = vec![0u8; 64 * 1024];
        let mut scan = program_status::Scanner::default();
        // 앱 터미널의 `TMUX` 표시를 본 프로그램이 tmux 통과 묶음으로 싼 OSC를 푼다(tmux_shim).
        let mut unwrap = crate::tmux_shim::Unwrap::default();
        loop {
            let n = match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            // 읽은 바이트가 있으면 출력으로 친다. 묶음 중간이라 풀린 글이 아직 없어도 프로그램은 쓰고 있다.
            lock(&s.seen).output = Some(Instant::now());
            let data = unwrap.feed(&buf[..n]);
            if data.is_empty() {
                continue;
            }
            // 묶음으로 싸인 OSC 7501도 푼 뒤에 읽는다.
            program_status_events(&s, scan.feed(&data));
            // Send outside the `out` lock: a slow client must not hold up the monitor, which reads it.
            let client = {
                let mut out = lock(&s.out);
                out.ring.extend(&data);
                out.pictures.feed(&data);
                let over = out.ring.len().saturating_sub(RING);
                out.ring.drain(..over);
                out.client.clone()
            };
            if let Some(c) = client
                && !send(&c, &Frame::Data(data))
            {
                let mut out = lock(&s.out);
                if out.client.as_ref().is_some_and(|now| Arc::ptr_eq(now, &c)) {
                    out.client = None;
                }
            }
        }
        let status = lock(&s.child).wait().ok();
        finish(&host, id, &s, status);
    });
    Ok((id, session))
}

/// Whether this terminal's agent is working. A foreground program that is no known agent is not work.
fn working(s: &Session, now: Instant) -> bool {
    use crate::agent_state;
    let fg = lock(&s.fg).clone().unwrap_or_default();
    let agent = agent_of(&fg);
    let mut seen = lock(&s.seen);
    let Some(agent) = agent else {
        seen.stream = agent_state::Streaming::default();
        return false;
    };
    let reported = fg["pid"]
        .as_u64()
        .filter(|_| {
            agent.deep == Some(crate::sessions::Agent::Claude)
                || agent.hooks != crate::agent_cli::Hooks::None
        })
        .and_then(|pid| agent_state::read(u32::try_from(pid).ok()?).settle(None, None).state);
    let reported = if agent.deep.is_none() {
        agent_state::settle_stale(reported, seen.output, now)
    } else {
        reported
    };
    seen.stream = agent_state::stream_step(seen.stream, seen.output, seen.input, now);
    agent_state::keeps_awake(agent_state::decide(reported, &seen.stream, now).as_ref())
}

/// 호스트의 잠자기 막기. 앱이 붙어 있으면 앱이 맡으므로 하지 않는다.
#[derive(Default)]
struct Awake {
    child: Option<std::process::Child>,
    idle: Option<Instant>,
}

impl Awake {
    fn update(&mut self, sessions: &[Arc<Session>]) {
        let now = Instant::now();
        let alone = sessions.iter().all(|s| lock(&s.out).client.is_none());
        // 일하는지는 앱이 없을 때만 본다(설정 파일·상태 파일을 읽는 일이라).
        let want = alone
            && sessions.iter().any(|s| working(s, now))
            && crate::settings::Settings::load().keep_awake;
        let on = self.child.is_some();
        let (keep, idle) = if alone || !on {
            crate::agent_state::awake_step(on, want, self.idle, now)
        } else {
            (false, None)
        };
        self.idle = idle;
        if keep && !on {
            self.child = start_awake();
        } else if !keep && let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// 호스트가 끝나면 함께 끝나는 잠자기 막기. 화면은 꺼져도 되고 시스템만 깨워 둔다.
fn start_awake() -> Option<std::process::Child> {
    let mut command = if cfg!(target_os = "macos") {
        let mut c = crate::background::command("caffeinate");
        c.args(["-i", "-w", &std::process::id().to_string()]);
        c
    } else if cfg!(target_os = "linux") {
        crate::agent_state::linux_inhibit("sleep", std::process::id())
    } else if cfg!(windows) {
        crate::agent_state::windows_awake(false, std::process::id())
    } else {
        return None;
    };
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()
}

/// 앞 프로그램이 바뀌었으면 알린다. 같은 그룹이라도 `exec`로 프로그램이 바뀔 수 있어 매번 다시 본다.
/// 셸인지는 터미널이 가린다(macOS 로그인 셸은 `login`이 띄워 여기서는 셸 이름을 모른다).
fn watch_foreground(s: &Session) {
    let Some((pid, name, argv, cwd)) = front(s) else {
        return;
    };
    let message = json!({"t": "fg", "pid": pid, "name": name, "argv": argv, "cwd": cwd});
    if lock(&s.fg).as_ref().is_some_and(|m| *m == message) {
        return;
    }
    let client = lock(&s.out).client.clone();
    // While the reader is busy writing to a slow client, try again next tick instead of waiting.
    if let Some(c) = client
        && send_now(&c, &Frame::Json(message.clone())).is_none()
    {
        return;
    }
    *lock(&s.fg) = Some(message);
}

/// Agent named by a foreground program's name or arguments.
fn agent_of(fg: &Value) -> Option<&'static crate::agent_cli::Cli> {
    let argv: Vec<String> = fg["argv"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    crate::agent_cli::detect(fg["name"].as_str().unwrap_or_default(), &argv)
}

/// Whether an agent that reports its state with OSC 7501 (`Cli::program_status`) is the terminal's
/// foreground program now. OSC 7501 is answered and passed on only then, so other output (a printed
/// file) cannot make the host type a reply into the terminal or set a tab's state.
fn status_agent_in_front(s: &Session) -> bool {
    front(s).is_some_and(|(_, name, argv, _)| {
        agent_of(&json!({"name": name, "argv": argv})).is_some_and(|a| a.program_status())
    })
}

/// The terminal's foreground program: (pid, name, arguments, working folder).
type Front = (u32, String, Vec<String>, Option<String>);

/// On Unix, the leader of the terminal's foreground process group.
#[cfg(unix)]
fn front(s: &Session) -> Option<Front> {
    let pgid = lock(&s.master).as_ref()?.process_group_leader()?;
    let (name, argv, cwd) = crate::process_info::describe(pgid)?;
    Some((u32::try_from(pgid).ok()?, name, argv, cwd))
}

/// Windows has no foreground group for a console: take the shell's newest descendant, which is what
/// reads the keys in a shell that runs one command at a time, or the shell itself. Windows does not
/// let another process read a program's arguments or working folder cheaply, so they stay empty.
#[cfg(windows)]
fn front(s: &Session) -> Option<Front> {
    let (pid, name) = newest_descendant(s.pid, &processes())?;
    Some((pid, name, Vec::new(), None))
}

/// Every running process as (pid, parent pid, executable name), from a Toolhelp snapshot.
#[cfg(windows)]
pub fn processes() -> Vec<(u32, u32, String)> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    // SAFETY: the snapshot handle is checked and closed here; the entry's size is set as the API asks.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
            return out;
        }
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &raw mut entry) != 0;
        while more {
            let name = &entry.szExeFile;
            let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
            out.push((
                entry.th32ProcessID,
                entry.th32ParentProcessID,
                String::from_utf16_lossy(&name[..len]),
            ));
            more = Process32NextW(snapshot, &raw mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    out
}

/// The last process a breadth-first walk down from `root` reaches (the deepest, and among those the
/// one listed last, the newest), or `root` itself. Windows reuses a dead parent's pid, so each pid is
/// visited once.
#[cfg_attr(not(windows), allow(dead_code))]
fn newest_descendant(root: u32, table: &[(u32, u32, String)]) -> Option<(u32, String)> {
    let mut last = table.iter().find(|(pid, ..)| *pid == root)?;
    let mut seen = std::collections::HashSet::from([root]);
    let mut queue = VecDeque::from([root]);
    while let Some(parent) = queue.pop_front() {
        let children = table
            .iter()
            .filter(|(pid, ppid, _)| *ppid == parent && *pid != parent);
        for child in children {
            if seen.insert(child.0) {
                last = child;
                queue.push_back(child.0);
            }
        }
    }
    Some((last.0, last.2.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Frames the attached app reads, until `done` says enough or a few seconds pass.
    #[cfg(unix)]
    fn read_until(
        app: &std::sync::mpsc::Receiver<Frame>,
        done: impl Fn(&str, &[Value]) -> bool,
    ) -> (String, Vec<Value>) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let (mut text, mut messages) = (String::new(), Vec::new());
        while !done(&text, &messages) {
            let left = deadline.saturating_duration_since(Instant::now());
            match app.recv_timeout(left) {
                Ok(Frame::Data(bytes)) => text.push_str(&String::from_utf8_lossy(&bytes)),
                Ok(Frame::Json(v)) => messages.push(v),
                Err(_) => break,
            }
        }
        (text, messages)
    }

    /// A shell on a pty of this test process: no socket, no running host is touched.
    /// The returned channel carries what the attached app would read.
    #[cfg(unix)]
    fn start(
        host: &Arc<Host>,
        script: &str,
    ) -> (u64, Arc<Session>, std::sync::mpsc::Receiver<Frame>) {
        let m = json!({
            "program": "/bin/sh",
            "argv": ["/bin/sh", "-c", script],
            "env": [["LC_ALL", "C"]],
            "cwd": "/",
            "rows": 10, "cols": 60,
        });
        let (id, s) = spawning(host, || spawn(host, &m)).unwrap();
        let (ours, mut app) = UnixStream::pair().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(Some(frame)) = read_frame(&mut app) {
                if tx.send(frame).is_err() {
                    break;
                }
            }
        });
        attach(&s, &Arc::new(Mutex::new(ours)), &m, true);
        (id, s, rx)
    }

    #[cfg(unix)]
    #[test]
    fn terminal_runs_until_its_shell_exits() {
        let host = Arc::new(Host::default());
        let (id, s, app) = start(&host, "printf 'ready:%s;' \"$COZZLE_TERM\"; read x; echo got:$x; exit 3");
        assert!(lock(&host.sessions).contains_key(&id));
        assert!(host.ever.load(Ordering::Relaxed));
        assert_eq!(host.busy.load(Ordering::Relaxed), 0);
        let (text, _) = read_until(&app, |t, _| t.contains("ready:"));
        // The shell knows its own terminal number.
        assert!(text.contains(&format!("ready:{id};")), "{text:?}");
        lock(&s.writer).write_all(b"abc\n").unwrap();
        let (text, messages) = read_until(&app, |_, m| m.iter().any(|v| v["t"] == "exit"));
        assert!(text.contains("got:abc"), "{text:?}");
        let exit = messages.iter().find(|v| v["t"] == "exit").unwrap();
        assert_eq!(exit["code"], 3);
        assert!(!lock(&host.sessions).contains_key(&id));
        // Output stays in the ring for an app that attaches again.
        let ring: Vec<u8> = lock(&s.out).ring.iter().copied().collect();
        assert!(String::from_utf8_lossy(&ring).contains("got:abc"));
    }

    #[cfg(unix)]
    #[test]
    fn hang_up_ends_the_shell_and_reports_it() {
        let host = Arc::new(Host::default());
        let (id, s, app) = start(&host, "echo up; exec sleep 100");
        read_until(&app, |t, _| t.contains("up"));
        // The foreground program is reported once, and not again while it stays the same.
        let deadline = Instant::now() + Duration::from_secs(5);
        while lock(&s.fg).as_ref().is_none_or(|m| m["name"] != "sleep") && Instant::now() < deadline {
            watch_foreground(&s);
            std::thread::sleep(Duration::from_millis(50));
        }
        let fg = lock(&s.fg).clone().unwrap();
        assert_eq!((fg["t"].as_str(), fg["name"].as_str()), (Some("fg"), Some("sleep")));
        assert_eq!(fg["argv"], json!(["sleep", "100"]));
        hang_up(&host, &s);
        let (_, messages) = read_until(&app, |_, m| m.iter().any(|v| v["t"] == "exit"));
        assert!(messages.contains(&fg), "{messages:?}");
        let exit = messages.iter().find(|v| v["t"] == "exit").unwrap();
        assert!(exit["code"] != 0 || exit["signal"].is_string(), "{exit}");
        assert!(!lock(&host.sessions).contains_key(&id));
    }

    #[cfg(unix)]
    #[test]
    fn status_from_a_program_that_is_not_claude_code_only_clears() {
        let host = Arc::new(Host::default());
        let (_, s, app) = start(&host, "exec sleep 100");
        let status = |state: &str| program_status::Event::Status { state: state.into(), kind: None };
        program_status_events(&s, vec![program_status::Event::Query, status("working")]);
        assert!(lock(&s.status).is_none());
        program_status_events(&s, vec![status("clear")]);
        let (_, messages) = read_until(&app, |_, m| m.iter().any(|v| v["t"] == "status"));
        let want = json!({"t": "status", "state": "clear", "kind": null, "tasks": null});
        assert_eq!(lock(&s.status).as_ref(), Some(&want));
        assert!(messages.contains(&want));
        assert!(!working(&s, Instant::now()), "a shell is no agent at work");
        hang_up(&host, &s);
    }

    #[test]
    fn the_list_of_background_work_has_each_once_and_an_end() {
        let mut tasks = Value::Null;
        let mut change = |id: &str, is_live| change_task(&mut tasks, id.to_owned(), "TG9uZw==".to_owned(), is_live);
        assert!(change("b1", true) && !change("b1", true), "its progress is no news");
        assert!(!change("b2", false) && change("b2", true));
        assert!(change("b1", false));
        (0..2 * crate::agent_state::TASKS_MAX).for_each(|n| _ = change(&format!("c{n}"), true));
        assert_eq!(tasks[0]["id"], "b2");
        assert!(tasks[0]["since"].as_u64().is_some_and(|since| since > 0));
        assert_eq!(tasks.as_array().unwrap().len(), crate::agent_state::TASKS_MAX);
    }

    #[test]
    fn spawn_needs_a_program() {
        let host = Arc::new(Host::default());
        let error = spawn(&host, &json!({"argv": ["/bin/sh"]})).err().unwrap();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidInput);
        assert!(lock(&host.sessions).is_empty());
    }

    #[test]
    fn replay_leaves_out_cursor_position_queries() {
        assert_eq!(replayable(b"\x1b[6nhi\x1b[6n\x1b[6;1Hok\x1b[6n", false), b"hi\x1b[6;1Hok");
        assert_eq!(replayable(b"plain", false), b"plain");
    }

    /// Only the query goes, also one this engine does not answer yet. What it does answer is tested in
    /// `pty_client` with the engine itself.
    #[test]
    fn replay_leaves_out_every_query() {
        for query in [
            "\x1b[c", "\x1bZ", "\x1b[?996n", "\x1b[?4m", "\x1b[21t", "\x1b[?2;1;0S", "\x1b[0x", "\x1b]11;?\x07",
            "\x1b]52;c;?\x07", "\x1b]5522;type=read;Lg==\x1b\\", "\x1b]72;t=q\x07", "\x1bP$qm\x1b\\", "\x1bP$qm\x18",
        ] {
            assert_eq!(replayable(format!("a{query}b").as_bytes(), false), b"ab", "{query:?}");
        }
        // What sets a mode, a color, a title or the cursor is no query.
        for kept in [
            "\x1b[>1u", "\x1b[<u", "\x1b[u", "\x1b[>4;2m", "\x1b[>4n", "\x1b[?2031h", "\x1b[2 q", "\x1b[!p", "\x1b[22;0t",
            "\x1b[8;24;80t", "\x1b[2S", "\x1b[1;31m", "\x1b]11;#282c34\x07", "\x1b]0;why?\x07", "\x1b]2;?\x07",
            "\x1b]8;;https://a.test/?\x1b\\", "\x1b]52;c;aGk=\x07", "\x1bPq#0\x1b\\",
            // Still being written: its rest comes as live output, and that is when it is answered.
            "\x1b[?", "\x1b]11;?", "\x1bP$q", "\x1b",
        ] {
            assert_eq!(replayable(kept.as_bytes(), false), kept.as_bytes(), "{kept:?}");
        }
    }

    #[test]
    fn replay_turns_reports_on_only_while_they_are_wanted() {
        let ended = b"\x1b[?2048ha\x1b[?2048lb";
        assert_eq!(replayable(ended, false), b"a\x1b[?2048lb");
        for wanted in ["\x1b[?2048l\x1b[?2048ha", "\x1b[?2033h\x1b[?2048l", "\x1bc\x1b[?2033;2048h"] {
            assert_eq!(replayable(wanted.as_bytes(), false), wanted.as_bytes(), "{wanted:?}");
        }
        // Only the ended one of several modes goes.
        assert_eq!(replayable(b"\x1b[?1004;2033ha\x1b[?2033l", false), b"\x1b[?1004ha\x1b[?2033l");
    }

    /// An app on its own connection, as `serve` would accept it.
    #[cfg(unix)]
    fn connect_app(host: &Arc<Host>) -> (UnixStream, std::sync::mpsc::Receiver<Frame>) {
        let (ours, mut app) = UnixStream::pair().unwrap();
        let host = host.clone();
        std::thread::spawn(move || handle(&host, ours, "token"));
        write_frame(&mut app, &Frame::Json(json!({"t": "hello", "v": VERSION, "token": "token"}))).unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let mut reader = app.try_clone().unwrap();
        std::thread::spawn(move || {
            while let Ok(Some(frame)) = read_frame(&mut reader) {
                if tx.send(frame).is_err() {
                    break;
                }
            }
        });
        (app, rx)
    }

    #[cfg(unix)]
    #[test]
    fn an_app_that_handed_its_terminal_over_reaches_it_no_more() {
        let host = Arc::new(Host::default());
        let say = |app: &mut UnixStream, v: Value| write_frame(app, &Frame::Json(v)).unwrap();
        let has = |messages: &[Value], t: &str| messages.iter().any(|v| v["t"] == t);
        let script = "stty -echo; echo ready; while read x; do echo \"got:$x $(stty size)\"; done";
        let (mut old, from_old) = connect_app(&host);
        say(
            &mut old,
            json!({"t": "spawn", "program": "/bin/sh", "argv": ["/bin/sh", "-c", script],
                "env": [["PATH", "/usr/bin:/bin"]], "cwd": "/", "rows": 10, "cols": 60}),
        );
        let (_, mut messages) = read_until(&from_old, |t, m| t.contains("ready") && has(m, "spawned"));
        let id = messages.iter().find(|v| v["t"] == "spawned").unwrap()["id"].clone();
        write_frame(&mut old, &Frame::Data(b"one\n".to_vec())).unwrap();
        let (mut text, _) = read_until(&from_old, |t, _| t.contains("got:one"));
        assert!(text.contains("got:one 10 60"), "its own terminal hears it: {text:?}");

        let (mut new, from_new) = connect_app(&host);
        say(&mut new, json!({"t": "attach", "id": id, "rows": 12, "cols": 70}));
        // The size comes after the replay: wait until the host takes this app's next word.
        say(&mut new, json!({"t": "list"}));
        (_, messages) = read_until(&from_new, |_, m| has(m, "sessions"));
        assert!(has(&messages, "attached"));
        assert!(has(&messages, "welcome") && messages.iter().any(|v| v["turns"] == true), "{messages:?}");
        assert!(messages.iter().any(|v| v["accessibility"].is_boolean()), "{messages:?}");
        (_, messages) = read_until(&from_old, |_, m| has(m, "taken"));
        assert!(has(&messages, "taken"), "the old app learns that it lost the terminal");

        write_frame(&mut old, &Frame::Data(b"ghost\n".to_vec())).unwrap();
        say(&mut old, json!({"t": "resize", "rows": 5, "cols": 5}));
        say(&mut old, json!({"t": "kill"}));
        // Answered only after the host handled the three before it.
        say(&mut old, json!({"t": "list"}));
        (_, messages) = read_until(&from_old, |_, m| has(m, "sessions"));
        assert!(has(&messages, "sessions"));

        write_frame(&mut new, &Frame::Data(b"two\n".to_vec())).unwrap();
        (text, _) = read_until(&from_new, |t, m| t.contains("got:two") || has(m, "exit"));
        assert!(text.contains("got:two 12 70"), "{text:?}");
        assert!(!text.contains("ghost"), "{text:?}");
        say(&mut new, json!({"t": "kill"}));
        (_, messages) = read_until(&from_new, |_, m| has(m, "exit"));
        assert!(has(&messages, "exit"), "the app that has it now can end it");
    }

    #[test]
    fn replayed_images_ask_for_no_answer() {
        let kept = replayable(b"a\x1b_Gi=31,a=q,q=1,t=d;AAAA\x1b\\b\x1b_Gm=0;AA\x1b\\", false);
        assert_eq!(kept, b"a\x1b_Gi=31,a=q,t=d,q=2;AAAA\x1b\\b\x1b_Gm=0,q=2;AA\x1b\\");
        // One that is still being written stays as it is.
        assert_eq!(replayable(b"\x1b_Ga=", false), b"\x1b_Ga=");
    }

    #[test]
    fn a_cut_replay_does_not_start_inside_image_data() {
        assert_eq!(replayable(b"AAAA\x1b\\next", true), b"\x1b\\next");
        assert_eq!(replayable(b"AAAA\x1b\\next", false), b"AAAA\x1b\\next");
        assert_eq!(replayable(b"half a line\nnext", true), b"\nnext");
    }

    #[test]
    fn terminal_size_is_clamped() {
        let s = size(&json!({"rows": 0, "cols": 5000}));
        assert_eq!((s.rows, s.cols), (1, 1000));
        let s = size(&json!({}));
        assert_eq!((s.rows, s.cols), (24, 80));
    }

    #[test]
    fn tokens_are_random_hex() {
        let (a, b) = (random_token().unwrap(), random_token().unwrap());
        assert_eq!(a.len(), 64);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, b);
    }

    #[test]
    fn foreground_on_windows_is_the_newest_descendant() {
        let p = |pid: u32, ppid: u32, name: &str| (pid, ppid, name.to_owned());
        // shell 10 runs node 20, which started a helper 30; 40 belongs to someone else.
        let table = [p(1, 0, "init"), p(10, 1, "pwsh.exe"), p(20, 10, "node.exe"), p(30, 20, "git.exe"), p(40, 1, "x")];
        assert_eq!(newest_descendant(10, &table), Some((30, "git.exe".into())));
        assert_eq!(newest_descendant(40, &table), Some((40, "x".into())));
        assert_eq!(newest_descendant(99, &table), None);
        // A pid listed as its own parent, or a cycle from reused pids, ends the walk.
        let cycle = [p(5, 6, "a.exe"), p(6, 5, "b.exe"), p(7, 7, "c.exe")];
        assert_eq!(newest_descendant(5, &cycle), Some((6, "b.exe".into())));
        assert_eq!(newest_descendant(7, &cycle), Some((7, "c.exe".into())));
    }

    #[test]
    fn agents_are_named_by_program_or_arguments() {
        let claude = agent_of(&json!({"name": "claude", "argv": ["claude"]})).unwrap();
        assert_eq!(claude.deep, Some(crate::sessions::Agent::Claude));
        assert!(agent_of(&json!({"name": "vim", "argv": ["vim", "a.rs"]})).is_none());
        assert!(agent_of(&json!({})).is_none());
    }
}
