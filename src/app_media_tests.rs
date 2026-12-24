//! Image and video files in tabs: opening from the CLI and the file list, SVG text, reload, rename, restore.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gpui_kit::TestAppContext;
use image::{DynamicImage, ImageFormat};

use super::test_ui::{self, AppWindow};
use crate::agent_ask::Choice;
use crate::media::Problem;
use crate::media_view::MediaView;
use crate::shortcuts::ToggleMarkdownView;
use crate::workspace::{Tab, TabKind};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("cozzle-ui-media-{}", crate::ipc::token()));
        std::fs::create_dir_all(&dir).expect("temp dir is writable");
        Self(dunce::canonicalize(&dir).expect("just made"))
    }

    fn picture(&self, name: &str, width: u32, height: u32) -> PathBuf {
        let path = self.0.join(name);
        DynamicImage::new_rgb8(width, height).save_with_format(&path, ImageFormat::Png).expect("temp dir is writable");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn open(app: &AppWindow, cx: &mut TestAppContext, file: &Path) -> usize {
    let file = file.to_path_buf();
    app.act(cx, move |a, window, cx| a.open_file(&file, None, false, window, cx).expect("opens"))
}

fn tab<R>(app: &AppWindow, cx: &mut TestAppContext, id: usize, f: impl FnOnce(&Tab) -> R) -> R {
    app.read(cx, |a, _| {
        let (w, t) = a.find_tab(id).expect("the tab is open");
        f(&a.workspaces[w].tabs[t])
    })
}

fn viewer<R>(app: &AppWindow, cx: &mut TestAppContext, id: usize, f: impl FnOnce(&MediaView) -> R) -> R {
    app.read(cx, |a, cx| {
        let (w, t) = a.find_tab(id).expect("the tab is open");
        f(a.workspaces[w].tabs[t].media.as_ref().expect("a viewer tab").read(cx))
    })
}

#[gpui_kit::test]
fn an_image_opens_in_a_viewer_from_the_cli(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let file = dir.picture("a.png", 30, 20);
    let app = test_ui::open_app(cx, &[&dir.0]);
    let opened = app.command(cx, None, &["open", file.to_str().expect("utf-8 temp path")]).expect("opens");
    let id = opened["id"].as_u64().expect("an id") as usize;
    test_ui::settle(cx, app.window);
    assert!(viewer(&app, cx, id, |m| m.is_ready()));
    assert_eq!(viewer(&app, cx, id, |m| m.detail("dimensions").map(str::to_owned)).as_deref(), Some("30 × 20"));
    assert!(tab(&app, cx, id, |t| t.editor.is_none()));
    assert!(app.read(cx, |a, _| a.alerts.is_empty()), "no error is shown");
    // The same file goes to the same tab.
    assert_eq!(open(&app, cx, &file), id);
}

#[gpui_kit::test]
fn the_cli_reads_details_of_files_in_the_workspace(cx: &mut TestAppContext) {
    let (dir, other) = (Folder::new(), Folder::new());
    let app = test_ui::open_app(cx, &[&dir.0]);
    let mut info = |file: PathBuf| app.command(cx, None, &["media", "info", file.to_str().expect("utf-8 temp path")]);
    assert_eq!(info(dir.picture("a.png", 30, 20)).expect("reads")["dimensions"], "30 × 20");
    assert!(info(other.picture("a.png", 30, 20)).unwrap_err().contains("outside"));
}

#[gpui_kit::test]
fn a_damaged_image_says_so_in_its_tab(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let file = dir.0.join("bad.png");
    std::fs::write(&file, [0x89, 0, 1, 2]).expect("temp dir is writable");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = open(&app, cx, &file);
    assert_eq!(viewer(&app, cx, id, |m| m.problem().cloned()), Some(Problem::Corrupt));
}

#[gpui_kit::test]
fn a_damaged_video_says_so_in_its_tab(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let file = dir.0.join("bad.mp4");
    std::fs::write(&file, b"\0\0\0\x10ftypisom\0\0\0\0").expect("temp dir is writable");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = open(&app, cx, &file);
    assert_eq!(viewer(&app, cx, id, |m| m.problem().cloned()), Some(Problem::Corrupt));
    assert!(viewer(&app, cx, id, |m| m.detail("size").is_some()));
}

#[gpui_kit::test]
fn an_svg_switches_between_picture_and_text(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let file = dir.0.join("a.svg");
    let text = "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'/>";
    std::fs::write(&file, text).expect("temp dir is writable");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = open(&app, cx, &file);
    assert!(viewer(&app, cx, id, |m| m.is_ready()));
    assert!(tab(&app, cx, id, |t| super::shown_media(t).is_some()), "the picture comes first");
    app.dispatch(cx, ToggleMarkdownView);
    assert!(tab(&app, cx, id, |t| super::shown_media(t).is_none()));
    let shown = app.read(cx, |a, cx| {
        let (w, t) = a.find_tab(id).expect("the tab is open");
        a.workspaces[w].tabs[t].editor.as_ref().map(|e| e.read(cx).value().to_string())
    });
    assert_eq!(shown.as_deref(), Some(text));
}

#[gpui_kit::test]
fn a_saved_svg_shows_its_new_picture(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let file = dir.0.join("a.svg");
    let text = |width: u32| format!("<svg xmlns='http://www.w3.org/2000/svg' width='{width}' height='10'/>");
    std::fs::write(&file, text(10)).expect("temp dir is writable");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = open(&app, cx, &file);
    app.dispatch(cx, ToggleMarkdownView);
    app.act(cx, move |a, window, cx| {
        let (w, t) = a.find_tab(id).expect("the tab is open");
        let editor = a.workspaces[w].tabs[t].editor.clone().expect("its text");
        editor.update(cx, |e, cx| e.set_value(text(70), window, cx));
        a.save_tab(id, cx).expect("saves");
    });
    assert_eq!(viewer(&app, cx, id, |m| m.detail("dimensions").map(str::to_owned)).as_deref(), Some("70 × 10"));
}

#[gpui_kit::test]
fn a_tab_follows_a_file_that_becomes_another_kind(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let (svg, txt) = (dir.0.join("a.svg"), dir.0.join("a.txt"));
    std::fs::write(&svg, "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'/>").expect("temp dir is writable");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = open(&app, cx, &svg);
    let rename = |cx: &mut TestAppContext, from: &Path, to: &Path| {
        std::fs::rename(from, to).expect("temp dir is writable");
        let (from, to) = (from.to_path_buf(), to.to_path_buf());
        app.act(cx, move |a, window, cx| a.follow_move(&from, Some(from.clone()), &to, window, cx));
    };
    rename(cx, &svg, &txt);
    assert!(tab(&app, cx, id, |t| t.media.is_none() && t.editor.is_some() && !t.markdown_view), "only text is left");
    rename(cx, &txt, &svg);
    assert!(viewer(&app, cx, id, |m| m.is_ready()));
    assert!(tab(&app, cx, id, |t| super::shown_media(t).is_none()), "the text stays in view");
}

#[gpui_kit::test]
fn a_viewer_waits_for_a_missing_file(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let file = dir.picture("a.png", 30, 20);
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = open(&app, cx, &file);
    app.act(cx, move |a, _, _| a.tab_mut(id).expect("the tab is open").modified = None);
    dir.picture("a.png", 50, 40);
    app.act(cx, |a, window, cx| a.check_files(window, cx));
    assert_eq!(viewer(&app, cx, id, |m| m.detail("dimensions").map(str::to_owned)).as_deref(), Some("50 × 40"));
}

#[gpui_kit::test]
fn a_viewer_follows_its_file(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let file = dir.picture("a.png", 30, 20);
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = open(&app, cx, &file);
    let moved = dir.0.join("b.png");
    std::fs::rename(&file, &moved).expect("temp dir is writable");
    let (from, to) = (file.clone(), moved.clone());
    app.act(cx, move |a, window, cx| a.follow_move(&from, Some(from.clone()), &to, window, cx));
    dir.picture("b.png", 50, 40);
    let later = SystemTime::now() + Duration::from_secs(5);
    std::fs::File::options().write(true).open(&moved).and_then(|f| f.set_modified(later)).expect("own file");
    app.act(cx, |a, window, cx| a.check_files(window, cx));
    assert_eq!(viewer(&app, cx, id, |m| m.detail("dimensions").map(str::to_owned)).as_deref(), Some("50 × 40"));
}

#[gpui_kit::test]
fn the_cli_changes_details_and_the_open_viewer_follows(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let file = dir.picture("a.png", 30, 20);
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = open(&app, cx, &file);
    let file = file.to_str().expect("utf-8 temp path");
    let set = ["media", "set", file, "title=Hill", "--replace-for-good"];
    let rx = app.command_later(cx, Some(id), &set);
    assert!(rx.try_recv().is_err(), "the command waits for the user");
    let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
    app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
    test_ui::settle(cx, app.window);
    let answer = rx.try_recv().expect("answered").expect("changes the file");
    assert_eq!((&answer["title"], &answer["original"]), (&"Hill".into(), &"replaced".into()));
    let later = SystemTime::now() + Duration::from_secs(5);
    std::fs::File::options().write(true).open(file).and_then(|f| f.set_modified(later)).expect("own file");
    app.act(cx, |a, window, cx| a.check_files(window, cx));
    assert_eq!(viewer(&app, cx, id, |m| m.detail("title").map(str::to_owned)).as_deref(), Some("Hill"));
    let other = Folder::new();
    let outside = other.picture("a.png", 30, 20);
    let refused = app.command_later(cx, Some(id), &["media", "remove", outside.to_str().expect("utf-8"), "all"]);
    test_ui::settle(cx, app.window);
    assert!(refused.try_recv().expect("answered").unwrap_err().contains("outside this workspace"));
}

/// What the command names can be a link.
#[cfg(unix)]
#[gpui_kit::test]
fn the_card_names_the_file_that_changes(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let file = dir.picture("real.png", 30, 20);
    let link = dir.0.join("link.png");
    std::os::unix::fs::symlink(&file, &link).expect("links");
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
    let set = ["media", "set", link.to_str().expect("utf-8 temp path"), "title=Hill", "--replace-for-good"];
    let rx = app.command_later(cx, Some(id), &set);
    let card = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, a.ask.detail.clone())));
    let (seq, detail) = card.unwrap_or_else(|| panic!("no card: {:?}", rx.try_recv()));
    assert!(detail.contains(&format!("media set {} title=Hill", file.display())), "{detail}");
    app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
    test_ui::settle(cx, app.window);
    let answer = rx.try_recv().expect("answered").expect("changes the file");
    assert_eq!(answer["file"].as_str(), file.to_str());
}

#[gpui_kit::test]
fn a_tab_that_is_only_named_changes_no_file(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let file = dir.picture("a.png", 30, 20);
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = open(&app, cx, &file);
    let before = std::fs::read(&file).expect("own file");
    let path = file.to_str().expect("utf-8 temp path");
    let changes: [&[&str]; 4] = [
        &["set", path, "title=Hill"],
        &["remove", path, "location"],
        &["set", path, "title=Hill", "--replace-for-good"],
        &["explode", path],
    ];
    for (tab, tab_key) in [(Some(id), Some("not-this-tab's-key")), (Some(id), None), (None, None)] {
        for change in changes {
            let (tx, rx) = smol::channel::unbounded();
            let args = std::iter::once("media").chain(change.iter().copied()).map(str::to_owned).collect();
            let tab_key = tab_key.map(str::to_owned);
            let request = crate::ipc::Request { args, tab, term: None, secret: None, scope: None, tab_key, sender: None };
            app.act(cx, |a, window, cx| a.handle_command(request, tx, window, cx));
            assert!(rx.try_recv().expect("refused at once").is_err(), "{change:?}");
        }
    }
    test_ui::settle(cx, app.window);
    assert!(app.read(cx, |a, _| a.asks.is_empty()), "no card");
    assert_eq!(std::fs::read(&file).expect("own file"), before);
    assert_eq!(std::fs::read_dir(&dir.0).expect("own folder").count(), 1, "nothing new beside it");
}

#[gpui_kit::test]
fn a_restored_image_tab_loads_when_shown(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let file = dir.picture("a.png", 30, 20);
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = app.act(cx, move |a, _, cx| {
        let mut tab = Tab::new(TabKind::Editor, file.parent().expect("a folder").to_path_buf());
        tab.file = Some(file);
        let id = tab.id;
        a.workspaces[0].tabs.push(tab);
        let at = a.workspaces[0].tabs.len() - 1;
        a.select_tab(0, at);
        cx.notify();
        id
    });
    test_ui::settle(cx, app.window);
    assert!(viewer(&app, cx, id, |m| m.is_ready()));
}

#[gpui_kit::test]
fn keys_zoom_and_fit(cx: &mut TestAppContext) {
    let dir = Folder::new();
    let file = dir.picture("a.png", 3000, 2000);
    let app = test_ui::open_app(cx, &[&dir.0]);
    let id = open(&app, cx, &file);
    let scale = |cx: &mut TestAppContext| viewer(&app, cx, id, |m| m.scale());
    let fitted = scale(cx);
    assert!(0. < fitted && fitted < 1., "{fitted}");
    app.keys(cx, "1");
    assert_eq!(scale(cx), 1.);
    app.keys(cx, "-");
    assert_eq!(scale(cx), 0.8);
    app.keys(cx, "0");
    assert_eq!(scale(cx), fitted);
}
