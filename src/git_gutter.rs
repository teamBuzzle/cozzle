//! Change bars in the editor's gutter against the last commit, and Revert Change for the
//! change at the cursor.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::{EditorState, InputEvent, RopeExt as _};
use gpui_kit::*;

use crate::workspace::quiet_git;

/// Wait after the last edit before comparing again.
const SETTLE: Duration = Duration::from_millis(300);

/// Lines of the buffer that differ from the committed file, and the committed lines they
/// replace. An empty `new` range is a deletion before line `new.start`.
#[derive(Clone, Debug, PartialEq)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// The changes from `old` to `new`, line by line.
pub fn hunks(old: &str, new: &str) -> Vec<Hunk> {
    let diff = similar::TextDiff::configure()
        .timeout(Duration::from_millis(500))
        .diff_lines(old, new);
    let mut out: Vec<Hunk> = Vec::new();
    for op in diff.ops() {
        let (tag, o, n) = op.as_tag_tuple();
        if tag == similar::DiffTag::Equal {
            continue;
        }
        // A deletion next to an insertion is one change.
        match out.last_mut() {
            Some(last) if last.old.end == o.start && last.new.end == n.start => {
                last.old.end = o.end;
                last.new.end = n.end;
            }
            _ => out.push(Hunk { old: o, new: n }),
        }
    }
    out
}

/// The edit that puts `hunk` back to the committed lines of `old`.
pub fn revert_edit(old: &str, hunk: &Hunk) -> lsp_types::TextEdit {
    let new_text: String = old
        .split_inclusive('\n')
        .skip(hunk.old.start)
        .take(hunk.old.len())
        .collect();
    let position = |line: usize| lsp_types::Position::new(line as u32, 0);
    lsp_types::TextEdit {
        range: lsp_types::Range::new(position(hunk.new.start), position(hunk.new.end)),
        new_text,
    }
}

/// The change that covers `row`, or a deletion right at it.
pub fn hunk_at(hunks: &[Hunk], row: usize) -> Option<&Hunk> {
    hunks
        .iter()
        .find(|h| h.new.contains(&row) || (h.new.is_empty() && h.new.start == row))
}

/// The file as of the last commit. `None` outside a repository and for new files.
fn committed(file: &Path) -> Option<String> {
    let (dir, name) = (file.parent()?, file.file_name()?.to_str()?);
    let out = quiet_git(dir)
        .args(["show", "--no-textconv", &format!("HEAD:./{name}")])
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8(out.stdout).ok())
        .flatten()
}

pub struct Gutter {
    editor: WeakEntity<EditorState>,
    old: Option<Rc<String>>,
    hunks: Rc<Vec<Hunk>>,
    /// From the last paint: per visible changed row, (row, top, line height).
    marks: Rc<RefCell<Vec<(usize, Pixels, Pixels)>>>,
    _compare: Task<()>,
}

thread_local! {
    static VIEWS: RefCell<HashMap<EntityId, Entity<Gutter>>> = RefCell::new(HashMap::new());
}

pub fn attach(editor: &Entity<EditorState>, file: &Path, cx: &mut App) {
    let key = editor.entity_id();
    let file = file.to_path_buf();
    let view = cx.new(|cx: &mut Context<Gutter>| {
        cx.observe(editor, |_, _, cx| cx.notify()).detach();
        let changed = file.clone();
        cx.subscribe(editor, move |this: &mut Gutter, editor, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.compare(editor, changed.clone(), cx);
            }
        })
        .detach();
        let mut gutter = Gutter {
            editor: editor.downgrade(),
            old: None,
            hunks: Rc::default(),
            marks: Rc::default(),
            _compare: Task::ready(()),
        };
        gutter.compare(editor.clone(), file, cx);
        gutter
    });
    VIEWS.with(|v| v.borrow_mut().insert(key, view));
    cx.observe_release(editor, move |_, _| {
        VIEWS.with(|v| v.borrow_mut().remove(&key));
    })
    .detach();
}

pub fn overlay(editor: &Entity<EditorState>) -> Option<AnyView> {
    VIEWS.with(|v| v.borrow().get(&editor.entity_id()).cloned().map(Into::into))
}

/// Puts the change at the cursor back to the committed lines, as one undo step.
pub fn revert_at_cursor(editor: &Entity<EditorState>, window: &mut Window, cx: &mut App) -> bool {
    let Some(view) = VIEWS.with(|v| v.borrow().get(&editor.entity_id()).cloned()) else {
        return false;
    };
    let (old, hunks) = {
        let g = view.read(cx);
        (g.old.clone(), g.hunks.clone())
    };
    let Some(old) = old else { return false };
    let row = editor.read(cx).cursor_position().line as usize;
    let Some(hunk) = hunk_at(&hunks, row) else { return false };
    let edit = revert_edit(&old, hunk);
    crate::lsp::nav::edit_editor(editor, &[edit], crate::lsp::nav::Encoding::Utf16, window, cx)
}

impl Gutter {
    /// Compares the buffer with the committed file in the background.
    // ponytail: the committed file is read again only after an edit, so a commit made with the
    // buffer untouched leaves the bars until the next edit; watch the index like blame if it matters.
    fn compare(&mut self, editor: Entity<EditorState>, file: PathBuf, cx: &mut Context<Self>) {
        let rope = editor.read(cx).text().clone();
        self._compare = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let found = cx
                .background_spawn(async move {
                    let text = rope.to_string();
                    let old = committed(&file);
                    let hunks = old.as_ref().map(|o| hunks(o, &text)).unwrap_or_default();
                    (old, hunks)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                (this.old, this.hunks) = (found.0.map(Rc::new), Rc::new(found.1));
                cx.notify();
            });
        });
    }
}

impl Render for Gutter {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(editor) = self.editor.upgrade() else {
            return div();
        };
        let (hunks, marks, view) = (self.hunks.clone(), self.marks.clone(), cx.entity().downgrade());
        let probe = canvas(
            |_, _, _| {},
            move |bounds, _, _, cx| {
                // The editor painted just before this, so its layout is this frame's.
                let state = editor.read(cx);
                let mut fresh = Vec::new();
                if let Some(visible) = state.text_bounds() {
                    let text = state.text();
                    for hunk in hunks.iter() {
                        let rows = hunk.new.start..hunk.new.end.max(hunk.new.start + 1);
                        for row in rows.filter(|r| *r < text.lines_len()) {
                            let at = text.line_start_offset(row);
                            if let Some(b) = state.range_to_bounds(&(at..at))
                                && b.bottom() >= visible.top()
                                && b.top() <= visible.bottom()
                            {
                                fresh.push((row, b.top() - bounds.origin.y, b.size.height));
                            }
                        }
                    }
                }
                if *marks.borrow() != fresh {
                    *marks.borrow_mut() = fresh;
                    let _ = view.update(cx, |_, cx| cx.notify());
                }
            },
        )
        .absolute()
        .size_full();
        let mut layer = div().absolute().inset_0().overflow_hidden().child(probe);
        for (row, top, height) in self.marks.borrow().iter() {
            let Some(hunk) = hunk_at(&self.hunks, *row) else { continue };
            let (color, top, height) = if hunk.new.is_empty() {
                (crate::theme::deleted(), *top - px(1.), px(2.))
            } else if hunk.old.is_empty() {
                (crate::theme::added(), *top, *height)
            } else {
                (crate::theme::modified(), *top, *height)
            };
            layer = layer.child(div().absolute().left_0().top(top).w(px(2.)).h(height).bg(color));
        }
        layer
    }
}

#[cfg(test)]
mod tests {
    use super::{Hunk, hunk_at, hunks, revert_edit};
    use crate::lsp::nav::{Encoding, apply_edits};

    fn revert(old: &str, new: &str, hunk: &Hunk) -> String {
        apply_edits(new, &[revert_edit(old, hunk)], Encoding::Utf16).unwrap()
    }

    #[test]
    fn hunks_cover_added_changed_and_deleted_lines() {
        let old = "a\nb\nc\nd\n";
        let new = "a\nB\nc\nx\n";
        let found = hunks(old, "a\nB\nc\nd\nnew\n");
        assert_eq!(found, [Hunk { old: 1..2, new: 1..2 }, Hunk { old: 4..4, new: 4..5 }]);
        let gone = hunks(old, "a\nd\n");
        assert_eq!(gone, [Hunk { old: 1..3, new: 1..1 }]);
        assert_eq!(hunk_at(&gone, 1), Some(&gone[0]));
        assert_eq!(hunk_at(&gone, 0), None);
        let changed = hunks(old, new);
        assert_eq!(changed.len(), 2);
        assert_eq!(revert(old, new, &changed[0]), "a\nb\nc\nx\n");
        assert_eq!(revert(old, "a\nd\n", &gone[0]), old);
        assert!(hunks(old, old).is_empty());
    }

    #[test]
    fn reads_the_committed_file_from_a_temp_repo() {
        let dir = std::env::temp_dir().join(format!("cozzle-gutter-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(["-c", "user.name=Jane Doe", "-c", "user.email=jane@example.com"])
                .args(["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"])
                .args(args)
                .output()
                .unwrap()
        };
        git(&["init", "-q"]);
        std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
        git(&["add", "a.txt"]);
        git(&["commit", "-q", "-m", "first"]);
        std::fs::write(dir.join("a.txt"), "one\n2\n").unwrap();
        std::fs::write(dir.join("new.txt"), "x\n").unwrap();
        let head = super::committed(&dir.join("a.txt"));
        let untracked = super::committed(&dir.join("new.txt"));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(head.as_deref(), Some("one\ntwo\n"));
        assert!(untracked.is_none());
    }
}
