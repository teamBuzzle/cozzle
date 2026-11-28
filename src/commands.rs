//! Cozzle CLI 명령 처리. `agent_guide.md`에 적힌 명령과 짝이다.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::browser::Device;
use crate::ipc::{Reply, Request};

/// 값을 받는 옵션. 나머지 `--무엇`은 켜고 끄는 옵션이다.
const VALUE_FLAGS: &[&str] = &[
    "--tab",
    "--cwd",
    "--name",
    "--run",
    "--timeout",
    "--lines",
    "--max",
    "--limit",
    "--color",
    "--label",
    "--line",
    "--direction",
    "--repo",
];

struct Args {
    words: Vec<String>,
    flags: HashMap<String, String>,
}

impl Args {
    fn parse(raw: &[String]) -> Self {
        let mut words = Vec::new();
        let mut flags = HashMap::new();
        let mut iter = raw.iter();
        while let Some(arg) = iter.next() {
            if VALUE_FLAGS.contains(&arg.as_str()) {
                flags.insert(arg.clone(), iter.next().cloned().unwrap_or_default());
            } else if arg.starts_with("--") && arg.len() > 2 {
                flags.insert(arg.clone(), String::new());
            } else {
                words.push(arg.clone());
            }
        }
        Self { words, flags }
    }

    fn word(&self, i: usize) -> Option<&str> {
        self.words.get(i).map(String::as_str)
    }

    /// i번째부터 끝까지 이어 붙인 글. 따옴표 없이 쓴 문장도 받는다.
    fn rest(&self, i: usize) -> String {
        self.words.get(i..).map(|w| w.join(" ")).unwrap_or_default()
    }

    fn has(&self, flag: &str) -> bool {
        self.flags.contains_key(flag)
    }

    fn number(&self, flag: &str, default: u64) -> u64 {
        self.flags
            .get(flag)
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    }
}

/// 바로 답하거나, 웹뷰처럼 늦게 답하는 일이면 나중에 `reply`로 보낸다.
enum Answer {
    Now(Result<Value, String>),
    Later,
}

fn kind_name(kind: TabKind) -> &'static str {
    match kind {
        TabKind::Shell => "terminal",
        TabKind::Browser => "browser",
        TabKind::Graph => "graph",
        TabKind::Editor => "editor",
        TabKind::Subagent => "subagent",
    }
}

fn parse_kind(name: &str) -> Option<TabKind> {
    Some(match name {
        "terminal" | "shell" | "터미널" => TabKind::Shell,
        "browser" | "브라우저" => TabKind::Browser,
        "graph" | "git" | "그래프" => TabKind::Graph,
        _ => return None,
    })
}

/// `--direction right|down`. 없으면 오른쪽.
fn split_down(args: &Args) -> Result<bool, String> {
    match args.flags.get("--direction").map(String::as_str) {
        None | Some("right" | "오른쪽") => Ok(false),
        Some("down" | "아래") => Ok(true),
        Some(other) => Err(format!("--direction은 right나 down입니다: {other}")),
    }
}

fn parse_panel(name: &str) -> Option<Panel> {
    Some(match name {
        "files" | "파일" => Panel::Files,
        "scm" | "git" | "source-control" | "소스" => Panel::SourceControl,
        "search" | "검색" => Panel::Search,
        "agent" | "에이전트" | "sessions" | "세션" => Panel::Agent,
        "notifications" | "알림" => Panel::Notifications,
        "settings" | "설정" => Panel::Settings,
        _ => return None,
    })
}

/// 웹뷰가 돌려준 JSON 글을 값으로 바꾼다. `{ok:false,error}`는 오류다.
fn interpret(text: &str) -> Result<Value, String> {
    let value: Value =
        serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned()));
    if value.get("ok") == Some(&Value::Bool(false)) {
        return Err(value["error"]
            .as_str()
            .unwrap_or("페이지에서 실패했습니다")
            .to_owned());
    }
    if let Some(error) = value
        .get("error")
        .and_then(Value::as_str)
        .filter(|_| value.as_object().is_some_and(|o| o.len() == 1))
    {
        return Err(error.to_owned());
    }
    Ok(value)
}

/// `window.__cozzle.이름(인자…)`를 부르는 스크립트.
fn runtime_call(name: &str, args: &[Value]) -> String {
    let args: Vec<String> = args.iter().map(Value::to_string).collect();
    format!(
        "(window.__cozzle ? window.__cozzle.{name}({}) : {{ok:false,error:'Cozzle 런타임이 없는 페이지입니다(about: 등)'}})",
        args.join(",")
    )
}

/// `browser draw` 인자를 런타임의 도형 설명으로 바꾼다.
fn draw_spec(args: &Args) -> Result<Value, String> {
    const USAGE: &str = "draw <rect|ellipse|highlight> <x> <y> <w> <h> | draw <box|highlight> <ref|css> | draw <arrow|line> <x1> <y1> <x2> <y2> | draw text <x> <y> <글자> | draw clear  [--color #f00] [--label 글자]";
    let shape = args.word(2).ok_or(USAGE)?;
    let number = |i: usize| -> Result<f64, String> {
        args.word(i)
            .and_then(|w| w.parse().ok())
            .ok_or_else(|| USAGE.to_owned())
    };
    let mut spec = json!({ "shape": shape });
    match shape {
        "clear" => {}
        "rect" | "ellipse" | "highlight" | "box"
            if args.word(3).is_some_and(|w| w.parse::<f64>().is_err()) =>
        {
            spec["target"] = json!(args.word(3));
        }
        "rect" | "ellipse" | "highlight" | "box" => {
            spec["x"] = json!(number(3)?);
            spec["y"] = json!(number(4)?);
            spec["w"] = json!(number(5)?);
            spec["h"] = json!(number(6)?);
        }
        "arrow" | "line" => {
            spec["x1"] = json!(number(3)?);
            spec["y1"] = json!(number(4)?);
            spec["x2"] = json!(number(5)?);
            spec["y2"] = json!(number(6)?);
        }
        "text" => {
            spec["x"] = json!(number(3)?);
            spec["y"] = json!(number(4)?);
            spec["text"] = json!(args.rest(5));
        }
        _ => return Err(USAGE.to_owned()),
    }
    if let Some(color) = args.flags.get("--color") {
        spec["color"] = json!(color);
    }
    if let Some(label) = args.flags.get("--label") {
        spec["label"] = json!(label);
    }
    Ok(spec)
}

impl CozzleApp {
    pub(super) fn handle_command(
        &mut self,
        request: Request,
        reply: Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let args = Args::parse(&request.args);
        self.sync_split();
        let caller = request.tab.and_then(|id| self.find_tab(id));
        let answer = match args.word(0) {
            Some("status") => Answer::Now(Ok(self.status_json(cx))),
            Some("tab") => self.tab_command(&args, caller, window, cx),
            Some("workspace") => Answer::Now(self.workspace_command(&args, window, cx)),
            Some("browser") => self.browser_command(&args, caller, reply.clone(), window, cx),
            Some("open") => Answer::Now(match args.word(1) {
                Some(file) => {
                    let line = args.flags.get("--line").and_then(|n| n.parse().ok());
                    self.open_file(Path::new(file), line, false, window, cx)
                        .map(|id| json!({ "id": id, "kind": "editor" }))
                }
                None => Err("open <파일> [--line N]".into()),
            }),
            Some("agents") => Answer::Now(
                self.resolve_tab(args.word(1), caller)
                    .map(|(w, t)| self.subagents_json(w, t, cx)),
            ),
            Some("search") => Answer::Now(self.search_command(&args, caller)),
            Some("git") => Answer::Now(self.git_command(&args, caller)),
            Some("panel") => Answer::Now(match args.word(1).and_then(parse_panel) {
                Some(panel) => {
                    // 예전 이름 `sessions`는 에이전트 패널의 세션 탭으로 간다.
                    if matches!(args.word(1), Some("sessions" | "세션")) {
                        self.agent_tab = AgentTab::Sessions;
                    }
                    self.jump_panel(panel, cx);
                    Ok(json!({ "panel": args.word(1) }))
                }
                None => Err("panel <files|scm|search|agent|notifications|settings>".into()),
            }),
            Some("agent") => Answer::Now(match args.word(1) {
                Some("config") => {
                    let root = self.workspaces[self.caller_workspace(caller)].root.clone();
                    let items: Vec<Value> = crate::agent_config::load(&root)
                        .iter()
                        .map(crate::agent_config::Item::to_json)
                        .collect();
                    Ok(Value::Array(items))
                }
                _ => Err("agent config".into()),
            }),
            Some("notify") => Answer::Now(match args.word(1) {
                Some(title) => {
                    let tab = caller.map(|(w, t)| self.workspaces[w].tabs[t].id);
                    self.alert_at(tab, title, args.rest(2), false);
                    cx.notify();
                    Ok(Value::Null)
                }
                None => Err("notify <제목> [내용]".into()),
            }),
            Some(other) => Answer::Now(Err(format!(
                "모르는 명령입니다: {other}. `cozzle guide`를 보세요"
            ))),
            None => Answer::Now(Err("명령이 없습니다. `cozzle guide`를 보세요".into())),
        };
        if let Answer::Now(result) = answer {
            reply.try_send(result).ok();
        }
        cx.notify();
    }

    fn caller_workspace(&self, caller: Option<(usize, usize)>) -> usize {
        caller.map_or(self.active_workspace, |(w, _)| w)
    }

    fn tab_json(&self, w: usize, t: usize, cx: &App) -> Value {
        let tab = &self.workspaces[w].tabs[t];
        json!({
            "id": tab.id,
            "workspace": w + 1,
            "kind": kind_name(tab.kind),
            "title": tab_label(tab, cx).to_string(),
            "cwd": tab.cwd.display().to_string(),
            "active": w == self.active_workspace && t == self.active_tab,
            "visible": self.visibility(w, t),
            // 나눠 보면 탭이 든 칸: 1은 왼쪽(위), 2는 오른쪽(아래). 나누지 않았으면 null.
            "pane": self.pane_of(w, t).map(|pane| pane + 1),
        })
    }

    fn status_json(&self, cx: &App) -> Value {
        let workspaces: Vec<Value> = self
            .workspaces
            .iter()
            .enumerate()
            .map(|(w, ws)| {
                json!({
                    "number": w + 1,
                    "name": ws.name,
                    "root": ws.root.display().to_string(),
                    "active": w == self.active_workspace,
                    "tabs": (0..ws.tabs.len()).map(|t| self.tab_json(w, t, cx)).collect::<Vec<_>>(),
                })
            })
            .collect();
        json!({ "workspaces": workspaces })
    }

    /// `self`나 탭 id를 탭 자리로 바꾼다.
    fn resolve_tab(
        &self,
        word: Option<&str>,
        caller: Option<(usize, usize)>,
    ) -> Result<(usize, usize), String> {
        match word {
            Some("self") | None => {
                caller.ok_or_else(|| "이 터미널 탭을 찾지 못했습니다".to_owned())
            }
            Some(id) => id
                .parse()
                .ok()
                .and_then(|id| self.find_tab(id))
                .ok_or_else(|| format!("탭을 찾지 못했습니다: {id}")),
        }
    }

    fn tab_command(
        &mut self,
        args: &Args,
        caller: Option<(usize, usize)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let result = match args.word(1) {
            Some("list") | None => Ok(Value::Array(
                self.workspaces
                    .iter()
                    .enumerate()
                    .flat_map(|(w, ws)| (0..ws.tabs.len()).map(move |t| (w, t)))
                    .map(|(w, t)| self.tab_json(w, t, cx))
                    .collect(),
            )),
            Some("new") => match args.word(2).map_or(Some(TabKind::Shell), parse_kind) {
                None => Err("tab new <terminal|browser|graph>".into()),
                Some(kind) => {
                    let w = self.caller_workspace(caller);
                    if let Some(t) = self.reusable_tab(w, kind, args, cx) {
                        return Answer::Now(self.show_tab(w, t, true, args, window, cx));
                    }
                    let cwd = args
                        .flags
                        .get("--cwd")
                        .map(PathBuf::from)
                        .unwrap_or_else(|| self.workspaces[w].root.clone());
                    let mut tab = crate::workspace::Tab::new(kind, cwd);
                    tab.title = args.flags.get("--name").cloned();
                    tab.startup = args.flags.get("--run").map(|c| format!("{c}\n"));
                    self.workspaces[w].tabs.push(tab);
                    let t = self.workspaces[w].tabs.len() - 1;
                    // 사용자가 보지 않는 탭이어도 바로 돌게 만든다.
                    self.make_terminal(w, t, window, cx);
                    self.make_browser(w, t, window, cx);
                    self.show_tab(w, t, false, args, window, cx)
                }
            },
            Some(op @ ("run" | "send")) => {
                self.resolve_tab(args.word(2), caller).and_then(|(w, t)| {
                    let terminal = self.workspaces[w].tabs[t]
                        .terminal
                        .clone()
                        .ok_or("터미널 탭이 아닙니다")?;
                    let mut text = args.rest(3);
                    if op == "run" || args.has("--enter") {
                        text.push('\r');
                    }
                    terminal.update(cx, |state, cx| state.send_text(text, cx));
                    Ok(Value::Null)
                })
            }
            Some("read") => self.resolve_tab(args.word(2), caller).and_then(|(w, t)| {
                let terminal = self.workspaces[w].tabs[t]
                    .terminal
                    .clone()
                    .ok_or("터미널 탭이 아닙니다")?;
                let text = terminal.read(cx).frame().text();
                // 화면 아래 빈 줄은 세지 않는다.
                let lines: Vec<&str> = text.trim_end().lines().collect();
                let keep = args.number("--lines", 40) as usize;
                let tail = lines[lines.len().saturating_sub(keep)..].join("\n");
                Ok(Value::String(tail.trim_end().to_owned()))
            }),
            Some("select") => self.resolve_tab(args.word(2), caller).map(|(w, t)| {
                self.select_tab(w, t);
                self.focus_active(window, cx);
                Value::Null
            }),
            Some("close") => self.resolve_tab(args.word(2), caller).map(|(w, t)| {
                let id = self.workspaces[w].tabs[t].id;
                if let Some(browser) = &self.workspaces[w].tabs[t].browser {
                    browser.update(cx, |b, cx| b.set_shown(false, cx));
                }
                self.close_tabs(w, |_, tab| tab == id);
                Value::Null
            }),
            Some("split") => match (args.word(2), split_down(args)) {
                (_, Err(error)) => Err(error),
                (None, _) => Err("tab split <id> [--direction right|down]".into()),
                (Some(_), Ok(down)) => self.resolve_tab(args.word(2), caller).and_then(|(w, t)| {
                    let id = self.workspaces[w].tabs[t].id;
                    self.split_with(id, down)?;
                    let (w, t) = self.find_tab(id).unwrap_or((w, t));
                    Ok(self.tab_json(w, t, cx))
                }),
            },
            Some("unsplit") => {
                self.split = None;
                Ok(Value::Null)
            }
            Some("rename") => self.resolve_tab(args.word(2), caller).map(|(w, t)| {
                let name = args.rest(3);
                self.workspaces[w].tabs[t].title = (!name.is_empty()).then_some(name);
                Value::Null
            }),
            Some(other) => Err(format!("모르는 tab 명령입니다: {other}")),
        };
        Answer::Now(result)
    }

    /// `tab new`이 다시 쓸 탭. `--name`이 같고 종류가 같은 탭이며, 터미널은 셸이 놀고 있어야 한다.
    /// `--new`면 다시 쓰지 않는다.
    fn reusable_tab(&self, w: usize, kind: TabKind, args: &Args, cx: &App) -> Option<usize> {
        let name = args.flags.get("--name")?;
        if args.has("--new") {
            return None;
        }
        self.workspaces[w].tabs.iter().position(|tab| {
            tab.kind == kind
                && tab.title.as_ref() == Some(name)
                && (kind != TabKind::Shell
                    || match &tab.terminal {
                        Some(terminal) => {
                            terminal.read(cx).foreground().is_some_and(|p| p.is_shell())
                        }
                        // 아직 셸을 띄우지 않은 탭은 이어서 열 명령이 없을 때만 쓴다.
                        None => tab.startup.is_none(),
                    })
        })
    }

    /// `tab new`이 만들거나 다시 쓴 탭에 `--run`·`--split`·`--focus`를 적용하고 답을 만든다.
    fn show_tab(
        &mut self,
        w: usize,
        t: usize,
        reused: bool,
        args: &Args,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let id = self.workspaces[w].tabs[t].id;
        if reused && let Some(command) = args.flags.get("--run") {
            self.make_terminal(w, t, window, cx);
            if let Some(terminal) = self.workspaces[w].tabs[t].terminal.clone() {
                let text = format!("{command}\r");
                terminal.update(cx, |state, cx| state.send_text(text, cx));
            }
        }
        let mut note = None;
        if args.has("--split") {
            note = split_down(args)
                .and_then(|down| self.split_with(id, down))
                .err();
        } else if args.has("--focus") {
            self.select_tab(w, t);
            self.focus_active(window, cx);
        }
        self.sync_split();
        // 나누면 칸 순서에 맞춰 탭 자리가 바뀐다.
        let (w, t) = self.find_tab(id).unwrap_or((w, t));
        let mut answer = json!({
            "id": id,
            "kind": kind_name(self.workspaces[w].tabs[t].kind),
            "reused": reused,
            "visible": self.visibility(w, t),
            "pane": self.pane_of(w, t).map(|pane| pane + 1),
        });
        if let Some(note) = note {
            answer["split_error"] = json!(note);
        }
        Ok(answer)
    }

    fn workspace_command(
        &mut self,
        args: &Args,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let number = |i: usize| {
            args.word(i)
                .and_then(|n| n.parse::<usize>().ok())
                .filter(|n| *n >= 1 && *n <= self.workspaces.len())
                .map(|n| n - 1)
                .ok_or_else(|| "워크스페이스 번호가 맞지 않습니다 (1부터)".to_owned())
        };
        match args.word(1) {
            Some("list") | None => Ok(Value::Array(
                self.workspaces
                    .iter()
                    .enumerate()
                    .map(|(w, ws)| json!({ "number": w + 1, "name": ws.name, "root": ws.root.display().to_string(), "tabs": ws.tabs.len(), "active": w == self.active_workspace }))
                    .collect(),
            )),
            Some("open") => {
                let path = PathBuf::from(args.rest(2));
                let root = path.canonicalize().map_err(|e| format!("폴더를 열지 못했습니다: {e}"))?;
                if !root.is_dir() {
                    return Err("폴더가 아닙니다".into());
                }
                self.workspaces.push(Workspace::open(root));
                self.select_tab(self.workspaces.len() - 1, 0);
                self.reload_sessions(cx);
                Ok(json!({ "number": self.workspaces.len() }))
            }
            Some("select") => number(2).map(|w| {
                self.select_tab(w, 0);
                self.focus_active(window, cx);
                Value::Null
            }),
            Some("close") => number(2).map(|w| {
                self.remove_workspace(w, cx);
                Value::Null
            }),
            Some(other) => Err(format!("모르는 workspace 명령입니다: {other}")),
        }
    }

    fn search_command(&self, args: &Args, caller: Option<(usize, usize)>) -> Result<Value, String> {
        let query = args.rest(1);
        if query.is_empty() {
            return Err("search <검색어>".into());
        }
        let root = &self.workspaces[self.caller_workspace(caller)].root;
        let hits = ws_git::search(root, &query)?;
        Ok(Value::Array(
            hits.into_iter()
                .map(|h| json!({ "path": h.path, "line": h.line, "text": h.text }))
                .collect(),
        ))
    }

    fn git_command(
        &mut self,
        args: &Args,
        caller: Option<(usize, usize)>,
    ) -> Result<Value, String> {
        let w = self.caller_workspace(caller);
        let root = self.workspaces[w].root.clone();
        let picked = args.flags.get("--repo").map(|r| r.trim_end_matches('/'));
        match args.word(1) {
            Some("status") | None => {
                self.workspaces[w].refresh_git();
                let repos = &self.workspaces[w].repos;
                if let Some(rel) = picked
                    && !repos.iter().any(|r| r.rel == rel)
                {
                    return Err(not_a_repo(rel, repos.iter().map(|r| r.rel.as_str())));
                }
                Ok(Value::Array(
                    repos
                        .iter()
                        .filter(|r| picked.is_none_or(|rel| r.rel == rel))
                        .map(|r| {
                            json!({
                                "repo": r.rel,
                                "branch": r.branch,
                                "ahead": r.ahead,
                                "behind": r.behind,
                                "changes": r.changes.iter()
                                    .map(|c| json!({ "path": c.path, "change": c.label() }))
                                    .collect::<Vec<_>>(),
                            })
                        })
                        .collect(),
                ))
            }
            Some("log") => {
                let limit = args.number("--limit", 20) as usize;
                let repos = ws_git::find_repos(&root);
                let rels: Vec<String> = repos.iter().map(|r| ws_git::rel_path(&root, r)).collect();
                let at = match picked {
                    Some(rel) => rels
                        .iter()
                        .position(|r| r == rel)
                        .ok_or_else(|| not_a_repo(rel, rels.iter().map(String::as_str)))?,
                    None if repos.len() == 1 => 0,
                    None if repos.is_empty() => return Err("Git 저장소가 없습니다".into()),
                    None => {
                        return Err(format!(
                            "워크스페이스가 Git 저장소가 아닙니다. --repo <상대경로>로 고르세요: {}",
                            rels.join(", ")
                        ));
                    }
                };
                let commits = graph::load(&repos[at])?;
                Ok(Value::Array(
                    commits
                        .into_iter()
                        .take(limit)
                        .map(|c| {
                            json!({
                                "hash": c.hash.chars().take(7).collect::<String>(),
                                "subject": c.subject,
                                "author": c.author,
                                "when": c.when,
                                "refs": c.refs.join(", "),
                            })
                        })
                        .collect(),
                ))
            }
            Some(other) => Err(format!("모르는 git 명령입니다: {other}")),
        }
    }

    /// 명령이 다룰 브라우저 탭. `--tab`, 부른 워크스페이스에서 보고 있는 브라우저, 그 워크스페이스의 마지막 브라우저 순.
    fn target_browser(
        &self,
        args: &Args,
        caller: Option<(usize, usize)>,
    ) -> Option<(usize, usize)> {
        if let Some(id) = args.flags.get("--tab") {
            return id.parse().ok().and_then(|id| self.find_tab(id));
        }
        let w = self.caller_workspace(caller);
        let tabs = &self.workspaces[w].tabs;
        if let Some(name) = args.flags.get("--name") {
            return tabs
                .iter()
                .position(|t| t.kind == TabKind::Browser && t.title.as_ref() == Some(name))
                .map(|t| (w, t));
        }
        if w == self.active_workspace
            && tabs
                .get(self.active_tab)
                .is_some_and(|t| t.kind == TabKind::Browser)
        {
            return Some((w, self.active_tab));
        }
        tabs.iter()
            .rposition(|t| t.kind == TabKind::Browser)
            .map(|t| (w, t))
    }

    fn browser_command(
        &mut self,
        args: &Args,
        caller: Option<(usize, usize)>,
        reply: Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let op = args.word(1).unwrap_or("info");
        // 설치한 확장·사용자 스크립트 목록. 브라우저 탭이 없어도 된다. 설치는 사용자만 한다.
        if op == "extensions" {
            return Answer::Now(Ok(crate::extensions::list_json()));
        }
        // open은 대상 브라우저 탭을 다시 쓰고, 없거나 `--new`면 새로 만든다.
        let target = if op == "open" && args.has("--new") {
            None
        } else {
            self.target_browser(args, caller)
        };
        let place = match target {
            Some(place) => place,
            None if op == "open" => {
                let w = self.caller_workspace(caller);
                let mut tab =
                    crate::workspace::Tab::new(TabKind::Browser, self.workspaces[w].root.clone());
                tab.title = args.flags.get("--name").cloned();
                self.workspaces[w].tabs.push(tab);
                (w, self.workspaces[w].tabs.len() - 1)
            }
            None => {
                return Answer::Now(Err(
                    "브라우저 탭이 없습니다. `cozzle browser open <url>`로 여세요".into(),
                ));
            }
        };
        let Some(browser) = self.make_browser(place.0, place.1, window, cx) else {
            return Answer::Now(Err("브라우저를 만들지 못했습니다".into()));
        };
        let tab_id = self.workspaces[place.0].tabs[place.1].id;
        if args.has("--split") {
            if let Err(error) = split_down(args).and_then(|down| self.split_with(tab_id, down)) {
                return Answer::Now(Err(error));
            }
        } else if args.has("--focus") {
            self.select_tab(place.0, place.1);
        }
        let timeout = args.number("--timeout", 15_000);
        let call = |name: &str, values: &[Value]| runtime_call(name, values);
        let eval = |js: String, this: &mut Self, cx: &mut Context<Self>| {
            this.eval_reply(&browser, js, timeout, reply.clone(), cx);
            Answer::Later
        };
        match op {
            "open" | "goto" => {
                let url = args.rest(2);
                if url.is_empty() {
                    return Answer::Now(Err("browser open <url>".into()));
                }
                browser.update(cx, |b, cx| b.navigate(&url, window, cx));
                self.wait_reply(
                    &browser,
                    "document.readyState === 'complete' && location.href !== 'about:blank'".into(),
                    timeout,
                    true,
                    tab_id,
                    reply,
                    cx,
                );
                Answer::Later
            }
            "info" => Answer::Now(Ok(json!({
                "tab": tab_id,
                "url": browser.read(cx).url(cx),
                "title": browser.read(cx).title().unwrap_or_default(),
                "device": browser.read(cx).device().name(),
            }))),
            "back" => {
                browser.update(cx, |b, cx| b.back(cx));
                Answer::Now(Ok(Value::Null))
            }
            "forward" => {
                browser.update(cx, |b, cx| b.forward(cx));
                Answer::Now(Ok(Value::Null))
            }
            "reload" => {
                browser.read(cx).reload(cx);
                Answer::Now(Ok(Value::Null))
            }
            "device" => match args.word(2).and_then(Device::parse) {
                Some(device) => {
                    browser.update(cx, |b, cx| b.set_device(device, cx));
                    Answer::Now(Ok(json!({ "device": device.name() })))
                }
                None => Answer::Now(Err("device <fit|mobile|tablet|pc|tv>".into())),
            },
            "devtools" => {
                browser.read(cx).open_devtools(cx);
                Answer::Now(Ok(Value::Null))
            }
            "cookies" => Answer::Now(Ok(browser.read(cx).cookies(cx))),
            "snapshot" => eval(
                call("snapshot", &[json!(args.number("--limit", 300))]),
                self,
                cx,
            ),
            "text" => eval(call("text", &[json!(args.number("--max", 8000))]), self, cx),
            "html" => eval(
                call(
                    "html",
                    &[
                        args.word(2).map_or(Value::Null, |s| json!(s)),
                        json!(args.number("--max", 20_000)),
                    ],
                ),
                self,
                cx,
            ),
            "click" => match args.word(2) {
                Some(target) => eval(call("click", &[json!(target)]), self, cx),
                None => Answer::Now(Err("click <ref|css>".into())),
            },
            "fill" => match args.word(2) {
                Some(target) => eval(
                    call("fill", &[json!(target), json!(args.rest(3))]),
                    self,
                    cx,
                ),
                None => Answer::Now(Err("fill <ref|css> <text>".into())),
            },
            "press" => eval(
                call("press", &[json!(args.word(2).unwrap_or("Enter"))]),
                self,
                cx,
            ),
            "scroll" => eval(
                call("scroll", &[json!(args.word(2).unwrap_or("down"))]),
                self,
                cx,
            ),
            "console" => eval(call("logs", &[json!(args.has("--clear"))]), self, cx),
            "network" => eval(call("net", &[json!(args.has("--clear"))]), self, cx),
            "storage" => eval(call("storage", &[]), self, cx),
            "perf" => eval(call("perf", &[]), self, cx),
            "eval" => eval(args.rest(2), self, cx),
            "draw" => match draw_spec(args) {
                Ok(spec) => eval(call("draw", &[spec]), self, cx),
                Err(error) => Answer::Now(Err(error)),
            },
            "wait" => match args.word(2) {
                Some(target) => {
                    let js = call("exists", &[json!(args.rest(2))]);
                    let _ = target;
                    self.wait_reply(&browser, js, timeout, false, tab_id, reply, cx);
                    Answer::Later
                }
                None => Answer::Now(Err("wait <css|text:글자>".into())),
            },
            other => Answer::Now(Err(format!("모르는 browser 명령입니다: {other}"))),
        }
    }

    /// 스크립트를 한 번 돌려 결과를 답한다.
    fn eval_reply(
        &self,
        browser: &Entity<Browser>,
        js: String,
        timeout: u64,
        reply: Reply,
        cx: &mut Context<Self>,
    ) {
        let answer = browser.read(cx).eval(&js, cx);
        cx.spawn(async move |_, cx| {
            let timer = cx
                .background_executor()
                .timer(Duration::from_millis(timeout));
            let text = smol::future::or(async { answer.recv().await.ok() }, async {
                timer.await;
                None
            })
            .await;
            let result = text.map_or_else(
                || Err("페이지가 응답하지 않았습니다(시간 초과)".to_owned()),
                |t| interpret(&t),
            );
            reply.try_send(result).ok();
        })
        .detach();
    }

    /// 조건 스크립트가 참이 될 때까지 0.25초마다 확인한다. `info`면 끝난 뒤 주소·제목을 답한다.
    #[allow(clippy::too_many_arguments)]
    fn wait_reply(
        &self,
        browser: &Entity<Browser>,
        condition: String,
        timeout: u64,
        info: bool,
        tab_id: usize,
        reply: Reply,
        cx: &mut Context<Self>,
    ) {
        let browser = browser.clone();
        cx.spawn(async move |_, cx| {
            let started = std::time::Instant::now();
            loop {
                let answer = cx.update(|cx| browser.read(cx).eval(&condition, cx));
                let done = answer.recv().await.ok().is_some_and(|t| t.trim() == "true");
                if done || started.elapsed() > Duration::from_millis(timeout) {
                    let result = if info || done {
                        Ok(cx.update(|cx| {
                            json!({
                                "tab": tab_id,
                                "ok": done,
                                "url": browser.read(cx).url(cx),
                                "title": browser.read(cx).title().unwrap_or_default(),
                            })
                        }))
                    } else {
                        Err(format!("{}ms 안에 나타나지 않았습니다", timeout))
                    };
                    reply.try_send(result).ok();
                    return;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(250))
                    .await;
            }
        })
        .detach();
    }
}

/// `--repo`로 고른 경로가 워크스페이스의 저장소가 아닐 때의 안내.
fn not_a_repo<'a>(rel: &str, rels: impl Iterator<Item = &'a str>) -> String {
    format!(
        "{rel}: 워크스페이스의 Git 저장소가 아닙니다. 고를 수 있는 것: {}",
        rels.collect::<Vec<_>>().join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::{Args, interpret};
    use serde_json::json;

    #[test]
    fn parses_args_and_flags() {
        let raw: Vec<String> = ["tab", "new", "terminal", "--cwd", "/tmp", "--focus"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let args = Args::parse(&raw);
        assert_eq!(args.words, vec!["tab", "new", "terminal"]);
        assert_eq!(args.flags.get("--cwd").map(String::as_str), Some("/tmp"));
        assert!(args.has("--focus"));
    }

    #[test]
    fn interprets_page_results() {
        assert_eq!(interpret("\"hi\"").unwrap(), json!("hi"));
        assert!(interpret(r#"{"ok":false,"error":"x"}"#).is_err());
        assert_eq!(
            interpret(r#"{"ok":true,"clicked":"e1"}"#).unwrap()["clicked"],
            "e1"
        );
    }
}
