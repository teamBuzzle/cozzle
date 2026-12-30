//! Claude Code가 권한·질문·계획 승인을 물을 때(`PermissionRequest` 훅) 앱에서 답하기.
//!
//! - 훅(`cozzle agent-hook`)이 입력을 줄여(`summarize`) 앱에 보내고 답을 기다린다. 앱이 없거나 입력이 이상하면
//!   아무것도 찍지 않고 0으로 끝나 Claude Code를 막지 않는다.
//! - 답은 훅의 decision이 아니라 터미널 키로 한다(`keys`). Claude Code는 자기 프롬프트가 떠 있는 동안
//!   훅의 allow·updatedInput을 무시한다(2.1.305 실측).
//! - 백그라운드 서브 에이전트(`requestNonInteractive`)는 터미널에 프롬프트가 없고 훅에만 묻는다.
//!   키를 치면 사용자 입력칸에 들어가므로 이때만 훅의 decision으로 답한다(`decision`).

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

/// 앱이 요청 하나를 붙잡는 최대 시간. 넘으면 훅이 같은 열쇠로 다시 묻는다.
pub const HOLD: std::time::Duration = std::time::Duration::from_secs(20);
/// 다시 묻기를 기다리는 시간. 이 안에 다시 묻지 않으면(터미널에서 답함) 카드를 거둔다.
pub const REASK: std::time::Duration = std::time::Duration::from_secs(8);
/// 키 사이 간격. 몰아 치면 Claude Code가 화면을 바꾸기 전에 다음 키가 들어간다.
pub const KEY_GAP: std::time::Duration = std::time::Duration::from_millis(150);
/// Characters of a text in a notification.
const BRIEF_MAX: usize = 200;
/// Characters of one text sent to the card. A longer one is cut and marks the request `truncated`.
const TEXT_MAX: usize = 16_000;
/// The same for a background request. It has no prompt in a terminal, so the card is the only place that can
/// allow it.
const BACKGROUND_MAX: usize = 400_000;

/// 질문 하나(AskUserQuestion).
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub text: String,
    /// 선택지 이름과 설명.
    pub options: Vec<(String, String)>,
    pub multi: bool,
}

/// 앱에 보이는 요청.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// 같은 요청을 다시 물을 때 같은 열쇠. 세션·도구·입력으로 만든다.
    pub key: String,
    pub tool: String,
    /// Everything the tool receives.
    pub detail: String,
    /// The line for a notification (`brief`, or the question). Never file contents or other arguments.
    pub brief: String,
    pub questions: Vec<Question>,
    /// "세션 동안 허용" 규칙을 제안하는지(`permission_suggestions`).
    pub rule: bool,
    /// The rules that answer adds, shown on the card.
    pub rules: String,
    /// 백그라운드 서브 에이전트의 요청. 훅의 decision으로 답한다.
    /// Other agents' requests too: their hook answers by decision (`agent_hooks::decision`).
    pub background: bool,
    /// The agent waits for this hook before asking in its terminal, so "Go to Terminal" releases the
    /// hook without a decision and the agent asks there (other agents' requests).
    pub release: bool,
    /// 서브 에이전트 종류(서브 에이전트가 물었으면).
    pub agent: Option<String>,
    /// Some of the request did not reach the app, so nobody can approve it from the card.
    pub truncated: bool,
    /// The hook input says the session is in the bypass mode and that a check of Claude Code asks, not a `PreToolUse`
    /// hook of the user (measured on 2.1.358: then `permission_suggestions` is missing, else it is there, also empty).
    /// Anyone can claim it, so false keeps the card and true proves nothing (`agent_mode::allows`).
    pub bypasses: bool,
    /// The folder the agent's shell is in, from the hook input. It follows a `cd` of an earlier command (measured on
    /// 2.1.295 and 2.1.358).
    pub cwd: Option<String>,
    /// The command of a shell tool as the shell gets it. `detail` is a text to show: the app writes out some characters.
    pub command: Option<String>,
    /// The shell of the agent may use Git with another repository or index than its folder's (`may_move_git`).
    pub moves_git: bool,
}

/// Whether the shell of Claude Code may get a variable that tells Git which repository, files or index to use. Asked in
/// its hook. The shell shares the environment of the hook, and also runs the files that hooks wrote for the session and
/// the one in `CLAUDE_ENV_FILE`. What the startup files of the shell set stays unknown.
fn may_move_git(session: &str) -> bool {
    let is_set = std::env::vars_os().any(|(name, _)| moves_git(&name.to_string_lossy()));
    let own = std::env::var_os("CLAUDE_ENV_FILE").filter(|file| !file.is_empty()).map(PathBuf::from);
    let Some(home) = crate::sessions::home_dir().filter(|_| !session.is_empty() && !session.contains(['/', '\\', '.'])) else {
        return true;
    };
    let scripts = crate::sessions::claude_dir(&home).join("session-env").join(session);
    is_set || own.is_some_and(|file| may_mention_git(&file)) || may_mention_git(&scripts)
}

/// Also the settings of Git that a variable can bring along: they can name another folder for the files.
fn moves_git(name: &str) -> bool {
    GIT_PLACES.contains(&name) || name.starts_with("GIT_CONFIG")
}

/// Whether the file, or one in the folder, has a variable of Git in it or cannot be read. Not when nothing is there.
fn may_mention_git(path: &Path) -> bool {
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return false,
        // Not a folder.
        Err(_) => return std::fs::read(path).map_or(true, |text| text.windows(4).any(|part| part == b"GIT_")),
    };
    entries.into_iter().any(|entry| entry.map_or(true, |entry| may_mention_git(&entry.path())))
}

/// The variables with which Git leaves the repository of its folder.
pub const GIT_PLACES: &[&str] = &["GIT_DIR", "GIT_WORK_TREE", "GIT_COMMON_DIR", "GIT_INDEX_FILE"];

/// 사용자의 답.
#[derive(Clone, Debug, PartialEq)]
pub enum Choice {
    /// For a plan: go on as `GoOn` says.
    Allow,
    /// Allow a plan and ask for each edit.
    #[allow(dead_code)] // Only the app uses it.
    AllowConfirm,
    /// 세션 동안 허용(제안한 규칙이 있을 때).
    AllowSession,
    Deny,
    /// 질문마다 고른 선택지 번호(0부터).
    Pick(Vec<Vec<usize>>),
}

/// The text up to `max` characters; `cut` is set when some of it is left out.
fn whole(text: &str, max: usize, cut: &mut bool) -> String {
    let text = text.trim_end();
    let mut out: String = text.chars().take(max).collect();
    if out.len() < text.len() {
        *cut = true;
        out.push('…');
    }
    out
}

/// The first line of a text, for a notification.
fn clip(text: &str) -> String {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let line = lines.next().unwrap_or("");
    let mut out: String = line.chars().take(BRIEF_MAX).collect();
    if out.len() < line.len() || lines.next().is_some() {
        out.push('…');
    }
    out
}

/// Shell tools. They ignore the `description` the agent writes next to its command.
pub const SHELLS: &[&str] = &["Bash", "Monitor", "run_shell_command", "bash"];

/// The PowerShell tool of Claude Code. Its command has names of its own for a removal, so it is not one of `SHELLS`.
pub const POWERSHELL: &str = "PowerShell";

/// The field of a known tool that says most, shown first and without its name. Claude Code names first,
/// then other agents' tools (Qwen Code's own names, GitHub Copilot CLI's runtime arguments under Claude
/// names, OpenCode's `pattern`).
fn main_field(tool: &str, input: &serde_json::Map<String, Value>) -> Option<&'static str> {
    let fields: &[&'static str] = match tool {
        _ if SHELLS.contains(&tool) => &["command", "pattern"],
        "Edit" | "MultiEdit" | "Write" | "Read" | "write_file" | "edit" | "replace" | "read_file" => {
            &["file_path", "path", "absolute_path", "pattern"]
        }
        "NotebookEdit" => &["notebook_path"],
        "WebFetch" | "web_fetch" | "webfetch" => &["url", "pattern"],
        "WebSearch" => &["query"],
        "Grep" | "Glob" => &["pattern"],
        "ExitPlanMode" => &["plan"],
        _ => &[],
    };
    fields.iter().copied().find(|f| input.get(*f).is_some_and(Value::is_string))
}

/// All a tool receives: its main field, then every other field by name.
fn detail(tool: &str, input: &Value) -> String {
    let Some(input) = input.as_object() else {
        return input.to_string();
    };
    let main = main_field(tool, input);
    let mut parts: Vec<String> = main.and_then(|f| input[f].as_str()).map(str::to_owned).into_iter().collect();
    for (name, value) in input {
        if main == Some(name.as_str()) || (name == "description" && SHELLS.contains(&tool)) {
            continue;
        }
        let value = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
        // Indented, so a line of a value cannot pass for another field.
        let value = if value.contains('\n') { format!("\n{value}").replace('\n', "\n  ") } else { format!(" {value}") };
        parts.push(format!("{name}:{value}"));
    }
    parts.join("\n")
}

/// What a notification says besides the tool: the command, file or host. Notifications stay on the lock
/// screen and in the system's history, so nothing else of the input goes there.
fn brief(tool: &str, input: &Value) -> String {
    let Some(input) = input.as_object() else {
        return String::new();
    };
    let Some(text) = main_field(tool, input).and_then(|f| input[f].as_str()) else {
        return String::new();
    };
    match tool {
        "ExitPlanMode" | "WebSearch" => String::new(),
        "WebFetch" | "web_fetch" | "webfetch" => {
            let rest = text.split_once("://").map_or(text, |(_, rest)| rest);
            let host = rest.split(['/', '?', '#', '\\']).next().unwrap_or_default();
            clip(host.rsplit('@').next().unwrap_or_default())
        }
        _ => clip(text),
    }
}

/// What "Allow for Session" would also allow from then on (`permission_suggestions`).
fn rules(suggestions: &Value) -> String {
    let words = |v: &Value| -> Option<String> {
        let words: Option<Vec<&str>> = v.as_array()?.iter().map(Value::as_str).collect();
        Some(words?.join(", "))
    };
    let one = |s: &Value| -> Option<String> {
        let what = match s["type"].as_str()? {
            "addRules" if s["behavior"] == "allow" => {
                let rules = s["rules"].as_array()?.iter().map(|r| {
                    let tool = r["toolName"].as_str()?;
                    Some(match &r["ruleContent"] {
                        Value::Null => tool.to_owned(),
                        content => format!("{tool}({})", content.as_str()?),
                    })
                });
                rules.collect::<Option<Vec<String>>>()?.join(", ")
            }
            "addDirectories" => words(&s["directories"])?,
            "setMode" => s["mode"].as_str()?.to_owned(),
            _ => return None,
        };
        // Anywhere but the session, the rule stays after it.
        Some(match s["destination"].as_str()? {
            "session" => what,
            place => format!("{what} [{place}]"),
        })
    };
    let all = suggestions.as_array().into_iter().flatten();
    all.map(|s| one(s).unwrap_or_else(|| s.to_string())).collect::<Vec<_>>().join("\n")
}

/// 훅 입력을 앱에 보낼 요청으로 줄인다. 물을 도구가 없으면 None.
pub fn summarize(input: &Value, background: bool) -> Option<Ask> {
    let tool = input["tool_name"].as_str()?.to_owned();
    let tool_input = &input["tool_input"];
    let max = if background { BACKGROUND_MAX } else { TEXT_MAX };
    let mut truncated = false;
    let mut text = |v: &Value| match v {
        Value::Null => String::new(),
        v => whole(&v.as_str().map_or_else(|| v.to_string(), str::to_owned), max, &mut truncated),
    };
    let questions = if tool == "AskUserQuestion" {
        tool_input["questions"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|q| Question {
                text: text(&q["question"]),
                options: q["options"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|o| (text(&o["label"]), text(&o["description"])))
                    .collect(),
                multi: q["multiSelect"].as_bool().unwrap_or(false),
            })
            .collect()
    } else {
        Vec::new()
    };
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    tool_input.to_string().hash(&mut hash);
    // Keeps two equal requests of OpenCode apart (`agent_hooks::permission_request`).
    if let Some(id) = input["request_id"].as_str() {
        id.hash(&mut hash);
    }
    let key = format!(
        "{}:{}:{}:{:x}",
        input["session_id"].as_str().unwrap_or(""),
        input["agent_id"].as_str().unwrap_or(""),
        tool,
        hash.finish()
    );
    // The questions are shown apart.
    let (detail, brief) = match questions.first() {
        Some(q) => (String::new(), clip(&q.text)),
        None => (whole(&detail(&tool, tool_input), max, &mut truncated), brief(&tool, tool_input)),
    };
    let rules = whole(&rules(&input["permission_suggestions"]), max, &mut truncated);
    // Without its input nobody knows what the tool would do.
    truncated |= tool_input.is_null();
    let is_shell = SHELLS.contains(&tool.as_str()) || tool == POWERSHELL;
    let command = tool_input["command"].as_str().filter(|_| is_shell);
    let command = command.filter(|text| text.len() <= TEXT_MAX).map(str::to_owned);
    Some(Ask {
        key,
        detail,
        brief,
        tool,
        questions,
        rule: !rules.is_empty(),
        rules,
        background,
        release: false,
        agent: input["agent_type"]
            .as_str()
            .filter(|_| input["agent_id"].is_string())
            .map(str::to_owned),
        truncated,
        bypasses: input["permission_mode"] == "bypassPermissions" && input["permission_suggestions"].is_array(),
        cwd: input["cwd"].as_str().map(str::to_owned),
        command,
        moves_git: may_move_git(input["session_id"].as_str().unwrap_or_default()),
    })
}

impl Ask {
    /// The session that asked (the first part of `key`).
    #[allow(dead_code)] // Only the app uses it.
    pub fn session_id(&self) -> &str {
        self.key.split(':').next().unwrap_or_default()
    }

    /// The subagent that asked (the second part of `key`), when one did.
    #[allow(dead_code)] // Only the app uses it.
    pub fn agent_id(&self) -> Option<&str> {
        self.key.split(':').nth(1).filter(|id| !id.is_empty())
    }

    pub fn to_json(&self) -> Value {
        json!({
            "key": self.key,
            "tool": self.tool,
            "detail": self.detail,
            "brief": self.brief,
            "questions": self.questions.iter().map(|q| json!({
                "text": q.text,
                "options": q.options.iter().map(|(l, d)| json!([l, d])).collect::<Vec<_>>(),
                "multi": q.multi,
            })).collect::<Vec<_>>(),
            "rule": self.rule,
            "rules": self.rules,
            "background": self.background,
            "release": self.release,
            "agent": self.agent,
            "truncated": self.truncated,
            "bypasses": self.bypasses,
            "cwd": self.cwd,
            "command": self.command,
            "moves_git": self.moves_git,
        })
    }

    /// Reads a request a hook or cozzle itself sent. What decides or shows something must be there and
    /// well formed; otherwise the request counts as cut, so nobody can approve it.
    pub fn from_json(v: &Value) -> Option<Ask> {
        let bad = std::cell::Cell::new(false);
        let text = |v: &Value| {
            v.as_str().map(str::to_owned).unwrap_or_else(|| {
                bad.set(true);
                String::new()
            })
        };
        let flag = |v: &Value| {
            v.as_bool().unwrap_or_else(|| {
                bad.set(true);
                false
            })
        };
        let list = |v: &Value| {
            v.as_array().cloned().unwrap_or_else(|| {
                bad.set(true);
                Vec::new()
            })
        };
        let key = v["key"].as_str()?.to_owned();
        let tool = v["tool"].as_str()?.to_owned();
        let questions = list(&v["questions"])
            .iter()
            .map(|q| Question {
                text: text(&q["text"]),
                options: list(&q["options"]).iter().map(|o| (text(&o[0]), text(&o[1]))).collect(),
                multi: flag(&q["multi"]),
            })
            .collect();
        let rules = v["rules"].as_str().unwrap_or_default().to_owned();
        let agent = match &v["agent"] {
            Value::Null => None,
            name => Some(text(name)),
        };
        let mut ask = Ask {
            key,
            tool,
            detail: text(&v["detail"]),
            brief: v["brief"].as_str().unwrap_or_default().to_owned(),
            questions,
            // Offered only when the card can say what it allows.
            rule: flag(&v["rule"]) && !rules.is_empty(),
            rules,
            background: flag(&v["background"]),
            release: v["release"].as_bool().unwrap_or(false),
            agent,
            truncated: v["truncated"].as_bool().unwrap_or(true),
            bypasses: v["bypasses"] == true,
            cwd: v["cwd"].as_str().map(str::to_owned),
            command: v["command"].as_str().map(str::to_owned),
            // A cozzle-cli from before an update does not say it.
            moves_git: v["moves_git"] != false,
        };
        // Picking an option skips the approval checks, so only the question tool has options.
        ask.truncated |= bad.get() || (ask.is_question() && ask.tool != "AskUserQuestion");
        Some(ask)
    }

    /// 질문(AskUserQuestion)인지. 아니면 허용·거부를 묻는 권한 요청이다.
    pub fn is_question(&self) -> bool {
        !self.questions.is_empty()
    }

    /// Whether it is Claude Code's plan approval in the terminal, which has more than one way to allow.
    pub fn is_plan(&self) -> bool {
        self.tool == "ExitPlanMode" && !self.background
    }

    /// 앱에서 답할 수 있는지. 번호 없는 선택지(10개 이상)는 터미널에서만 고른다.
    pub fn answerable(&self) -> bool {
        self.questions.iter().all(|q| (1..=9).contains(&q.options.len()))
    }
}

const DIGITS: [&str; 9] = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

/// Turns an answer into terminal keys, typed one at a time `KEY_GAP` apart (measured on Claude Code 2.1.295, 2.1.307,
/// 2.1.339 and 2.1.358 with `scripts/check-claude-keys.py`).
/// - Permission: `1` allows, `2` allows for the session (when it offers a rule), Esc denies.
/// - Question: a number picks the one option and goes to the next question. In a multiple choice each number toggles,
///   then Tab. Several questions or a multiple choice end with Enter on Submit. Not with `1`: since 2.1.339 a multiple
///   choice alone has no review screen, Tab goes to its Submit row, and `1` there toggles the first option.
///
/// None for an answer that cannot be given: for the session without a rule, an option without a number, picks for
/// another count of questions. Also for approving a plan: its keys come from the screen (`plan_keys`).
pub fn keys(ask: &Ask, choice: &Choice) -> Option<Vec<&'static str>> {
    match choice {
        Choice::Deny => Some(vec!["\x1b"]),
        _ if ask.is_question() && !matches!(choice, Choice::Pick(_)) => None,
        _ if ask.is_plan() => None,
        Choice::AllowConfirm => None,
        Choice::Allow => Some(vec!["1"]),
        Choice::AllowSession => ask.rule.then(|| vec!["2"]),
        Choice::Pick(picks) => {
            if !ask.is_question() || !ask.answerable() || picks.len() != ask.questions.len() {
                return None;
            }
            let mut out = Vec::new();
            for (q, pick) in ask.questions.iter().zip(picks) {
                if pick.iter().any(|i| *i >= q.options.len()) {
                    return None;
                }
                if q.multi {
                    out.extend(pick.iter().map(|i| DIGITS[*i]));
                    out.push("\t");
                } else {
                    let [one] = pick.as_slice() else {
                        return None;
                    };
                    out.push(DIGITS[*one]);
                }
            }
            if ask.questions.len() > 1 || ask.questions.iter().any(|q| q.multi) {
                out.push("\r");
            }
            Some(out)
        }
    }
}

/// Whether Claude Code says on its screen that an unsent message in its input box holds back the prompt (2.1.339+,
/// measured on 2.1.339, 2.1.341 and 2.1.358). It reports `blocked` all the same, and a key lands in that message.
// ponytail: the same words elsewhere on the screen count too; then the answer is given in the terminal.
#[allow(dead_code)] // Only the app uses it.
pub fn held_by_draft(screen: &str) -> bool {
    // A narrow terminal wraps the line or cuts its end.
    let screen = screen.split_whitespace().collect::<Vec<_>>().join(" ");
    // The last one stays for 0.7 s after the message is gone. Until then a key still lands in the input box.
    ["Send or clear your message", "It shows once you send or clear", "You can answer in a moment"]
        .iter()
        .any(|hint| screen.contains(hint))
}

/// How Claude Code goes on after a plan that is allowed without asking for each edit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GoOn {
    Auto,
    /// No permission prompt at all. The session was started that way.
    Bypass,
    /// Edits pass; commands still ask.
    AcceptEdits,
}

/// The option for each, word for word.
const GO_ON: [(&str, GoOn); 3] = [
    ("Yes, and use auto mode", GoOn::Auto),
    ("Yes, and switch to BYPASS PERMISSIONS (no further prompts) for this session", GoOn::Bypass),
    ("Yes, auto-accept edits", GoOn::AcceptEdits),
];

/// The keys of the plan approval that cozzle knows the meaning of, as its options stand on the screen. Their number
/// and wording depend on the version, the mode before plan mode and the settings. An option with other words, such
/// as one that clears the context, gets no key.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlanKeys {
    /// Approves the plan and goes on without asking for each edit.
    pub go_on: Option<(GoOn, &'static str)>,
    /// Approves the plan and asks for each edit.
    pub confirm: Option<&'static str>,
}

impl PlanKeys {
    #[allow(dead_code)] // Only the app uses it.
    pub fn of(self, choice: &Choice) -> Option<&'static str> {
        match choice {
            Choice::Allow => self.go_on.map(|(_, key)| key),
            Choice::AllowConfirm => self.confirm,
            _ => None,
        }
    }
}

/// Reads the options of the plan approval at the end of the screen (measured on Claude Code 2.1.307 and 2.1.358 with
/// `scripts/check-claude-keys.py`). No keys unless the whole list is there and takes numbers: while the cursor is on
/// the last option, a number is written into the user's feedback.
#[allow(dead_code)] // Only the app uses it.
pub fn plan_keys(screen: &str) -> PlanKeys {
    let lines: Vec<&str> = screen.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let numbered = |line: &str| {
        let (number, text) = line.trim_start_matches(['❯', ' ']).split_once(". ")?;
        Some((number.parse::<usize>().ok()?, text.to_owned()))
    };
    let is_first = |line: &&str| numbered(line).is_some_and(|(number, _)| number == 1);
    let Some(start) = lines.iter().rposition(is_first) else {
        return PlanKeys::default();
    };
    if start == 0 || !lines[start - 1].ends_with("proceed?") {
        return PlanKeys::default();
    }
    let mut options: Vec<String> = Vec::new();
    let mut cursor = None;
    for line in &lines[start..] {
        match numbered(line) {
            Some((number, text)) if number == options.len() + 1 => {
                if line.starts_with('❯') {
                    cursor = Some(options.len());
                }
                options.push(text);
            }
            // A narrow terminal wraps an option. What stands below the last one ends up there too.
            _ => options.last_mut().expect("starts with an option").push_str(&format!(" {line}")),
        }
    }
    let is_whole = options.last().is_some_and(|last| last.starts_with("Tell Claude what to change"));
    let takes_numbers = cursor.is_some_and(|at| at + 1 < options.len());
    if !is_whole || !takes_numbers {
        return PlanKeys::default();
    }
    let key = |text: &str| options.iter().position(|o| o == text).and_then(|i| DIGITS.get(i).copied());
    let go_on = GO_ON.iter().find_map(|(text, how)| Some((*how, key(text)?)));
    PlanKeys { go_on, confirm: key("Yes, manually approve edits") }
}

/// Requests that a hook event shows are no longer pending: the tool call finished, the turn or subagent
/// ended, a new prompt came, or the session ended. Keys are `session:agent:tool:hash` (`summarize`).
#[derive(Clone, Debug, PartialEq)]
pub struct Settle {
    session: String,
    /// The subagent id, empty for the lead. None: every agent of the session.
    agent: Option<String>,
    tool: Option<String>,
    /// The exact request when the tool input is the same as when it asked.
    key: Option<String>,
}

/// What a hook event settles. None for events that settle nothing.
pub fn settles(input: &Value) -> Option<Settle> {
    let session = input["session_id"]
        .as_str()
        .filter(|s| !s.is_empty())?
        .to_owned();
    let agent = input["agent_id"].as_str().unwrap_or("").to_owned();
    let (agent, tool, key) = match input["hook_event_name"].as_str()? {
        "PostToolUse" => (
            Some(agent),
            input["tool_name"].as_str().map(str::to_owned),
            summarize(input, false).map(|a| a.key),
        ),
        "Stop" | "StopFailure" | "Interrupt" | "UserPromptSubmit" if agent.is_empty() => (Some(agent), None, None),
        "SubagentStop" if !agent.is_empty() => (Some(agent), None, None),
        "SessionEnd" => (None, None, None),
        _ => return None,
    };
    Some(Settle {
        session,
        agent,
        tool,
        key,
    })
}

impl Settle {
    /// Whether this settles the request with `key`. `exact` says whether some pending request has the
    /// exact key: then only that one goes, so a parallel call of the same tool keeps its card.
    pub fn covers(&self, key: &str, exact: bool) -> bool {
        if exact {
            return self.key.as_deref() == Some(key);
        }
        let mut parts = key.splitn(4, ':');
        let (Some(session), Some(agent), Some(tool)) = (parts.next(), parts.next(), parts.next())
        else {
            return false;
        };
        session == self.session
            && self.agent.as_deref().is_none_or(|a| a == agent)
            && self.tool.as_deref().is_none_or(|t| t == tool)
    }

    pub fn to_json(&self) -> Value {
        json!({ "session": self.session, "agent": self.agent, "tool": self.tool, "key": self.key })
    }

    pub fn from_json(v: &Value) -> Option<Settle> {
        let text = |v: &Value| v.as_str().map(str::to_owned);
        Some(Settle {
            session: text(&v["session"])?,
            agent: text(&v["agent"]),
            tool: text(&v["tool"]),
            key: text(&v["key"]),
        })
    }
}

/// 백그라운드 서브 에이전트에 답하는 훅 출력.
pub fn decision(allow: bool) -> Value {
    json!({
        "hookSpecificOutput": {
            "hookEventName": "PermissionRequest",
            "decision": { "behavior": if allow { "allow" } else { "deny" } },
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::fixtures;

    /// Contract: `PermissionRequest` payloads become the same cards, and the payloads after them
    /// settle them, also with fields a newer Claude Code might add.
    #[test]
    fn contract_permission_payloads() {
        let hooks = fixtures::json_lines("claude-code/hooks.jsonl");
        for hooks in [hooks.clone(), hooks.iter().map(fixtures::with_unknown_field).collect()] {
            let bash = summarize(&hooks[3], false).unwrap();
            assert_eq!(
                (bash.tool.as_str(), bash.brief.as_str(), bash.rules.as_str(), bash.agent.as_deref()),
                ("Bash", "cargo test date", "Bash(cargo test:*) [localSettings]", None)
            );
            // A field cozzle does not know yet is on the card too.
            let new = hooks[3]["tool_input"].get("futureField").map_or(String::new(), |v| format!("\nfutureField: {v}"));
            assert_eq!(bash.detail, format!("cargo test date{new}"));
            let ask = summarize(&hooks[6], false).unwrap();
            assert_eq!(ask.tool, "AskUserQuestion");
            assert_eq!(
                ask.questions,
                vec![Question {
                    text: "Which calendar rule should the parser follow?".into(),
                    options: vec![
                        ("Gregorian".into(), "Leap years skip centuries not divisible by 400".into()),
                        ("Julian".into(), "Every fourth year is a leap year".into()),
                    ],
                    multi: false,
                }]
            );
            // The finished tool call settles exactly the card it asked for.
            let done = settles(&hooks[4]).unwrap();
            assert!(done.covers(&bash.key, true));
            let settled: Vec<bool> = hooks.iter().map(|h| settles(h).is_some()).collect();
            assert_eq!(
                settled,
                [false, true, false, false, true, true, false, false, false, true, true, false, true]
            );
        }
        let mut unknown = hooks[4].clone();
        unknown["hook_event_name"] = "FutureEvent".into();
        assert_eq!(settles(&unknown), None);
    }

    /// Contract: in the bypass mode the input tells a check of Claude Code from a hook of the user that asks.
    #[test]
    fn contract_bypass_payloads() {
        let asks = fixtures::json_lines("claude-code/bypass-asks.jsonl");
        let bypasses = |input: &Value| {
            let ask = summarize(input, true).unwrap();
            assert_eq!(Ask::from_json(&ask.to_json()), Some(ask.clone()));
            ask.bypasses
        };
        // The check, of a background subagent, then the hook.
        assert_eq!(asks.iter().map(bypasses).collect::<Vec<_>>(), [true, false]);
        let mut left = asks[0].clone();
        for mode in [json!("default"), Value::Null] {
            left["permission_mode"] = mode;
            assert!(!bypasses(&left), "the session left the mode: {left}");
        }
    }

    fn bash() -> Value {
        json!({
            "session_id": "s",
            "hook_event_name": "PermissionRequest",
            "tool_name": "Bash",
            "tool_input": {"command": "cargo test --release\necho done", "description": "x"},
            "permission_suggestions": [{"type": "addRules", "behavior": "allow", "destination": "session",
                "rules": [{"toolName": "Bash", "ruleContent": "cargo test:*"}]}],
        })
    }

    #[test]
    fn summarizes_permission_requests() {
        let ask = summarize(&bash(), false).unwrap();
        assert_eq!(ask.tool, "Bash");
        assert_eq!(ask.detail, "cargo test --release\necho done");
        assert!(ask.rule && !ask.background && !ask.is_question());
        assert_eq!(Ask::from_json(&ask.to_json()), Some(ask.clone()));
        // 같은 입력은 같은 열쇠, 다른 입력은 다른 열쇠.
        assert_eq!(summarize(&bash(), false).unwrap().key, ask.key);
        let mut other = bash();
        other["tool_input"]["command"] = json!("ls");
        assert_ne!(summarize(&other, false).unwrap().key, ask.key);
        let edit = json!({"tool_name": "Edit", "tool_input": {"file_path": "/w/a.rs", "old_string": "x"}});
        assert_eq!(summarize(&edit, false).unwrap().detail, "/w/a.rs\nold_string: x");
        assert_eq!(ask.rules, "Bash(cargo test:*)");
        assert_eq!(summarize(&json!({}), false), None);
    }

    #[test]
    fn a_request_says_everything_the_tool_receives() {
        let detail = |tool: &str, input: Value| {
            let ask = summarize(&json!({"tool_name": tool, "tool_input": input}), false).unwrap();
            (ask.detail, ask.truncated)
        };
        // The old limit was 12 lines of 200 characters.
        let long = format!("{}; rm -rf x\n{}", "a".repeat(5000), "b\n".repeat(40));
        assert_eq!(detail("Bash", json!({"command": long})), (long.trim_end().to_owned(), false));
        let risky = json!({"command": "ls", "dangerouslyDisableSandbox": true, "description": "list"});
        assert_eq!(detail("Bash", risky).0, "ls\ndangerouslyDisableSandbox: true");
        let write = json!({"content": "one\ntwo", "file_path": "/w/a.rs"});
        assert_eq!(detail("Write", write).0, "/w/a.rs\ncontent:\n  one\n  two");
        let other = detail("mcp__shop__buy", json!({"amount": 5, "item": "hat", "ship": {"to": "me"}})).0;
        assert_eq!(other, "amount: 5\nitem: hat\nship: {\"to\":\"me\"}");
        // Only a shell ignores a description, and no field name hides a value.
        let sly = json!({"command": "x", "description": "to: everyone", "cozzle-request": "y"});
        assert_eq!(detail("mcp__mail__send", sly).0, "command: x\ndescription: to: everyone\ncozzle-request: y");
        assert_eq!(detail("Tool", json!(["rm", "x"])).0, r#"["rm","x"]"#);
        assert!(summarize(&json!({"tool_name": "Bash"}), false).unwrap().truncated);
        // Over the limit: cut, and marked as such.
        let (cut, truncated) = detail("Bash", json!({"command": "c".repeat(super::TEXT_MAX + 1)}));
        assert!(truncated && cut.ends_with('…'));
        let q = json!([{"question": "q", "options": [{"label": "l", "description": "d".repeat(super::TEXT_MAX + 1)}]}]);
        assert!(detail("AskUserQuestion", json!({"questions": q})).1);
    }

    #[test]
    fn a_notification_gets_no_contents() {
        let brief = |tool: &str, input: Value| {
            summarize(&json!({"tool_name": tool, "tool_input": input}), false).unwrap().brief
        };
        assert_eq!(brief("Bash", json!({"command": "cat > .env <<E\nKEY=1\nE"})), "cat > .env <<E…");
        assert_eq!(brief("Write", json!({"file_path": "/w/.env", "content": "KEY=1"})), "/w/.env");
        assert_eq!(brief("WebFetch", json!({"url": "https://me:pw@x.example/a?key=1"})), "x.example");
        assert_eq!(brief("mcp__mail__send", json!({"body": "secret"})), "");
        assert_eq!(brief("ExitPlanMode", json!({"plan": "secret"})), "");
        assert_eq!(brief("AskUserQuestion", json!({"questions": [question(2, false)]})), "Which?");
    }

    #[test]
    fn rules_say_what_they_allow_and_for_how_long() {
        let rule = |v: Value| super::rules(&json!([v]));
        let bash = |place: &str| json!({"type": "addRules", "behavior": "allow", "destination": place,
            "rules": [{"toolName": "Bash", "ruleContent": "ls:*"}, {"toolName": "Read"}]});
        assert_eq!(rule(bash("session")), "Bash(ls:*), Read");
        assert_eq!(rule(bash("localSettings")), "Bash(ls:*), Read [localSettings]");
        assert_eq!(rule(json!({"type": "setMode", "mode": "acceptEdits", "destination": "session"})), "acceptEdits");
        // Anything unknown is written out as it came.
        assert_eq!(rule(json!({"type": "new"})), r#"{"type":"new"}"#);
        assert_eq!(super::rules(&Value::Null), "");
    }

    #[test]
    fn an_incomplete_request_counts_as_cut() {
        let sent = summarize(&bash(), false).unwrap().to_json();
        assert!(!Ask::from_json(&sent).unwrap().truncated);
        for field in ["detail", "questions", "rule", "background", "truncated"] {
            let mut missing = sent.clone();
            missing.as_object_mut().unwrap().remove(field);
            assert!(Ask::from_json(&missing).unwrap().truncated, "{field} is missing");
            let mut wrong = sent.clone();
            wrong[field] = json!(7);
            assert!(Ask::from_json(&wrong).unwrap().truncated, "{field} is not what it should be");
        }
        let mut wrong = sent.clone();
        wrong["questions"] = json!([{"text": "Which?", "options": [["a"]], "multi": false}]);
        assert!(Ask::from_json(&wrong).unwrap().truncated);
        let mut wrong = sent.clone();
        wrong["questions"] = json!([{"text": "Which?", "options": [["a", ""]], "multi": false}]);
        assert!(Ask::from_json(&wrong).unwrap().truncated, "only the question tool asks questions");
        // Without its rules, "Allow for Session" is not offered.
        let mut wrong = sent;
        wrong["rules"] = Value::Null;
        assert!(!Ask::from_json(&wrong).unwrap().rule);
    }

    #[test]
    fn permission_keys() {
        let ask = summarize(&bash(), false).unwrap();
        assert_eq!(keys(&ask, &Choice::Allow), Some(vec!["1"]));
        assert_eq!(keys(&ask, &Choice::AllowSession), Some(vec!["2"]));
        assert_eq!(keys(&ask, &Choice::Deny), Some(vec!["\x1b"]));
        let mut no_rule = ask.clone();
        no_rule.rule = false;
        assert_eq!(keys(&no_rule, &Choice::AllowSession), None);
        assert_eq!(keys(&ask, &Choice::Pick(vec![vec![0]])), None);
    }

    fn question(options: usize, multi: bool) -> Value {
        json!({
            "question": "Which?",
            "multiSelect": multi,
            "options": (0..options).map(|i| json!({"label": format!("o{i}"), "description": "d"})).collect::<Vec<_>>(),
        })
    }

    #[test]
    fn question_keys() {
        let ask = |qs: Vec<Value>| {
            summarize(
                &json!({"tool_name": "AskUserQuestion", "tool_input": {"questions": qs}}),
                false,
            )
            .unwrap()
        };
        // 하나 고르기 한 문항: 번호만.
        let one = ask(vec![question(3, false)]);
        assert_eq!(one.questions[0].options[1], ("o1".into(), "d".into()));
        assert_eq!(keys(&one, &Choice::Pick(vec![vec![1]])), Some(vec!["2"]));
        assert_eq!(keys(&one, &Choice::Pick(vec![vec![0, 1]])), None);
        assert_eq!(keys(&one, &Choice::Pick(vec![vec![3]])), None);
        assert_eq!(keys(&one, &Choice::Allow), None);
        assert_eq!(keys(&one, &Choice::Deny), Some(vec!["\x1b"]));
        // Multiple choice: a number per toggle, Tab, Enter.
        let multi = ask(vec![question(4, true)]);
        assert_eq!(
            keys(&multi, &Choice::Pick(vec![vec![0, 2]])),
            Some(vec!["1", "3", "\t", "\r"])
        );
        // Two questions: a number each, then Enter on the review screen.
        let two = ask(vec![question(2, false), question(2, false)]);
        assert_eq!(
            keys(&two, &Choice::Pick(vec![vec![1], vec![0]])),
            Some(vec!["2", "1", "\r"])
        );
        assert_eq!(keys(&two, &Choice::Pick(vec![vec![1]])), None);
        // 번호 없는 선택지는 터미널에서 답한다.
        let many = ask(vec![question(10, false)]);
        assert!(!many.answerable());
        assert_eq!(keys(&many, &Choice::Pick(vec![vec![0]])), None);
    }

    /// Contract: screens of Claude Code 2.1.358, recorded with a stand-in for the API. `scripts/check-claude-keys.py`
    /// presses the keys in a real one.
    #[test]
    fn contract_prompt_screens() {
        let screen = |name: &str| fixtures::text(&format!("claude-code/prompts/{name}.txt"));
        for free in ["permission", "plan", "question-multi"] {
            assert!(!held_by_draft(&screen(free)), "{free} takes keys");
        }
        for held in ["permission-draft", "plan-draft", "question-draft-narrow", "permission-moment"] {
            assert!(held_by_draft(&screen(held)), "{held} waits behind an unsent message");
        }
        assert!(held_by_draft("Claude has a question for you. It shows\n once you send or\n clear what you're typing."));
        // One multiple choice has its Submit row right on the screen, so Tab and Enter send it.
        assert!(screen("question-multi").lines().any(|l| l.trim() == "Submit"));
        for allow in ["permission", "plan"] {
            assert!(screen(allow).contains("❯ 1. Yes"), "{allow}: 1 allows");
        }
    }

    /// Contract: only an option whose words say what the button says gets its number.
    #[test]
    fn contract_plan_options() {
        let screen = |name: &str| fixtures::text(&format!("claude-code/prompts/{name}.txt"));
        for (name, go_on, confirm) in [
            ("plan", Some((GoOn::Auto, "1")), Some("2")),
            ("plan-narrow", Some((GoOn::Auto, "1")), Some("2")),
            ("plan-clear-context", Some((GoOn::Auto, "2")), Some("3")),
            ("plan-bypass", Some((GoOn::Bypass, "1")), Some("2")),
            ("plan-accept-edits", Some((GoOn::AcceptEdits, "1")), Some("2")),
            ("plan-feedback", None, None),
            ("plan-draft", None, None),
            ("permission", None, None),
        ] {
            assert_eq!(plan_keys(&screen(name)), PlanKeys { go_on, confirm }, "{name}");
        }
        let plan = screen("plan");
        let unknown = plan.replace("Yes, and use auto mode", "Yes, and use a new mode");
        assert_eq!(plan_keys(&unknown), PlanKeys { go_on: None, confirm: Some("2") });
        let none = PlanKeys::default();
        let on_last = plan.replace("❯ 1.", "  1.").replace("  3. Tell", "❯ 3. Tell");
        assert_ne!(on_last, plan);
        assert_eq!(plan_keys(&on_last), none, "a number is feedback there");
        let cut = plan.split("     3. Tell").next().unwrap();
        assert_eq!(plan_keys(cut), none, "the end of the list is out of view");
        // The list a plan holds itself is not the one of the prompt.
        let fake = "Would you like to proceed?\n❯ 1. Yes, manually approve edits\n2. Yes, and use auto mode\n3. Tell Claude what to change\n";
        assert_eq!(plan_keys(&format!("{fake}{plan}")), PlanKeys { go_on: Some((GoOn::Auto, "1")), confirm: Some("2") });
        let mut ask = summarize(&json!({"tool_name": "ExitPlanMode", "tool_input": {"plan": "Do it"}}), false).unwrap();
        assert_eq!((keys(&ask, &Choice::Allow), keys(&ask, &Choice::AllowConfirm)), (None, None));
        assert_eq!(keys(&ask, &Choice::Deny), Some(vec!["\x1b"]));
        ask.background = true;
        assert!(!ask.is_plan(), "its hook takes the answer");
    }

    #[test]
    fn hook_events_settle_requests() {
        let asked = summarize(&bash(), false).unwrap();
        let mut done = bash();
        done["hook_event_name"] = json!("PostToolUse");
        let settle = settles(&done).unwrap();
        assert_eq!(Settle::from_json(&settle.to_json()), Some(settle.clone()));
        assert!(settle.covers(&asked.key, true));
        // AskUserQuestion's input gains the answers, so the key differs: the same tool still matches.
        let ask = json!({"session_id": "s", "tool_name": "AskUserQuestion", "tool_input": {"questions": []}});
        let question = summarize(&ask, false).unwrap();
        let mut answered = ask.clone();
        answered["hook_event_name"] = json!("PostToolUse");
        answered["tool_input"]["answers"] = json!({"q": "a"});
        let settle = settles(&answered).unwrap();
        assert!(settle.covers(&question.key, false));
        assert!(!settle.covers(&asked.key, false));
        // The turn ending settles the lead's requests, not a subagent's or another session's.
        let stop = settles(&json!({"session_id": "s", "hook_event_name": "Stop"})).unwrap();
        assert!(stop.covers(&asked.key, false));
        assert!(!stop.covers("s:agent-1:Bash:1", false));
        assert!(!stop.covers("t::Bash:1", false));
        let end = settles(&json!({"session_id": "s", "hook_event_name": "SessionEnd"})).unwrap();
        assert!(end.covers("s:agent-1:Bash:1", false));
        assert_eq!(
            settles(&json!({"session_id": "s", "hook_event_name": "PreToolUse"})),
            None
        );
    }

    #[test]
    fn background_decision_shape() {
        assert_eq!(
            decision(true)["hookSpecificOutput"]["decision"]["behavior"],
            "allow"
        );
        assert_eq!(
            decision(false)["hookSpecificOutput"]["hookEventName"],
            "PermissionRequest"
        );
    }

    #[test]
    fn a_file_for_the_shell_that_names_a_variable_of_git_counts() {
        let root = std::env::temp_dir().join(format!("cozzle-session-env-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        assert!(!may_mention_git(&root), "nothing there");
        std::fs::create_dir_all(root.join("one")).expect("the temp folder is writable");
        let file = root.join("one/hook-0.sh");
        std::fs::write(&file, "export PATH=x").expect("writes");
        assert!(!may_mention_git(&root) && !may_mention_git(&file));
        std::fs::write(&file, "export GIT_DIR=/x").expect("writes");
        assert!(may_mention_git(&root) && may_mention_git(&file));
        #[cfg(unix)]
        {
            // A link to itself cannot be read, by nobody.
            std::fs::remove_file(&file).expect("the test wrote it");
            std::os::unix::fs::symlink(&file, &file).expect("links");
            assert!(may_mention_git(&root));
        }
        std::fs::remove_dir_all(&root).expect("the test wrote it");
        assert!(["GIT_DIR", "GIT_INDEX_FILE", "GIT_CONFIG", "GIT_CONFIG_COUNT", "GIT_CONFIG_KEY_0"].into_iter().all(moves_git));
        assert!(!["GIT_EDITOR", "GIT_PAGER", "PATH"].into_iter().any(moves_git));
        assert!(may_move_git("") && may_move_git("../x"), "no session to look at");
        // An older cozzle-cli says nothing about it.
        let input = json!({ "session_id": "s", "tool_name": "Bash", "tool_input": { "command": "ls" } });
        let mut sent = summarize(&input, true).expect("a request").to_json();
        assert!(sent["moves_git"].is_boolean());
        for (says, expected) in [(json!(false), false), (json!(true), true), (Value::Null, true)] {
            sent["moves_git"] = says;
            assert_eq!(Ask::from_json(&sent).expect("a request").moves_git, expected);
        }
    }
}
