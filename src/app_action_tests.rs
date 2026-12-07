//! The window's own actions and the state it draws from: tabs that open, close and restore.

use gpui_kit::TestAppContext;

use super::test_ui::{self, AppWindow};
use crate::i18n::tr;

/// A temp folder (not a repository), removed on drop.
struct Folder(std::path::PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("cozzle-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir is writable");
        Self(dunce::canonicalize(&dir).expect("just made"))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Opens `file` from the CLI and shows its editor tab; returns the tab id.
fn open_editor(app: &AppWindow, cx: &mut TestAppContext, file: &std::path::Path) -> usize {
    let opened = app.command(cx, None, &["open", file.to_str().expect("utf-8 temp path")]);
    let id = opened.expect("opened")["id"].as_u64().expect("an id") as usize;
    app.act(cx, move |a, window, cx| {
        let (w, t) = a.find_tab(id).expect("the new tab");
        a.select_tab(w, t);
        a.focus_active(window, cx);
    });
    id
}

fn alert_titles(app: &AppWindow, cx: &mut TestAppContext) -> Vec<String> {
    app.read(cx, |a, _| a.alerts.iter().map(|al| al.title.clone()).collect())
}

/// Regression: a restored editor tab whose file was deleted closed while the window drew, and the
/// tab strip then read past the end of the tab list.
#[gpui_kit::test]
fn restoring_an_editor_of_a_deleted_file_closes_its_tab_without_breaking_the_window(cx: &mut TestAppContext) {
    let dir = Folder::new("act-restore-gone");
    let file = dir.0.join("gone.txt");
    std::fs::write(&file, "x\n").unwrap();
    let app = test_ui::open_app(cx, &[&dir.0]);
    open_editor(&app, cx, &file);
    let saved = app.read(cx, |a, cx| a.saved_state(cx));
    let again = test_ui::open_app(cx, &[&dir.0]);
    // Restored in the background (another tab in view); the file goes before the tab is shown.
    let w = again.act(cx, move |a, _, _| {
        a.restore_session(&saved);
        a.workspaces.len() - 1
    });
    std::fs::remove_file(&file).unwrap();
    again.act(cx, move |a, _, cx| {
        let t = a.workspaces[w].tabs.iter().position(|t| t.file.is_some()).expect("the editor tab");
        a.select_tab(w, t);
        cx.notify();
    });
    let files = again.read(cx, |a, _| a.workspaces.iter().flat_map(|ws| &ws.tabs).filter(|t| t.file.is_some()).count());
    assert_eq!(files, 0, "the tab of the deleted file is gone");
    assert_eq!(alert_titles(&again, cx).first().map(String::as_str), Some(tr("common.open_file_failed")));
}
