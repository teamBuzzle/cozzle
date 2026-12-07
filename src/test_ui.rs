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

/// Components (inputs, menus) need the kit's globals, as in `main`.
pub(crate) fn init(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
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
const QUIET_SETTINGS: &str = r#"{ "systemNotifications": false, "keepAwake": false }"#;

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
    let (window, app) = open(cx, move |window, cx| CozzleApp::build(roots, window, cx));
    cx.update(|cx| {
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

    /// Sends a `cozzle` CLI request from tab `tab` (with its input key, as its shell would) and
    /// returns the answer. Panics when the request is left unanswered.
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
        let (tx, rx) = smol::channel::unbounded();
        let tab_key = tab.and_then(|id| {
            self.read(cx, |a, _| {
                a.find_tab(id).map(|(w, t)| a.workspaces[w].tabs[t].input_key.clone())
            })
        });
        let request = crate::ipc::Request {
            args: args.iter().map(|s| (*s).to_owned()).collect(),
            tab,
            term: None,
            secret: None,
            scope: None,
            tab_key,
        };
        self.act(cx, |a, window, cx| a.handle_command(request, tx, window, cx));
        rx
    }
}
