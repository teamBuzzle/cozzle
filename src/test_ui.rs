//! Shared setup for headless UI tests: a gpui test window (no display server, nothing drawn on
//! screen) and throwaway git repositories with a local bare remote. Nothing here reads or writes
//! the user's settings, and no test reaches the network.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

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
