//! Commit info for the editor's cursor line (inline blame).
//!
//! `git blame --porcelain --contents -` runs on the buffer text in the background, so unsaved
//! edits shift lines correctly and new lines read "Not committed yet". The result is kept per
//! editor and thrown away when the text changes, the branch moves or a commit lands (the reflog
//! and index change).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use gpui_kit::component::input::{EditorState, InputEvent, RopeExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::tr;
use crate::workspace::quiet_git;

/// Wait after the last edit before blaming again.
const SETTLE: Duration = Duration::from_millis(800);
/// Gap between the end of the line and the annotation.
const GAP: f32 = 32.;
/// `--no-textconv`: a repository's attributes and config could name a textconv program.
const BLAME_ARGS: &[&str] = &["blame", "--no-textconv", "--porcelain", "--contents", "-", "--"];
/// `--no-show-signature`: signature checks run a program the repository config names.
const LOG_ARGS: &[&str] = &[
    "log",
    "--no-show-signature",
    "--no-walk=unsorted",
    "--format=%H%x00%B%x01",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub hash: String,
    pub author: String,
    /// Author time, seconds since the epoch.
    pub time: i64,
    /// Author time zone as git writes it (`+0900`).
    pub tz: String,
    pub summary: String,
}

impl Commit {
    /// The all-zero hash git gives lines that are not committed.
    pub fn uncommitted(&self) -> bool {
        self.hash.bytes().all(|b| b == b'0')
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blame {
    pub commits: Vec<Commit>,
    /// Index into `commits` for each line, from line 0.
    pub lines: Vec<usize>,
}

impl Blame {
    pub fn line(&self, row: usize) -> Option<&Commit> {
        self.commits.get(*self.lines.get(row)?)
    }
}

/// Parses `git blame --porcelain`. A commit's headers come only with its first line group.
pub fn parse(out: &str) -> Blame {
    let mut blame = Blame::default();
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut current: Option<usize> = None;
    for line in out.lines() {
        if line.starts_with('\t') {
            continue;
        }
        let mut words = line.split(' ');
        let first = words.next().unwrap_or_default();
        if first.len() == 40 && first.bytes().all(|b| b.is_ascii_hexdigit()) {
            let Some(final_line) = words.nth(1).and_then(|w| w.parse::<usize>().ok()) else {
                continue;
            };
            let ix = *index.entry(first.to_owned()).or_insert_with(|| {
                blame.commits.push(Commit {
                    hash: first.to_owned(),
                    author: String::new(),
                    time: 0,
                    tz: String::new(),
                    summary: String::new(),
                });
                blame.commits.len() - 1
            });
            if final_line >= 1 {
                if blame.lines.len() < final_line {
                    blame.lines.resize(final_line, ix);
                }
                blame.lines[final_line - 1] = ix;
            }
            current = Some(ix);
            continue;
        }
        let Some(commit) = current.and_then(|ix| blame.commits.get_mut(ix)) else {
            continue;
        };
        let value = line.split_once(' ').map_or("", |(_, v)| v);
        match first {
            "author" => commit.author = value.to_owned(),
            "author-time" => commit.time = value.parse().unwrap_or(0),
            "author-tz" => commit.tz = value.to_owned(),
            "summary" => commit.summary = value.to_owned(),
            _ => {}
        }
    }
    blame
}

/// Full messages of `hashes`, by hash.
fn messages(dir: &Path, hashes: &[&str]) -> HashMap<String, String> {
    if hashes.is_empty() {
        return HashMap::new();
    }
    let Ok(out) = quiet_git(dir)
        .args(LOG_ARGS)
        .args(hashes)
        .stderr(Stdio::null())
        .output()
    else {
        return HashMap::new();
    };
    parse_messages(&String::from_utf8_lossy(&out.stdout))
}

fn parse_messages(out: &str) -> HashMap<String, String> {
    out.split('\u{1}')
        .filter_map(|record| {
            let (hash, body) = record.trim_start_matches('\n').split_once('\0')?;
            Some((hash.to_owned(), body.trim_end().to_owned()))
        })
        .collect()
}

/// What one blame run found.
#[derive(Default)]
struct Found {
    /// The repository's git folder, to notice commits and checkouts. `None` outside a repository.
    git_dir: Option<PathBuf>,
    blame: Option<Blame>,
    messages: HashMap<String, String>,
}

fn run(file: &Path, text: &str) -> Found {
    let (Some(dir), Some(name)) = (file.parent(), file.file_name()) else {
        return Found::default();
    };
    let git_dir = quiet_git(dir)
        .args(["rev-parse", "--absolute-git-dir"])
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()));
    if git_dir.is_none() {
        return Found::default();
    }
    let blame = blame_text(dir, name.as_ref(), text);
    let messages = blame.as_ref().map_or_else(HashMap::new, |b| {
        let hashes: Vec<&str> = b
            .commits
            .iter()
            .filter(|c| !c.uncommitted())
            .map(|c| c.hash.as_str())
            .collect();
        messages(dir, &hashes)
    });
    Found {
        git_dir,
        blame,
        messages,
    }
}

/// Blames `text` as the content of `name`. `None` for untracked files and on any error.
fn blame_text(dir: &Path, name: &Path, text: &str) -> Option<Blame> {
    let mut child = quiet_git(dir)
        .args(BLAME_ARGS)
        .arg(name)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let text = text.to_owned();
    // Write from another thread so a large file cannot fill both pipes and stall.
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(text.as_bytes());
    });
    let out = child.wait_with_output().ok()?;
    let _ = writer.join();
    out.status
        .success()
        .then(|| parse(&String::from_utf8_lossy(&out.stdout)))
}

/// Changes when HEAD moves (commit, checkout, reset) or the index is written.
fn stamp(git_dir: Option<&Path>) -> Option<(Option<SystemTime>, Option<SystemTime>)> {
    let dir = git_dir?;
    let modified = |p: PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    Some((modified(dir.join("logs/HEAD")), modified(dir.join("index"))))
}

/// "Jane Doe, 3 days ago • fix: thing", or the uncommitted label.
pub fn annotation(commit: &Commit) -> String {
    if commit.uncommitted() {
        return tr("editor.blame.uncommitted").to_owned();
    }
    let when = SystemTime::UNIX_EPOCH + Duration::from_secs(commit.time.max(0) as u64);
    format!(
        "{}, {} • {}",
        commit.author,
        crate::sessions::time_ago(when),
        commit.summary
    )
}

/// Author date in the author's own time zone: `2026-11-28 10:00 +0900`.
pub fn absolute_date(time: i64, tz: &str) -> String {
    let offset = (|| {
        let sign = match tz.get(..1)? {
            "-" => -1,
            _ => 1,
        };
        let h: i64 = tz.get(1..3)?.parse().ok()?;
        let m: i64 = tz.get(3..5)?.parse().ok()?;
        Some(sign * (h * 3600 + m * 60))
    })()
    .unwrap_or(0);
    let local = time + offset;
    let (days, secs) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    // Days to civil date (proleptic Gregorian).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02} {tz}",
        secs / 3600,
        secs % 3600 / 60
    )
    .trim_end()
    .to_owned()
}

struct Result {
    version: u64,
    stamp: Option<(Option<SystemTime>, Option<SystemTime>)>,
    found: Found,
}

/// Draws the cursor line's annotation over one editor.
pub struct BlameView {
    editor: WeakEntity<EditorState>,
    file: PathBuf,
    /// Bumped on every edit.
    version: u64,
    /// An edit happened less than `SETTLE` ago.
    settling: bool,
    running: bool,
    result: Option<Result>,
    /// Where the annotation goes, relative to the overlay, from the last paint.
    anchor: Rc<Cell<Option<(Point<Pixels>, Pixels)>>>,
    _settle: Task<()>,
}

thread_local! {
    static VIEWS: RefCell<HashMap<EntityId, Entity<BlameView>>> = RefCell::new(HashMap::new());
}

/// Gives the editor of `file` an inline blame view. Blame runs only while the view is drawn.
pub fn attach(editor: &Entity<EditorState>, file: &Path, cx: &mut App) {
    let key = editor.entity_id();
    let weak = editor.downgrade();
    let file = file.to_path_buf();
    let view = cx.new(|cx: &mut Context<BlameView>| {
        cx.observe(editor, |_, _, cx| cx.notify()).detach();
        cx.subscribe(editor, |this: &mut BlameView, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.version += 1;
                this.settling = true;
                this._settle = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(SETTLE).await;
                    let _ = this.update(cx, |this, cx| {
                        this.settling = false;
                        cx.notify();
                    });
                });
            }
        })
        .detach();
        BlameView {
            editor: weak,
            file,
            version: 0,
            settling: false,
            running: false,
            result: None,
            anchor: Rc::new(Cell::new(None)),
            _settle: Task::ready(()),
        }
    });
    VIEWS.with(|v| v.borrow_mut().insert(key, view));
    cx.observe_release(editor, move |_, _| {
        VIEWS.with(|v| v.borrow_mut().remove(&key));
    })
    .detach();
}

/// The overlay to put over the editor body (a `relative` parent).
pub fn overlay(editor: &Entity<EditorState>) -> Option<AnyView> {
    VIEWS.with(|v| v.borrow().get(&editor.entity_id()).cloned().map(Into::into))
}

impl BlameView {
    fn fresh(&self) -> bool {
        self.result.as_ref().is_some_and(|r| {
            r.version == self.version && r.stamp == stamp(r.found.git_dir.as_deref())
        })
    }

    fn start(&mut self, text: String, cx: &mut Context<Self>) {
        self.running = true;
        let (file, version) = (self.file.clone(), self.version);
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_spawn(async move { run(&file, &text) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.running = false;
                this.result = Some(Result {
                    version,
                    stamp: stamp(found.git_dir.as_deref()),
                    found,
                });
                cx.notify();
            });
        })
        .detach();
    }

    /// The cursor line's commit, when the blame matches the text on screen.
    fn current(&self, cx: &App) -> Option<(Commit, Option<String>)> {
        let editor = self.editor.upgrade()?;
        let result = self.result.as_ref().filter(|r| r.version == self.version)?;
        let row = editor.read(cx).cursor_position().line as usize;
        if crate::lsp::has_problem(editor.entity_id(), row, cx) {
            return None;
        }
        let commit = result.found.blame.as_ref()?.line(row)?.clone();
        let message = result.found.messages.get(&commit.hash).cloned();
        Some((commit, message))
    }
}

impl Render for BlameView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(editor) = self.editor.upgrade() else {
            return div();
        };
        if !self.fresh() && !self.running && !self.settling {
            let text = editor.read(cx).text().to_string();
            self.start(text, cx);
        }
        let current = self.current(cx);
        let anchor = self.anchor.clone();
        let view = cx.entity().downgrade();
        let probe = canvas(
            |_, _, _| {},
            move |bounds, _, _, cx| {
                // The editor painted just before this, so its layout is this frame's.
                let found = editor.read(cx).text_bounds().and_then(|visible| {
                    let state = editor.read(cx);
                    let row = state.cursor_position().line as usize;
                    let eol = state.text().line_end_offset(row);
                    let end = state.range_to_bounds(&(eol..eol))?;
                    (end.top() >= visible.top() && end.bottom() <= visible.bottom()).then(|| {
                        (
                            point(end.right() - bounds.left() + px(GAP), end.top() - bounds.top()),
                            end.size.height,
                        )
                    })
                });
                if anchor.get() != found {
                    anchor.set(found);
                    let _ = view.update(cx, |_, cx| cx.notify());
                }
            },
        )
        .absolute()
        .size_full();
        let place = self.anchor.get();
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(probe)
            .when_some(current.zip(place), |d, ((commit, message), (at, height))| {
                let text = annotation(&commit);
                let line = div()
                    .id("inline-blame")
                    .absolute()
                    .left(at.x)
                    .top(at.y)
                    .h(height)
                    .flex()
                    .items_center()
                    .whitespace_nowrap()
                    .font_family(crate::theme::UI_FONT)
                    .text_size(px(crate::theme::TEXT_SMALL))
                    .text_color(crate::theme::text_muted())
                    .child(text);
                d.child(if commit.uncommitted() {
                    line
                } else {
                    line.tooltip(move |_, cx| {
                        let card = Card {
                            commit: commit.clone(),
                            message: message.clone(),
                        };
                        cx.new(|_| card).into()
                    })
                })
            })
    }
}

/// Hover card with the commit's details.
struct Card {
    commit: Commit,
    message: Option<String>,
}

impl Render for Card {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let c = &self.commit;
        let message = self.message.clone().unwrap_or_else(|| c.summary.clone());
        div()
            .max_w(px(480.))
            .px(px(12.))
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .rounded(px(crate::theme::RADIUS_MENU))
            .bg(crate::theme::popover())
            .border_1()
            .border_color(crate::theme::border())
            .font_family(crate::theme::UI_FONT)
            .text_size(px(crate::theme::TEXT_SMALL))
            .text_color(crate::theme::text())
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .font_family(crate::theme::mono_font())
                            .text_color(crate::theme::text_secondary())
                            .child(c.hash.chars().take(8).collect::<String>()),
                    )
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(c.author.clone())),
            )
            .child(
                div()
                    .text_size(px(crate::theme::TEXT_CAPTION))
                    .text_color(crate::theme::text_muted())
                    .child(absolute_date(c.time, &c.tz)),
            )
            .child(
                div()
                    .pt(px(4.))
                    .flex()
                    .flex_col()
                    .children(message.lines().map(|l| match l.trim() {
                        "" => div().h(px(4.)),
                        _ => div().child(l.to_owned()),
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        BLAME_ARGS, LOG_ARGS, Path, absolute_date, annotation, parse, parse_messages, run, stamp,
    };

    #[test]
    fn git_args_turn_off_repository_programs() {
        assert!(BLAME_ARGS.contains(&"--no-textconv"));
        assert!(LOG_ARGS.contains(&"--no-show-signature"));
    }

    const OUT: &str = "\
1111111111111111111111111111111111111111 1 1 2
author Jane Doe
author-mail <jane@example.com>
author-time 1764295200
author-tz +0900
committer Jane Doe
summary fix(terminal): keep scroll
filename a.rs
\tfn a() {}
1111111111111111111111111111111111111111 2 2
\t}
0000000000000000000000000000000000000000 3 3 1
author Not Committed Yet
author-time 1764300000
author-tz +0000
summary Version of a.rs from a.rs
filename a.rs
\tnew line
";

    #[test]
    fn parses_porcelain_with_repeated_commits() {
        let blame = parse(OUT);
        assert_eq!(blame.commits.len(), 2);
        assert_eq!(blame.lines, vec![0, 0, 1]);
        let first = blame.line(1).unwrap();
        assert_eq!(first.author, "Jane Doe");
        assert_eq!(first.summary, "fix(terminal): keep scroll");
        assert_eq!(first.time, 1_764_295_200);
        assert!(!first.uncommitted());
        assert!(blame.line(2).unwrap().uncommitted());
        assert!(blame.line(3).is_none());
        assert!(annotation(first).starts_with("Jane Doe, "));
        assert!(annotation(first).ends_with(" • fix(terminal): keep scroll"));
    }

    #[test]
    fn formats_author_date_in_author_zone() {
        // 2025-11-28 02:00 UTC.
        assert_eq!(absolute_date(1_764_295_200, "+0900"), "2025-11-28 11:00 +0900");
        assert_eq!(absolute_date(1_764_295_200, "-0130"), "2025-11-28 00:30 -0130");
        assert_eq!(absolute_date(0, ""), "1970-01-01 00:00");
    }

    #[test]
    fn splits_full_messages() {
        let out = "aaa\0fix: a\n\nbody line\n\u{1}\nbbb\0feat: b\n\u{1}\n";
        let m = parse_messages(out);
        assert_eq!(m["aaa"], "fix: a\n\nbody line");
        assert_eq!(m["bbb"], "feat: b");
    }

    /// Runs real git on a temporary repository: unsaved lines are "uncommitted", committed ones
    /// keep their commit even when an edit above shifts them.
    #[test]
    fn blames_buffer_text_in_a_temp_repo() {
        let dir = std::env::temp_dir().join(format!("cozzle-blame-{}", std::process::id()));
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
        git(&["commit", "-q", "-m", "feat: first", "-m", "Body."]);
        let file = dir.join("a.txt");
        let found = run(&file, "zero\none\ntwo\n");
        let blame = found.blame.expect("blame");
        assert!(blame.line(0).unwrap().uncommitted());
        assert_eq!(blame.line(1).unwrap().summary, "feat: first");
        assert_eq!(blame.line(2).unwrap().author, "Jane Doe");
        let hash = &blame.line(1).unwrap().hash;
        assert_eq!(found.messages[hash], "feat: first\n\nBody.");
        let before = stamp(found.git_dir.as_deref());
        assert!(before.is_some());
        // A new commit changes the stamp, so the cached blame is dropped.
        std::fs::write(dir.join("b.txt"), "b\n").unwrap();
        git(&["add", "b.txt"]);
        git(&["commit", "-q", "-m", "feat: second"]);
        assert_ne!(stamp(found.git_dir.as_deref()), before);
        // Untracked files and folders outside a repository have no blame.
        std::fs::write(dir.join("c.txt"), "c\n").unwrap();
        assert!(run(&dir.join("c.txt"), "c\n").blame.is_none());
        assert!(run(Path::new("/c.txt"), "").git_dir.is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod prop_tests {
    use super::{parse, parse_messages};
    use proptest::prelude::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";

    proptest! {
        #[test]
        fn porcelain_parsers_never_panic(lines in proptest::collection::vec("[a-z가 0-9\t-]{0,12}", 0..8)) {
            // Mix commit lines with the arbitrary ones so the per-commit branches run too.
            let out: String = lines.iter().enumerate().map(|(i, l)| {
                if i % 2 == 0 { format!("{HASH} {l}\n") } else { format!("{l}\n") }
            }).collect();
            parse(&out);
            parse_messages(&out);
        }
    }
}
