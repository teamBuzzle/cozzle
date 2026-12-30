//! 탭에서 도는 Claude Code의 작업 상태(작업 중·입력 대기).
//!
//! Claude Code는 `<설정 폴더>/sessions/<pid>.json`의 `status`(`busy`·`waiting`·`idle`·`shell`)와
//! `waitingFor`(예: `input needed`)를 갱신한다. 이 파일이 없는 판(예: `--resume`으로 연 세션)도 있어,
//! cozzle이 붙인 훅(`cozzle agent-hook`)이 남기는 `<상태 폴더>/<세션 id>.state`를 함께 읽는다.
//! 둘 다 없는 탭(훅을 붙이기 전에 띄운 Claude Code, Codex)은 터미널 출력이 이어지는지로 작업 중을 가늠한다.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::i18n::{tr, tr_args};
use crate::sessions;

/// 입력 대기로 바뀐 뒤 알림을 띄우기까지 기다리는 시간.
/// 그사이 Claude Code가 터미널 알림을 직접 보내면 겹치지 않게 그쪽만 둔다.
const SETTLE: Duration = Duration::from_millis(1500);

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    Busy,
    /// 사용자의 답을 기다린다. 무엇을 기다리는지 적혀 있으면 함께 둔다.
    /// `asks`는 권한·질문처럼 정말 답해야 하는 대기인지다. 이때만 입력 대기 알림을 띄운다.
    Waiting {
        what: Option<String>,
        asks: bool,
    },
    /// The turn is over and only background work goes on (`Report::tasks`).
    Background,
}

impl State {
    /// The agent itself is in a turn, or waits for the user in one.
    pub fn in_turn(&self) -> bool {
        !matches!(self, Self::Background)
    }
}

/// Background work of a session: a command, a monitor, a subagent.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub id: String,
    pub title: String,
    /// `type` in the `Stop` hook (`shell`, `monitor`, `subagent`, `workflow`, `teammate`). OSC 7501 does not tell it.
    pub kind: Option<String>,
    pub command: Option<String>,
    /// When cozzle first heard of it (ms).
    pub since: u64,
}

impl Task {
    /// Claude Code lists a teammate for as long as it is in the team, also when it only waits. The teammate has
    /// a row, or a tab, of its own that tells its state.
    fn is_teammate(&self) -> bool {
        self.is_kind(&["teammate"], 't')
    }

    /// A command or monitor. Those alone never keep the session file `busy`.
    fn is_command(&self) -> bool {
        self.is_kind(&["shell", "monitor"], 'b')
    }

    /// Until the first `Stop` hook names its kind, only the id tells it: a letter and 8 more characters (measured
    /// with 2.1.358: `b` command or monitor, `t` teammate, `w` workflow; a subagent has `a` and 16).
    fn is_kind(&self, kinds: &[&str], letter: char) -> bool {
        match self.kind.as_deref() {
            Some(kind) => kinds.contains(&kind),
            None => self.id.len() == 9 && self.id.starts_with(letter),
        }
    }

    /// Subagents have rows of their own, from their records.
    #[allow(dead_code)] // Only the app uses it.
    pub fn is_subagent(&self) -> bool {
        self.kind.as_deref() == Some("subagent")
    }
}

/// 탭 하나의 Claude Code에서 읽은 것.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// 알린 상태. 바깥 None은 알린 것이 없음, 안쪽 None은 쉬는 중.
    pub state: Option<Option<State>>,
    /// cozzle 훅이 붙어 상태를 알리는지. 붙었으면 터미널 알림(OSC 9/777)은 훅과 같은 일이라 버린다.
    pub hooked: bool,
    /// The state came from the agent's own OSC 7501 report (`from_program_status`), so it is exact
    /// even for an agent without hooks.
    pub exact: bool,
    /// 마지막으로 끝난 차례(`Stop` 훅).
    pub finished: Option<Finished>,
    /// What Claude Code's own session file says. None: there is no file, or it is another agent.
    pub session: Option<Session>,
    /// The agent stopped on an error (OSC 7501 `error`).
    pub failed: bool,
    /// The hooks told the end of the last turn, and no new one since.
    pub over: bool,
    /// Only the transcript told that end, so no `Stop` hook listed what is left.
    pub stop_lost: bool,
    /// The background work that is left.
    pub tasks: Vec<Task>,
    /// What the last `Stop` hook listed, also when another turn has started since.
    pub listed: Vec<Task>,
    /// The last hook came right before a tool. The prompt of the tool can be up, which a hook tells later.
    pub before_tool: bool,
}

/// How long the title says that Claude Code rests before the ring goes. The hook of a new prompt comes a moment
/// before the title changes.
const TITLE_SETTLE: Duration = Duration::from_millis(1500);
/// The same after a hook that came before a tool. The hook about its prompt comes 6 seconds after the prompt.
const PROMPT_TOLD: Duration = Duration::from_secs(10);

/// Whether the terminal title says that neither Claude Code nor a subagent of it works. Its mark is another one
/// during a turn and while a subagent is left, but not for a command or a prompt (measured with 2.1.260 to 2.1.358).
pub fn title_rests(title: &str) -> bool {
    title.starts_with('✳')
}

impl Report {
    /// Takes in what the terminal knows by OSC 7501 (`word`: state and kind, `live`: the work it lists, None when
    /// it never listed any) and settles
    /// the state. A session that has background work reports `working`, and `busy` in its file, after the turn too
    /// (measured with 2.1.358): only the hooks tell the end of the turn then.
    pub fn settle(mut self, word: Option<(&str, Option<&str>)>, live: Option<&[Task]>) -> Self {
        let told = word.and_then(|(word, kind)| from_program_status(word, kind));
        let mut known = std::mem::take(&mut self.tasks);
        self.listed = known.clone();
        if let Some(live) = live {
            let named = |task: &Task| {
                let hook = known.iter().find(|k| k.id == task.id).cloned().unwrap_or_default();
                Task { kind: hook.kind, command: hook.command, ..task.clone() }
            };
            known = live.iter().map(named).collect();
        } else if self.session == Some(Session::Idle) || !self.over || self.stop_lost {
            // The list of an earlier `Stop`.
            known.clear();
        }
        let is_listed = !known.is_empty();
        // `busy` with nothing but commands left: a hook of the user makes the agent go on after its `Stop`, or it compacts.
        let goes_on = is_listed && self.session == Some(Session::Works) && known.iter().all(Task::is_command);
        self.tasks = known.into_iter().filter(|task| !task.is_teammate()).collect();
        let is_shell = self.session == Some(Session::Shell);
        // Something is left that nothing names. It may be only a teammate, but "finished" could be wrong.
        let is_unnamed = self.stop_lost && live.is_none() && self.session == Some(Session::Works);
        let rest = (is_shell || is_unnamed || !self.tasks.is_empty()).then_some(State::Background);
        // Nothing listed and not at rest: the same, or a teammate's message leads a turn.
        let is_over = is_shell || is_unnamed || (self.over && !goes_on && (is_listed || self.session == Some(Session::Idle)));
        self.exact = told.is_some();
        self.failed |= word.is_some_and(|(word, _)| word == "error");
        self.state = match told.or(self.state.take()) {
            Some(Some(State::Busy)) if is_over => Some(rest),
            Some(None) => Some(rest),
            state => state,
        };
        self
    }

    /// Ends a turn that the hooks still tell of although the title has said for `rested` that nothing works
    /// (`title_rests`): Esc, or a lost `Stop`. For an agent whose session file and log cozzle cannot read. A command
    /// can be left that no hook named.
    pub fn end_by_title(&mut self, rested: Duration) -> bool {
        let wait = if self.before_tool { PROMPT_TOLD } else { TITLE_SETTLE };
        if self.state != Some(Some(State::Busy)) || rested < wait {
            return false;
        }
        self.tasks = std::mem::take(&mut self.listed);
        self.tasks.retain(Task::is_command);
        self.state = Some((!self.tasks.is_empty()).then_some(State::Background));
        true
    }

    /// The agent itself says whether it works, so that its output says nothing more: at rest it still draws
    /// the time of its background work every second.
    pub fn is_certain(&self) -> bool {
        self.exact || matches!(self.session, Some(Session::Idle | Session::Shell))
    }
}

/// The `status` of Claude Code's session file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Session {
    Idle,
    /// Only background commands are left.
    Shell,
    /// `busy`: a turn is active, or a subagent or teammate is left.
    Works,
    /// It shows a dialog, or a status this version does not know.
    Other,
}

impl Session {
    fn of(status: &str) -> Self {
        match status {
            "idle" => Self::Idle,
            "shell" => Self::Shell,
            "busy" => Self::Works,
            _ => Self::Other,
        }
    }
}

/// `Stop` 훅이 남긴 끝난 차례.
#[derive(Clone, Debug, PartialEq)]
pub struct Finished {
    /// 훅이 적은 때(밀리초). 같은 차례를 두 번 알리지 않게 이것으로 가른다.
    pub at: u64,
    /// Claude의 마지막 응답 첫머리.
    pub message: Option<String>,
    /// 아직 도는 백그라운드 셸·모니터 수.
    pub background: usize,
    /// 끝나면 세션을 깨우는 일(서브 에이전트·워크플로)을 기다리려고 끝낸 차례인지. 이때는 완료가 아니다.
    pub waits: bool,
    /// When the user last sent a prompt in this session (ms), 0 if no hook saw one. A turn that no
    /// prompt of this app run led to (a resumed or woken session) is not news for the user.
    pub prompt: u64,
}

/// 훅 상태와 세션 파일 상태를 합친다. 훅이 앞서되 세션 파일이 더 잘 아는 두 경우만 그쪽을 따른다.
fn merge(hook: Option<Option<State>>, file: Option<Option<State>>) -> Option<Option<State>> {
    match (hook, file) {
        // Esc로 멈춘 차례는 Stop 훅이 없다. 세션 파일이 쉰다고 하면 끝난 것이다.
        (Some(Some(State::Busy)), Some(None)) => Some(None),
        // 터미널에서 바로 답하면 다음 도구 훅까지 훅은 묻는 중으로 남는다. 묻는 뒤의 busy는 믿는다.
        (Some(Some(State::Waiting { .. })), Some(Some(State::Busy))) => Some(Some(State::Busy)),
        // 팀원이 살아 있으면 세션 파일은 차례가 끝나도 busy다. 그 밖에는 훅을 따른다.
        (Some(hook), _) => Some(hook),
        (None, file) => file,
    }
}

/// 그 pid의 Claude Code가 알린 상태(`merge`)와 끝난 차례. `Report::settle` has to follow.
pub fn read(pid: u32) -> Report {
    let info = sessions::claude_pid_info(pid).filter(|info| info["status"].is_string());
    let dir = sessions::statusline_dir();
    let record = dir.as_ref().and_then(|dir| hook_record(dir, pid));
    let file = info.as_ref().map(parse);
    let tasks = record.as_ref().zip(dir.as_ref()).map(|(record, dir)| tasks_left(dir, record));
    let turn = record.as_ref().map(|record| turn_of(record, || transcript_tail(record)));
    let over = turn.as_ref().is_some_and(|(_, over)| *over);
    Report {
        state: merge(turn.as_ref().map(|(state, _)| state.clone()), file),
        hooked: record.is_some(),
        exact: false,
        finished: record.as_ref().and_then(finished),
        session: info.as_ref().and_then(|info| info["status"].as_str()).map(Session::of),
        failed: record.as_ref().is_some_and(has_failed),
        over,
        stop_lost: over && !record.as_ref().is_some_and(is_over),
        tasks: tasks.unwrap_or_default(),
        ..Report::default()
    }
}

/// Whether the hooks told the end of the turn. A later request of a background subagent does not change that.
fn is_over(record: &Value) -> bool {
    record["over"].as_bool().unwrap_or(record["state"] == "idle")
}

fn has_failed(record: &Value) -> bool {
    record["event"] == "StopFailure"
}

/// The work the last `Stop` hook listed, without the subagents that ended since.
fn tasks_left(dir: &Path, record: &Value) -> Vec<Task> {
    let text = |v: &Value| v.as_str().map(clip).filter(|t| !t.is_empty());
    let has_ended = |id: &str| sessions::safe_id(id) && dir.join(format!("sub-{id}.{SUB_DONE_EXT}")).exists();
    let task = |v: &Value| {
        Some(Task {
            id: text(&v["id"])?,
            title: text(&v["description"]).or(text(&v["command"])).unwrap_or_default(),
            kind: text(&v["type"]),
            command: text(&v["command"]),
            since: v["since"].as_u64().unwrap_or_default(),
        })
    };
    let tasks = record["tasks"].as_array().into_iter().flatten().filter_map(task);
    tasks.filter(|task| !has_ended(&task.id)).take(TASKS_MAX).collect()
}

/// `background_tasks` of a `Stop` hook for the record: when each was first seen, clipped.
#[allow(dead_code)]
fn listed_tasks(input: &Value, old: &Value, at: u64) -> Option<Value> {
    let old = old["tasks"].as_array().map(Vec::as_slice).unwrap_or_default();
    let short = |v: &Value| v.as_str().map(clip);
    let task = |v: &Value| {
        let since = old.iter().find(|o| o["id"] == v["id"]).and_then(|o| o["since"].as_u64());
        serde_json::json!({
            "id": short(&v["id"]),
            "type": short(&v["type"]),
            "description": short(&v["description"]),
            "command": short(&v["command"]),
            "since": since.unwrap_or(at),
        })
    };
    Some(input["background_tasks"].as_array()?.iter().take(TASKS_MAX).map(task).collect())
}

/// OSC 7501 세션 상태(`program_status`)를 탭 상태로. 모르는 상태는 None(다른 신호를 따른다).
pub fn from_program_status(state: &str, kind: Option<&str>) -> Option<Option<State>> {
    match state {
        "working" => Some(Some(State::Busy)),
        // Only a permission or question asks. A dialog (no kind) or a paused background agent is not a request.
        "blocked" => Some(Some(State::Waiting {
            what: kind.map(str::to_owned),
            asks: kind.is_some(),
        })),
        "done" | "idle" | "error" => Some(None),
        _ => None,
    }
}

/// Whether a finished turn is news: new since `seen`, not waiting on background agents, not a teammate's,
/// and led by a prompt the user sent after the app started (`started_ms`). A session resumed or woken
/// with no such prompt only replays old work.
pub fn turn_is_news(done: &Finished, seen: u64, teammate: bool, started_ms: u64) -> bool {
    done.at > seen && !done.waits && !teammate && done.prompt >= started_ms
}

/// 훅 기록의 끝난 차례.
fn finished(record: &Value) -> Option<Finished> {
    let done = record.get("done")?;
    Some(Finished {
        at: done["at"].as_u64()?,
        message: done["message"].as_str().map(str::to_owned),
        background: done["background"].as_u64().unwrap_or(0) as usize,
        waits: done["waits"].as_bool().unwrap_or(false),
        prompt: record["prompt"].as_u64().unwrap_or(0),
    })
}

/// `Stop` 훅 입력에서 끝난 차례를 꺼낸다. 서브 에이전트의 것은 리더의 차례가 아니라 버린다.
#[allow(dead_code)]
fn turn_end(input: &Value, at: u64) -> Option<Value> {
    if input["hook_event_name"] != "Stop" || input["agent_id"].is_string() {
        return None;
    }
    let tasks = input["background_tasks"].as_array();
    let waking = |t: &&Value| matches!(t["type"].as_str(), Some("subagent" | "workflow"));
    let waits = tasks.is_some_and(|t| t.iter().any(|t| waking(&t)));
    let background = tasks.map_or(0, |t| t.iter().filter(|t| !waking(t)).count());
    let message = input["last_assistant_message"]
        .as_str()
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(|m| m.chars().take(MESSAGE_MAX).collect::<String>());
    Some(serde_json::json!({
        "at": at,
        "message": message,
        "background": background,
        "waits": waits,
    }))
}

fn parse(info: &Value) -> Option<State> {
    match info["status"].as_str()? {
        "busy" => Some(State::Busy),
        "waiting" => {
            let what = info["waitingFor"]
                .as_str()
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .map(str::to_owned);
            waiting(what, None)
        }
        _ => None,
    }
}

/// 기다림 상태. `typed`는 훅 알림 종류가 권한·질문이라고 알렸는지(None이면 모름)다.
/// 종류를 모르면 글로 가른다. 끝난 차례를 알리는 글(오래 쉬면 오는 알림)은 쉬는 것으로 본다.
fn waiting(what: Option<String>, typed: Option<bool>) -> Option<State> {
    let kind = what.as_deref().map_or(Kind::Other, kind);
    if typed.is_none() && kind == Kind::Done {
        return None;
    }
    let asks = typed.unwrap_or(matches!(kind, Kind::Permission | Kind::Answer));
    Some(State::Waiting { what, asks })
}

/// 에이전트가 보내는 글의 뜻.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// 도구·네트워크·편집 권한을 묻는다.
    Permission,
    /// 질문·계획 승인처럼 답을 기다린다.
    Answer,
    /// 차례를 마쳤다(오래 쉬면 오는 알림 포함).
    Done,
    /// 알릴 것 없는 알림(로그인 성공 등). 질문도 끝남도 아니다.
    Quiet,
    /// 그 밖의 알림, 또는 모르는 글.
    Other,
}

/// Claude Code·Codex가 영어로만 보내는 알림 글(영어 틀, 키, 뜻). `{이름}` 자리는 아무 글이나 받는다.
/// 틀은 설치된 판의 실행 파일에서 찾은 그대로다(Claude Code 2.1.332, Codex 0.169). 좁은 틀을 앞에 둔다.
const AGENT_TEXTS: &[(&str, &str, Kind)] = &[
    // Claude Code
    (
        "Claude is waiting for your input",
        "agent.notice.idle",
        Kind::Done,
    ),
    (
        "Claude needs your permission",
        "agent.notice.permission",
        Kind::Permission,
    ),
    (
        "Claude needs your permission to use {tool}",
        "agent.notice.permission_tool",
        Kind::Permission,
    ),
    (
        "Claude Code needs your input",
        "agent.notice.input",
        Kind::Answer,
    ),
    (
        "Claude Code needs your approval for the plan",
        "agent.notice.plan_approval",
        Kind::Answer,
    ),
    (
        "Claude Code wants to enter plan mode",
        "agent.notice.plan_enter",
        Kind::Answer,
    ),
    (
        "An MCP server needs your input",
        "agent.notice.mcp_input",
        Kind::Answer,
    ),
    (
        "A sandboxed command needs network access",
        "agent.notice.sandbox_network",
        Kind::Permission,
    ),
    (
        "Claude wants to use your browser",
        "agent.notice.browser",
        Kind::Permission,
    ),
    (
        "Claude wants to use your computer",
        "agent.notice.computer",
        Kind::Permission,
    ),
    (
        "Claude is done using your computer",
        "agent.notice.computer_done",
        Kind::Other,
    ),
    (
        "Claude Code login successful",
        "agent.notice.login_ok",
        Kind::Quiet,
    ),
    (
        "Claude proposed a session goal",
        "agent.notice.goal",
        Kind::Answer,
    ),
    (
        "{name} needs your input: {needs}",
        "agent.notice.named_input_what",
        Kind::Answer,
    ),
    (
        "{name} needs your input",
        "agent.notice.named_input",
        Kind::Answer,
    ),
    (
        "{name} needs permission for {tool}",
        "agent.notice.named_permission",
        Kind::Permission,
    ),
    (
        "{name} needs network access to {host}",
        "agent.notice.named_network",
        Kind::Permission,
    ),
    ("{name} finished", "agent.notice.named_finished", Kind::Done),
    ("{name} failed", "agent.notice.named_failed", Kind::Other),
    // Codex
    ("Agent turn complete", "agent.notice.turn_done", Kind::Done),
    (
        "Approval requested by {server}",
        "agent.notice.approve_server",
        Kind::Permission,
    ),
    (
        "Approval requested: {command}",
        "agent.notice.approve_command",
        Kind::Permission,
    ),
    (
        "Codex wants to edit {count} files",
        "agent.notice.edit_files",
        Kind::Permission,
    ),
    (
        "Codex wants to edit {target}",
        "agent.notice.edit_file",
        Kind::Permission,
    ),
    (
        "Plan mode prompt: {title}",
        "agent.notice.plan_prompt",
        Kind::Answer,
    ),
];

/// Claude Code가 세션 정보 파일의 `waitingFor`에 적는 짧은 까닭. 입력 대기 문장 안에 넣는다.
const WAIT_REASONS: &[(&str, &str, Kind)] = &[
    ("permission prompt", "agent.notice.permission", Kind::Permission),
    ("input needed", "agent.reason.input_needed", Kind::Answer),
    // Any dialog (a picker, status, settings), not a question: it never counts as a request.
    ("dialog open", "agent.reason.dialog_open", Kind::Other),
    ("goal proposal", "agent.reason.goal_proposal", Kind::Answer),
    (
        "sandbox request",
        "agent.reason.sandbox_request",
        Kind::Permission,
    ),
];

/// 틀에 맞으면 (`{이름}`, 값) 목록. 값은 비지 않아야 하고 `{count}`는 숫자만 받는다.
fn fill<'p, 't>(pattern: &'p str, text: &'t str) -> Option<Vec<(&'p str, &'t str)>> {
    let mut parts = pattern.split('{').peekable();
    let mut rest = text.strip_prefix(parts.next()?)?;
    let mut args = Vec::new();
    while let Some(part) = parts.next() {
        let (name, literal) = part.split_once('}')?;
        let end = if parts.peek().is_none() {
            rest.strip_suffix(literal)?.len()
        } else {
            // 값이 한 글자 이상이어야 하므로 다음 글은 둘째 글자부터 찾는다.
            let skip = rest.chars().next()?.len_utf8();
            skip + rest[skip..].find(literal)?
        };
        let value = &rest[..end];
        if value.is_empty() || (name == "count" && !value.bytes().all(|b| b.is_ascii_digit())) {
            return None;
        }
        args.push((name, value));
        rest = &rest[end + literal.len()..];
    }
    rest.is_empty().then_some(args)
}

fn lookup(text: &str) -> Option<(&'static str, Kind, Vec<(&'static str, &str)>)> {
    let text = text.trim();
    AGENT_TEXTS
        .iter()
        .chain(WAIT_REASONS)
        .find_map(|(pattern, key, kind)| Some((*key, *kind, fill(pattern, text)?)))
}

/// Whether the text is Claude Code's idle reminder ("waiting for your input", sent after a minute
/// at the prompt). It is neither a question nor a finished turn, so it must raise no alert.
pub fn is_idle_reminder(text: &str) -> bool {
    lookup(text).is_some_and(|(key, ..)| key == "agent.notice.idle")
}

/// 알림 글의 뜻. 모르는 글은 `Other`.
pub fn kind(text: &str) -> Kind {
    lookup(text).map_or(Kind::Other, |(_, kind, _)| kind)
}

/// 아는 알림 글이면 지금 언어로, 모르는 글은 그대로.
pub fn localize(text: &str) -> String {
    match lookup(text) {
        Some((key, _, args)) => {
            let args: Vec<(&str, &dyn std::fmt::Display)> = args
                .iter()
                .map(|(name, value)| (*name, value as &dyn std::fmt::Display))
                .collect();
            tr_args(key, &args)
        }
        None => text.to_owned(),
    }
}

/// 입력 대기 알림의 본문. 아는 알림 문장은 번역해 그대로 쓰고, 짧은 까닭·모르는 글은 문장 안에 넣는다.
#[allow(dead_code)] // 앱만 쓴다.
pub fn waiting_body(what: Option<&str>) -> String {
    match what {
        Some(what)
            if AGENT_TEXTS
                .iter()
                .any(|(pattern, ..)| fill(pattern, what.trim()).is_some()) =>
        {
            localize(what)
        }
        Some(what) => tr_args("app.agent.waiting_what", &[("what", &localize(what))]),
        None => tr("app.agent.waiting").to_owned(),
    }
}

/// 훅이 남기는 상태 파일의 확장자. 상태 줄 파일(`.json`)과 섞이지 않게 따로 둔다.
const STATE_EXT: &str = "state";
/// 기다림 알림 글을 이보다 길게 남기지 않는다.
#[allow(dead_code)] // 훅은 cozzle-cli만 받는다.
const MESSAGE_MAX: usize = 200;
/// Background work listed per session. More is dropped: it comes from terminal output and hook input.
pub const TASKS_MAX: usize = 50;

/// A program's notification text as a wait reason: untrusted, so one trimmed line without control
/// characters and at most `MESSAGE_MAX` characters.
pub fn clip(text: &str) -> String {
    text.trim()
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(MESSAGE_MAX)
        .collect()
}
/// 중단 표시를 찾으려고 기록 끝에서 읽는 양.
const TAIL_BYTES: u64 = 256 * 1024;

/// Extension of the mark that an agent of a session, the main one or a subagent, asks its user (`note_mode`).
const ASKS_EXT: &str = "asks";

/// Claude Code tells its current permission mode with most hook events, also right before each tool. Leaves a mark
/// for each agent of session `id` that does not run without permission prompts. Teammates have a mode of their own.
#[allow(dead_code)] // Only cozzle-cli takes hooks.
fn note_mode(dir: &Path, id: &str, input: &Value) {
    let agent = input["agent_id"].as_str().filter(|agent| sessions::safe_id(agent));
    // A stopped subagent leaves its mark. One that goes on marks itself again before its next tool.
    if input["hook_event_name"] == "UserPromptSubmit" && agent.is_none() {
        for mark in asks_marks(dir, id) {
            let _ = std::fs::remove_file(mark);
        }
    }
    let name = format!("{id}.{}.{ASKS_EXT}", agent.unwrap_or("main"));
    let is_over = matches!(input["hook_event_name"].as_str(), Some("SubagentStop" | "SessionEnd"));
    match input["permission_mode"].as_str() {
        Some("bypassPermissions") => _ = std::fs::remove_file(dir.join(name)),
        _ if is_over => _ = std::fs::remove_file(dir.join(name)),
        Some(_) if !dir.join(&name).exists() => write_private(dir, &name, b""),
        _ => {}
    }
}

fn asks_marks(dir: &Path, id: &str) -> Vec<std::path::PathBuf> {
    let is_mark = |name: &str| {
        name.strip_prefix(id).is_some_and(|rest| rest.starts_with('.') && rest.ends_with(&format!(".{ASKS_EXT}")))
    };
    let entries = std::fs::read_dir(dir).into_iter().flatten().flatten();
    entries.filter(|e| e.file_name().to_str().is_some_and(is_mark)).map(|e| e.path()).collect()
}

/// Whether the hooks last said that an agent of session `id` asks its user. Any local process can write the marks, so
/// "no" proves nothing.
#[allow(dead_code)] // Only the app asks.
pub fn asks_user(dir: &Path, id: &str) -> bool {
    !asks_marks(dir, id).is_empty()
}

/// 훅 입력(JSON) 하나를 상태 파일에 반영한다. 모르는 이벤트·알림은 건드리지 않는다.
/// `pids`는 훅을 부른 Claude Code 프로세스 후보(셸의 부모, 우리의 부모)다.
#[allow(dead_code)]
pub fn apply_hook(dir: &Path, input: &Value, pids: &[u32]) {
    let Some(id) = input["session_id"]
        .as_str()
        .filter(|id| sessions::safe_id(id))
    else {
        return;
    };
    note_mode(dir, id, input);
    let name = format!("{id}.{STATE_EXT}");
    // 서브 에이전트가 끝났다는 표시. 서브 에이전트 목록이 기록 끝을 어림하지 않고 바로 끝으로 본다.
    if input["hook_event_name"] == "SubagentStop" {
        if let Some(agent) = input["agent_id"].as_str().filter(|a| sessions::safe_id(a)) {
            write_private(dir, &format!("sub-{agent}.{SUB_DONE_EXT}"), b"");
        }
        return;
    }
    let old = std::fs::read(dir.join(&name))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
    // Another agent's model and context (`agent_hooks`) come with some events only; keep the last.
    let usage = Some(&input["usage"])
        .filter(|u| u.is_object())
        .or(old.as_ref().map(|o| &o["usage"]))
        .cloned()
        .unwrap_or(Value::Null);
    let Some((state, message)) = hook_event(input) else {
        if let Some(mut old) = old.filter(|_| input["usage"].is_object()) {
            old["usage"] = usage;
            write_private(dir, &name, old.to_string().as_bytes());
        }
        return;
    };
    let at = now_ms();
    // A subagent works on after the turn of the main agent too. Its tools only show that a request was answered.
    if input["agent_id"].is_string() && input["hook_event_name"] != "Notification" {
        record_edit(dir, &format!("{id}.{EDITS_EXT}"), input, at);
        if let Some(mut old) = old.filter(|o| o["state"] == "asking" || o["state"] == "waiting") {
            old["state"] = if is_over(&old) { "idle" } else { "busy" }.into();
            write_private(dir, &name, old.to_string().as_bytes());
        }
        return;
    }
    if state == "end" {
        let _ = std::fs::remove_file(dir.join(name));
        let _ = std::fs::remove_file(dir.join(format!("{id}.{EDITS_EXT}")));
        return;
    }
    let old = old.unwrap_or(Value::Null);
    // Neither a question nor the reminder at the prompt starts a turn.
    let is_notice = input["hook_event_name"] == "Notification";
    // The last user prompt survives later events, so a `Stop` can tell whether a prompt led to it.
    let prompt = if input["hook_event_name"] == "UserPromptSubmit" {
        at
    } else {
        old["prompt"].as_u64().unwrap_or(0)
    };
    // When the main agent last did something. A question can come from a subagent, also after a lost `Stop`.
    let is_question = is_notice && state != "idle";
    let ended = old["ended"].as_u64().filter(|_| is_question || (is_notice && is_over(&old)));
    let record = serde_json::json!({
        "state": state,
        "event": input["hook_event_name"].as_str(),
        "message": message,
        "pids": pids,
        "transcript": input["transcript_path"].as_str(),
        "at": at,
        "prompt": prompt,
        "over": state == "idle" || (is_notice && is_over(&old)),
        "ended": ended.unwrap_or(at),
        "done": turn_end(input, at).or_else(|| is_notice.then(|| old["done"].clone())),
        // A process that starts has nothing left from the one before.
        "tasks": listed_tasks(input, &old, at).or_else(|| (input["hook_event_name"] != "SessionStart").then(|| old["tasks"].clone())),
        "usage": usage,
    });
    write_private(dir, &name, record.to_string().as_bytes());
    record_edit(dir, &format!("{id}.{EDITS_EXT}"), input, at);
}

#[allow(dead_code)]
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// `SubagentStop` 훅이 남기는 끝 표시의 확장자.
pub const SUB_DONE_EXT: &str = "subdone";

/// 훅이 남기는 편집 기록의 확장자. 한 줄에 JSON 하나씩 덧붙인다.
pub const EDITS_EXT: &str = "edits";
/// An edit record larger than this is rewritten with only its last `EDITS_KEEP` bytes of whole lines.
#[allow(dead_code)]
const EDITS_MAX: u64 = 16 * 1024;
#[allow(dead_code)]
const EDITS_KEEP: usize = 8 * 1024;
const EDIT_TOOLS: [&str; 4] = ["Edit", "MultiEdit", "Write", "NotebookEdit"];

/// 편집 도구가 고친 파일과 셸 명령이 돈 시간을 편집 기록에 덧붙인다. 경로와 시각만 남긴다.
/// - `PreToolUse` `Bash`: `{"at", "start": 호출 id}`
/// - `PostToolUse` 편집 도구: `{"at", "paths": [절대 경로]}`
/// - `PostToolUse` `Bash`: `{"at", "shell": [시작, 끝], "cwd"}`. 시작은 같은 호출 id의 `start` 줄, 없으면 `duration_ms`.
#[allow(dead_code)]
fn record_edit(dir: &Path, name: &str, input: &Value, at: u64) {
    let tool = input["tool_name"].as_str().unwrap_or_default();
    let id = input["tool_use_id"].as_str();
    let path = dir.join(name);
    let record = match (input["hook_event_name"].as_str(), tool) {
        (Some("PreToolUse"), "Bash") => {
            let Some(id) = id else { return };
            serde_json::json!({ "at": at, "start": id })
        }
        (Some("PostToolUse"), "Bash") => {
            let start = id
                .and_then(|id| shell_start(&path, id))
                .or_else(|| Some(at.saturating_sub(input["duration_ms"].as_u64()?)));
            let Some(start) = start else { return };
            serde_json::json!({ "at": at, "shell": [start, at], "cwd": input["cwd"].as_str() })
        }
        (Some("PostToolUse"), tool) if EDIT_TOOLS.contains(&tool) => {
            let tool_input = &input["tool_input"];
            let Some(file) = tool_input["file_path"]
                .as_str()
                .or_else(|| tool_input["notebook_path"].as_str())
            else {
                return;
            };
            // 도구 경로는 절대 경로지만, 상대 경로가 오면 훅의 `cwd` 기준으로 둔다.
            let file = input["cwd"].as_str().map_or_else(
                || Path::new(file).to_path_buf(),
                |cwd| Path::new(cwd).join(file),
            );
            if !file.is_absolute() {
                return;
            }
            serde_json::json!({ "at": at, "paths": [file] })
        }
        _ => return,
    };
    append_private(&path, &format!("{record}\n"));
}

/// 그 호출 id의 셸 명령이 시작한 때. 기록이 작아서 통째로 읽는다.
#[allow(dead_code)]
fn shell_start(path: &Path, id: &str) -> Option<u64> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .rev()
        .filter(|line| line.contains(id))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|v| v["start"] == id)?["at"]
        .as_u64()
}

/// 0600 파일에 줄을 덧붙인다. 커지면 끝의 줄만 남겨 새로 쓴다.
#[allow(dead_code)]
fn append_private(path: &Path, line: &str) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    if std::fs::metadata(path).is_ok_and(|m| m.len() > EDITS_MAX) {
        // Keep whole lines from the last `EDITS_KEEP` bytes, so the new file is always much
        // smaller than the old one (readers also check the file id, `ai_edits::file_id`).
        let mut kept = std::fs::read(path).unwrap_or_default();
        let cut = kept.len().saturating_sub(EDITS_KEEP);
        let start = kept[cut..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(kept.len(), |i| cut + i + 1);
        kept.drain(..start);
        kept.extend_from_slice(line.as_bytes());
        write_private(dir, &name.to_string_lossy(), &kept);
        return;
    }
    let mut options = std::fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // 줄 하나를 한 번에 써서 동시에 도는 훅(서브에이전트)의 줄이 섞이지 않게 한다.
    let _ = options
        .open(path)
        .and_then(|mut file| file.write_all(line.as_bytes()));
}

/// 편집 기록 한 줄이 뜻하는 것.
#[derive(Debug, PartialEq)]
pub enum HookEdit {
    /// (기록한 때, 고친 파일).
    Files(u64, Vec<std::path::PathBuf>),
    /// 셸 명령이 돈 (시작, 끝)(밀리초)과 그 작업 폴더.
    Shell(u64, u64, Option<std::path::PathBuf>),
}

/// 편집 기록 한 줄을 읽는다. 시작 줄과 모르는 줄은 `None`.
pub fn parse_edit(line: &str) -> Option<HookEdit> {
    let value = serde_json::from_str::<Value>(line).ok()?;
    let at = value["at"].as_u64()?;
    if let Some(paths) = value["paths"].as_array() {
        let paths = paths
            .iter()
            .filter_map(Value::as_str)
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .collect();
        return Some(HookEdit::Files(at, paths));
    }
    let shell = value["shell"].as_array()?;
    let cwd = value["cwd"]
        .as_str()
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute());
    Some(HookEdit::Shell(
        shell.first()?.as_u64()?,
        shell.get(1)?.as_u64()?,
        cwd,
    ))
}

/// 그 pid의 Claude Code가 남긴 편집 기록 파일들. 훅 상태 파일의 `pids`로 세션을 찾는다.
pub fn edit_files(dir: &Path, pid: u32) -> Vec<std::path::PathBuf> {
    hook_records(dir)
        .filter(|(_, r)| has_pid(r, pid))
        .map(|(path, _)| path.with_extension(EDITS_EXT))
        .filter(|path| path.is_file())
        .collect()
}

/// 그 pid의 Claude Code 훅이 알려 준 세션 기록 경로. 같은 pid가 여러 세션을 거쳤으면 가장 최근 것.
pub fn hook_transcript(pid: u32) -> Option<std::path::PathBuf> {
    hook_records(&sessions::statusline_dir()?)
        .filter(|(_, r)| has_pid(r, pid))
        .max_by_key(|(_, r)| r["at"].as_u64().unwrap_or(0))
        .and_then(|(_, r)| r["transcript"].as_str().map(std::path::PathBuf::from))
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
}

/// 훅 상태 파일과 그 내용.
fn hook_records(dir: &Path) -> impl Iterator<Item = (std::path::PathBuf, Value)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == STATE_EXT))
        .filter_map(|p| {
            let record = serde_json::from_slice::<Value>(&std::fs::read(&p).ok()?).ok()?;
            Some((p, record))
        })
}

fn has_pid(record: &Value, pid: u32) -> bool {
    record["pids"]
        .as_array()
        .is_some_and(|p| p.iter().any(|p| p.as_u64() == Some(pid.into())))
}

/// 훅 이벤트가 뜻하는 (상태, 기다리는 것). 상태는 `busy`·`asking`·`waiting`·`idle`·`end`.
#[allow(dead_code)]
fn hook_event(input: &Value) -> Option<(&'static str, Option<String>)> {
    match input["hook_event_name"].as_str()? {
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" => Some(("busy", None)),
        // 대화 압축 뒤의 SessionStart는 차례 한가운데서 온다. 쉬는 것으로 바꾸지 않는다.
        "SessionStart" if input["source"] == "compact" => None,
        // `Interrupt`: Claude Code 2.1.335 and later.
        // `StopFailure`: an API error ended the turn, and no `Stop` comes.
        "Stop" | "StopFailure" | "Interrupt" | "SessionStart" => Some(("idle", None)),
        "SessionEnd" => Some(("end", None)),
        "Notification" => {
            let message = input["message"]
                .as_str()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(|m| m.chars().take(MESSAGE_MAX).collect());
            match input["notification_type"].as_str() {
                // 오래 쉬면 오는 알림은 이미 끝난 차례다.
                Some("idle_prompt") => Some(("idle", None)),
                Some(
                    "permission_prompt"
                    | "elicitation_dialog"
                    | "elicitation_url_dialog"
                    | "agent_needs_input",
                ) => Some(("asking", message)),
                // 종류를 안 주는 판은 글로 가른다. 끝난 차례를 알리는 글이면 쉬는 것이다.
                None if message.as_deref().map(kind) == Some(Kind::Done) => Some(("idle", None)),
                None => Some(("waiting", message)),
                Some(_) => None,
            }
        }
        _ => None,
    }
}

/// Model and context left that another agent's hooks reported for the session that pid runs.
pub fn hook_usage(pid: u32) -> Option<Value> {
    let record = hook_record(&sessions::statusline_dir()?, pid)?;
    Some(record["usage"].clone()).filter(Value::is_object)
}

/// The session ID another agent's hooks reported for the process `pid`: its newest record's name.
pub fn hook_session(pid: u32) -> Option<String> {
    session_of(&sessions::statusline_dir()?, pid)
}

fn session_of(dir: &Path, pid: u32) -> Option<String> {
    hook_records(dir)
        .filter(|(_, r)| has_pid(r, pid))
        .max_by_key(|(_, r)| r["at"].as_u64().unwrap_or(0))
        .and_then(|(path, _)| Some(path.file_stem()?.to_str()?.to_owned()))
        .filter(|id| sessions::safe_id(id))
}

/// The newest hook record in a folder that holds one tab's records only (an agent container's).
#[allow(dead_code)] // app only
pub fn read_only_records(dir: &Path) -> Option<Report> {
    let record = hook_records(dir)
        .max_by_key(|(_, r)| r["at"].as_u64().unwrap_or(0))
        .map(|(_, r)| r)?;
    let (state, over) = turn_of(&record, || transcript_tail(&record));
    Some(Report {
        state: Some(state),
        hooked: true,
        exact: false,
        finished: finished(&record),
        failed: has_failed(&record),
        over,
        tasks: tasks_left(dir, &record),
        before_tool: record["event"] == "PreToolUse",
        ..Report::default()
    })
}

/// 그 pid가 남긴 훅 기록 중 가장 새것.
fn hook_record(dir: &Path, pid: u32) -> Option<Value> {
    hook_records(dir)
        .filter(|(_, r)| has_pid(r, pid))
        .max_by_key(|(_, r)| r["at"].as_u64().unwrap_or(0))
        .map(|(_, r)| r)
}

/// 그 pid가 남긴 훅 상태 중 가장 새것. 훅이 남긴 것이 없으면 None.
#[cfg(test)]
fn hook_state(dir: &Path, pid: u32) -> Option<Option<State>> {
    hook_record(dir, pid).as_ref().map(record_state)
}

/// The state of a hook record and whether its turn is over. Three things show only at the end of the transcript (`tail`,
/// read at most once): Esc in a version without the `Interrupt` hook, a turn whose `Stop` hook got lost, and a turn that
/// the message of a teammate leads. No hook starts that turn, and neither OSC 7501 nor the session file changes (measured
/// with 2.1.358).
fn turn_of(record: &Value, tail: impl FnOnce() -> Option<String>) -> (Option<State>, bool) {
    let (state, over) = (record_state(record), is_over(record));
    let ended = record["ended"].as_u64().unwrap_or(u64::MAX);
    if !over && state.is_some() {
        let text = tail().unwrap_or_default();
        let is_busy = state == Some(State::Busy);
        if (is_busy && last_turn_interrupted(&text)) || ends_a_turn(&text, ended) {
            // A subagent can ask after the turn.
            return (state.filter(|_| !is_busy), true);
        }
        return (state, over);
    }
    let is_mate = |task: &Value| task["type"] == "teammate";
    let has_mates = record["tasks"].as_array().is_some_and(|tasks| tasks.iter().any(is_mate));
    if over && has_mates && state.is_none() && tail().is_some_and(|text| leads_a_turn(&text, ended)) {
        return (Some(State::Busy), false);
    }
    (state, over)
}

/// Whether a teammate's message came into the conversation after `ended` (ms) and its turn still goes on.
fn leads_a_turn(text: &str, ended: u64) -> bool {
    let mut lines = text.lines().rev().filter(|line| line.contains("<teammate-message"));
    lines
        .find_map(|line| serde_json::from_str::<Value>(line).ok().filter(|v| v["type"] == "user"))
        .is_some_and(|line| is_after(&line, ended))
        && !last_turn_interrupted(text)
        && !ends_a_turn(text, ended)
}

/// Whether the conversation ends with the last words of a turn, or the API error that ended it, from after `since` (ms).
/// Before a tool call the `stop_reason` is another one, and a hook that makes the agent go on adds a line.
fn ends_a_turn(text: &str, since: u64) -> bool {
    last_message(text).is_some_and(|line| {
        let is_last = line["message"]["stop_reason"] == "end_turn" || line["isApiErrorMessage"] == true;
        line["type"] == "assistant" && is_last && is_after(&line, since)
    })
}

fn is_after(line: &Value, ms: u64) -> bool {
    let at = line["timestamp"].as_str().and_then(sessions::parse_time);
    at.and_then(|at| at.duration_since(UNIX_EPOCH).ok()).is_some_and(|at| at.as_millis() as u64 > ms)
}

/// 훅 기록 하나가 뜻하는 상태.
fn record_state(record: &Value) -> Option<State> {
    match record["state"].as_str().unwrap_or_default() {
        "busy" => Some(State::Busy),
        // `asking`은 알림 종류가 권한·질문이라고 알린 기다림, `waiting`은 종류를 모르는 기다림이다.
        "asking" => waiting(record["message"].as_str().map(str::to_owned), Some(true)),
        "waiting" => waiting(record["message"].as_str().map(str::to_owned), None),
        _ => None,
    }
}

/// 출력이 이만큼 안에 왔으면 이번 확인에서 출력이 있었다고 본다.
const OUTPUT_FRESH: Duration = Duration::from_millis(1800);
/// 출력이 이만큼 끊기면 쉬는 것으로 돌아간다.
const OUTPUT_SILENT: Duration = Duration::from_secs(3);
/// 입력·크기 바꿈 뒤 이만큼 안의 출력은 메아리·다시 그림이라 일로 치지 않는다.
const ECHO: Duration = Duration::from_millis(300);
/// 작업 중으로 보려면 출력이 이어진 확인 횟수. 한 번 튄 출력에 깜박이지 않게 한다.
const STREAM_POLLS: u32 = 2;
/// 훅이 쉰다고 했어도 출력이 이만큼 이어지면 작업 중으로 본다(놓친 훅).
const HOOK_OVERRIDE: Duration = Duration::from_secs(5);

/// 확인할 때마다 이어 세는 탭 출력.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Streaming {
    polls: u32,
    since: Option<Instant>,
}

/// Whether a terminal whose last output came at `output` still prints.
#[allow(dead_code)] // Only the app uses it.
pub fn is_printing(output: Option<Instant>, now: Instant) -> bool {
    output.is_some_and(|o| now.duration_since(o) < OUTPUT_SILENT)
}

/// 마지막 출력(`output`)과 입력(`input`) 시각으로 출력 흐름을 갱신한다.
pub fn stream_step(
    prev: Streaming,
    output: Option<Instant>,
    input: Option<Instant>,
    now: Instant,
) -> Streaming {
    let Some(output) = output.filter(|o| now.duration_since(*o) < OUTPUT_SILENT) else {
        return Streaming::default();
    };
    let echo = input.is_some_and(|i| output.checked_duration_since(i).is_some_and(|d| d <= ECHO));
    if now.duration_since(output) > OUTPUT_FRESH || echo {
        return prev;
    }
    Streaming {
        polls: prev.polls + 1,
        since: prev.since.or(Some(now)),
    }
}

/// 보일 상태. 알린 상태가 앞서고, 입력 대기는 알린 것만 따른다.
/// 알린 것이 없으면 출력 흐름으로, 쉰다고 했는데 출력이 오래 이어지면 작업 중으로 본다.
pub fn decide(reported: Option<Option<State>>, stream: &Streaming, now: Instant) -> Option<State> {
    let streaming = stream.polls >= STREAM_POLLS;
    match reported {
        Some(Some(state)) => Some(state),
        Some(None) => (streaming
            && stream
                .since
                .is_some_and(|t| now.duration_since(t) >= HOOK_OVERRIDE))
        .then_some(State::Busy),
        None => streaming.then_some(State::Busy),
    }
}

/// Another agent's hooks said "working" but its terminal has been quiet this long.
pub const STALE_BUSY: Duration = Duration::from_secs(20);

/// A hooked agent other than Claude Code may stop without a turn-end event (interrupted with Esc).
/// Its interface animates while it works, so a quiet terminal means the turn is over.
// ponytail: a silence timeout; a documented interrupt event, where one exists, would be exact.
pub fn settle_stale(
    reported: Option<Option<State>>,
    output: Option<Instant>,
    now: Instant,
) -> Option<Option<State>> {
    let quiet = output.is_none_or(|o| now.duration_since(o) >= STALE_BUSY);
    match reported {
        Some(Some(State::Busy)) if quiet => Some(None),
        other => other,
    }
}

/// 잠자기를 막을 일인지. 답을 기다리는 것은 일이 아니다(사용자가 자리에 없으면 밤새 깨워 둘 이유가 없다).
/// Background work is work, whoever waits for it.
pub fn keeps_awake(state: Option<&State>) -> bool {
    matches!(state, Some(State::Busy | State::Background))
}

/// 끄면 잃을 것이 있는 터미널인지: 일하거나 답을 기다리는 에이전트, 에이전트가 없으면 앞에서 도는 프로그램.
/// 프롬프트에 앉아 쉬는 에이전트와 셸은 잃을 것이 없다.
pub fn holds_work(agent: bool, state: Option<&State>, program: bool) -> bool {
    if agent { state.is_some() } else { program }
}

/// Linux sleep inhibitor held while process `pid` lives. Killing the returned child releases it,
/// and it also ends by itself when `pid` exits, like `caffeinate -w` on macOS.
pub fn linux_inhibit(what: &str, pid: u32) -> std::process::Command {
    let mut command = crate::background::command("systemd-inhibit");
    command
        .arg(format!("--what={what}"))
        .args(["--who=cozzle", "--why=Agents are working", "/bin/sh", "-c"])
        .arg("while kill -0 \"$1\" 2>/dev/null; do sleep 5; done")
        .args(["sh", &pid.to_string()]);
    command
}

/// Windows sleep blocker held while process `pid` lives: a PowerShell helper calling
/// SetThreadExecutionState, which holds while the helper runs. Killing it releases it, and it ends by
/// itself when `pid` exits. `display` also keeps the screen on.
pub fn windows_awake(display: bool, pid: u32) -> std::process::Command {
    // ES_CONTINUOUS | ES_SYSTEM_REQUIRED, plus ES_DISPLAY_REQUIRED.
    let flags: u32 = if display { 0x8000_0003 } else { 0x8000_0001 };
    let mut command = crate::background::command("powershell");
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "$k = Add-Type -Name Power -Namespace Cozzle -PassThru -MemberDefinition \
                 '[DllImport(\"kernel32.dll\")] public static extern uint SetThreadExecutionState(uint f);';\
                 [void]$k::SetThreadExecutionState([uint32]{flags});\
                 Wait-Process -Id $env:COZZLE_PID"
            ),
        ])
        .env("COZZLE_PID", pid.to_string());
    command
}

/// 일이 멈춘 뒤에도 잠자기 막기를 이만큼 더 둔다. 다음 차례를 잠깐 기다리는 사이에 잠들지 않게.
pub const AWAKE_GRACE: Duration = Duration::from_secs(30);

/// 잠자기 막기를 켜 둘지와 일이 멈춘 때. 켜기는 바로, 끄기는 일이 멈춘 뒤 `AWAKE_GRACE`가 지나서.
/// `on`은 지금 막고 있는지, `want`는 막을 일이 있는지다. 설정을 끈 것은 부르는 쪽이 바로 끈다.
pub fn awake_step(
    on: bool,
    want: bool,
    idle: Option<Instant>,
    now: Instant,
) -> (bool, Option<Instant>) {
    if want || !on {
        return (want, None);
    }
    let since = idle.unwrap_or(now);
    if now.duration_since(since) >= AWAKE_GRACE {
        (false, None)
    } else {
        (true, Some(since))
    }
}

/// The end of the transcript a hook record names. Reads only a `.jsonl` in the config folder of Claude Code.
fn transcript_tail(record: &Value) -> Option<String> {
    let transcript = Path::new(record["transcript"].as_str()?);
    let inside = sessions::home_dir()
        .map(|home| sessions::claude_dir(&home).join("projects"))
        .is_some_and(|projects| transcript.starts_with(projects));
    let plain = transcript.components().all(|c| {
        matches!(
            c,
            std::path::Component::Normal(_) | std::path::Component::RootDir
        )
    });
    if !inside || !plain || transcript.extension().is_none_or(|e| e != "jsonl") {
        return None;
    }
    tail(transcript)
}

fn tail(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES)))
        .ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// Whether the last line of the conversation is `[Request interrupted by user…]`.
fn last_turn_interrupted(text: &str) -> bool {
    let is_mark = |line: Value| {
        line["type"] == "user" && line["message"]["content"].to_string().contains("[Request interrupted by user")
    };
    last_message(text).is_some_and(is_mark)
}

/// The last `user` or `assistant` line of the main agent. File records, titles and the like can follow it, and older
/// versions write the lines of subagents (`isSidechain`) into the same transcript.
fn last_message(text: &str) -> Option<Value> {
    let is_message = |v: &Value| matches!(v["type"].as_str(), Some("user" | "assistant")) && v["isSidechain"] != true;
    text.lines().rev().filter_map(|line| serde_json::from_str::<Value>(line).ok()).find(is_message)
}

/// `<폴더>/<이름>`에 사용자만 읽게(0600) 원자적으로 쓴다. 폴더는 0700으로 만든다.
#[allow(dead_code)]
pub fn write_private(dir: &Path, name: &str, bytes: &[u8]) {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    if builder.create(dir).is_err() {
        return;
    }
    let part = dir.join(format!("{name}.{}.part", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(&part)
        .and_then(|mut file| file.write_all(bytes))
        .and_then(|()| std::fs::rename(&part, dir.join(name)));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
}

/// 훅이 없는 탭에서 이만큼 일하다 멈춰야 끝난 차례로 알린다. 잠깐 튄 출력에 울리지 않게 한다.
// ponytail: 출력 흐름만 보는 어림이다. 훅·OSC 7501을 못 받는 에이전트에만 쓴다.
pub const POLL_TURN_MIN: Duration = Duration::from_secs(10);

/// 에이전트 팀의 팀원으로 띄운 Claude Code인지(리더가 `--agent-name`·`--team-name`을 붙여 띄운다).
/// 팀원이 차례를 마친 것은 알리지 않는다. 묻는 것은 알린다.
pub fn is_teammate(argv: &[String]) -> bool {
    argv.iter()
        .any(|a| a == "--agent-name" || a == "--team-name" || a.starts_with("--team-name="))
}

/// The agent type of a teammate (`--agent-type`).
#[allow(dead_code)] // Only the app uses it.
pub fn teammate_type(argv: &[String]) -> Option<&str> {
    let at = argv.iter().position(|a| a == "--agent-type")?;
    argv.get(at + 1).map(String::as_str)
}

/// What the polls of one teammate add up to. "Finished" closes its tab, so every doubt counts against it: a
/// teammate that has only just started is idle too, the hooks tell of new instructions only with its first tool
/// call, a later idle reminder replaces the `Stop` record, and a turn stopped with Esc leaves none.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TeamTurn {
    idle: bool,
    works: bool,
    worked: bool,
    /// Background work is left, which closing the tab would end.
    pending: bool,
    /// A `Stop` record told what the last turn left running.
    stopped: bool,
    /// What the agent itself says now: it is idle by its session file, or by OSC 7501.
    file_idle: bool,
    exact: bool,
    failed: bool,
    /// The agent has quit after it had worked, and nothing else has run in its tab since.
    quit: bool,
}

#[allow(dead_code)] // Only the app uses it.
impl TeamTurn {
    /// Takes in one poll. `ended`: the agent has quit and its tab is back at the shell.
    pub fn step(&mut self, report: &Report, ended: bool) {
        if ended {
            // The next agent in this tab starts anew.
            *self = Self { quit: self.quit || (self.worked && !self.failed), failed: self.failed, ..Self::default() };
            return;
        }
        self.quit = false;
        let is_left = report.state == Some(Some(State::Background));
        self.works = !is_left && (matches!(report.state, Some(Some(_))) || matches!(report.session, Some(Session::Works | Session::Other)));
        self.idle = !self.works && (is_left || matches!(report.state, Some(None)));
        self.worked |= self.works || report.finished.is_some();
        self.file_idle = report.session == Some(Session::Idle);
        self.exact = report.exact;
        if self.works {
            (self.pending, self.stopped, self.failed) = (false, false, false);
        }
        self.failed |= report.failed;
        if let Some(done) = &report.finished {
            (self.pending, self.stopped) = (done.waits || done.background > 0, true);
            // The report knows what has ended since.
            if report.over && report.is_certain() {
                self.pending = false;
            }
        } else if self.file_idle {
            self.pending = false;
        }
        self.pending |= is_left || report.session == Some(Session::Shell);
    }

    /// Its work is done and it waits for new instructions. False while cozzle cannot tell.
    pub fn is_finished(self) -> bool {
        let is_sure = self.file_idle || (self.exact && self.stopped);
        self.quit || (self.idle && self.worked && !self.pending && !self.failed && is_sure)
    }

    /// It works, or background work of its last turn still does.
    pub fn is_working(self) -> bool {
        self.works || (self.idle && self.pending)
    }

    pub fn has_failed(self) -> bool {
        self.failed
    }
}

/// 끝난 차례 알림의 본문: 마지막 응답 첫 줄, 백그라운드 일이 남았으면 그 수.
#[allow(dead_code)] // 앱만 쓴다.
pub fn done_body(done: &Finished) -> String {
    let first = done
        .message
        .as_deref()
        .and_then(|m| m.lines().map(str::trim).find(|l| !l.is_empty()))
        .map_or_else(|| tr("app.agent.done").to_owned(), str::to_owned);
    if done.background == 0 {
        return first;
    }
    format!(
        "{first}\n{}",
        tr_args("app.agent.background_left", &[("n", &done.background)])
    )
}

/// 탭마다 기억하는 상태와 그 상태가 된 때, 알림을 띄웠는지.
#[derive(Clone, Debug)]
pub struct Tracked {
    pub state: State,
    since: Instant,
    alerted: bool,
}

impl Tracked {
    /// 지금 상태가 된 때.
    pub fn since(&self) -> Instant {
        self.since
    }
}

/// 새로 읽은 상태로 갱신한다. 입력 대기 알림을 띄울 때면 참을 함께 돌려준다.
/// 권한·질문 대기에만, 같은 대기에는 한 번만 띄우고, 대기로 바뀐 뒤 터미널 알림(`notice`)이 왔으면 띄우지 않는다.
pub fn step(
    prev: Option<&Tracked>,
    state: Option<State>,
    notice: Option<Instant>,
    now: Instant,
) -> (Option<Tracked>, bool) {
    let Some(state) = state else {
        return (None, false);
    };
    let kind = std::mem::discriminant(&state);
    let Some(prev) = prev.filter(|p| std::mem::discriminant(&p.state) == kind) else {
        let tracked = Tracked {
            state,
            since: now,
            alerted: false,
        };
        return (Some(tracked), false);
    };
    // 권한·질문이 아닌 기다림(무엇을 기다리는지 모르는 것)에는 알림을 띄우지 않는다.
    let asks = matches!(state, State::Waiting { asks: true, .. });
    let settled = asks && now.duration_since(prev.since) >= SETTLE;
    let alert = settled && !prev.alerted && notice.is_none_or(|at| at < prev.since);
    let tracked = Tracked {
        state,
        since: prev.since,
        alerted: prev.alerted || settled,
    };
    (Some(tracked), alert)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::fixtures;

    /// Contract: Claude Code hook payloads, in a session's order, with and without fields a newer
    /// version might add. Checks the state each one means, the turn end and the edit records.
    #[test]
    fn contract_hook_payloads() {
        let hooks = fixtures::json_lines("claude-code/hooks.jsonl");
        let event = |h: &Value| h["hook_event_name"].as_str().unwrap().to_owned();
        let expected: Vec<(&str, Option<(&str, Option<&str>)>)> = vec![
            ("SessionStart", Some(("idle", None))),
            ("UserPromptSubmit", Some(("busy", None))),
            ("PreToolUse", Some(("busy", None))),
            ("PermissionRequest", None),
            ("PostToolUse", Some(("busy", None))),
            ("PostToolUse", Some(("busy", None))),
            ("PermissionRequest", None),
            ("Notification", Some(("asking", Some("Claude needs your permission to use Bash")))),
            ("Notification", Some(("idle", None))),
            ("SubagentStop", None),
            ("Stop", Some(("idle", None))),
            ("SessionStart", None),
            ("SessionEnd", Some(("end", None))),
        ];
        for hooks in [hooks.clone(), hooks.iter().map(fixtures::with_unknown_field).collect()] {
            let got: Vec<_> = hooks
                .iter()
                .map(|h| (event(h), hook_event(h).map(|(s, m)| (s.to_owned(), m))))
                .collect();
            let want: Vec<_> = expected
                .iter()
                .map(|(e, r)| (e.to_string(), r.map(|(s, m)| (s.to_owned(), m.map(str::to_owned)))))
                .collect();
            assert_eq!(got, want);

            let stop = hooks.iter().find(|h| h["hook_event_name"] == "Stop").unwrap();
            let done = turn_end(stop, 7).unwrap();
            assert_eq!(
                finished(&serde_json::json!({ "done": done })),
                Some(Finished {
                    at: 7,
                    message: Some("Leap years now follow the 100 and 400 rules, and the date tests pass.".into()),
                    background: 1,
                    waits: true,
                    prompt: 0,
                })
            );

            // The whole session through `apply_hook`: state file, subagent mark and edit records.
            let dir = std::env::temp_dir().join(format!("cozzle-hook-contract-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            for hook in hooks.iter().take(10) {
                apply_hook(&dir, hook, &[41001]);
            }
            let record = hook_record(&dir, 41001).unwrap();
            assert_eq!(record_state(&record), None);
            assert!(dir.join(format!("sub-a1b2c3d4e5f60718.{SUB_DONE_EXT}")).is_file());
            let edits: Vec<HookEdit> = edit_files(&dir, 41001)
                .iter()
                .flat_map(|p| std::fs::read_to_string(p).unwrap().lines().map(str::to_owned).collect::<Vec<_>>())
                .filter_map(|l| parse_edit(&l))
                .collect();
            // The fixture records Unix paths, which are not absolute on Windows.
            #[cfg(unix)]
            assert!(matches!(&edits[..], [HookEdit::Shell(start, end, Some(cwd)), HookEdit::Files(_, files)]
                if start <= end && cwd == Path::new("/work/example-app")
                    && files == &[std::path::PathBuf::from("/work/example-app/src/date.rs")]));
            #[cfg(not(unix))]
            let _ = edits;
            apply_hook(&dir, &hooks[12], &[41001]);
            assert!(hook_record(&dir, 41001).is_none());
            let _ = std::fs::remove_dir_all(&dir);
        }

        // A hook event or notification kind this version does not know changes nothing.
        let mut unknown = hooks[1].clone();
        unknown["hook_event_name"] = "FutureEvent".into();
        assert_eq!(hook_event(&unknown), None);
        let mut note = hooks[7].clone();
        note["notification_type"] = "future_kind".into();
        assert_eq!(hook_event(&note), None);
    }

    /// Contract: the status Claude Code keeps in `<config>/sessions/<pid>.json`, and the
    /// interruption mark at the end of a transcript.
    #[test]
    fn contract_pid_status_and_interruption() {
        let info = fixtures::json("claude-code/session-pid.json");
        for info in [info.clone(), fixtures::with_unknown_field(&info)] {
            assert_eq!(
                parse(&info),
                Some(State::Waiting { what: Some("input needed".into()), asks: true })
            );
        }
        let mut info = info;
        info["status"] = "future_status".into();
        assert_eq!(parse(&info), None);

        let interrupted = fixtures::text("claude-code/interrupted.jsonl");
        assert!(last_turn_interrupted(&interrupted));
        assert!(last_turn_interrupted(&fixtures::with_unknowns(&interrupted)));
        assert!(!last_turn_interrupted(&fixtures::text("claude-code/session.jsonl")));
    }

    #[test]
    fn clips_notification_text() {
        assert_eq!(clip("  Task done\nsecond line"), "Task done");
        assert_eq!(clip("a\x1b[31mb\x07"), "a[31mb");
        assert_eq!(clip(&"x".repeat(5000)).len(), MESSAGE_MAX);
        assert_eq!(clip(""), "");
    }

    #[test]
    fn parses_status() {
        let info = |v: Value| parse(&v);
        assert_eq!(
            info(serde_json::json!({"status": "busy"})),
            Some(State::Busy)
        );
        assert_eq!(
            info(serde_json::json!({"status": "waiting", "waitingFor": "input needed"})),
            Some(State::Waiting {
                what: Some("input needed".into()),
                asks: true
            })
        );
        // 무엇을 기다리는지 모르면 표시만 하고 알림은 띄우지 않는다.
        assert_eq!(
            info(serde_json::json!({"status": "waiting"})),
            Some(State::Waiting {
                what: None,
                asks: false
            })
        );
        // 끝난 차례를 알리는 글은 쉬는 것이다.
        assert_eq!(
            info(
                serde_json::json!({"status": "waiting", "waitingFor": "Claude is waiting for your input"})
            ),
            None
        );
        assert_eq!(info(serde_json::json!({"status": "idle"})), None);
        assert_eq!(info(serde_json::json!({"status": "shell"})), None);
        assert_eq!(info(serde_json::json!({})), None);
    }

    #[test]
    fn hook_events_make_states() {
        let dir = std::env::temp_dir().join(format!("cozzle-hook-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Claude Code 훅 입력과 같은 모양.
        let hook = |event: &str, extra: Value| {
            let mut input = serde_json::json!({
                "session_id": "s-1",
                "hook_event_name": event,
                "cwd": "/tmp",
                "transcript_path": "/nowhere/s-1.jsonl",
            });
            if let (Some(input), Some(extra)) = (input.as_object_mut(), extra.as_object()) {
                input.extend(extra.clone());
            }
            apply_hook(&dir, &input, &[41, 42]);
        };
        let none = serde_json::json!({});
        hook("UserPromptSubmit", none.clone());
        assert_eq!(hook_state(&dir, 42), Some(Some(State::Busy)));
        // 다른 프로세스의 상태는 따르지 않는다.
        assert_eq!(hook_state(&dir, 7), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("s-1.state"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        hook(
            "Notification",
            serde_json::json!({
                "notification_type": "permission_prompt",
                "message": "Claude needs your permission to use Bash",
            }),
        );
        assert_eq!(
            hook_state(&dir, 41),
            Some(Some(State::Waiting {
                what: Some("Claude needs your permission to use Bash".into()),
                asks: true
            }))
        );
        // 모르는 알림은 상태를 바꾸지 않는다.
        hook(
            "Notification",
            serde_json::json!({"notification_type": "auth_success"}),
        );
        assert!(matches!(
            hook_state(&dir, 41),
            Some(Some(State::Waiting { asks: true, .. }))
        ));
        // 종류가 권한·질문이면 모르는 글이어도 답해야 하는 기다림이다.
        hook(
            "Notification",
            serde_json::json!({"notification_type": "elicitation_dialog", "message": "Pick one"}),
        );
        assert!(matches!(
            hook_state(&dir, 41),
            Some(Some(State::Waiting { asks: true, .. }))
        ));
        // 종류를 안 주는 판: 쉬는 알림 글은 쉬는 것, 권한 글은 기다림이다.
        hook(
            "Notification",
            serde_json::json!({"message": "Claude is waiting for your input"}),
        );
        assert_eq!(hook_state(&dir, 41), Some(None));
        hook(
            "Notification",
            serde_json::json!({"message": "Claude needs your permission to use Read"}),
        );
        assert!(matches!(
            hook_state(&dir, 41),
            Some(Some(State::Waiting { asks: true, .. }))
        ));
        hook(
            "Notification",
            serde_json::json!({"message": "Something else"}),
        );
        assert!(matches!(
            hook_state(&dir, 41),
            Some(Some(State::Waiting { asks: false, .. }))
        ));
        hook("PostToolUse", none.clone());
        assert_eq!(hook_state(&dir, 41), Some(Some(State::Busy)));
        // 대화 압축 뒤 SessionStart는 일하는 중을 지우지 않는다.
        hook("SessionStart", serde_json::json!({"source": "compact"}));
        assert_eq!(hook_state(&dir, 41), Some(Some(State::Busy)));
        hook("Stop", none.clone());
        assert_eq!(hook_state(&dir, 41), Some(None));
        hook("UserPromptSubmit", none.clone());
        hook("SessionStart", serde_json::json!({"source": "clear"}));
        assert_eq!(hook_state(&dir, 41), Some(None));
        hook(
            "SessionEnd",
            serde_json::json!({"reason": "prompt_input_exit"}),
        );
        assert!(!dir.join("s-1.state").exists());
        // 파일 이름으로 못 쓰는 세션 id는 남기지 않는다.
        apply_hook(
            &dir,
            &serde_json::json!({"session_id": "../x", "hook_event_name": "Stop"}),
            &[1],
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn idle_reminders_dialogs_and_unprompted_turns_raise_nothing() {
        // The idle reminder is recognized in any text form the agent sends, and nothing else is.
        assert!(is_idle_reminder("Claude is waiting for your input"));
        assert!(!is_idle_reminder("Claude needs your permission"));
        assert!(!is_idle_reminder("Agent turn complete"));
        // A dialog (OSC 7501 blocked, no kind) and `waitingFor: dialog open` are no request.
        assert_eq!(
            from_program_status("blocked", None),
            Some(Some(State::Waiting { what: None, asks: false }))
        );
        assert_eq!(
            waiting(Some("dialog open".into()), None),
            Some(State::Waiting { what: Some("dialog open".into()), asks: false })
        );
        // A turn is news only when a prompt after app start led to it.
        let done = |at, prompt| Finished { at, message: None, background: 0, waits: false, prompt };
        assert!(turn_is_news(&done(20, 15), 10, false, 12));
        assert!(!turn_is_news(&done(20, 0), 10, false, 12), "no prompt seen");
        assert!(!turn_is_news(&done(20, 11), 10, false, 12), "prompt from an earlier app run");
        assert!(!turn_is_news(&done(10, 15), 10, false, 12), "already announced");
        assert!(!turn_is_news(&done(20, 15), 10, true, 12), "teammate");
    }

    #[test]
    fn hook_carries_the_last_prompt_to_the_finished_turn() {
        let dir = std::env::temp_dir().join(format!("cozzle-hook-prompt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let hook = |event: &str| {
            let input = serde_json::json!({"session_id": "s-p", "hook_event_name": event});
            apply_hook(&dir, &input, &[71]);
            hook_record(&dir, 71).as_ref().and_then(finished)
        };
        // A resumed session's Stop and an idle reminder come with no prompt.
        assert_eq!(hook("SessionStart"), None);
        assert_eq!(hook("Stop").unwrap().prompt, 0);
        assert_eq!(hook("Notification").map(|d| d.prompt), Some(0), "the reminder at the prompt ends no other turn");
        // After a prompt, later events keep it and the next Stop carries it.
        hook("UserPromptSubmit");
        hook("PostToolUse");
        assert!(hook("Stop").unwrap().prompt > 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// What Claude Code 2.1.358 reported in each case, recorded with a stand-in for its API: hook events, the
    /// `status` of the session file and OSC 7501 (the state and the work it lists).
    #[test]
    fn a_turn_that_ended_with_work_left_does_not_look_busy() {
        let dir = std::env::temp_dir().join(format!("cozzle-hook-left-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let event = |name: &str| serde_json::json!({"session_id": "s-l", "hook_event_name": name});
        let stop = |tasks: &[(&str, &str)]| {
            let list: Vec<_> = tasks.iter().map(|(id, kind)| serde_json::json!({"id": id, "type": kind, "status": "running", "description": "Long wait"})).collect();
            let mut stop = event("Stop");
            stop["background_tasks"] = list.into();
            stop
        };
        let by_subagent = |name: &str| {
            let mut input = event(name);
            input["agent_id"] = "a1".into();
            input["tool_name"] = "Bash".into();
            input
        };
        let asks = || {
            let mut input = event("Notification");
            input["notification_type"] = "permission_prompt".into();
            input
        };
        let transcript = std::cell::RefCell::new(String::new());
        let settle = |hooks: &[Value], file: Session, word: Option<&str>, live: Option<&[&str]>| {
            let _ = std::fs::remove_dir_all(&dir);
            hooks.iter().for_each(|hook| apply_hook(&dir, hook, &[81]));
            let record = hook_record(&dir, 81).unwrap();
            let status = match file {
                Session::Works => Some(State::Busy),
                _ => None,
            };
            let task = |id: &&str| Task { id: (*id).into(), title: "Long wait".into(), since: 5, ..Task::default() };
            let live: Option<Vec<Task>> = live.map(|ids| ids.iter().map(task).collect());
            let (state, over) = turn_of(&record, || Some(transcript.borrow().clone()));
            let read = Report {
                state: merge(Some(state), Some(status)),
                session: Some(file),
                over,
                stop_lost: over && !is_over(&record),
                tasks: tasks_left(&dir, &record),
                ..Report::default()
            };
            let report = read.settle(word.map(|w| (w, None)), live.as_deref());
            (report.state.unwrap(), report.tasks.len())
        };
        let settled = |hooks: &[Value], file, word: Option<&str>, live: &[&str]| settle(hooks, file, word, word.map(|_| live));
        // Before 2.1.326 OSC 7501 names no work.
        let settled_unlisted = |hooks: &[Value], word| settle(hooks, Session::Works, word, None);
        let (prompt, tool) = (event("UserPromptSubmit"), event("PostToolUse"));
        let turn = |end: Value| vec![prompt.clone(), tool.clone(), end];
        let (busy, left, rests) = (Some(State::Busy), Some(State::Background), None);
        let works = Some("working");
        use Session::{Idle, Shell, Works};

        // During the turn.
        assert_eq!(settled(&[prompt.clone(), tool.clone()], Works, works, &["b1"]), (busy.clone(), 1));
        // A command, a monitor, a subagent or a workflow is left: the session still says it works.
        for kind in ["shell", "monitor"] {
            assert_eq!(settled(&turn(stop(&[("b1", kind)])), Shell, works, &["b1"]), (left.clone(), 1));
            assert_eq!(settled(&turn(stop(&[("b1", kind)])), Shell, None, &[]), (left.clone(), 1), "without OSC 7501");
        }
        for kind in ["subagent", "workflow"] {
            assert_eq!(settled(&turn(stop(&[("a1", kind)])), Works, works, &["a1"]), (left.clone(), 1));
            assert_eq!(settled(&turn(stop(&[("a1", kind)])), Works, None, &[]), (left.clone(), 1), "without OSC 7501");
        }
        // The next turn that a command does not outlive ends with `done`, although the command still runs.
        assert_eq!(settled(&turn(stop(&[("b1", "shell")])), Shell, Some("done"), &["b1"]), (left.clone(), 1));
        // The tools of a subagent go on after the turn.
        let mut hooks = turn(stop(&[("a1", "subagent")]));
        hooks.extend([by_subagent("PreToolUse"), by_subagent("PostToolUse")]);
        assert_eq!(settled(&hooks, Works, works, &["a1"]), (left.clone(), 1));
        // It asked, and the user answered: no hook tells that.
        hooks.push(asks());
        assert_eq!(settled(&hooks, Works, works, &["a1"]), (left.clone(), 1));
        assert!(matches!(settled(&hooks, Works, Some("blocked"), &["a1"]).0, Some(State::Waiting { .. })));
        // Without an end of its own: OSC 7501 has dropped it, or its `SubagentStop` came.
        assert_eq!(settled(&turn(stop(&[("a1", "subagent")])), Idle, Some("done"), &[]), (rests.clone(), 0));
        let mut hooks = turn(stop(&[("a1", "subagent")]));
        hooks.push(by_subagent("SubagentStop"));
        assert_eq!(settled(&hooks, Works, None, &[]), (rests.clone(), 0), "its result wakes the agent");
        // A teammate in a tab of its own is listed as long as it is in the team; nothing changes after later turns.
        assert_eq!(settled(&turn(stop(&[("t1", "teammate")])), Works, works, &["t1"]), (rests.clone(), 0));
        assert_eq!(settled(&turn(stop(&[("t1", "teammate")])), Works, None, &[]), (rests.clone(), 0));
        // One inside the lead's process is listed only while it works. After that, `working` is a turn its message leads.
        assert_eq!(settled(&turn(stop(&[("t1", "teammate")])), Works, works, &[]), (busy.clone(), 0));
        // For one in a tab of its own only the transcript tells such a turn. The next `Stop` ends it.
        let message = |time: &str| format!("{{\"type\":\"user\",\"timestamp\":\"{time}\",\"message\":{{\"role\":\"user\",\"content\":\"Another Claude session sent a message:\\n<teammate-message teammate_id=\\\"tester\\\">\\ndone\"}}}}\n");
        transcript.replace(message("2099-01-01T00:00:00.000Z"));
        for word in [works, None] {
            assert_eq!(settled(&turn(stop(&[("t1", "teammate")])), Works, word, &["t1"]), (busy.clone(), 0));
        }
        transcript.borrow_mut().push_str("{\"type\":\"user\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"[Request interrupted by user]\"}]}}\n");
        assert_eq!(settled(&turn(stop(&[("t1", "teammate")])), Works, works, &["t1"]), (rests.clone(), 0));
        transcript.replace(message("2020-01-01T00:00:00.000Z"));
        assert_eq!(settled(&turn(stop(&[("t1", "teammate")])), Works, works, &["t1"]), (rests.clone(), 0));
        // Esc in the very turn that starts it, so that no `Stop` has named it yet.
        let started = [prompt.clone(), tool.clone(), event("Interrupt")];
        assert_eq!(settled(&started, Works, works, &["t7k0fh0d1"]), (rests.clone(), 0));
        assert_eq!(settled(&started[..2], Works, works, &["t7k0fh0d1"]), (busy.clone(), 0), "no second row for it");
        // An API error ends the turn, and the rest stays as it was.
        let failed = [stop(&[("t1", "teammate")]), prompt.clone(), event("StopFailure")];
        assert_eq!(settled(&failed, Works, works, &["t1"]), (rests.clone(), 0));
        let failed = [stop(&[("a1", "subagent")]), prompt.clone(), event("StopFailure")];
        assert_eq!(settled(&failed, Works, works, &["a1"]), (left.clone(), 1));
        assert_eq!(settled(&turn(stop(&[("t1", "teammate"), ("b1", "shell")])), Works, works, &["t1", "b1"]), (left.clone(), 1));
        // Esc while a subagent runs: neither the file nor OSC 7501 says anything.
        let mut hooks = turn(stop(&[("a1", "subagent")]));
        hooks.extend([prompt.clone(), event("Interrupt")]);
        assert_eq!(settled(&hooks, Works, works, &["a1"]), (left.clone(), 1));
        // Esc with a command left, and with nothing left.
        assert_eq!(settled(&[prompt.clone(), event("Interrupt")], Shell, Some("idle"), &["b1"]), (left.clone(), 1));
        assert_eq!(settled(&[prompt.clone(), event("Interrupt")], Idle, Some("idle"), &[]), (rests.clone(), 0));
        // A lost `Stop`.
        assert_eq!(settled(&[prompt.clone(), tool.clone()], Shell, works, &["b1"]), (left.clone(), 1));
        assert_eq!(settled(&[prompt.clone(), tool.clone()], Idle, None, &[]), (rests.clone(), 0));
        // A lost `Stop` with a subagent or a teammate left: only the transcript tells the end of the turn.
        let line = |kind: &str, time: &str, reason: &str| {
            let message = serde_json::json!({"stop_reason": reason, "content": [{"type": "text", "text": "ok"}]});
            serde_json::json!({"type": kind, "timestamp": time, "message": message}).to_string() + "\n"
        };
        let (later, earlier) = ("2099-01-01T00:00:01.000Z", "2020-01-01T00:00:00.000Z");
        let lost = [prompt.clone(), tool.clone()];
        let sub = "a1b2c3d4e5f607182";
        transcript.replace(line("assistant", later, "end_turn"));
        assert_eq!(settled(&lost, Works, works, &[sub]), (left.clone(), 1));
        assert_eq!(settled(&lost, Works, works, &["t7k0fh0d1"]), (rests.clone(), 0), "a teammate has its own row");
        for word in [works, None] {
            let hooks = [&turn(stop(&[("t1", "teammate")]))[..], &lost].concat();
            let read = settled_unlisted(&hooks, word);
            assert_eq!(read, (left.clone(), 0), "nothing names what is left, so it does not look finished");
        }
        // The subagent works on, asks, and gets its answer.
        let mut hooks = lost.to_vec();
        hooks.push(by_subagent("PostToolUse"));
        assert_eq!(settled(&hooks, Works, works, &[sub]), (left.clone(), 1));
        hooks.push(asks());
        assert!(matches!(settled(&hooks, Session::Other, Some("blocked"), &[sub]).0, Some(State::Waiting { .. })));
        assert!(matches!(settled(&hooks, Session::Other, None, &[]).0, Some(State::Waiting { .. })));
        assert_eq!(settled(&hooks, Works, works, &[sub]), (left.clone(), 1));
        hooks.push(by_subagent("PostToolUse"));
        assert_eq!(settled(&hooks, Works, works, &[sub]), (left.clone(), 1));
        // It crashed, so that no `SubagentStop` comes either.
        for word in [Some("done"), None] {
            assert_eq!(settled(&lost, Idle, word, &[]), (rests.clone(), 0));
        }
        // An API error ended the turn, and `StopFailure` got lost or is not known to this version.
        let error = line("assistant", later, "stop_sequence").replacen('{', "{\"isApiErrorMessage\":true,", 1);
        transcript.replace(error);
        assert_eq!(settled(&lost, Works, works, &[sub]), (left.clone(), 1));
        // The turn goes on: the end is that of the turn before, a tool runs, a subagent of an older version ended, or
        // a hook of the user made the agent go on.
        let end = line("assistant", later, "end_turn");
        for text in [
            line("assistant", earlier, "end_turn"),
            line("assistant", later, "tool_use"),
            line("assistant", later, "tool_use") + &end.replacen('{', "{\"isSidechain\":true,", 1),
            end.clone() + &line("user", later, ""),
        ] {
            transcript.replace(text);
            assert_eq!(settled(&lost, Works, works, &[sub]), (busy.clone(), 1));
            assert_eq!(settled(&lost, Works, None, &[]), (busy.clone(), 0), "without OSC 7501");
        }
        // The turn that a teammate's message leads can lose its `Stop` too.
        let mate = turn(stop(&[("t1", "teammate")]));
        transcript.replace(message("2099-01-01T00:00:00.000Z") + &line("assistant", later, "tool_use"));
        assert_eq!(settled(&mate, Works, works, &["t1"]), (busy.clone(), 0));
        transcript.replace(message("2099-01-01T00:00:00.000Z") + &end);
        assert_eq!(settled(&mate, Works, works, &["t1"]), (rests.clone(), 0));
        transcript.take();
        // After the turn it compacts, or a hook of the user makes it go on, also while a command is left.
        assert_eq!(settled(&turn(stop(&[])), Works, works, &[]), (busy.clone(), 0));
        assert_eq!(settled(&turn(stop(&[("b1", "shell")])), Works, works, &["b1"]), (busy, 1));
        // A dialog is no turn.
        assert_eq!(settled(&turn(stop(&[("b1", "shell")])), Session::Other, works, &["b1"]), (left.clone(), 1));
        // The process that resumes the session has none of the commands of the one before.
        let mut hooks = turn(stop(&[("b1", "shell")]));
        hooks.push(event("SessionStart"));
        assert_eq!(settled(&hooks, Idle, None, &[]), (rests.clone(), 0));
        assert_eq!(tasks_left(&dir, &hook_record(&dir, 81).unwrap()), []);
        // An idle reminder does not forget the command.
        let mut hooks = turn(stop(&[("b1", "shell")]));
        let mut reminder = event("Notification");
        reminder["notification_type"] = "idle_prompt".into();
        hooks.push(reminder);
        assert_eq!(settled(&hooks, Shell, None, &[]), (left, 1));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Turns recorded with Claude Code 2.1.358 and a stand-in for its API, not a user's session: hook events, the status
    /// of the session file and OSC 7501, each with its time. Compares what the tab shows between them with what it showed
    /// up to 0.38.0, which took the state from OSC 7501 alone where there is one.
    #[test]
    fn recorded_turns_end_although_work_is_left() {
        use crate::program_status::{Event, Scanner};
        let (busy, left, rests) = (Some(State::Busy), Some(State::Background), None);
        let ended = [rests.clone(), left.clone(), rests.clone()];
        for (name, now, before) in [
            ("command", &ended[..], &[rests.clone(), busy.clone(), rests.clone()][..]),
            ("subagent", &ended, &[rests.clone(), busy.clone(), rests.clone()]),
            // The ring stayed on for as long as the teammate, or the subagent that never answers, was there.
            ("teammate", std::slice::from_ref(&rests), &[rests.clone(), busy.clone()]),
            ("esc-with-subagent", &[rests.clone(), left.clone(), busy.clone(), left.clone()], &[rests.clone(), busy.clone()]),
        ] {
            let dir = std::env::temp_dir().join(format!("cozzle-hook-replay-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let events = fixtures::json_lines(&format!("claude-code/turns/{name}.jsonl"));
            let (mut status, mut word) = (None, None);
            let mut live: Option<Vec<Task>> = None;
            let (mut shown, mut shown_before) = (Vec::new(), Vec::new());
            for (i, event) in events.iter().enumerate() {
                if event["hook"].is_object() {
                    let mut input = event["hook"].clone();
                    input["session_id"] = "s-r".into();
                    apply_hook(&dir, &input, &[82]);
                }
                if let Some(file) = event["file"].as_str() {
                    status = Some(file);
                }
                let osc = event["osc"].as_str().map(|body| format!("\x1b]7501;{body}\x07")).unwrap_or_default();
                for told in Scanner::default().feed(osc.as_bytes()) {
                    match told {
                        Event::Status { state, .. } => word = Some(state),
                        Event::Task { id, is_live: true, .. } => live.get_or_insert_default().push(Task { id, ..Task::default() }),
                        Event::Task { id, .. } => live.get_or_insert_default().retain(|task| task.id != id),
                        Event::Query => {}
                    }
                }
                // Events within a second belong together: a poll comes every two.
                let next = events.get(i + 1).map_or(f64::MAX, |next| next["t"].as_f64().unwrap());
                if next - event["t"].as_f64().unwrap() < 1. {
                    continue;
                }
                let record = hook_record(&dir, 82).unwrap();
                let (state, over) = turn_of(&record, || None);
                let file = status.map(|status| parse(&serde_json::json!({"status": status})));
                let read = Report {
                    state: merge(Some(state), file),
                    session: status.map(Session::of),
                    over,
                    tasks: tasks_left(&dir, &record),
                    ..Report::default()
                };
                let word = word.as_deref().unwrap();
                shown.push(read.settle(Some((word, None)), live.as_deref()).state.unwrap());
                shown_before.push(from_program_status(word, None).unwrap());
            }
            shown.dedup();
            shown_before.dedup();
            assert_eq!((&shown[..], &shown_before[..]), (now, before), "{name}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Times measured with Claude Code 2.1.358: the mark of the title changes at once with Esc and with the end of the
    /// turn, and the hook about a prompt comes 6 seconds after it.
    #[test]
    fn the_title_ends_a_turn_that_no_hook_ended() {
        assert!(title_rests("✳ Claude Code"));
        assert!(!title_rests("◐ Claude Code") && !title_rests("⠂ Claude Code") && !title_rests("Claude Code") && !title_rests(""));
        let task = |id: &str, kind: &str| Task { id: id.into(), kind: Some(kind.into()), ..Task::default() };
        let busy = |listed: &[Task], before_tool| Report {
            state: Some(Some(State::Busy)),
            hooked: true,
            tasks: listed.to_vec(),
            before_tool,
            ..Report::default()
        };
        let ends = |report: Report, secs| {
            let mut report = report.settle(None, None);
            let is_ended = report.end_by_title(Duration::from_secs(secs));
            (is_ended, report.state.unwrap(), report.tasks.len())
        };
        assert_eq!(ends(busy(&[], false), 2), (true, None, 0));
        assert_eq!(ends(busy(&[], false), 1), (false, Some(State::Busy), 0), "a new turn may just begin");
        assert_eq!(ends(busy(&[], true), 7), (false, Some(State::Busy), 0), "a prompt may be up");
        assert_eq!(ends(busy(&[], true), 10), (true, None, 0));
        // A command that ran before this turn is still there. A subagent is not: the title would say so.
        let listed = [task("b1", "shell"), task("m1", "monitor"), task("a1", "subagent")];
        assert_eq!(ends(busy(&listed, false), 2), (true, Some(State::Background), 2));
        let asks = Report { state: Some(waiting(None, Some(true))), ..busy(&[], false) };
        assert!(matches!(ends(asks, 99), (false, Some(State::Waiting { .. }), 0)));
    }

    #[test]
    fn work_left_is_awake_and_worth_a_question_but_no_turn() {
        assert!(keeps_awake(Some(&State::Background)) && holds_work(true, Some(&State::Background), false));
        assert!(!State::Background.in_turn());
        let mut turn = TeamTurn::default();
        let report = |state| Report { state: Some(state), exact: true, over: true, session: Some(Session::Works), ..Report::default() };
        turn.step(&Report { over: false, ..report(Some(State::Busy)) }, false);
        turn.step(&report(Some(State::Background)), false);
        assert!(turn.is_working() && !turn.is_finished(), "closing its tab would end the work");
        // Its state changes from the turn to what is left, and the time starts anew.
        let start = Instant::now();
        let (busy, _) = step(None, Some(State::Busy), None, start);
        let later = start + Duration::from_secs(9);
        let (left, _) = step(busy.as_ref(), Some(State::Background), None, later);
        assert_eq!(left.unwrap().since(), later);
    }

    #[test]
    fn program_status_maps_to_states() {
        assert_eq!(from_program_status("working", None), Some(Some(State::Busy)));
        assert_eq!(
            from_program_status("blocked", Some("permission")),
            Some(Some(State::Waiting {
                what: Some("permission".into()),
                asks: true
            }))
        );
        for idle in ["done", "idle", "error"] {
            assert_eq!(from_program_status(idle, None), Some(None));
        }
        assert_eq!(from_program_status("future", None), None);
    }

    #[test]
    fn done_body_and_teammates() {
        let mut done = Finished {
            at: 1,
            message: Some("\n  다 고쳤어요.\n자세히는…".into()),
            background: 0,
            waits: false,
            prompt: 0,
        };
        assert_eq!(done_body(&done), "다 고쳤어요.");
        done.background = 2;
        assert_eq!(
            done_body(&done),
            format!(
                "다 고쳤어요.\n{}",
                tr_args("app.agent.background_left", &[("n", &2)])
            )
        );
        done.message = None;
        assert!(done_body(&done).starts_with(tr("app.agent.done")));
        let argv = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(is_teammate(&argv(&["claude", "--agent-name", "tester", "--team-name", "t"])));
        assert!(!is_teammate(&argv(&["claude", "--resume", "x"])));
        assert_eq!(teammate_type(&argv(&["claude", "--agent-type", "Explore"])), Some("Explore"));
        assert_eq!(teammate_type(&argv(&["claude", "--agent-type"])), None);
    }

    #[test]
    fn a_teammate_is_finished_only_when_it_worked_and_rests() {
        let report = |state: Option<Option<State>>, session: Option<Session>| Report { state, session, ..Report::default() };
        let stopped = |background, session| Report {
            finished: Some(Finished { at: 1, message: None, background, waits: false, prompt: 0 }),
            ..report(Some(None), session)
        };
        let exact = |report: Report| Report { exact: true, ..report };
        let after = |reports: &[Report]| {
            let mut turn = TeamTurn::default();
            reports.iter().for_each(|r| turn.step(r, false));
            turn
        };
        let busy = || report(Some(Some(State::Busy)), Some(Session::Works));
        let idle = |session| report(Some(None), session);
        let (rests, shell) = (Some(Session::Idle), Some(Session::Shell));
        assert!(!after(&[idle(rests)]).is_finished(), "it has not started its work yet");
        assert!(!after(&[busy()]).is_finished());
        assert!(after(&[busy(), idle(rests)]).is_finished(), "also a turn stopped with Esc");
        assert!(after(&[stopped(0, rests)]).is_finished(), "a turn shorter than the poll");
        assert!(!after(&[stopped(0, rests), busy()]).is_finished(), "new instructions");
        assert!(!after(&[busy(), report(None, None)]).is_finished(), "a state nobody reports");
        // The hooks stay idle until the first tool call; the session file knows.
        for idle in [idle(Some(Session::Works)), exact(idle(Some(Session::Works)))] {
            let called = after(&[stopped(0, rests), idle]);
            assert!(!called.is_finished() && called.is_working());
        }
        // Esc writes no `Stop` record, so nothing but the file tells of a background shell that is left.
        for left in [idle(shell), exact(idle(shell))] {
            let left = after(&[busy(), left]);
            assert!(!left.is_finished() && left.is_working());
        }
        // Without the file only OSC 7501 together with a `Stop` record is enough.
        assert!(!after(&[busy(), stopped(0, None)]).is_finished());
        assert!(!after(&[busy(), exact(idle(None))]).is_finished(), "Esc, and maybe a shell left");
        assert!(after(&[busy(), exact(stopped(0, None))]).is_finished());
        assert!(after(&[busy(), exact(stopped(0, None)), exact(idle(None))]).is_finished(), "the idle reminder");
        let left = after(&[exact(stopped(1, None)), exact(idle(None))]);
        assert!(!left.is_finished() && left.is_working(), "a background shell still runs");
        // An error is no finished work, until it gets on.
        let error = Report { failed: true, ..exact(stopped(0, rests)) };
        let failed = after(&[busy(), error.clone(), idle(rests)]);
        assert!(!failed.is_finished() && failed.has_failed());
        assert!(after(&[busy(), error, busy(), idle(rests)]).is_finished());
    }

    #[test]
    fn a_teammate_that_quits_leaves_nothing_to_the_next_agent_in_its_tab() {
        let report = |state, session| Report { state: Some(state), session: Some(session), ..Report::default() };
        let mut turn = TeamTurn::default();
        turn.step(&Report::default(), true);
        assert!(!turn.is_finished(), "it never got to work");
        turn.step(&report(Some(State::Busy), Session::Works), false);
        for _ in 0..2 {
            turn.step(&Report::default(), true);
            assert!(turn.is_finished());
        }
        turn.step(&report(None, Session::Idle), false);
        assert!(!turn.is_finished(), "another agent, which has not worked yet");
    }

    #[test]
    fn a_terminal_prints_until_it_was_silent_for_a_while() {
        let start = Instant::now();
        assert!(!is_printing(None, start));
        assert!(is_printing(Some(start), start));
        assert!(!is_printing(Some(start), start + OUTPUT_SILENT));
    }

    #[test]
    fn hook_beats_session_file_except_known_cases() {
        let busy = Some(Some(State::Busy));
        let idle = Some(None);
        let asking = Some(wait_asking());
        // 팀원 때문에 세션 파일이 busy여도 훅이 쉰다고 하면 쉰다.
        assert_eq!(merge(idle.clone(), busy.clone()), idle);
        // Esc로 멈춘 차례: 훅은 busy, 세션 파일은 idle.
        assert_eq!(merge(busy.clone(), idle.clone()), idle);
        // 터미널에서 답한 뒤의 busy.
        assert_eq!(merge(asking.clone(), busy.clone()), busy);
        assert_eq!(merge(asking.clone(), idle.clone()), asking);
        assert_eq!(merge(None, busy.clone()), busy);
        assert_eq!(merge(None, None), None);
    }

    #[test]
    fn stop_hook_leaves_the_finished_turn() {
        let dir = std::env::temp_dir().join(format!("cozzle-hook-done-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let stop = |extra: Value| {
            let mut input = serde_json::json!({"session_id": "s-3", "hook_event_name": "Stop"});
            input.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            apply_hook(&dir, &input, &[61]);
            hook_record(&dir, 61).as_ref().and_then(finished)
        };
        let done = stop(serde_json::json!({
            "last_assistant_message": "  고쳤습니다.\n",
            "background_tasks": [
                {"id": "1", "type": "shell", "status": "running", "description": "dev"},
                {"id": "2", "type": "monitor", "status": "running", "description": "log"},
            ],
        }))
        .unwrap();
        assert_eq!(done.message.as_deref(), Some("고쳤습니다."));
        assert_eq!((done.background, done.waits), (2, false));
        // 서브 에이전트·워크플로를 기다리는 차례 끝은 완료가 아니다.
        let done = stop(serde_json::json!({
            "background_tasks": [{"id": "3", "type": "subagent", "status": "running", "description": "x"}],
        }))
        .unwrap();
        assert!(done.waits && done.message.is_none());
        // The `Stop` of a subagent is no turn of the lead, and it leaves the lead's record alone.
        assert_eq!(stop(serde_json::json!({"agent_id": "a1"})), Some(done));
        // SubagentStop은 끝 표시만 남긴다.
        apply_hook(
            &dir,
            &serde_json::json!({"session_id": "s-3", "hook_event_name": "SubagentStop", "agent_id": "a9"}),
            &[61],
        );
        assert!(dir.join(format!("sub-a9.{SUB_DONE_EXT}")).is_file());
        // 다음 이벤트는 끝난 차례를 지운다.
        apply_hook(
            &dir,
            &serde_json::json!({"session_id": "s-3", "hook_event_name": "UserPromptSubmit"}),
            &[61],
        );
        assert_eq!(hook_record(&dir, 61).as_ref().and_then(finished), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Feeds absolute Unix paths (`/w/a.rs`) as agent input; they are not absolute on Windows.
    #[cfg(unix)]
    #[test]
    fn hook_records_keep_the_last_usage() {
        let dir = std::env::temp_dir().join(format!("cozzle-hook-usage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let usage = || hook_record(&dir, 71).map(|r| r["usage"].clone());
        let event = |input: Value| apply_hook(&dir, &input, &[71]);
        event(serde_json::json!({"session_id": "o-1", "hook_event_name": "UserPromptSubmit"}));
        assert_eq!(usage(), Some(Value::Null));
        // A usage-only event updates the record and keeps its state.
        let report = serde_json::json!({"model": "m-1", "context_left": 75.0});
        event(serde_json::json!({"session_id": "o-1", "hook_event_name": "Usage", "usage": report}));
        assert_eq!(usage(), Some(report.clone()));
        assert_eq!(hook_state(&dir, 71), Some(Some(State::Busy)));
        // Later events without usage keep the last one.
        event(serde_json::json!({"session_id": "o-1", "hook_event_name": "Stop"}));
        assert_eq!(usage(), Some(report));
        assert_eq!(hook_state(&dir, 71), Some(None));
        // A usage-only event for a session with no record writes nothing.
        event(serde_json::json!({"session_id": "o-2", "hook_event_name": "Usage", "usage": {}}));
        assert!(!dir.join("o-2.state").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn hook_records_name_the_session_of_a_process() {
        let dir = std::env::temp_dir().join(format!("cozzle-hook-session-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        apply_hook(&dir, &serde_json::json!({"session_id": "s-1", "hook_event_name": "SessionStart"}), &[81]);
        apply_hook(&dir, &serde_json::json!({"session_id": "s-2", "hook_event_name": "SessionStart"}), &[82]);
        assert_eq!(session_of(&dir, 81).as_deref(), Some("s-1"));
        assert_eq!(session_of(&dir, 82).as_deref(), Some("s-2"));
        assert_eq!(session_of(&dir, 83), None);
        // A session that ended leaves nothing to resume.
        apply_hook(&dir, &serde_json::json!({"session_id": "s-1", "hook_event_name": "SessionEnd"}), &[81]);
        assert_eq!(session_of(&dir, 81), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn stale_busy_settles_only_without_output() {
        let now = Instant::now();
        let busy = Some(Some(State::Busy));
        assert_eq!(settle_stale(busy.clone(), Some(now - Duration::from_secs(1)), now), busy);
        assert_eq!(settle_stale(busy.clone(), Some(now - STALE_BUSY), now), Some(None));
        assert_eq!(settle_stale(busy, None, now), Some(None));
        let asks = Some(Some(State::Waiting { what: None, asks: true }));
        assert_eq!(settle_stale(asks.clone(), None, now), asks);
    }

    // Hook payload paths are Unix paths.
    #[cfg(unix)]
    #[test]
    fn hook_records_edits_and_shell_windows() {
        let dir = std::env::temp_dir().join(format!("cozzle-hook-edits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let hook = |event: &str, tool: &str, extra: Value| {
            let mut input = serde_json::json!({
                "session_id": "s-2",
                "hook_event_name": event,
                "cwd": "/w",
                "tool_name": tool,
            });
            if let (Some(input), Some(extra)) = (input.as_object_mut(), extra.as_object()) {
                input.extend(extra.clone());
            }
            apply_hook(&dir, &input, &[51]);
        };
        let lines = || {
            std::fs::read_to_string(dir.join("s-2.edits"))
                .unwrap()
                .lines()
                .filter_map(parse_edit)
                .collect::<Vec<_>>()
        };
        hook(
            "PostToolUse",
            "Edit",
            serde_json::json!({"tool_input": {"file_path": "/w/a.rs", "old_string": "secret"}}),
        );
        hook(
            "PostToolUse",
            "NotebookEdit",
            serde_json::json!({"tool_input": {"notebook_path": "n.ipynb"}}),
        );
        // 읽기 도구와 PreToolUse 편집은 남기지 않는다.
        hook(
            "PostToolUse",
            "Read",
            serde_json::json!({"tool_input": {"file_path": "/w/b.rs"}}),
        );
        hook(
            "PreToolUse",
            "Write",
            serde_json::json!({"tool_input": {"file_path": "/w/c.rs"}}),
        );
        let found = lines();
        assert!(
            matches!(&found[..], [HookEdit::Files(_, a), HookEdit::Files(_, b)]
            if a == &[std::path::PathBuf::from("/w/a.rs")] && b == &[std::path::PathBuf::from("/w/n.ipynb")])
        );
        // 파일 내용·명령 글은 남기지 않는다.
        let text = std::fs::read_to_string(dir.join("s-2.edits")).unwrap();
        assert!(!text.contains("secret") && !text.contains("rm -rf"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("s-2.edits"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // 셸 명령: 시작 줄의 시각부터 끝까지.
        let bash = |id: &str| serde_json::json!({"tool_use_id": id, "tool_input": {"command": "rm -rf x"}});
        hook("PreToolUse", "Bash", bash("b1"));
        let start = std::fs::read_to_string(dir.join("s-2.edits"))
            .unwrap()
            .lines()
            .last()
            .and_then(|l| serde_json::from_str::<Value>(l).ok())
            .and_then(|v| v["at"].as_u64())
            .unwrap();
        hook("PostToolUse", "Bash", bash("b1"));
        let Some(HookEdit::Shell(from, to, cwd)) = lines().pop() else {
            panic!("셸 줄이 없다");
        };
        assert_eq!(from, start);
        assert!(to >= from);
        assert_eq!(cwd.as_deref(), Some(Path::new("/w")));
        // 시작 줄이 없으면 걸린 시간으로 시작을 셈한다.
        hook(
            "PostToolUse",
            "Bash",
            serde_json::json!({"tool_use_id": "b2", "duration_ms": 3000}),
        );
        let Some(HookEdit::Shell(from, to, _)) = lines().pop() else {
            panic!("셸 줄이 없다");
        };
        assert_eq!(to - from, 3000);

        // 커지면 끝의 줄만 남긴다.
        for i in 0..2000 {
            hook(
                "PostToolUse",
                "Write",
                serde_json::json!({"tool_input": {"file_path": format!("/w/f{i}.rs")}}),
            );
        }
        let size = std::fs::metadata(dir.join("s-2.edits")).unwrap().len();
        assert!(size <= EDITS_MAX + 1024, "{size}");
        let found = lines();
        assert!((100..=400).contains(&found.len()), "{}", found.len());
        assert!(
            matches!(found.last(), Some(HookEdit::Files(_, p)) if p == &[std::path::PathBuf::from("/w/f1999.rs")])
        );

        // 탭 pid로 그 세션의 편집 기록을 찾는다.
        assert_eq!(edit_files(&dir, 51), vec![dir.join("s-2.edits")]);
        assert!(edit_files(&dir, 52).is_empty());
        hook("SessionEnd", "", serde_json::json!({}));
        assert!(!dir.join("s-2.edits").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_interrupt_at_transcript_end() {
        let user = |text: &str| {
            serde_json::json!({
                "type": "user",
                "message": {"role": "user", "content": [{"type": "text", "text": text}]},
            })
            .to_string()
        };
        let snapshot = r#"{"type":"file-history-snapshot"}"#;
        let stopped = format!(
            "{}\n{}\n{snapshot}\n",
            user("go"),
            user("[Request interrupted by user]")
        );
        assert!(last_turn_interrupted(&stopped));
        assert!(!last_turn_interrupted(&format!(
            "{stopped}{}\n",
            user("next")
        )));
        let answered = format!(
            "{stopped}{}\n",
            r#"{"type":"assistant","message":{"content":[]}}"#
        );
        assert!(!last_turn_interrupted(&answered));
        // 설정 폴더 밖의 파일은 읽지 않는다.
        assert_eq!(transcript_tail(&serde_json::json!({"transcript": "/etc/passwd"})), None);
    }

    #[test]
    fn alerts_once_per_wait() {
        let t0 = Instant::now();
        let wait = wait_asking;
        let (a, alert) = step(None, wait(), None, t0);
        assert!(!alert);
        // 아직 기다리는 중이 아니다.
        let (a, alert) = step(a.as_ref(), wait(), None, t0 + Duration::from_millis(500));
        assert!(!alert);
        let (a, alert) = step(a.as_ref(), wait(), None, t0 + Duration::from_secs(2));
        assert!(alert);
        let (a, alert) = step(a.as_ref(), wait(), None, t0 + Duration::from_secs(4));
        assert!(!alert, "같은 대기에 두 번 띄웠다");
        // 다시 일하다 또 기다리면 새로 띄운다.
        let (a, _) = step(
            a.as_ref(),
            Some(State::Busy),
            None,
            t0 + Duration::from_secs(5),
        );
        let t1 = t0 + Duration::from_secs(6);
        let (a, _) = step(a.as_ref(), wait(), None, t1);
        let (_, alert) = step(a.as_ref(), wait(), None, t1 + Duration::from_secs(2));
        assert!(alert);
    }

    #[test]
    fn no_alert_unless_it_asks() {
        let t0 = Instant::now();
        let vague = || {
            Some(State::Waiting {
                what: None,
                asks: false,
            })
        };
        let (a, _) = step(None, vague(), None, t0);
        let (a, alert) = step(a.as_ref(), vague(), None, t0 + Duration::from_secs(2));
        assert!(!alert);
        // 같은 대기가 뒤늦게 권한 요청이 되면 그때 띄운다.
        let (_, alert) = step(a.as_ref(), wait_asking(), None, t0 + Duration::from_secs(3));
        assert!(alert);
    }

    fn wait_asking() -> Option<State> {
        Some(State::Waiting {
            what: None,
            asks: true,
        })
    }

    #[test]
    fn yields_to_terminal_notification() {
        let t0 = Instant::now();
        let wait = wait_asking;
        let (a, _) = step(None, wait(), None, t0);
        let notice = Some(t0 + Duration::from_millis(300));
        let (a, alert) = step(a.as_ref(), wait(), notice, t0 + Duration::from_secs(2));
        assert!(!alert);
        let (_, alert) = step(a.as_ref(), wait(), notice, t0 + Duration::from_secs(4));
        assert!(!alert);
        assert!(step(None, None, None, t0).0.is_none());
    }

    #[test]
    fn output_stream_debounces_and_ignores_echo() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let poll = |s: Streaming, out: u64, input: Option<u64>, now: u64| {
            stream_step(s, Some(ms(out)), input.map(ms), ms(now))
        };
        let busy = |s: &Streaming, now: u64| decide(None, s, ms(now)) == Some(State::Busy);
        // 한 번 튄 출력은 작업 중이 아니고, 두 번 이어지면 작업 중이다.
        let s = poll(Streaming::default(), 9_900, None, 10_000);
        assert!(!busy(&s, 10_000));
        let s = poll(s, 11_950, None, 12_000);
        assert!(busy(&s, 12_000));
        // 확인 사이 잠깐 조용해도 3초 전에는 그대로 둔다.
        let s2 = poll(s, 12_000, None, 14_500);
        assert!(busy(&s2, 14_500));
        // 3초 넘게 조용하면 쉰다.
        let s2 = poll(s2, 12_000, None, 15_100);
        assert!(!busy(&s2, 15_100));
        assert_eq!(stream_step(s, None, None, ms(16_000)), Streaming::default());

        // 키를 누른 직후의 출력(메아리)은 세지 않는다.
        let mut s = Streaming::default();
        for t in [20_000, 22_000, 24_000] {
            s = poll(s, t + 20, Some(t), t + 100);
        }
        assert!(!busy(&s, 24_100));
        // 키를 누른 뒤에도 출력이 이어지면 센다.
        let s = poll(Streaming::default(), 30_900, Some(30_000), 31_000);
        let s = poll(s, 32_900, Some(30_000), 33_000);
        assert!(busy(&s, 33_000));
    }

    #[test]
    fn reported_state_comes_first() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let wait = State::Waiting {
            what: Some("x".into()),
            asks: false,
        };
        let mut s = Streaming::default();
        // 출력이 없어도 알린 상태를 따른다.
        assert_eq!(decide(Some(Some(State::Busy)), &s, t0), Some(State::Busy));
        assert_eq!(decide(Some(Some(wait.clone())), &s, t0), Some(wait.clone()));
        assert_eq!(decide(Some(None), &s, t0), None);
        for t in (0..=8_000).step_by(2_000) {
            s = stream_step(s, Some(ms(t)), None, ms(t));
        }
        // 출력이 흘러도 입력 대기는 그대로다.
        assert_eq!(decide(Some(Some(wait.clone())), &s, ms(8_000)), Some(wait));
        // 쉰다는 훅은 출력이 5초 넘게 이어지기 전까지 따른다.
        assert_eq!(decide(Some(None), &s, ms(2_000)), None);
        assert_eq!(decide(Some(None), &s, ms(8_000)), Some(State::Busy));
        assert_eq!(decide(None, &s, ms(8_000)), Some(State::Busy));
    }

    #[test]
    fn matches_agent_texts() {
        // 틀마다 맞는 글 하나와 그 자리 값. 테스트 언어는 한국어다.
        let cases: &[(&str, &str, &[(&str, &str)])] = &[
            ("Claude is waiting for your input", "agent.notice.idle", &[]),
            (
                "Claude needs your permission",
                "agent.notice.permission",
                &[],
            ),
            (
                "Claude needs your permission to use Bash",
                "agent.notice.permission_tool",
                &[("tool", "Bash")],
            ),
            (
                "Claude needs your permission to use mcp__x__y",
                "agent.notice.permission_tool",
                &[("tool", "mcp__x__y")],
            ),
            ("Claude Code needs your input", "agent.notice.input", &[]),
            (
                "Claude Code needs your approval for the plan",
                "agent.notice.plan_approval",
                &[],
            ),
            (
                "Claude Code wants to enter plan mode",
                "agent.notice.plan_enter",
                &[],
            ),
            (
                "An MCP server needs your input",
                "agent.notice.mcp_input",
                &[],
            ),
            (
                "A sandboxed command needs network access",
                "agent.notice.sandbox_network",
                &[],
            ),
            (
                "Claude wants to use your browser",
                "agent.notice.browser",
                &[],
            ),
            (
                "Claude wants to use your computer",
                "agent.notice.computer",
                &[],
            ),
            (
                "Claude is done using your computer",
                "agent.notice.computer_done",
                &[],
            ),
            ("Claude Code login successful", "agent.notice.login_ok", &[]),
            ("Claude proposed a session goal", "agent.notice.goal", &[]),
            (
                "tester needs your input: choose: A or B",
                "agent.notice.named_input_what",
                &[("name", "tester"), ("needs", "choose: A or B")],
            ),
            (
                "Review agent needs your input",
                "agent.notice.named_input",
                &[("name", "Review agent")],
            ),
            (
                "tester needs permission for Bash",
                "agent.notice.named_permission",
                &[("name", "tester"), ("tool", "Bash")],
            ),
            (
                "tester needs network access to a host",
                "agent.notice.named_network",
                &[("name", "tester"), ("host", "a host")],
            ),
            (
                "tester finished",
                "agent.notice.named_finished",
                &[("name", "tester")],
            ),
            (
                "tester failed",
                "agent.notice.named_failed",
                &[("name", "tester")],
            ),
            ("Agent turn complete", "agent.notice.turn_done", &[]),
            (
                "Approval requested by github",
                "agent.notice.approve_server",
                &[("server", "github")],
            ),
            (
                "Approval requested: cargo test",
                "agent.notice.approve_command",
                &[("command", "cargo test")],
            ),
            (
                "Codex wants to edit 3 files",
                "agent.notice.edit_files",
                &[("count", "3")],
            ),
            (
                "Codex wants to edit src/a.rs",
                "agent.notice.edit_file",
                &[("target", "src/a.rs")],
            ),
            (
                "Codex wants to edit my files",
                "agent.notice.edit_file",
                &[("target", "my files")],
            ),
            (
                "Plan mode prompt: Ship it?",
                "agent.notice.plan_prompt",
                &[("title", "Ship it?")],
            ),
            ("input needed", "agent.reason.input_needed", &[]),
            ("dialog open", "agent.reason.dialog_open", &[]),
            ("goal proposal", "agent.reason.goal_proposal", &[]),
            ("sandbox request", "agent.reason.sandbox_request", &[]),
        ];
        for (text, key, args) in cases {
            let (found, _, got) = lookup(text).unwrap_or_else(|| panic!("못 맞춤: {text}"));
            assert_eq!(found, *key, "{text}");
            assert_eq!(got, *args, "{text}");
            assert_ne!(localize(text), *text, "번역 안 됨: {text}");
        }
        // 모든 틀이 위에서 한 번 이상 맞았다.
        for (_, key, _) in AGENT_TEXTS.iter().chain(WAIT_REASONS) {
            assert!(
                cases.iter().any(|(_, k, _)| k == key),
                "시험 없는 틀: {key}"
            );
        }
        assert_eq!(
            localize("Claude needs your permission to use Bash"),
            "Claude가 Bash 사용 권한을 요청해요"
        );
        assert_eq!(
            localize("  Claude is waiting for your input\n"),
            "Claude가 작업을 마쳤어요"
        );
    }

    #[test]
    fn unknown_texts_pass_through() {
        for text in [
            "",
            "Build finished in 3s, see log",
            "Claude needs your permission to use ",
            "Approval requested:",
            "finished",
            "Codex wants to edit ",
            "빌드 끝",
        ] {
            assert_eq!(localize(text), text);
            assert_eq!(kind(text), Kind::Other, "{text}");
        }
    }

    #[test]
    fn classifies_agent_texts() {
        assert_eq!(kind("Claude is waiting for your input"), Kind::Done);
        assert_eq!(kind("Agent turn complete"), Kind::Done);
        assert_eq!(kind("tester finished"), Kind::Done);
        assert_eq!(
            kind("Claude needs your permission to use Bash"),
            Kind::Permission
        );
        assert_eq!(kind("Approval requested: rm -rf build"), Kind::Permission);
        assert_eq!(kind("Codex wants to edit 2 files"), Kind::Permission);
        assert_eq!(kind("Claude Code needs your input"), Kind::Answer);
        assert_eq!(kind("Plan mode prompt: Go?"), Kind::Answer);
        assert_eq!(kind("dialog open"), Kind::Other);
        assert_eq!(kind("Claude Code login successful"), Kind::Quiet);
        assert_eq!(kind("tester failed"), Kind::Other);
    }

    #[test]
    fn waiting_body_reads_naturally() {
        assert_eq!(
            waiting_body(Some("input needed")),
            tr_args("app.agent.waiting_what", &[("what", &"입력 필요")])
        );
        // 알림 문장은 문장 그대로 쓴다(겹친 "기다려요 (… 요청해요)"가 되지 않게).
        assert_eq!(
            waiting_body(Some("Claude needs your permission to use Bash")),
            "Claude가 Bash 사용 권한을 요청해요"
        );
        assert_eq!(
            waiting_body(Some("custom text")),
            tr_args("app.agent.waiting_what", &[("what", &"custom text")])
        );
        assert_eq!(waiting_body(None), tr("app.agent.waiting"));
    }

    /// 잠자기와 종료 확인이 같은 판단을 쓴다. 기다림은 일이 아니지만 끄면 잃는다.
    #[test]
    fn work_for_sleep_and_quit() {
        let wait = State::Waiting {
            what: None,
            asks: true,
        };
        assert!(keeps_awake(Some(&State::Busy)));
        assert!(!keeps_awake(Some(&wait)) && !keeps_awake(None));
        assert!(holds_work(true, Some(&State::Busy), true));
        assert!(holds_work(true, Some(&wait), true));
        // 프롬프트에 앉은 에이전트는 앞 프로그램이어도 잃을 것이 없다.
        assert!(!holds_work(true, None, true));
        assert!(holds_work(false, None, true) && !holds_work(false, None, false));
        // 켜기는 바로, 끄기는 30초 뒤.
        let t = Instant::now();
        assert_eq!(awake_step(false, true, None, t), (true, None));
        assert_eq!(awake_step(false, false, None, t), (false, None));
        assert_eq!(awake_step(true, false, None, t), (true, Some(t)));
        let later = t + AWAKE_GRACE - Duration::from_secs(1);
        assert_eq!(awake_step(true, false, Some(t), later), (true, Some(t)));
        assert_eq!(
            awake_step(true, false, Some(t), t + AWAKE_GRACE),
            (false, None)
        );
        // 그사이 다시 일하면 처음부터 센다.
        assert_eq!(awake_step(true, true, Some(t), later), (true, None));
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Notice texts and hook lines come from agents.
        #[test]
        fn agent_texts_never_panic(text in "[a-z가é 0-9{}:\"\\[\\],.]{0,40}") {
            lookup(&text);
            localize(&text);
            clip(&text);
            kind(&text);
            parse_edit(&text);
        }

        /// Every known notice, filled with any value, is recognized.
        #[test]
        fn filled_notices_are_found(value in "[a-z가é0-9]{1,8}") {
            for (pattern, key, _) in AGENT_TEXTS {
                if pattern.contains("{count}") {
                    continue;
                }
                let text = pattern.replace("{title}", &value).replace("{tool}", &value).replace("{name}", &value);
                if text.contains('{') {
                    continue;
                }
                prop_assert_eq!(lookup(&text).map(|l| l.0), Some(*key), "{}", text);
            }
        }
    }
}
