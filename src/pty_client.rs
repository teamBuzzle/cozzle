//! 앱 쪽 터미널 호스트 연결. 터미널을 호스트(`cozzle-cli pty-host`)에 띄우거나, 다시 켠 뒤 살아 있는 터미널에 다시 붙는다.
//! 붙으면 호스트가 쌓아 둔 출력을 받아 화면을 되살리고 이어서 받는다. 호스트에 닿지 못하면 터미널은 시작하지 못한다고 알린다.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use gpui_cn::terminal::{
    ByteHandle, ByteSink, ByteSource, ExitStatus, ForegroundProcess, LocalTerminalOptions,
    ShellIntegration, Viewport, WorkingDirectory,
};
use crate::agent_state::Task;
use serde_json::{Value, json};

use crate::pty_proto::{self, Frame, UnixStream, VERSION, read_frame, write_frame};

/// 업데이트로 다시 켜는 중. 이때는 터미널을 닫아도 호스트의 셸을 끝내지 않는다.
pub static DETACH: AtomicBool = AtomicBool::new(false);

/// Whether the host ignores an app that another one took a terminal from (hosts of 0.30.0 and older do not).
static HAS_TURNS: AtomicBool = AtomicBool::new(false);

/// Whether macOS lets the terminal host, and so what runs in its terminals, use other apps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Accessibility {
    /// Also without a host.
    No,
    Yes,
    /// The host is of a version that does not say.
    Unknown,
}

/// What the host said last.
static ACCESSIBILITY: Mutex<Accessibility> = Mutex::new(Accessibility::No);

/// The connections of this app's terminals.
static OPEN: Mutex<Vec<Weak<Outbox>>> = Mutex::new(Vec::new());

/// 탭 id → 호스트의 터미널 번호. 세션에 적어 두었다가 다시 붙는다.
static SESSIONS: Mutex<Option<HashMap<usize, u64>>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// 이 탭의 터미널이 호스트에 살아 있으면 그 번호.
pub fn session_of(tab: usize) -> Option<u64> {
    lock(&SESSIONS).as_ref()?.get(&tab).copied()
}

/// 호스트의 터미널 번호(셸의 `COZZLE_TERM`) → 지금 그 터미널을 보이는 탭. 탭 번호는 앱을 다시 켜면 바뀐다.
pub fn tab_of(term: u64) -> Option<usize> {
    lock(&SESSIONS)
        .as_ref()?
        .iter()
        .find_map(|(tab, id)| (*id == term).then_some(*tab))
}

/// 탭 id → Claude Code가 OSC 7501로 알린 (상태, 종류). 터미널 호스트가 찾아 넘긴다(`program_status`).
static STATUS: Mutex<Option<HashMap<usize, (String, Option<String>)>>> = Mutex::new(None);

/// Tab id → the background work its agent lists by OSC 7501. Only the host's own words, still as untrusted as output.
static TASKS: Mutex<Option<HashMap<usize, Vec<Task>>>> = Mutex::new(None);

/// None: the agent has listed nothing yet, or the host is older. Empty: all it listed has ended.
pub fn program_tasks(tab: usize) -> Option<Vec<Task>> {
    lock(&TASKS).as_ref()?.get(&tab).cloned()
}

fn task_of(v: &Value) -> Option<Task> {
    let title = crate::browser::base64_decode(v["title"].as_str()?).unwrap_or_default();
    Some(Task {
        id: v["id"].as_str()?.to_owned(),
        title: crate::agent_state::clip(&String::from_utf8_lossy(&title)),
        since: v["since"].as_u64()?,
        ..Task::default()
    })
}

/// 그 탭의 Claude Code가 OSC 7501로 마지막으로 알린 (상태, 종류). `clear`면 없앤다.
pub fn program_status(tab: usize) -> Option<(String, Option<String>)> {
    lock(&STATUS).as_ref()?.get(&tab).cloned()
}

/// The state a program in tab `tab` would report.
#[cfg(test)]
pub fn set_test_status(tab: usize, state: &str) {
    set_status(tab, Some(&serde_json::json!({ "state": state })));
}

/// The same while it shows a permission prompt. Only the tests that run a program need it.
#[cfg(all(test, unix))]
pub fn set_test_prompt(tab: usize) {
    set_status(tab, Some(&serde_json::json!({ "state": "blocked", "kind": "permission" })));
}

fn set_status(tab: usize, v: Option<&Value>) {
    let listed = v.and_then(|v| v["tasks"].as_array()).map(|all| all.iter().filter_map(task_of).collect());
    let mut tasks = lock(&TASKS);
    let tasks = tasks.get_or_insert_with(HashMap::new);
    match listed {
        Some(listed) => _ = tasks.insert(tab, listed),
        None => _ = tasks.remove(&tab),
    }
    let mut map = lock(&STATUS);
    let map = map.get_or_insert_with(HashMap::new);
    match v.and_then(|v| v["state"].as_str()).filter(|s| *s != "clear") {
        Some(state) => {
            let kind = v.and_then(|v| v["kind"].as_str()).map(str::to_owned);
            map.insert(tab, (state.to_owned(), kind));
        }
        None => {
            map.remove(&tab);
        }
    }
}

/// Remembers the process the host started for tab `tab`, from its answer.
fn set_root(tab: usize, v: &Value) {
    let pid = v["pid"].as_u64().and_then(|p| u32::try_from(p).ok()).filter(|p| *p != 0);
    crate::shell_front::set_root(tab, pid);
}

pub(crate) fn set_session(tab: usize, id: Option<u64>) {
    let mut map = lock(&SESSIONS);
    let map = map.get_or_insert_with(HashMap::new);
    match id {
        Some(id) => map.insert(tab, id),
        None => {
            set_shell_key(tab, None);
            crate::shell_front::set_root(tab, None);
            map.remove(&tab)
        }
    };
}

/// Tab id → the `COZZLE_TAB_KEY` its reattached shell started with, from an earlier run of the app. None when
/// its terminal host is too old to have kept it.
static SHELL_KEYS: Mutex<Option<HashMap<usize, Option<String>>>> = Mutex::new(None);

/// The key a shell that outlived an app restart still sends; the tab's own `input_key` is new.
pub fn shell_key(tab: usize) -> Option<String> {
    lock(&SHELL_KEYS).as_ref()?.get(&tab).cloned().flatten()
}

/// Whether the shell of `tab` outlived an app restart in a terminal host that did not keep its key (before
/// v0.24), so that it cannot prove its tab.
pub fn lost_key(tab: usize) -> bool {
    lock(&SHELL_KEYS).as_ref().is_some_and(|map| map.get(&tab) == Some(&None))
}

/// A shell from an earlier run of the app shows in `tab` again.
pub(crate) fn shell_attached(tab: usize, key: Option<&str>) {
    let key = key.filter(|k| !k.is_empty()).map(str::to_owned);
    lock(&SHELL_KEYS).get_or_insert_with(HashMap::new).insert(tab, key);
}

pub(crate) fn set_shell_key(tab: usize, key: Option<&str>) {
    let mut map = lock(&SHELL_KEYS);
    let map = map.get_or_insert_with(HashMap::new);
    match key.filter(|k| !k.is_empty()) {
        Some(key) => map.insert(tab, Some(key.to_owned())),
        None => map.remove(&tab),
    };
}

/// 호스트에 띄울 프로그램. cozzle 터미널(LocalPty)과 같은 환경을 만든다.
#[derive(Clone, Debug, PartialEq)]
pub struct Spawn {
    pub program: PathBuf,
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: Option<PathBuf>,
    pub input: String,
    /// 셸 실행 파일 이름(`zsh`). macOS 로그인 셸은 `/usr/bin/login`이 띄우므로 `program`과 다르다.
    pub shell: String,
}

fn detect(program: &Path) -> ShellIntegration {
    match program.file_name().and_then(|n| n.to_str()) {
        Some("bash") => ShellIntegration::Bash,
        Some("zsh") => ShellIntegration::Zsh,
        Some("fish") => ShellIntegration::Fish,
        Some("elvish") => ShellIntegration::Elvish,
        Some("nu") => ShellIntegration::Nushell,
        _ => ShellIntegration::None,
    }
}

/// `options`와 이 앱의 환경으로 띄울 명령. gpui-cn LocalPty의 환경 규칙(TERM, 셸 통합 주입, 로그인 셸)을 따른다.
pub fn spawn_from(
    options: &LocalTerminalOptions,
    base: impl IntoIterator<Item = (String, String)>,
) -> io::Result<Spawn> {
    let resources = ghostty_vt::shell_integration::resources_dir()?;
    let terminfo = ghostty_vt::terminfo::dir()?;
    Ok(build(options, base, &resources, &terminfo))
}

fn build(
    options: &LocalTerminalOptions,
    base: impl IntoIterator<Item = (String, String)>,
    resources: &Path,
    terminfo: &Path,
) -> Spawn {
    let mut env: std::collections::BTreeMap<String, String> =
        base.into_iter().map(|(k, v)| (env_key(&k), v)).collect();
    let explicit = options.program().map(Path::to_path_buf);
    let program = explicit
        .clone()
        .unwrap_or_else(gpui_cn::shell::default_shell);
    let integration = match options.shell_integration() {
        ShellIntegration::Detect => detect(&program),
        other => other,
    };
    let mut args = options.args().to_vec();
    let home = home_of(&env);
    let cwd = match options.cwd() {
        WorkingDirectory::Path(path) if path.is_dir() => Some(path.clone()),
        WorkingDirectory::Path(_) | WorkingDirectory::Home => home.clone().or(Some("/".into())),
        _ => None,
    };
    for name in gpui_cn::shell::FOREIGN_TERMINAL_ENV {
        env.remove(&env_key(name));
    }
    for name in options.env_remove() {
        env.remove(&env_key(name));
    }
    let set = |env: &mut std::collections::BTreeMap<String, String>,
               k: &str,
               v: &dyn AsRef<std::ffi::OsStr>| {
        env.insert(k.to_owned(), v.as_ref().to_string_lossy().into_owned());
    };
    set(&mut env, "TERM", &ghostty_vt::terminfo::TERM);
    set(&mut env, "TERMINFO", &terminfo);
    set(&mut env, "COLORTERM", &"truecolor");
    set(&mut env, "TERM_PROGRAM", &"ghostty");
    set(
        &mut env,
        "TERM_PROGRAM_VERSION",
        &ghostty_vt::build_info::pinned_version(),
    );
    set(&mut env, "GHOSTTY_RESOURCES_DIR", &resources);
    if env.get("LANG").is_none_or(|v| v.is_empty()) {
        set(&mut env, "LANG", &"en_US.UTF-8");
    }
    if explicit.is_none() {
        set(&mut env, "SHELL", &program);
    }
    let features = options.shell_integration_features();
    if !features.is_empty() && integration != ShellIntegration::None {
        set(&mut env, "GHOSTTY_SHELL_FEATURES", &features.join(","));
    }
    let dir = resources.join("shell-integration");
    match integration {
        ShellIntegration::Bash => {
            if let Some(old) = env.get("ENV").cloned() {
                set(&mut env, "GHOSTTY_BASH_ENV", &old);
            }
            set(&mut env, "ENV", &dir.join("bash/ghostty.bash"));
            set(
                &mut env,
                "GHOSTTY_BASH_INJECT",
                &if options.login() { "1 --login" } else { "1" },
            );
            if !env.contains_key("HISTFILE")
                && let Some(home) = &home
            {
                set(&mut env, "HISTFILE", &home.join(".bash_history"));
                set(&mut env, "GHOSTTY_BASH_UNEXPORT_HISTFILE", &"1");
            }
            args.insert(0, "--posix".to_owned());
        }
        ShellIntegration::Zsh => {
            if let Some(old) = env.get("ZDOTDIR").cloned() {
                set(&mut env, "GHOSTTY_ZSH_ZDOTDIR", &old);
            }
            set(&mut env, "ZDOTDIR", &dir.join("zsh"));
        }
        ShellIntegration::Fish | ShellIntegration::Elvish | ShellIntegration::Nushell => {
            set(&mut env, "GHOSTTY_SHELL_INTEGRATION_XDG_DIR", &dir);
            let old = env
                .get("XDG_DATA_DIRS")
                .filter(|v| !v.is_empty())
                .cloned()
                .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
            set(
                &mut env,
                "XDG_DATA_DIRS",
                &format!("{}:{old}", dir.display()),
            );
            if integration == ShellIntegration::Nushell {
                args.extend(["--execute".to_owned(), "use ghostty *".to_owned()]);
            }
        }
        _ => {}
    }
    for (k, v) in options.env() {
        env.insert(env_key(k), v.clone());
    }
    // A debug test run keeps its isolated HOME: `/usr/bin/login` would reset it to the real one,
    // with the real shell startup files, PATH and agents.
    let testing = cfg!(debug_assertions) && std::env::var_os("COZZLE_TEST_INPUT").is_some();
    let login = options.login()
        && explicit.is_none()
        && !testing
        && (cfg!(target_os = "macos")
            || !matches!(
                integration,
                ShellIntegration::Bash | ShellIntegration::Nushell
            ));
    let shell = program
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (program, args) = if login {
        gpui_cn::shell::login_command(&program, &args).into_parts()
    } else {
        (program, args)
    };
    let mut argv = vec![program.to_string_lossy().into_owned()];
    argv.extend(args);
    Spawn {
        program,
        argv,
        env: env.into_iter().collect(),
        cwd,
        input: String::from_utf8_lossy(options.input()).into_owned(),
        shell,
    }
}

/// The key an environment variable is stored under. Windows names are case-insensitive (`Path` and
/// `PATH` are one variable), so they are kept in capitals there: otherwise the app's `PATH` with the
/// cozzle folder and the system's `Path` would both reach the shell, and either could win.
fn env_key(name: &str) -> String {
    if cfg!(windows) {
        name.to_ascii_uppercase()
    } else {
        name.to_owned()
    }
}

/// The user's home: `HOME`, or `USERPROFILE` on Windows, as a terminal inside the app uses.
fn home_of(env: &std::collections::BTreeMap<String, String>) -> Option<PathBuf> {
    let var = |name: &str| env.get(name).filter(|v| !v.is_empty());
    let home = if cfg!(windows) {
        var("USERPROFILE").or_else(|| var("HOME"))
    } else {
        var("HOME")
    };
    home.map(PathBuf::from)
}

/// 호스트를 쓸 수 있는지: 소켓을 둘 안전한 사용자 폴더가 있다. 없으면 터미널을 앱 안에서 돌린다.
pub fn available() -> bool {
    pty_proto::private_dir().is_ok()
}

/// 호스트에 닿아 인사를 마친 연결. 호스트가 없으면 띄운다.
/// 연결하기 전마다 폴더(내 것, 0700)를 확인하고, 건너편이 같은 사용자인지 본 뒤에야 토큰을 읽어 보낸다.
fn connect() -> io::Result<UnixStream> {
    pty_proto::private_dir()?;
    let socket = pty_proto::socket_path().ok_or(io::ErrorKind::NotFound)?;
    let mut stream = match UnixStream::connect(&socket) {
        Ok(stream) => stream,
        Err(_) => {
            start_host()?;
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match UnixStream::connect(&socket) {
                    Ok(stream) => break stream,
                    Err(e) if Instant::now() > deadline => return Err(e),
                    Err(_) => std::thread::sleep(Duration::from_millis(30)),
                }
            }
        }
    };
    // Windows: only the user (and administrators) can make a socket in that folder.
    #[cfg(unix)]
    if !pty_proto::peer_ok(pty_proto::peer_uid(&stream), pty_proto::my_uid()) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "pty host peer",
        ));
    }
    pty_proto::private_dir()?;
    let token = pty_proto::read_token().ok_or(io::ErrorKind::PermissionDenied)?;
    write_frame(
        &mut stream,
        &Frame::Json(json!({"t": "hello", "v": VERSION, "token": token})),
    )?;
    match read_frame(&mut stream)? {
        Some(Frame::Json(v)) if v["t"] == "welcome" => {
            welcomed(&v);
            Ok(stream)
        }
        _ => Err(io::Error::new(io::ErrorKind::ConnectionRefused, "pty host")),
    }
}

fn welcomed(said: &Value) {
    HAS_TURNS.store(said["turns"] == true, Ordering::Relaxed);
    *lock(&ACCESSIBILITY) = match said["accessibility"].as_bool() {
        Some(true) => Accessibility::Yes,
        Some(false) => Accessibility::No,
        None => Accessibility::Unknown,
    };
}

/// Asks the terminal host, if one runs, whether macOS lets it use other apps. One that does not answer in time counts as
/// it did before.
#[cfg(all(not(test), target_os = "macos"))]
pub fn host_accessibility() -> Accessibility {
    within(Duration::from_secs(1), || {
        // Without a socket there is no host, and `connect` would start one.
        if pty_proto::socket_path().is_some_and(|socket| std::fs::symlink_metadata(socket).is_ok()) {
            drop(connect());
        }
    });
    *lock(&ACCESSIBILITY)
}

/// 앱과 따로 도는 호스트를 띄운다. 새 세션으로 떼어 앱이 끝나도 남는다.
fn start_host() -> io::Result<()> {
    // 호스트는 앱 실행 파일 옆의 `cozzle-cli`가 띄운다.
    let cli = crate::git_ops::cli_path().ok_or(io::ErrorKind::NotFound)?;
    #[allow(clippy::disallowed_methods, reason = "the terminal host gets no console at all (spawn_detached)")]
    let mut command = std::process::Command::new(cli);
    command
        .arg("pty-host")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    let mut child = spawn_detached(&mut command)?;
    // 호스트가 바로 떨어져 나가지 않으므로 기다리지 않는다. 좀비가 남지 않게 뒤에서 거둔다.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(unix)]
fn spawn_detached(command: &mut std::process::Command) -> io::Result<std::process::Child> {
    use std::os::unix::process::CommandExt;
    // SAFETY: fork 뒤 exec 전에 setsid만 부른다(async-signal-safe).
    unsafe {
        command.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    command.spawn()
}

/// Windows: no console, and its own process group so the app's Ctrl+C or console close does not reach
/// it. Leave the app's job if the job allows it, so a launcher that ends its job does not end the
/// shells; a job that forbids leaving refuses the flag, so then start inside it.
#[cfg(windows)]
fn spawn_detached(command: &mut std::process::Command) -> io::Result<std::process::Child> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
    let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
    command
        .creation_flags(flags | CREATE_BREAKAWAY_FROM_JOB)
        .spawn()
        .or_else(|_| command.creation_flags(flags).spawn())
}

/// Whether terminal `id` still runs in the host. Does not start a host.
pub fn alive(id: u64) -> bool {
    let ask = || -> Option<bool> {
        std::fs::symlink_metadata(pty_proto::socket_path()?).ok()?;
        let mut stream = connect().ok()?;
        write_frame(&mut stream, &Frame::Json(json!({"t": "list"}))).ok()?;
        match read_frame(&mut stream).ok()?? {
            Frame::Json(v) => Some(v["ids"].as_array()?.iter().any(|i| i.as_u64() == Some(id))),
            Frame::Data(_) => None,
        }
    };
    ask().unwrap_or(false)
}

/// On a normal quit, after this app's endpoint file is gone: closes the host's terminals, or only this
/// app's while another cozzle runs, because all of them share one host. Does nothing without a host.
pub fn shutdown() {
    let Some(socket) = pty_proto::socket_path() else {
        return;
    };
    // 호스트가 없으면 새로 띄우지 않는다. Windows cannot follow a socket file, so do not follow it.
    if std::fs::symlink_metadata(&socket).is_err() {
        return;
    }
    // The main thread waits here, so a host that does not answer must not hold the quit.
    within(Duration::from_secs(1), || {
        let is_shared = pty_proto::read_endpoint().is_some();
        match quit_ends(is_shared, HAS_TURNS.load(Ordering::Relaxed)) {
            Ends::All => {
                if let Ok(mut stream) = connect() {
                    let _ = write_frame(&mut stream, &Frame::Json(json!({"t": "shutdown"})));
                }
            }
            Ends::Own => {
                let open: Vec<_> = lock(&OPEN).iter().filter_map(Weak::upgrade).collect();
                end_over(&open);
            }
            // The tabs close as the app ends; they must not end their shells either.
            Ends::Nothing => DETACH.store(true, Ordering::Relaxed),
        }
    });
}

/// Runs `work` on a thread and waits for it, but no longer than `limit`.
fn within(limit: Duration, work: impl FnOnce() + Send + 'static) {
    let (done, finished) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let _done = done;
        work();
    });
    let _ = finished.recv_timeout(limit);
}

/// What a quit ends.
#[derive(Debug, PartialEq)]
enum Ends {
    All,
    Own,
    Nothing,
}

/// All cozzle apps share one host, and two that restored the same session also share terminals. A host
/// with turns ignores the app that a terminal was taken from. An older one would end the terminal under
/// the other app, so there they all stay, and the next start finds them again.
fn quit_ends(is_shared: bool, has_turns: bool) -> Ends {
    match (is_shared, has_turns) {
        (false, _) => Ends::All,
        (true, true) => Ends::Own,
        (true, false) => Ends::Nothing,
    }
}

/// Ends the terminals of these connections and returns once the host has been told.
fn end_over(open: &[Arc<Outbox>]) {
    for outbox in open {
        let _ = outbox.send(Frame::Json(json!({"t": "kill"})));
        outbox.close();
    }
    for outbox in open {
        outbox.wait_until_ended();
    }
}

/// 호스트의 터미널. 다시 붙을 번호가 있으면 붙고, 없거나 그새 끝났으면 `spawn`으로 새로 띄운다.
pub struct HostPty {
    pub tab: usize,
    pub attach: Option<u64>,
    /// None: only join `attach`, and fail if it is gone.
    pub spawn: Option<Spawn>,
    /// 다시 붙으면 쓰지 않는 복원 파일(새로 띄울 때만 셸이 읽고 지운다).
    pub cleanup: Option<PathBuf>,
}

struct Handle {
    input: Arc<Outbox>,
    exit: Arc<Mutex<Option<ExitStatus>>>,
    foreground: Arc<Mutex<Option<ForegroundProcess>>>,
    tab: usize,
}

/// 앞 프로그램이 이 터미널이 띄운 셸 자체인지. 실행 파일 이름(리눅스는 15바이트까지만 남긴다)이나
/// 인자 0(로그인 셸은 `-zsh`, `-/bin/zsh`)으로 가린다. 셸이면 닫을 때 묻지 않는다.
fn is_shell(shell: &str, name: &str, argv: &[String]) -> bool {
    // Byte 15 can fall inside a character; such a name cannot match the cut one anyway.
    let short = shell.get(..shell.len().min(15)).unwrap_or(shell);
    !shell.is_empty()
        && (name == shell
            || name == short
            || argv.first().is_some_and(|a| {
                Path::new(a.trim_start_matches('-'))
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy() == shell)
            }))
}

/// 호스트가 알린 앞 프로그램. 셸인지는 호스트 말 대신 `shell`로 여기서 가린다.
/// 호스트는 업데이트 뒤에도 옛 판으로 계속 돌 수 있어서다.
fn foreground(v: &Value, shell: &str) -> Option<ForegroundProcess> {
    let name = v["name"].as_str()?;
    let argv: Vec<String> = v["argv"]
        .as_array()?
        .iter()
        .filter_map(|a| a.as_str().map(str::to_owned))
        .collect();
    let mut p = ForegroundProcess::new(u32::try_from(v["pid"].as_i64()?).ok()?, name)
        .with_shell(is_shell(shell, name, &argv))
        .with_argv(argv);
    if let Some(cwd) = v["cwd"].as_str() {
        p = p.with_cwd(cwd);
    }
    Some(p)
}

fn exit_of(v: &Value) -> ExitStatus {
    ExitStatus::new(
        v["code"].as_i64().map(|c| c as i32),
        v["signal"].as_str().map(str::to_owned),
    )
}

/// Shown in a terminal that another app took, on a new last line. Leaving the alternate screen may move the
/// cursor up into the output, so it goes to the last line first.
fn taken_notice() -> String {
    format!("\x1b[?1049l\x1b[0m\x1b[999;1H\r\n{}", crate::i18n::tr("app.terminal.taken"))
}

/// Output for the engine. The first `replay` frames after `attached` are the replay, and an older host
/// leaves queries in it that the engine would answer again.
fn shown(replay: &mut u64, output: Vec<u8>) -> Vec<u8> {
    if *replay == 0 {
        return output;
    }
    *replay -= 1;
    pty_proto::replayable(&output, false)
}

/// How many frames of replay follow `attached`: the kept pictures, which older hosts do not have, and
/// always one with the output, even an empty one.
fn replay_frames(attached: &Value) -> u64 {
    attached["pictures"].as_u64().unwrap_or(0) + 1
}

impl ByteSource for HostPty {
    fn start(
        self: Box<Self>,
        sink: ByteSink,
        viewport: Viewport,
    ) -> io::Result<Box<dyn ByteHandle>> {
        let mut stream = connect()?;
        let grid = json!({"rows": viewport.rows(), "cols": viewport.columns()});
        let spawn = || {
            let s = self.spawn.as_ref().ok_or(io::ErrorKind::NotFound)?;
            Ok::<_, io::Error>(json!({
                "t": "spawn",
                "program": s.program,
                "argv": s.argv,
                "env": s.env,
                "cwd": s.cwd,
                "input": s.input,
                "rows": grid["rows"],
                "cols": grid["cols"],
            }))
        };
        let shell = self.spawn.as_ref().map(|s| s.shell.clone()).unwrap_or_default();
        let first = match self.attach {
            Some(id) => {
                json!({"t": "attach", "id": id, "rows": grid["rows"], "cols": grid["cols"]})
            }
            None => spawn()?,
        };
        write_frame(&mut stream, &Frame::Json(first))?;
        let fg: Arc<Mutex<Option<ForegroundProcess>>> = Arc::default();
        // Only a terminal that outlived the app was attached, and the host's next output is the replay.
        let mut replay = 0;
        let id = loop {
            match read_frame(&mut stream)? {
                Some(Frame::Json(v)) => match v["t"].as_str() {
                    Some("attached") => {
                        if let Some(file) = &self.cleanup {
                            let _ = std::fs::remove_file(file);
                        }
                        shell_attached(self.tab, v["key"].as_str());
                        set_root(self.tab, &v);
                        replay = replay_frames(&v);
                        break self.attach;
                    }
                    Some("spawned") => {
                        set_root(self.tab, &v);
                        break v["id"].as_u64();
                    }
                    Some("gone") => write_frame(&mut stream, &Frame::Json(spawn()?))?,
                    Some("fg") => *lock(&fg) = foreground(&v, &shell),
                    Some("status") => set_status(self.tab, Some(&v)),
                    Some("error") => {
                        return Err(io::Error::other(
                            v["error"].as_str().unwrap_or("pty host").to_owned(),
                        ));
                    }
                    _ => {}
                },
                Some(Frame::Data(bytes)) => {
                    sink.write(&bytes);
                }
                None => return Err(io::ErrorKind::UnexpectedEof.into()),
            }
        };
        set_session(self.tab, id);
        let exit: Arc<Mutex<Option<ExitStatus>>> = Arc::default();
        let mut reader = stream.try_clone()?;
        let (exit_r, fg_r, tab) = (exit.clone(), fg.clone(), self.tab);
        let writable = sink.clone();
        std::thread::Builder::new()
            .name("cozzle-pty-client".into())
            .spawn(move || {
                loop {
                    if !sink.wait_for_room() {
                        break;
                    }
                    match read_frame(&mut reader) {
                        Ok(Some(Frame::Data(bytes))) => {
                            if !sink.write(&shown(&mut replay, bytes)) {
                                break;
                            }
                        }
                        Ok(Some(Frame::Json(v))) => match v["t"].as_str() {
                            Some("fg") => {
                                *lock(&fg_r) = foreground(&v, &shell);
                                // 터미널은 출력이 온 뒤에만 앞 프로그램을 다시 읽는다.
                                // 빈 출력으로 깨워 바뀐 값을 읽게 한다. 안 그러면 프로그램이 끝나고
                                // 프롬프트가 먼저 그려진 뒤 늦게 온 셸 소식을 놓쳐 끝난 프로그램이 남는다.
                                sink.write(&[]);
                            }
                            Some("status") => set_status(tab, Some(&v)),
                            // Another app shows this terminal now; nothing more comes here.
                            Some("taken") => {
                                *lock(&fg_r) = None;
                                set_status(tab, None);
                                sink.write(taken_notice().as_bytes());
                            }
                            Some("exit") => {
                                *lock(&exit_r) = Some(exit_of(&v));
                                set_status(tab, None);
                                set_session(tab, None);
                                sink.finished();
                                break;
                            }
                            _ => {}
                        },
                        // 호스트가 끝났다(죽었다): 터미널도 끝난 것으로 본다.
                        Ok(None) | Err(_) => {
                            if !DETACH.load(Ordering::Relaxed) {
                                lock(&exit_r)
                                    .get_or_insert(ExitStatus::new(None, Some("pty host")));
                                set_session(tab, None);
                                sink.finished();
                            }
                            break;
                        }
                    }
                }
            })?;
        let input = Outbox::start(stream, move || writable.writable())?;
        let mut open = lock(&OPEN);
        open.retain(|outbox| outbox.strong_count() > 0);
        open.push(Arc::downgrade(&input));
        Ok(Box::new(Handle {
            input,
            exit,
            foreground: fg,
            tab,
        }))
    }
}

/// Input on its way to the host, at most this much at a time. The engine writes input on the thread
/// that also parses output, so a write must never wait on the host (`ByteHandle::write`): a program
/// busy writing reads no input, so the host stops taking it, and an engine waiting on the host stops
/// reading the output the program is blocked on, which freezes the terminal for good.
const INPUT_QUEUE_BYTES: usize = 64 * 1024;

/// Frames for the host, written in order by their own thread.
struct Outbox {
    queue: Mutex<Queue>,
    ready: std::sync::Condvar,
}

#[derive(Default)]
struct Queue {
    frames: std::collections::VecDeque<Frame>,
    /// Input bytes in `frames`.
    bytes: usize,
    /// A write was short: call `writable` once input has gone out.
    full: bool,
    /// Closing, or the connection broke: take nothing more and stop after what is queued.
    closed: bool,
    /// The thread wrote its last frame.
    ended: bool,
}

impl Outbox {
    fn start(mut stream: UnixStream, writable: impl Fn() + Send + 'static) -> io::Result<Arc<Self>> {
        let outbox = Arc::new(Self {
            queue: Mutex::default(),
            ready: std::sync::Condvar::new(),
        });
        let this = outbox.clone();
        std::thread::Builder::new()
            .name("cozzle-pty-input".into())
            .spawn(move || {
                while let Some(frame) = this.next() {
                    let sent = write_frame(&mut stream, &frame).is_ok();
                    let mut queue = lock(&this.queue);
                    if let Frame::Data(bytes) = &frame {
                        queue.bytes -= bytes.len();
                    }
                    if !sent {
                        queue.closed = true;
                        queue.frames.clear();
                        queue.bytes = 0;
                    }
                    let wake = std::mem::take(&mut queue.full);
                    drop(queue);
                    if wake {
                        writable();
                    }
                }
                let _ = stream.shutdown(std::net::Shutdown::Both);
                lock(&this.queue).ended = true;
                this.ready.notify_all();
            })?;
        Ok(outbox)
    }

    /// The next frame to write, waiting for one; `None` once closed and empty.
    fn next(&self) -> Option<Frame> {
        let mut queue = lock(&self.queue);
        loop {
            if let Some(frame) = queue.frames.pop_front() {
                return Some(frame);
            }
            if queue.closed {
                return None;
            }
            queue = self
                .ready
                .wait(queue)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    /// Queues as much input as fits and returns how much that was.
    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        let mut queue = lock(&self.queue);
        if queue.closed {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        let taken = bytes.len().min(INPUT_QUEUE_BYTES - queue.bytes);
        if taken < bytes.len() {
            queue.full = true;
        }
        if taken > 0 {
            queue.bytes += taken;
            queue.frames.push_back(Frame::Data(bytes[..taken].to_vec()));
            self.ready.notify_one();
        }
        Ok(taken)
    }

    /// Queues a control message. They are small, so they are never refused while open.
    fn send(&self, frame: Frame) -> io::Result<()> {
        let mut queue = lock(&self.queue);
        if queue.closed {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        queue.frames.push_back(frame);
        self.ready.notify_one();
        Ok(())
    }

    /// Writes what is queued, then closes the connection.
    fn close(&self) {
        lock(&self.queue).closed = true;
        self.ready.notify_one();
    }

    fn wait_until_ended(&self) {
        let queue = lock(&self.queue);
        let _ended = self
            .ready
            .wait_while(queue, |queue| !queue.ended)
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
}

impl ByteHandle for Handle {
    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        self.input.write(bytes)
    }

    fn resize(&self, viewport: Viewport) -> io::Result<()> {
        self.input.send(Frame::Json(
            json!({"t": "resize", "rows": viewport.rows(), "cols": viewport.columns()}),
        ))
    }

    fn try_wait(&self) -> io::Result<Option<ExitStatus>> {
        Ok(lock(&self.exit).clone())
    }

    /// Closing the tab ends the shell. While restarting for an update it only disconnects, and the
    /// shell stays in the host. A shell that already ended gets no `kill`: its pid may be reused.
    fn close(&self) {
        if !DETACH.load(Ordering::Relaxed) {
            if lock(&self.exit).is_none() {
                let _ = self.input.send(Frame::Json(json!({"t": "kill"})));
            }
            set_session(self.tab, None);
        }
        self.input.close();
    }

    fn foreground(&self) -> Option<ForegroundProcess> {
        lock(&self.foreground).clone()
    }
}

/// The shells and paths below are Unix ones.
#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// What the host says at each connection replaces what it said before.
    #[test]
    fn the_host_tells_whether_it_may_use_other_apps() {
        use Accessibility::{No, Unknown, Yes};
        for (said, has) in [(json!({"accessibility": true}), Yes), (json!({"accessibility": false}), No), (json!({}), Unknown), (json!({"accessibility": true}), Yes)] {
            welcomed(&said);
            assert_eq!(*lock(&ACCESSIBILITY), has, "{said}");
        }
    }

    #[test]
    fn builds_the_same_environment_as_a_local_terminal() {
        let options = LocalTerminalOptions::default()
            .with_program("/bin/zsh", ["-f"])
            .with_cwd(WorkingDirectory::Path("/".into()))
            .with_env("COZZLE_TAB", "7")
            .with_input(" clear\n");
        let base = [
            ("HOME".to_owned(), "/Users/a".to_owned()),
            ("ZDOTDIR".to_owned(), "/Users/a/.zsh".to_owned()),
            ("VTE_VERSION".to_owned(), "x".to_owned()),
            ("HTTPS_PROXY".to_owned(), "http://proxy:3128".to_owned()),
            ("no_proxy".to_owned(), ".corp".to_owned()),
            ("NODE_EXTRA_CA_CERTS".to_owned(), "/etc/corp-ca.pem".to_owned()),
        ];
        let s = build(&options, base, Path::new("/res"), Path::new("/ti"));
        let env: HashMap<_, _> = s.env.iter().cloned().collect();
        assert_eq!(s.program, Path::new("/bin/zsh"));
        assert_eq!(s.argv, ["/bin/zsh", "-f"]);
        assert_eq!(s.cwd.as_deref(), Some(Path::new("/")));
        assert_eq!(s.input, " clear\n");
        assert_eq!(env["TERM"], "xterm-ghostty");
        assert_eq!(env["ZDOTDIR"], "/res/shell-integration/zsh");
        assert_eq!(env["GHOSTTY_ZSH_ZDOTDIR"], "/Users/a/.zsh");
        assert_eq!(env["COZZLE_TAB"], "7");
        assert!(!env.contains_key("VTE_VERSION"));
        // Company proxy and root certificate variables reach the shell unchanged.
        assert_eq!(env["HTTPS_PROXY"], "http://proxy:3128");
        assert_eq!(env["no_proxy"], ".corp");
        assert_eq!(env["NODE_EXTRA_CA_CERTS"], "/etc/corp-ca.pem");
        // 셸을 정하지 않으면 로그인 셸로 띄운다.
        let login = build(
            &LocalTerminalOptions::default(),
            [],
            Path::new("/r"),
            Path::new("/t"),
        );
        assert!(login.env.iter().any(|(k, _)| k == "SHELL"));
    }

    #[test]
    fn picks_shell_integration_by_program_name() {
        for (path, want) in [
            ("/bin/bash", ShellIntegration::Bash),
            ("/bin/zsh", ShellIntegration::Zsh),
            ("/opt/homebrew/bin/fish", ShellIntegration::Fish),
            ("/usr/bin/elvish", ShellIntegration::Elvish),
            ("/usr/local/bin/nu", ShellIntegration::Nushell),
            ("/bin/sh", ShellIntegration::None),
            ("/usr/bin/zsh5", ShellIntegration::None),
        ] {
            assert_eq!(detect(Path::new(path)), want, "{path}");
        }
    }

    fn env_of(s: &Spawn) -> HashMap<String, String> {
        s.env.iter().cloned().collect()
    }

    #[test]
    fn bash_gets_posix_mode_and_its_own_history_file() {
        let options = LocalTerminalOptions::default()
            .with_program("/bin/bash", ["-i"])
            .with_login(false);
        let base = [
            ("HOME".to_owned(), "/Users/a".to_owned()),
            ("ENV".to_owned(), "/Users/a/.env.sh".to_owned()),
        ];
        let s = build(&options, base, Path::new("/res"), Path::new("/ti"));
        let env = env_of(&s);
        assert_eq!(s.argv, ["/bin/bash", "--posix", "-i"]);
        assert_eq!(env["ENV"], "/res/shell-integration/bash/ghostty.bash");
        assert_eq!(env["GHOSTTY_BASH_ENV"], "/Users/a/.env.sh");
        assert_eq!(env["GHOSTTY_BASH_INJECT"], "1");
        assert_eq!(env["HISTFILE"], "/Users/a/.bash_history");
        assert_eq!(env["GHOSTTY_BASH_UNEXPORT_HISTFILE"], "1");
        assert_eq!(env["GHOSTTY_SHELL_FEATURES"], "cursor,sudo,title");
        // An explicit program keeps the user's SHELL.
        assert!(!env.contains_key("SHELL"));
        // A history file the user set is kept.
        let base = [
            ("HOME".to_owned(), "/Users/a".to_owned()),
            ("HISTFILE".to_owned(), "/tmp/h".to_owned()),
        ];
        let options = options.with_login(true).with_env("TERM", "xterm-256color");
        let env = env_of(&build(&options, base, Path::new("/r"), Path::new("/t")));
        assert_eq!(env["HISTFILE"], "/tmp/h");
        assert_eq!(env["TERM"], "xterm-256color", "a tab's own variables win");
        assert_eq!(env["GHOSTTY_BASH_INJECT"], "1 --login");
        assert!(!env.contains_key("GHOSTTY_BASH_UNEXPORT_HISTFILE"));
    }

    #[test]
    fn fish_and_nushell_find_integration_through_xdg_data_dirs() {
        let fish = build(
            &LocalTerminalOptions::default().with_program("/usr/bin/fish", Vec::<String>::new()),
            [("XDG_DATA_DIRS".to_owned(), "/data".to_owned())],
            Path::new("/res"),
            Path::new("/ti"),
        );
        let env = env_of(&fish);
        assert_eq!(env["XDG_DATA_DIRS"], "/res/shell-integration:/data");
        assert_eq!(env["GHOSTTY_SHELL_INTEGRATION_XDG_DIR"], "/res/shell-integration");
        assert_eq!(fish.argv, ["/usr/bin/fish"]);
        let nu = build(
            &LocalTerminalOptions::default().with_program("/usr/bin/nu", Vec::<String>::new()),
            [],
            Path::new("/res"),
            Path::new("/ti"),
        );
        // An empty or unset list falls back to the standard one.
        assert_eq!(
            env_of(&nu)["XDG_DATA_DIRS"],
            "/res/shell-integration:/usr/local/share:/usr/share"
        );
        assert_eq!(nu.argv, ["/usr/bin/nu", "--execute", "use ghostty *"]);
    }

    #[test]
    fn no_integration_means_no_injected_variables() {
        let s = build(
            &LocalTerminalOptions::default()
                .with_program("/bin/zsh", Vec::<String>::new())
                .with_shell_integration(ShellIntegration::None)
                .without_env("SECRET_TO_DROP")
                .with_cwd(WorkingDirectory::Home),
            [
                ("HOME".to_owned(), "/Users/a".to_owned()),
                ("ZDOTDIR".to_owned(), "/z".to_owned()),
                ("SECRET_TO_DROP".to_owned(), "x".to_owned()),
                ("LANG".to_owned(), String::new()),
            ],
            Path::new("/res"),
            Path::new("/ti"),
        );
        let env = env_of(&s);
        assert_eq!(env["ZDOTDIR"], "/z");
        assert!(!env.contains_key("GHOSTTY_SHELL_FEATURES"));
        assert!(!env.contains_key("SECRET_TO_DROP"));
        // An empty LANG gets a UTF-8 default so the shell does not fall back to ASCII.
        assert_eq!(env["LANG"], "en_US.UTF-8");
        assert_eq!(env["TERMINFO"], "/ti");
        assert_eq!(s.cwd.as_deref(), Some(Path::new("/Users/a")));
    }

    #[test]
    fn missing_folder_starts_at_home_then_root() {
        let options = |cwd| {
            LocalTerminalOptions::default()
                .with_program("/bin/sh", Vec::<String>::new())
                .with_cwd(cwd)
        };
        let gone = WorkingDirectory::Path("/nonexistent/cozzle-test".into());
        let home = [("HOME".to_owned(), "/Users/a".to_owned())];
        let s = build(&options(gone.clone()), home, Path::new("/r"), Path::new("/t"));
        assert_eq!(s.cwd.as_deref(), Some(Path::new("/Users/a")));
        let s = build(&options(gone), [], Path::new("/r"), Path::new("/t"));
        assert_eq!(s.cwd.as_deref(), Some(Path::new("/")));
        let s = build(&options(WorkingDirectory::Inherit), [], Path::new("/r"), Path::new("/t"));
        assert_eq!(s.cwd, None);
    }

    #[test]
    fn program_status_is_kept_until_cleared() {
        let tab = 88_001;
        set_status(tab, Some(&json!({"state": "busy", "kind": "tool"})));
        assert_eq!(program_status(tab), Some(("busy".into(), Some("tool".into()))));
        assert_eq!(program_tasks(tab), None, "an older host sends no list");
        set_status(tab, Some(&json!({"state": "working", "tasks": []})));
        assert_eq!(program_tasks(tab), Some(Vec::new()), "all of it has ended");
        set_status(tab, Some(&json!({"state": "working", "tasks": [{"id": "b1", "title": "TG9uZyB3YWl0", "since": 5}, {"id": "b2"}]})));
        let listed: Vec<_> = program_tasks(tab).unwrap().into_iter().map(|t| (t.id, t.title, t.since)).collect();
        assert_eq!(listed, [("b1".to_owned(), "Long wait".to_owned(), 5)]);
        set_status(tab, Some(&json!({"state": "idle"})));
        assert_eq!(program_tasks(tab), None);
        assert_eq!(program_status(tab), Some(("idle".into(), None)));
        set_status(tab, Some(&json!({"state": "clear"})));
        assert_eq!(program_status(tab), None);
        set_status(tab, Some(&json!({"state": "busy"})));
        // A message without a state, or the terminal ending, clears it too.
        set_status(tab, Some(&json!({})));
        assert_eq!(program_status(tab), None);
        set_status(tab, Some(&json!({"state": "busy"})));
        set_status(tab, None);
        assert_eq!(program_status(tab), None);
    }

    #[test]
    fn reads_exit_and_foreground_messages() {
        let exit = exit_of(&json!({"t": "exit", "code": 2}));
        assert_eq!(exit, ExitStatus::new(Some(2), None::<String>));
        let killed = exit_of(&json!({"t": "exit", "signal": "SIGKILL"}));
        assert_eq!(killed, ExitStatus::new(None, Some("SIGKILL".to_owned())));
        let fg = foreground(
            &json!({"pid": 7, "name": "vim", "argv": ["vim", 3, "a.rs"], "cwd": "/w"}),
            "zsh",
        )
        .unwrap();
        assert_eq!(fg, ForegroundProcess::new(7, "vim").with_shell(false).with_argv(vec!["vim".to_owned(), "a.rs".to_owned()]).with_cwd("/w"));
        // Malformed messages from an old or broken host are ignored.
        for bad in [
            json!({"pid": -1, "name": "vim", "argv": []}),
            json!({"pid": 7, "argv": []}),
            json!({"pid": 7, "name": "vim"}),
        ] {
            assert!(foreground(&bad, "zsh").is_none(), "{bad}");
        }
    }

    /// A Claude Code session froze for good when input (a long paste) met a burst of output: the
    /// engine's write waited on the host, so nothing read the output the program was blocked on.
    #[test]
    fn input_never_waits_on_a_host_that_is_not_reading() {
        let (app, mut host) = UnixStream::pair().unwrap();
        let woken = Arc::new(AtomicBool::new(false));
        let woke = woken.clone();
        let input = Outbox::start(app, move || woke.store(true, Ordering::SeqCst)).unwrap();
        let handle = Handle {
            input,
            exit: Arc::default(),
            foreground: Arc::default(),
            tab: 0,
        };
        const CHUNK: usize = 64 * 1024;
        const CHUNKS: usize = 64;
        let (done, finished) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // Far more than the socket buffers hold, while the host reads nothing.
            let chunk = vec![b'x'; CHUNK];
            let taken: usize = (0..CHUNKS).map(|_| handle.write(&chunk).unwrap()).sum();
            let _ = done.send((taken, handle));
        });
        let (taken, _handle) = finished
            .recv_timeout(Duration::from_secs(5))
            .expect("a write waited on the host");
        assert!(0 < taken && taken < CHUNK * CHUNKS);
        // Once the host reads again, the engine hears it can write the rest.
        let mut read = 0;
        while read < taken {
            match read_frame(&mut host).unwrap() {
                Some(Frame::Data(bytes)) => read += bytes.len(),
                other => panic!("unexpected frame {other:?}"),
            }
        }
        let deadline = Instant::now() + Duration::from_secs(5);
        while !woken.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(woken.load(Ordering::SeqCst));
    }

    #[test]
    fn a_quit_ends_its_terminals_over_their_own_connections() {
        let (apps, hosts): (Vec<_>, Vec<_>) = (0..2).map(|_| UnixStream::pair().unwrap()).unzip();
        let open: Vec<_> = apps.into_iter().map(|app| Outbox::start(app, || {}).unwrap()).collect();
        open[0].write(b"last words").unwrap();
        end_over(&open);
        // All of it is on its way once this returns, so the app may end.
        for (mut host, input) in hosts.into_iter().zip([Some(b"last words".to_vec()), None]) {
            if let Some(input) = input {
                assert_eq!(read_frame(&mut host).unwrap(), Some(Frame::Data(input)));
            }
            assert_eq!(read_frame(&mut host).unwrap(), Some(Frame::Json(json!({"t": "kill"}))));
            assert_eq!(read_frame(&mut host).unwrap(), None);
        }
    }

    #[test]
    fn a_quit_never_ends_the_terminals_of_another_app() {
        assert_eq!(quit_ends(false, false), Ends::All);
        assert_eq!(quit_ends(false, true), Ends::All);
        assert_eq!(quit_ends(true, true), Ends::Own);
        assert_eq!(quit_ends(true, false), Ends::Nothing);
    }

    #[test]
    fn a_host_that_does_not_answer_holds_the_quit_only_for_the_limit() {
        let (mut app, host) = UnixStream::pair().unwrap();
        let (release, held) = std::sync::mpsc::channel::<()>();
        let silent = std::thread::spawn(move || {
            let _ = held.recv_timeout(Duration::from_secs(10));
            drop(host);
        });
        let started = Instant::now();
        within(Duration::from_millis(100), move || {
            let _ = read_frame(&mut app);
        });
        assert!(started.elapsed() < Duration::from_secs(5));
        let _ = release.send(());
        silent.join().unwrap();
    }

    #[test]
    fn only_the_replay_of_an_older_host_loses_its_queries() {
        let asks = b"hi\x1b[c".to_vec();
        let mut replay = replay_frames(&json!({"t": "attached"}));
        assert_eq!(shown(&mut replay, asks.clone()), b"hi");
        assert_eq!(shown(&mut replay, asks.clone()), asks, "live output is answered");
        // Two frames of pictures come before the output.
        let mut replay = replay_frames(&json!({"t": "attached", "pictures": 2}));
        for _ in 0..3 {
            assert_eq!(shown(&mut replay, asks.clone()), b"hi");
        }
        assert_eq!(shown(&mut replay, asks.clone()), asks);
    }

    #[test]
    fn a_terminal_that_another_app_took_says_so() {
        let notice = crate::i18n::tr("app.terminal.taken");
        let shell = screen_after(&format!("$ echo one\r\none\r\n$ {}", taken_notice()));
        assert!(shell.starts_with("one\n$\n") && shell.trim_end().ends_with(notice), "{shell}");
        let vim = screen_after(&format!("\x1b[?1049h\x1b[5;5Hfull screen{}", taken_notice()));
        assert_eq!(vim.trim(), notice);
    }

    fn screen_after(output: &str) -> String {
        use gpui_cn::terminal::{FixtureSource, FrameSink, FrameSource as _, StartOptions};
        let frames = FrameSink::new().0;
        let source = Box::new(FixtureSource::new(output));
        let handle = source.start(frames.clone(), StartOptions::default()).expect("the fixture starts");
        handle.request_frame();
        frames.take().expect("a frame").frame.text()
    }

    /// What the app's terminal engine writes back when it reads `output`.
    fn answers_to(output: &[u8]) -> Vec<u8> {
        use gpui_cn::terminal::{Engine, FrameSink, FrameSource as _, StartOptions};
        use std::sync::mpsc::{Sender, channel};
        struct Shell(Sender<Vec<u8>>, Sender<ByteSink>);
        struct Answers(Mutex<Sender<Vec<u8>>>);
        impl ByteSource for Shell {
            fn start(self: Box<Self>, sink: ByteSink, _: Viewport) -> io::Result<Box<dyn ByteHandle>> {
                let _ = self.1.send(sink);
                Ok(Box::new(Answers(Mutex::new(self.0))))
            }
        }
        impl ByteHandle for Answers {
            fn write(&self, bytes: &[u8]) -> io::Result<usize> {
                let _ = self.0.lock().unwrap().send(bytes.to_vec());
                Ok(bytes.len())
            }
            fn resize(&self, _: Viewport) -> io::Result<()> {
                Ok(())
            }
            fn try_wait(&self) -> io::Result<Option<ExitStatus>> {
                Ok(None)
            }
            fn close(&self) {}
        }
        // Answered after everything before it.
        const LAST: &[u8] = b"\x1b[5n";
        const LAST_ANSWER: &[u8] = b"\x1b[0n";
        let (tx, written) = channel();
        let (started, sinks) = channel();
        let engine = Box::new(Engine::new(Shell(tx, started), Default::default()));
        let _handle = engine.start(FrameSink::new().0, StartOptions::default()).expect("the engine starts");
        let sink = sinks.recv_timeout(Duration::from_secs(10)).expect("a sink");
        assert!(sink.write(output) && sink.write(LAST));
        let mut answers = Vec::new();
        while !answers.ends_with(LAST_ANSWER) {
            answers.extend(written.recv_timeout(Duration::from_secs(10)).expect("the engine answers"));
        }
        answers.truncate(answers.len() - LAST_ANSWER.len());
        answers
    }

    /// The engine itself decides what counts as a query. Each is sent raw first, so a sequence that this engine
    /// stopped answering does not stay here as a test of nothing.
    #[test]
    fn the_engine_answers_nothing_in_a_replay() {
        for query in [
            "\x1b[c", "\x1b[0c", "\x1b[>c", "\x1b[=c", "\x1bZ", "\x1b[5n", "\x1b[6n", "\x1b[?6n", "\x1b[?u", "\x1b[>q",
            "\x1b[>0q", "\x1b[?2026$p", "\x1b[4$p", "\x1b[14t", "\x1b[16t", "\x1b[18t", "\x1b[19t", "\x1b]11;?\x07",
            "\x1b]10;?;?\x1b\\", "\x1b]4;1;?\x07", "\x1b]21;foreground=?\x1b\\", "\x1bP$qm\x1b\\", "\x1bP$q q\x1b\\",
            "\x1bP+q544e\x1b\\",
            // Cut short, they are answered too.
            "\x1b]11;?\x1b[m", "\x1bP$qm\x1b[m", "\x1bP$qm\x18",
            // The clipboard and drag and drop of kitty
            "\x1b]5522;type=read;Lg==\x1b\\", "\x1b]5522;type=write\x07\x1b]5522;type=wdata\x07", "\x1b]72;t=q\x1b\\",
            "\x1b]72;t=q:i=1\x07", "\x1b]72;t=o\x1b\\", "\x1b]72;t=r:x=1\x1b\\",
            // Reports that were turned off again
            "\x1b[?2048h\x1b[?2048l", "\x1b[?2033h\x1b[?2033l", "\x1b[?1004;2033h\x1b[?2033;1004l", "\x1b[?2033;2048h\x1bc",
            "\x1b_Gi=31,a=q,s=1,v=1,t=d,f=24;AAAA\x1b\\",
        ] {
            let query = query.as_bytes();
            let shown = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
            assert!(!answers_to(query).is_empty(), "{:?} is no query", shown(query));
            let answers = answers_to(&pty_proto::replayable(query, false));
            assert!(answers.is_empty(), "{:?} is answered with {:?}", shown(query), shown(&answers));
        }
    }

    #[test]
    fn finds_the_tab_of_a_host_terminal() {
        // 다시 켠 앱이 지난번 터미널 번호 900_001에 다시 붙은 탭이 77_001이다.
        set_session(77_001, Some(900_001));
        set_session(77_002, Some(900_002));
        assert_eq!(tab_of(900_001), Some(77_001));
        assert_eq!(tab_of(900_002), Some(77_002));
        assert_eq!(tab_of(900_404), None);
        set_session(77_001, None);
        assert_eq!(tab_of(900_001), None);
        set_session(77_002, None);
    }

    #[test]
    fn remembers_the_shell_behind_the_login_wrapper() {
        let explicit = build(
            &LocalTerminalOptions::default().with_program("/bin/zsh", ["-f"]),
            [],
            Path::new("/r"),
            Path::new("/t"),
        );
        assert_eq!(explicit.shell, "zsh");
        // macOS 로그인 셸은 `/usr/bin/login`이 띄워도 셸 이름은 셸 그대로다.
        let login = build(
            &LocalTerminalOptions::default(),
            [],
            Path::new("/r"),
            Path::new("/t"),
        );
        assert_eq!(
            login.shell,
            gpui_cn::shell::default_shell()
                .file_name()
                .unwrap()
                .to_string_lossy()
        );
    }

    #[test]
    fn asks_before_closing_only_when_a_program_runs() {
        let fg = |name: &str, argv: &[&str]| {
            foreground(
                &json!({"t": "fg", "pid": 42, "name": name, "argv": argv}),
                "zsh",
            )
            .unwrap()
        };
        // 프롬프트에 선 셸: login이 띄운 `-/bin/zsh`, `-zsh`, 그냥 `zsh`.
        assert!(fg("zsh", &["-/bin/zsh"]).is_shell());
        assert!(fg("zsh", &["-zsh"]).is_shell());
        assert!(fg("zsh", &[]).is_shell());
        // 옛 호스트가 login 기준으로 `"shell": false`를 보내도 셸로 본다.
        let old = json!({"t": "fg", "pid": 42, "name": "zsh", "argv": ["-zsh"], "shell": false});
        assert!(foreground(&old, "zsh").unwrap().is_shell());
        // 셸이 띄운 프로그램은 묻는다.
        assert!(!fg("sleep", &["sleep", "100"]).is_shell());
        assert!(!fg("node", &["node", "/opt/homebrew/bin/npm", "run", "dev"]).is_shell());
        assert!(!fg("2.1.3", &["claude"]).is_shell());
        assert!(!fg("login", &["/usr/bin/login", "-flp", "a", "/bin/bash"]).is_shell());
        // 셸 안의 다른 셸(`bash`)은 사용자가 띄운 프로그램이다.
        assert!(!fg("bash", &["bash"]).is_shell());
        // 셸 이름을 모르면 아무것도 셸로 보지 않는다.
        assert!(!is_shell("", "zsh", &["zsh".into()]));
        // 리눅스는 실행 파일 이름을 15바이트까지만 남긴다.
        assert!(is_shell("a-very-long-shell-name", "a-very-long-she", &[]));
        // A cut inside a multibyte character must not panic.
        assert!(!is_shell("a셸셸셸셸셸", "zsh", &[]));
    }
}

#[cfg(all(test, windows))]
mod windows_tests {
    use super::*;

    /// The system's `Path` and the app's `PATH` (with the cozzle folder first) are one variable.
    #[test]
    fn variables_differing_in_case_are_one() {
        let options = LocalTerminalOptions::default()
            .with_program(r"C:\Windows\System32\cmd.exe", Vec::<String>::new())
            .with_env("PATH", r"C:\cozzle-bin;C:\Windows")
            .with_cwd(WorkingDirectory::Home);
        let base = [
            ("Path".to_owned(), r"C:\Windows".to_owned()),
            ("UserProfile".to_owned(), r"C:\Users\a".to_owned()),
        ];
        let s = build(&options, base, Path::new(r"C:\res"), Path::new(r"C:\ti"));
        let paths: Vec<_> = s.env.iter().filter(|(k, _)| k.eq_ignore_ascii_case("path")).collect();
        assert_eq!(paths, [&("PATH".to_owned(), r"C:\cozzle-bin;C:\Windows".to_owned())]);
        assert_eq!(s.cwd.as_deref(), Some(Path::new(r"C:\Users\a")));
    }
}
