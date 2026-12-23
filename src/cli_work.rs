//! `cozzle files replace` and the debugger's breakpoints and watches.

use std::collections::HashSet;

use serde_json::{Value, json};

use super::cli_files::{content_id, inside};
use super::approval::Caller;
use super::commands::{Answer, Args};
use super::*;
use crate::search::{self, Target};

const REPLACE: &str = "files replace <text> <new> [--regex] [--case] [--word] [--include <globs>] [--exclude <globs>]";
const POINTS: &str = "debug breakpoints | break <file>:<line> [--if <condition>|--off] | watch|unwatch <expression>";

/// `<file>:<line>`, the line counted from 1 as editors show it. Returns it counted from 0.
fn place(text: &str) -> Option<(&str, u32)> {
    let (file, line) = text.rsplit_once(':')?;
    let line: u32 = line.parse().ok()?;
    (!file.is_empty()).then_some((file, line.checked_sub(1)?))
}

impl CozzleApp {
    /// Replace in files, as the Search panel does it: files with unsaved edits are left alone. It can write
    /// what other tools trust (settings, hooks, CI files), so the user decides.
    pub(super) fn replace_command(
        &mut self,
        args: &Args,
        (w, t): (usize, usize),
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let (Some(text), Some(with), 4) = (args.word(2), args.word(3), args.words.len()) else {
            return Answer::Now(Err(REPLACE.into()));
        };
        if text.is_empty() {
            return Answer::Now(Err(REPLACE.into()));
        }
        let globs = |flag: &str| args.flags.get(flag).cloned().unwrap_or_default();
        let options = search::Options {
            query: search::Query {
                text: text.to_owned(),
                case: args.has("--case"),
                word: args.has("--word"),
                regex: args.has("--regex"),
            },
            include: globs("--include"),
            exclude: globs("--exclude"),
            ignored: false,
        };
        let (root, with) = (self.workspaces[w].root.clone(), with.to_owned());
        let dirty: HashSet<PathBuf> = self.dirty_files();
        let caller = Caller::now(self.caller_id(Some((w, t))));
        let title = tr_args("app.ask.card_action", &[("agent", &self.asker(caller.tab(), cx))]);
        cx.spawn_in(window, async move |this, cx| {
            let (at, find) = (root.clone(), options.clone());
            let plan = match cx.background_spawn(async move { plan(&at, &find, &dirty) }).await {
                Ok(plan) if !plan.files.is_empty() => plan,
                other => {
                    let nothing = other.map(|p| json!({ "files": [], "unsaved": p.unsaved, "failed": [] }));
                    reply.try_send(nothing).ok();
                    return;
                }
            };
            this.update_in(cx, |this, window, cx| {
                let lines = replace_lines(&root, &options, &with, &plan);
                this.ask_first("files replace".into(), title, lines, caller, reply, window, cx, move |this, reply, window, cx| {
                    let (dirty, reply) = (this.dirty_files(), reply.clone());
                    cx.spawn_in(window, async move |this, cx| {
                        let work = async move { replace(&root, &options, &with, &dirty, &plan) };
                        let done = cx.background_spawn(work).await;
                        this.update_in(cx, |this, window, cx| this.after_replace(window, cx)).ok();
                        reply.try_send(done).ok();
                    })
                    .detach();
                    Answer::Later
                });
            })
            .ok();
        })
        .detach();
        Answer::Later
    }

    /// Breakpoints and watches. The debugged program evaluates a condition and a watch, so adding one is
    /// `debug eval` later on and asks the same way, without the tab's eval grant: that one ends with the
    /// session, these do not.
    pub(super) fn debug_points(
        &mut self,
        args: &Args,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let verb = args.word(1).unwrap_or_default();
        if verb == "breakpoints" {
            return Answer::Now(Ok(self.points_json()));
        }
        let Some((w, _)) = me else {
            return Answer::Now(Err(super::cli_access::NO_TAB.into()));
        };
        let caller = Caller::now(self.caller_id(me));
        let title = tr_args("app.ask.card_debug_eval", &[("agent", &self.asker(caller.tab(), cx))]);
        if verb != "break" {
            let expression = args.rest(2).trim().to_owned();
            if expression.is_empty() {
                return Answer::Now(Err(POINTS.into()));
            }
            if verb == "unwatch" {
                return Answer::Now(match self.debug.watches.iter().position(|w| *w == expression) {
                    Some(i) => {
                        self.debug.watches.remove(i);
                        self.sync_watches();
                        cx.notify();
                        Ok(self.points_json())
                    }
                    None => Err("no such watch; see `cozzle debug breakpoints`".into()),
                });
            }
            let lines = vec!["debug watch".to_owned(), expression.clone()];
            return self.ask_first("debug watch".into(), title, lines, caller, reply.clone(), window, cx, move |this, _, _, cx| {
                if !this.debug.watches.contains(&expression) {
                    this.debug.watches.push(expression);
                    this.sync_watches();
                    cx.notify();
                }
                Answer::Now(Ok(this.points_json()))
            });
        }
        let root = self.workspaces[w].root.clone();
        let condition = args.flags.get("--if").map(|c| c.trim().to_owned());
        let (Some((file, line)), 3) = (args.word(2).and_then(place), args.words.len()) else {
            return Answer::Now(Err(POINTS.into()));
        };
        if condition.as_ref().is_some_and(|c| c.is_empty() || args.has("--off")) {
            return Answer::Now(Err(POINTS.into()));
        }
        let file = match inside(&root, file).map(dunce::canonicalize) {
            Ok(Ok(file)) if file.is_file() => file,
            Ok(_) => return Answer::Now(Err(format!("no file {file} in this workspace"))),
            Err(error) => return Answer::Now(Err(error)),
        };
        if let Some(condition) = condition {
            let at = format!("{}:{}", file.display(), line + 1);
            let lines = vec!["debug break --if".to_owned(), at, condition.clone()];
            return self.ask_first("debug break".into(), title, lines, caller, reply.clone(), window, cx, move |this, _, _, cx| {
                this.debug.breakpoints.lock().unwrap().set_condition(&file, line, &condition);
                this.sync_breakpoints(&file);
                cx.notify();
                Answer::Now(Ok(this.points_json()))
            });
        }
        {
            let mut points = self.debug.breakpoints.lock().unwrap();
            let there = points.lines(&file).any(|(l, _)| l == line);
            if there == args.has("--off") {
                points.toggle(&file, line);
            }
        }
        self.sync_breakpoints(&file);
        cx.notify();
        Answer::Now(Ok(self.points_json()))
    }

    fn points_json(&self) -> Value {
        let points = self.debug.breakpoints.lock().unwrap();
        let points: Vec<Value> = points
            .all()
            .map(|(file, line, b)| json!({ "file": file, "line": line + 1, "if": b.condition, "placed": !b.unverified }))
            .collect();
        json!({ "breakpoints": points, "watches": self.debug.watches })
    }
}

/// The files a replace would write, as the card shows them.
#[derive(PartialEq)]
struct Plan {
    /// Path, matches and content.
    files: Vec<(String, usize, String)>,
    unsaved: Vec<String>,
}

fn plan(root: &std::path::Path, options: &search::Options, dirty: &HashSet<PathBuf>) -> Result<Plan, String> {
    let found = search::search(root, options, || false)?;
    if found.capped {
        return Err("too many matches; nothing changed. Narrow with --include <globs>".into());
    }
    let mut plan = Plan { files: Vec::new(), unsaved: Vec::new() };
    for file in found.files {
        let path = root.join(&file.path);
        let real = dunce::canonicalize(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if dirty.contains(&real) {
            plan.unsaved.push(file.path);
        } else {
            let content = content_id(&path)?;
            plan.files.push((file.path, file.hits.len(), content));
        }
    }
    // The card names every file, so there may be only as many as a person reads.
    const MAX_FILES: usize = 200;
    if plan.files.len() > MAX_FILES {
        return Err(format!("{} files match, at most {MAX_FILES}; narrow with --include <globs>", plan.files.len()));
    }
    // Files that other tools read as settings come first.
    let is_plain = |path: &str| !path.split('/').any(|part| part.starts_with('.'));
    plan.files.sort_by_key(|(path, ..)| (is_plain(path), path.clone()));
    plan.unsaved.sort();
    Ok(plan)
}

fn replace_lines(root: &std::path::Path, options: &search::Options, with: &str, plan: &Plan) -> Vec<String> {
    let query = &options.query;
    let on = [("--regex", query.regex), ("--case", query.case), ("--word", query.word)];
    let on = on.iter().filter(|(_, on)| *on).map(|(name, _)| format!(" {name}")).collect::<String>();
    let total: usize = plan.files.iter().map(|(_, hits, _)| hits).sum();
    let mut lines = vec![
        format!("files replace{on}"),
        root.display().to_string(),
        format!("- {}", query.text),
        format!("+ {with}"),
        tr_args("app.search.summary", &[("n", &total), ("files", &plan.files.len())]),
    ];
    lines.extend(plan.files.iter().map(|(path, hits, _)| format!("{path} ({hits})")));
    lines
}

/// Writes only when the files are still what the card showed.
fn replace(
    root: &std::path::Path,
    options: &search::Options,
    with: &str,
    dirty: &HashSet<PathBuf>,
    seen: &Plan,
) -> Result<Value, String> {
    let regex = search::build_regex(&options.query)?;
    if plan(root, options, dirty)? != *seen {
        return Err("the files changed while the user was asked; nothing changed. Try again".into());
    }
    let (mut files, mut failed) = (Vec::new(), Vec::new());
    for (path, _, content) in &seen.files {
        match search::replace_file(root, path, &regex, with, options.query.regex, Target::All, Some(content)) {
            Ok(count) => files.push(json!({ "path": path, "replaced": count })),
            Err(error) => failed.push(format!("{path} · {error}")),
        }
    }
    Ok(json!({ "files": files, "unsaved": seen.unsaved, "failed": failed }))
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, Repo};
    use super::place;
    use crate::agent_ask::Choice;

    #[test]
    fn a_place_is_a_file_and_a_line_from_one() {
        assert_eq!(place("src/a.rs:3"), Some(("src/a.rs", 2)));
        assert_eq!(place("a:b:1"), Some(("a:b", 0)));
        for wrong in ["a.rs", "a.rs:0", "a.rs:x", ":3", ""] {
            assert_eq!(place(wrong), None, "{wrong}");
        }
    }

    #[gpui_kit::test]
    fn replace_skips_unsaved_files_and_stays_in_the_workspace(cx: &mut TestAppContext) {
        let repo = Repo::new("cli-replace");
        repo.commit("a.txt", "one One\n", "first");
        repo.commit("b.txt", "one\n", "second");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let file = repo.work.join("a.txt");
        let text = || std::fs::read_to_string(&file).expect("reads");
        // Answers the card, if one shows, after `meanwhile`. Returns what it showed.
        let mut run = |words: &[&str], choice: Choice, meanwhile: &dyn Fn()| {
            let rx = app.command_later(cx, Some(tab), words);
            test_ui::settle(cx, app.window);
            let card = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, format!("{:?}", a.ask))));
            if let Some((seq, _)) = &card {
                assert!(rx.try_recv().is_err(), "{words:?} waits");
                meanwhile();
                app.act(cx, |a, _, cx| a.answer_ask(*seq, choice, cx));
                test_ui::settle(cx, app.window);
            }
            (rx.try_recv().expect("answered"), card.map(|(_, shown)| shown))
        };
        let words = ["files", "replace", "one", "two", "--case", "--include", "a.txt"];
        let (out, shown) = run(&words, Choice::Deny, &|| {});
        assert!(out.is_err() && text() == "one One\n");
        let shown = shown.expect("a card");
        assert!(shown.contains("- one") && shown.contains("+ two") && shown.contains("a.txt (1)"), "{shown}");
        // Not what the user saw any more.
        let (out, _) = run(&words, Choice::Allow, &|| std::fs::write(&file, "one one\n").expect("writes"));
        assert!(out.unwrap_err().contains("changed while") && text() == "one one\n");
        std::fs::write(&file, "one One\n").expect("writes");
        let (out, _) = run(&words, Choice::Allow, &|| {});
        assert_eq!(out.expect("replaces")["files"][0]["path"], "a.txt");
        assert_eq!(text(), "two One\n");
        assert_eq!(std::fs::read_to_string(repo.work.join("b.txt")).expect("reads"), "one\n");
        for wrong in [&["files", "replace", "one"][..], &["files", "replace", "", "x"], &["files", "replace", "(", "x", "--regex"]] {
            let (out, card) = run(wrong, Choice::Allow, &|| {});
            assert!(out.is_err() && card.is_none(), "{wrong:?}");
        }
    }

    #[gpui_kit::test]
    fn conditions_and_watches_wait_for_the_user(cx: &mut TestAppContext) {
        let repo = Repo::new("cli-break");
        repo.commit("a.txt", "one\ntwo\n", "first");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        let out = app.command(cx, Some(tab), &["debug", "break", "a.txt:2"]).expect("sets it");
        assert_eq!((&out["breakpoints"][0]["line"], &out["breakpoints"][0]["if"]), (&2.into(), &"".into()));
        for wrong in [&["debug", "break", "../x:1"][..], &["debug", "break", "gone.txt:1"], &["debug", "watch"]] {
            assert!(app.command(cx, Some(tab), wrong).is_err(), "{wrong:?}");
        }
        for (words, choice) in [
            (&["debug", "break", "a.txt:2", "--if", "x()"][..], Choice::Deny),
            (&["debug", "watch", "x()"], Choice::Deny),
            (&["debug", "break", "a.txt:2", "--if", "x()"], Choice::Allow),
            (&["debug", "watch", "x()"], Choice::Allow),
        ] {
            let rx = app.command_later(cx, Some(tab), words);
            assert!(rx.try_recv().is_err(), "{words:?} waits");
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
            app.act(cx, |a, _, cx| a.answer_ask(seq, choice.clone(), cx));
            test_ui::settle(cx, app.window);
            assert_eq!(rx.try_recv().expect("answered").is_ok(), choice == Choice::Allow, "{words:?}");
        }
        let out = app.command(cx, Some(tab), &["debug", "breakpoints"]).expect("lists");
        assert_eq!((&out["breakpoints"][0]["if"], &out["watches"][0]), (&"x()".into(), &"x()".into()));
        app.command(cx, Some(tab), &["debug", "unwatch", "x()"]).expect("removes");
        let out = app.command(cx, Some(tab), &["debug", "break", "a.txt:2", "--off"]).expect("removes");
        assert_eq!(out["breakpoints"].as_array().map(Vec::len), Some(0));
    }
}
