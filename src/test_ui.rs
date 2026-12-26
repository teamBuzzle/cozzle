//! Shared setup for headless UI tests: a gpui test window (no display server, nothing drawn on
//! screen), the whole app window without its environment (`open_app`), and throwaway git
//! repositories with a local bare remote. Nothing here reads or writes the user's settings, and no
//! test reaches the network.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::CozzleApp;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, Render, Size, TestAppContext,
    Window, WindowBounds, WindowOptions, point, px,
};

thread_local! {
    /// Where elements marked with `menu::DrawnAs` were last drawn. Gpui tests draw on their own thread.
    pub(crate) static DRAWN: std::cell::RefCell<std::collections::HashMap<String, Bounds<gpui_kit::Pixels>>> =
        std::cell::RefCell::default();
}

/// Components (inputs, menus) need the kit's globals, as in `main`.
pub(crate) fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gpui_cn::init(cx);
        gpui_kit::component::Theme::change(gpui_kit::component::ThemeMode::Dark, None, cx);
    });
}

/// Opens a window of a fixed size around the view `build` makes, like the app's own window.
pub(crate) fn open<V: Render>(
    cx: &mut TestAppContext,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
) -> (AnyWindowHandle, Entity<V>) {
    init(cx);
    cx.update(|cx| {
        let bounds = Bounds {
            origin: point(px(0.), px(0.)),
            size: Size {
                width: px(1200.),
                height: px(800.),
            },
        };
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            cx,
            |window, cx: &mut App| cx.new(|cx| build(window, cx)),
        )
        .expect("the test platform always opens windows")
    })
}

/// Runs `f` on the view inside its window, then lets background work finish and draws a frame.
pub(crate) fn act<V: 'static, R>(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    view: &Entity<V>,
    f: impl FnOnce(&mut V, &mut Window, &mut Context<V>) -> R,
) -> R {
    let out = cx
        .update_window(window, |_, window, cx| {
            view.update(cx, |v, cx| f(v, window, cx))
        })
        .expect("window is open");
    settle(cx, window);
    out
}

/// Finishes queued work (git runs on the test executor) and draws the window again.
pub(crate) fn settle(cx: &mut TestAppContext, window: AnyWindowHandle) {
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.refresh();
        window.draw(cx).clear(cx);
    })
    .expect("window is open");
    cx.run_until_parked();
}

/// A temporary work repository with a local bare `origin`, removed on drop. Identity and signing
/// are set in the repository so the user's git config does not change the result.
pub(crate) struct Repo {
    base: PathBuf,
    pub work: PathBuf,
}

impl Repo {
    pub fn new(name: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!(
            "cozzle-ui-{name}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).expect("temp dir is writable");
        // Like the app's own roots (`main::workspace_roots`): the temp folder may sit behind a symlink.
        let base = dunce::canonicalize(&base).expect("temp dir exists");
        let (remote, work) = (base.join("remote.git"), base.join("work"));
        for d in [&remote, &work] {
            std::fs::create_dir_all(d).expect("temp dir is writable");
        }
        git(&remote, &["init", "-q", "--bare", "-b", "main"]);
        git(&work, &["init", "-q", "-b", "main"]);
        for (k, v) in [
            ("user.name", "Test Author"),
            ("user.email", "author@example.invalid"),
            ("commit.gpgsign", "false"),
            ("tag.gpgsign", "false"),
        ] {
            git(&work, &["config", k, v]);
        }
        git(
            &work,
            &[
                "remote",
                "add",
                "origin",
                remote.to_str().expect("utf-8 temp path"),
            ],
        );
        Self { base, work }
    }

    /// Writes `text` to `file` and commits it.
    pub fn commit(&self, file: &str, text: &str, message: &str) {
        std::fs::write(self.work.join(file), text).expect("temp dir is writable");
        self.git(&["add", file]);
        self.git(&["commit", "-q", "-m", message]);
    }

    /// Runs git in the work tree and returns its trimmed output; panics when git fails.
    pub fn git(&self, args: &[&str]) -> String {
        git(&self.work, args)
    }

    /// Like `git` but tolerates failure (a merge that stops on a conflict).
    pub fn git_may_fail(&self, args: &[&str]) {
        let _ = Command::new("git")
            .arg("-C")
            .arg(&self.work)
            .args(args)
            .output();
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .expect("git is installed");
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_owned()
}

/// The test thread's stand-in for `~/.config/cozzle` (see `settings::test_dir`).
pub(crate) fn config_dir() -> PathBuf {
    crate::settings::test_dir()
}

/// Settings every app test starts from: no system notifications and no sleep blocker, so a test
/// never reaches the desktop.
pub(crate) const QUIET_SETTINGS: &str = r#"{ "systemNotifications": false, "keepAwake": false, "editorFormatOnSave": false }"#;

/// The whole cozzle window, built with `CozzleApp::build` (no `start`: no IPC server, watchers,
/// session file, crash reports or terminal host).
pub(crate) struct AppWindow {
    pub window: AnyWindowHandle,
    pub app: Entity<CozzleApp>,
}

/// Opens the app on `roots` with `QUIET_SETTINGS` as the user file.
pub(crate) fn open_app(cx: &mut TestAppContext, roots: &[&Path]) -> AppWindow {
    open_app_with(cx, roots, QUIET_SETTINGS)
}

/// Opens the app with `settings` as the user file's text.
pub(crate) fn open_app_with(cx: &mut TestAppContext, roots: &[&Path], settings: &str) -> AppWindow {
    let dir = config_dir();
    std::fs::create_dir_all(&dir).expect("temp dir is writable");
    std::fs::write(dir.join("settings.json"), settings).expect("temp dir is writable");
    // As `main::workspace_roots` gives them.
    let roots: Vec<PathBuf> = roots
        .iter()
        .map(|p| dunce::canonicalize(p).expect("test roots exist"))
        .collect();
    // Terminal engines publish frames from their own thread, which wakes the window's tasks.
    cx.executor().allow_parking();
    let (window, app) = open(cx, move |window, cx| CozzleApp::build(roots, window, cx));
    // The keymap `main` binds, in its order.
    cx.update(|cx| {
        let terminal_keys = gpui_cn::terminal::default_key_bindings()
            .into_iter()
            .filter(|binding| !binding.action().name().contains("ResetFontSize"));
        cx.bind_keys(terminal_keys);
        cx.bind_keys(crate::shortcuts::terminal_key_bindings());
        cx.bind_keys(crate::shortcuts::find_key_bindings());
        let keys = crate::shortcuts::bindings(cx);
        cx.bind_keys(keys);
    });
    // The user is looking at the window.
    cx.update_window(window, |_, window, _| window.activate_window())
        .expect("window is open");
    settle(cx, window);
    AppWindow { window, app }
}

impl AppWindow {
    pub fn read<R>(&self, cx: &mut TestAppContext, f: impl FnOnce(&CozzleApp, &App) -> R) -> R {
        cx.read(|cx| f(self.app.read(cx), cx))
    }

    pub fn act<R>(
        &self,
        cx: &mut TestAppContext,
        f: impl FnOnce(&mut CozzleApp, &mut Window, &mut Context<CozzleApp>) -> R,
    ) -> R {
        act(cx, self.window, &self.app, f)
    }

    /// Runs a shortcut's action as the keymap would, from wherever focus is.
    pub fn dispatch(&self, cx: &mut TestAppContext, action: impl gpui_kit::Action) {
        cx.update_window(self.window, |_, window, cx| window.dispatch_action(Box::new(action), cx))
            .expect("window is open");
        settle(cx, self.window);
    }

    /// Types keys (`"space"`, `"cmd-d"`) into the focused element.
    pub fn keys(&self, cx: &mut TestAppContext, keys: &str) {
        cx.simulate_keystrokes(self.window, keys);
        settle(cx, self.window);
    }

    /// Presses and releases `key` on the focused element; a keyboard click needs both.
    pub fn press(&self, cx: &mut TestAppContext, key: &str) {
        cx.simulate_keystrokes(self.window, key);
        let os = cx.read(|cx| cx.platform_info().os);
        let keystroke = gpui_kit::Keystroke::parse_with_os(key, os).expect("a key name");
        cx.update_window(self.window, |_, window, cx| {
            use gpui_kit::InputEvent as _;
            window.dispatch_event(gpui_kit::KeyUpEvent { keystroke }.to_platform_input(), cx);
        })
        .expect("window is open");
        settle(cx, self.window);
    }

    /// Waits until terminal tab `id` has started its fake shell (a tab starts one once it is shown).
    #[track_caller]
    pub fn started(&self, cx: &mut TestAppContext, id: usize) {
        wait_until(cx, self.window, |cx| {
            self.read(cx, move |a, _| {
                a.find_tab(id)
                    .is_some_and(|(w, t)| a.workspaces[w].tabs[t].terminal.is_some())
            })
        });
    }

    /// Puts program `name` in front of the fake shell of tab `id`.
    #[track_caller]
    pub fn front(&self, cx: &mut TestAppContext, id: usize, name: &str) {
        self.started(cx, id);
        shell_runs(id, Some((42, name)));
        wait_until(cx, self.window, |cx| {
            self.read(cx, |a, cx| {
                let (w, t) = a.find_tab(id).expect("tab exists");
                let terminal = a.workspaces[w].tabs[t].terminal.as_ref().expect("started");
                terminal.read(cx).foreground().is_some_and(|p| p.name() == name)
            })
        });
    }

    /// Puts a shell with process `pid` and `argv` in front of tab `id`, whose own shell is the test
    /// process.
    pub fn front_shell(&self, cx: &mut TestAppContext, id: usize, pid: u32, argv: &[&str]) {
        self.started(cx, id);
        crate::shell_front::set_root(id, Some(std::process::id()));
        let shell = gpui_cn::terminal::ForegroundProcess::new(pid, "zsh");
        let shell = shell.with_shell(true).with_argv(argv.iter().copied());
        fake(id, |io| io.foreground = Some(shell.clone()));
        shell_says(id, " ");
        wait_until(cx, self.window, |cx| {
            self.read(cx, |a, cx| {
                let (w, t) = a.find_tab(id).expect("tab exists");
                let terminal = a.workspaces[w].tabs[t].terminal.as_ref().expect("started");
                terminal.read(cx).foreground() == Some(&shell)
            })
        });
    }

    /// The shell of tab `id` waits at its prompt.
    pub fn at_prompt(&self, cx: &mut TestAppContext, id: usize) {
        self.front_shell(cx, id, std::process::id(), &["-zsh"]);
    }

    /// Sends a `cozzle` CLI request from tab `tab` (with its input key, as its shell would; None: the first
    /// terminal tab in view) and returns the answer. Panics when the request is left unanswered.
    pub fn command(
        &self,
        cx: &mut TestAppContext,
        tab: Option<usize>,
        args: &[&str],
    ) -> Result<serde_json::Value, String> {
        let rx = self.command_later(cx, tab, args);
        rx.try_recv().expect("the command answered")
    }

    /// Like `command`, but returns the reply channel for requests that answer later.
    pub fn command_later(
        &self,
        cx: &mut TestAppContext,
        tab: Option<usize>,
        args: &[&str],
    ) -> smol::channel::Receiver<Result<serde_json::Value, String>> {
        self.send(cx, tab, args).0
    }

    /// `send_with_key` with the key of the tab.
    fn send(
        &self,
        cx: &mut TestAppContext,
        tab: Option<usize>,
        args: &[&str],
    ) -> (smol::channel::Receiver<Result<serde_json::Value, String>>, bool) {
        let tab = tab.or_else(|| {
            self.read(cx, |a, _| {
                let tabs = &a.workspaces[a.active_workspace].tabs;
                let shell = tabs.iter().find(|t| t.kind == crate::workspace::TabKind::Shell).map(|t| t.id);
                Some(shell.expect("a terminal tab in view; `command_with_key` sends a call without one"))
            })
        });
        let tab_key = tab.and_then(|id| {
            self.read(cx, |a, _| {
                a.find_tab(id).map(|(w, t)| a.workspaces[w].tabs[t].input_key.clone())
            })
        });
        self.send_with_key(cx, tab, tab_key, args)
    }

    /// Like `command`, for one that needs git or another program. Fails when the window ran it, or had the answer
    /// as soon as it was done with the request.
    #[track_caller]
    pub fn command_in_background(
        &self,
        cx: &mut TestAppContext,
        tab: Option<usize>,
        args: &[&str],
    ) -> Result<serde_json::Value, String> {
        let (rx, has_waited) = self.send(cx, tab, args);
        assert!(!has_waited, "the window waited for {args:?}");
        rx.try_recv().expect("the command answered")
    }

    /// The request as it arrives: the tab it names, and the key it sends for it.
    pub fn command_with_key(
        &self,
        cx: &mut TestAppContext,
        tab: Option<usize>,
        tab_key: Option<String>,
        args: &[&str],
    ) -> smol::channel::Receiver<Result<serde_json::Value, String>> {
        self.send_with_key(cx, tab, tab_key, args).0
    }

    /// `command_with_key`, and whether the window ran a program or had the answer before background work began.
    fn send_with_key(
        &self,
        cx: &mut TestAppContext,
        tab: Option<usize>,
        tab_key: Option<String>,
        args: &[&str],
    ) -> (smol::channel::Receiver<Result<serde_json::Value, String>>, bool) {
        let (tx, rx) = smol::channel::unbounded();
        let request = crate::ipc::Request {
            args: args.iter().map(|s| (*s).to_owned()).collect(),
            tab,
            term: None,
            secret: None,
            scope: None,
            tab_key,
            sender: tab.and_then(sender),
        };
        let has_waited = self.act(cx, |a, window, cx| {
            let ((), programs) = crate::background::programs_of(|| a.handle_command(request, tx, window, cx));
            !programs.is_empty() || !rx.is_empty()
        });
        (rx, has_waited)
    }
}

/// The actor and tab of every audit record of `event` so far.
pub fn audited(event: &str) -> Vec<(serde_json::Value, serde_json::Value)> {
    crate::audit::RECORDS.with_borrow(|all| {
        all.iter().filter(|r| r["event"] == event).map(|r| (r["actor"].clone(), r["tab"].clone())).collect()
    })
}

/// What a fake shell of one terminal tab has: the engine's output side, what the app typed into it
/// and how it ended.
#[derive(Default)]
struct FakeIo {
    sink: Option<gpui_cn::terminal::ByteSink>,
    typed: Vec<u8>,
    /// (columns, rows) of every resize.
    sizes: Vec<(u16, u16)>,
    exit: Option<i32>,
    closed: bool,
    is_broken: bool,
    /// The program does not take its input now, and whether the engine waits for that.
    is_held: bool,
    is_waiting: bool,
    foreground: Option<gpui_cn::terminal::ForegroundProcess>,
}

/// Fake shells by tab id (ids are unique across the test binary, so parallel tests never share one).
static FAKES: std::sync::LazyLock<std::sync::Mutex<std::collections::HashMap<usize, FakeIo>>> =
    std::sync::LazyLock::new(Default::default);

fn fake<R>(tab: usize, f: impl FnOnce(&mut FakeIo) -> R) -> R {
    let mut fakes = FAKES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    f(fakes.entry(tab).or_default())
}

thread_local! {
    static FAILED_START: std::cell::Cell<std::time::Duration> = const { std::cell::Cell::new(std::time::Duration::ZERO) };
}

/// Fake shells started from now on count as failed when they end within `time`. Without this, none
/// does, however slow the machine is.
pub(crate) fn set_failed_start_time(time: std::time::Duration) {
    FAILED_START.set(time);
}

pub(crate) fn failed_start_time() -> std::time::Duration {
    FAILED_START.get()
}

/// The terminal of tab `tab` in tests: no program runs; a test writes its output with `shell_says`
/// and reads its input with `typed`.
pub(crate) struct FakePty(pub usize);

struct FakeHandle(usize);

impl gpui_cn::terminal::ByteSource for FakePty {
    fn start(
        self: Box<Self>,
        sink: gpui_cn::terminal::ByteSink,
        _: gpui_cn::terminal::frame::Viewport,
    ) -> std::io::Result<Box<dyn gpui_cn::terminal::ByteHandle>> {
        fake(self.0, |io| io.sink = Some(sink));
        Ok(Box::new(FakeHandle(self.0)))
    }
}

impl gpui_cn::terminal::ByteHandle for FakeHandle {
    fn write(&self, bytes: &[u8]) -> std::io::Result<usize> {
        let is_held = |io: &mut FakeIo| {
            io.is_waiting = io.is_held;
            io.is_held
        };
        while fake(self.0, is_held) {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        fake(self.0, |io| {
            if io.is_broken {
                return Err(std::io::ErrorKind::BrokenPipe.into());
            }
            io.typed.extend_from_slice(bytes);
            Ok(bytes.len())
        })
    }

    fn resize(&self, size: gpui_cn::terminal::frame::Viewport) -> std::io::Result<()> {
        fake(self.0, |io| io.sizes.push((size.columns(), size.rows())));
        Ok(())
    }

    fn try_wait(&self) -> std::io::Result<Option<gpui_cn::terminal::ExitStatus>> {
        let code = fake(self.0, |io| io.exit);
        Ok(code.map(|c| gpui_cn::terminal::ExitStatus::new(Some(c), None::<String>)))
    }

    fn close(&self) {
        fake(self.0, |io| io.closed = true);
    }

    fn foreground(&self) -> Option<gpui_cn::terminal::ForegroundProcess> {
        fake(self.0, |io| io.foreground.clone())
    }
}

/// How long to wait for another thread or process. Only a hang gets this far: a busy machine needs
/// many seconds for what usually takes milliseconds.
pub(crate) const LIMIT: std::time::Duration = std::time::Duration::from_secs(60);

/// The sink of tab `tab`'s fake terminal. The engine starts the source on its own thread, so the
/// sink can come a moment after the tab.
fn sink(tab: usize) -> gpui_cn::terminal::ByteSink {
    let start = std::time::Instant::now();
    loop {
        if let Some(sink) = fake(tab, |io| io.sink.clone()) {
            return sink;
        }
        assert!(start.elapsed() < LIMIT, "the tab's terminal started");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Output of the fake shell in tab `tab`, as a program would print it.
pub(crate) fn shell_says(tab: usize, text: &str) {
    sink(tab).write(text.as_bytes());
}

/// Puts `name` (`claude`, `vim`) in front of the fake shell of tab `tab` as process `pid`, as if
/// the user started it; None goes back to the shell. The engine reads it after the next output.
pub(crate) fn shell_runs(tab: usize, program: Option<(u32, &str)>) {
    let foreground = program.map(|(pid, name)| {
        gpui_cn::terminal::ForegroundProcess::new(pid, name).with_argv([name])
    });
    fake(tab, |io| io.foreground = foreground);
    shell_says(tab, " ");
}

/// The agent in front of the fake shell of tab `tab`, as the system names it for what comes from there on Windows.
pub(crate) fn sender(tab: usize) -> Option<crate::agent_sender::Sender> {
    let front = fake(tab, |io| io.foreground.clone()).filter(|_| cfg!(windows))?;
    let agent = crate::agent_cli::detect(front.name(), front.argv())?;
    Some(crate::agent_sender::Sender { tab, agent: (agent.id, front.pid()) })
}

/// Like `shell_runs`, for a program whose folder matters.
pub(crate) fn shell_runs_in(tab: usize, pid: u32, name: &str, cwd: &std::path::Path) {
    let program = gpui_cn::terminal::ForegroundProcess::new(pid, name).with_argv([name]).with_cwd(cwd);
    fake(tab, |io| io.foreground = Some(program));
    shell_says(tab, " ");
}

/// Everything the app typed into the fake shell of tab `tab`.
pub(crate) fn typed(tab: usize) -> String {
    fake(tab, |io| String::from_utf8_lossy(&io.typed).into_owned())
}

/// Whether the app ended the fake shell of tab `tab`.
pub(crate) fn shell_closed(tab: usize) -> bool {
    fake(tab, |io| io.closed)
}

/// The connection to the fake shell of tab `tab` breaks: its terminal fails at the next input.
pub(crate) fn shell_breaks(tab: usize) {
    fake(tab, |io| io.is_broken = true);
}

/// Runs `act` while the engine of tab `tab` is busy, so that it finds all that `act` asked of it at once. It waits
/// for the program to take the answer to a question about the terminal.
pub(crate) fn while_busy(tab: usize, act: impl FnOnce()) {
    let hold = |is_held: bool| {
        fake(tab, |io| io.is_held = is_held);
        if is_held {
            shell_says(tab, "\x1b[c");
        }
        let start = std::time::Instant::now();
        while fake(tab, |io| io.is_waiting) != is_held {
            assert!(start.elapsed() < LIMIT, "the engine answers and goes on");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    };
    hold(true);
    act();
    hold(false);
}

/// Every size the fake shell of tab `tab` was given, oldest first.
pub(crate) fn sizes(tab: usize) -> Vec<(u16, u16)> {
    fake(tab, |io| io.sizes.clone())
}

/// Ends the fake shell of tab `tab` with `code`.
pub(crate) fn shell_exits(tab: usize, code: i32) {
    let sink = sink(tab);
    fake(tab, |io| io.exit = Some(code));
    sink.finished();
}

/// Runs the window until `done` holds; terminal output arrives from the engine's own thread.
#[track_caller]
pub(crate) fn wait_until(
    cx: &mut TestAppContext,
    window: AnyWindowHandle,
    mut done: impl FnMut(&mut TestAppContext) -> bool,
) {
    let start = std::time::Instant::now();
    loop {
        settle(cx, window);
        if done(cx) {
            return;
        }
        assert!(start.elapsed() < LIMIT, "timed out waiting for the window");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// A program `cargo test` builds next to this test binary from `tests/<name>.rs`.
pub(crate) fn test_program(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("the test binary has a path");
    let deps = exe.parent().expect("test binaries live in a folder");
    let prefix = format!("{name}-");
    let is_it = |p: &Path| {
        let file = p.file_name().unwrap_or_default().to_string_lossy();
        let is_program = match std::env::consts::EXE_EXTENSION {
            "" => p.extension().is_none(),
            ext => p.extension().is_some_and(|e| e == ext),
        };
        file.starts_with(&prefix) && is_program
    };
    // Cargo's newer build-dir layout gives each test binary its own `build/<package>/<hash>/out`.
    let siblings = deps
        .parent()
        .and_then(Path::parent)
        .and_then(|package| std::fs::read_dir(package).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join("out"));
    std::iter::once(deps.to_path_buf())
        .chain(siblings)
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_it(p))
        .max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())
        .unwrap_or_else(|| panic!("run `cargo test` so it builds tests/{name}.rs ({})", deps.display()))
}

thread_local! {
    static FAKE_CLI: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// The fake standing in for `name` (`gh`, `glab`, `tea`, `ssh`) on this test thread, if one is set.
/// Background work of a gpui test runs on the test thread, so it sees the fake too.
pub(crate) fn fake_program(name: &str) -> Option<PathBuf> {
    FAKE_CLI.with(|dir| {
        let path = dir.borrow().as_ref()?.join(name).with_extension(std::env::consts::EXE_EXTENSION);
        path.is_file().then_some(path)
    })
}

/// `tests/fake_cli.rs` as `gh`, `glab`, `tea` and `ssh` for this test thread, scripted by `config`
/// (see that file). Removed on drop.
pub(crate) struct FakeCli {
    pub dir: PathBuf,
}

impl FakeCli {
    pub fn new(name: &str, config: serde_json::Value) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "cozzle-fake-cli-{name}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir is writable");
        let program = test_program("fake_cli");
        for cli in ["gh", "glab", "tea", "ssh"] {
            let copy = dir.join(cli).with_extension(std::env::consts::EXE_EXTENSION);
            std::fs::copy(&program, copy).expect("temp dir is writable");
        }
        let fake = Self { dir };
        fake.script(config);
        FAKE_CLI.with(|d| *d.borrow_mut() = Some(fake.dir.clone()));
        fake
    }

    /// An agent that counts as installed while this lives.
    pub fn agent(&self, name: &str) {
        let path = self.dir.join(name).with_extension(std::env::consts::EXE_EXTENSION);
        std::fs::write(path, "").expect("temp dir is writable");
    }

    /// Replaces the answers.
    pub fn script(&self, config: serde_json::Value) {
        std::fs::write(self.dir.join("fake-cli.json"), config.to_string()).expect("temp dir is writable");
    }

    /// Every call so far: `{"cli", "args", "stdin"}`.
    pub fn calls(&self) -> Vec<serde_json::Value> {
        std::fs::read_to_string(self.dir.join("calls.log"))
            .unwrap_or_default()
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect()
    }

    /// Calls to `cli` whose arguments include every word of `has`.
    pub fn calls_with(&self, cli: &str, has: &[&str]) -> Vec<Vec<String>> {
        self.calls()
            .into_iter()
            .filter(|c| c["cli"] == cli)
            .map(|c| {
                c["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|a| a.as_str().map(str::to_owned))
                    .collect::<Vec<_>>()
            })
            .filter(|args| has.iter().all(|h| args.iter().any(|a| a == h)))
            .collect()
    }
}

impl Drop for FakeCli {
    fn drop(&mut self) {
        FAKE_CLI.with(|d| *d.borrow_mut() = None);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Repo {
    /// Runs git in the work tree; the trimmed output when it succeeds, None when it fails.
    pub fn git_ok(&self, args: &[&str]) -> Option<String> {
        let o = Command::new("git").arg("-C").arg(&self.work).args(args).output().ok()?;
        o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_owned())
    }
}
