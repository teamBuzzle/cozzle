//! State hooks of agents other than Claude Code (`agent_cli::Hooks`).
//!
//! cozzle hands each agent hooks of its own at launch (a settings file, a plugin folder or a plugin
//! named by a documented variable). They run `cozzle-cli agent-hook --agent <id>`, and `normalize`
//! turns the agent's event into the Claude Code hook input `agent_state::apply_hook` already records
//! (`UserPromptSubmit`, `PreToolUse`, `PostToolUse`, `Notification`, `Stop`, `SessionStart`,
//! `SessionEnd`). The app then reads every agent's working, waiting and finished state the same way.
//! Model and context left travel in `usage`.
//!
//! Formats, from each agent's docs:
//! - Gemini CLI: https://geminicli.com/docs/hooks/reference (events `BeforeAgent`, `BeforeTool`,
//!   `AfterTool`, `Notification` with `ToolPermission`, `AfterAgent`, `SessionStart`, `SessionEnd`).
//!   Its chat record (`transcript_path`) is JSON lines; `gemini` messages carry `model` and
//!   `tokens.input` (packages/core/src/services/chatRecordingTypes.ts).
//! - Qwen Code: docs/users/features/hooks.md in QwenLM/qwen-code (Claude Code event names; `Stop`
//!   carries `context_usage`).
//! - GitHub Copilot CLI: https://docs.github.com/en/copilot/reference/hooks-configuration (PascalCase
//!   event names give the snake_case payload).
//! - OpenCode: https://opencode.ai/v1/docs/plugins (cozzle's plugin forwards `session.status`,
//!   `session.idle`, `permission.asked`/`replied`, `question.asked`/`replied`/`rejected` and finished
//!   assistant messages of top-level sessions).

use std::path::Path;

use serde_json::{Map, Value, json};

/// Hook timeout. A state hook only writes a small file.
const TIMEOUT_SECS: u64 = 5;
/// How long a permission hook waits for an answer in the app before it denies.
pub const ASK_DEADLINE_SECS: u64 = 900;
/// The agent's timeout for the permission hook: longer than the deadline, so cozzle's deny comes first
/// (each agent's own timeout falls through to its terminal prompt). Under 1000, which Qwen Code reads
/// as milliseconds.
const ASK_TIMEOUT_SECS: u64 = 960;
/// Longest tool name a request may carry.
const TOOL_MAX: usize = 64;
/// Notification text kept for the wait reason.
const MESSAGE_MAX: usize = 200;
/// The end of a chat record read for the last reply's tokens.
const TAIL_BYTES: u64 = 256 * 1024;

/// Gemini CLI events cozzle hooks, and Qwen Code's and GitHub Copilot CLI's (Claude Code names).
pub const GEMINI_EVENTS: &[&str] = &[
    "BeforeAgent",
    "BeforeTool",
    "AfterTool",
    "Notification",
    "AfterAgent",
    "SessionStart",
    "SessionEnd",
];
pub const QWEN_EVENTS: &[&str] = &[
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "Notification",
    "Stop",
    "StopFailure",
    "SessionStart",
    "SessionEnd",
];
pub const COPILOT_EVENTS: &[&str] = &[
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "Notification",
    "Stop",
    "SessionStart",
    "SessionEnd",
];

/// The command a hook runs: `<cozzle-cli> agent-hook --agent <id> "$PPID"`. `$PPID` is the agent
/// process that started the hook's shell; the app matches it with the tab's foreground process.
pub fn command(exe: &str, agent: &str) -> String {
    format!("{exe} agent-hook --agent {agent} \"$PPID\"")
}

/// The settings file for Gemini CLI (`GEMINI_CLI_SYSTEM_DEFAULTS_PATH`, timeout in milliseconds) or
/// Qwen Code (`QWEN_CODE_SYSTEM_DEFAULTS_PATH`, timeout in seconds): only `hooks`.
pub fn settings_file(agent: &str, command: &str) -> Value {
    let (events, timeout) = match agent {
        "gemini" => (GEMINI_EVENTS, TIMEOUT_SECS * 1000),
        _ => (QWEN_EVENTS, TIMEOUT_SECS),
    };
    let hooks: Map<String, Value> = events
        .iter()
        .map(|e| {
            let hook = json!({ "type": "command", "command": command, "timeout": timeout });
            ((*e).to_owned(), json!([{ "hooks": [hook] }]))
        })
        .collect();
    let mut settings = json!({ "hooks": hooks });
    // Qwen Code waits for this hook before its terminal prompt; Gemini CLI has no hook that can approve.
    if agent == "qwen" {
        let hook = json!({ "type": "command", "command": command, "timeout": ASK_TIMEOUT_SECS });
        settings["hooks"]["PermissionRequest"] = json!([{ "hooks": [hook] }]);
    }
    settings
}

/// `hooks.json` of cozzle's GitHub Copilot CLI plugin (`--plugin-dir`). Unix shells only: there is no
/// `powershell` entry, so on Windows the plugin adds nothing.
pub fn copilot_hooks(command: &str) -> Value {
    let hooks: Map<String, Value> = COPILOT_EVENTS
        .iter()
        .map(|e| {
            let hook = json!({ "type": "command", "bash": command, "timeoutSec": TIMEOUT_SECS });
            ((*e).to_owned(), json!([hook]))
        })
        .collect();
    let mut file = json!({ "version": 1, "hooks": hooks });
    let ask = json!({ "type": "command", "bash": command, "timeoutSec": ASK_TIMEOUT_SECS });
    file["hooks"]["PermissionRequest"] = json!([ask]);
    file
}

/// Whether the OpenCode whose `--version` printed `version` runs cozzle's plugin: only 1.x. OpenCode 2.x
/// does not run 1.x plugins, and there `OPENCODE_CONFIG_DIR` replaces the user's own global config
/// folder (packages/cli/src/server-process.ts@v2.5.1), so handing it over would hide the user's config.
/// 2.x reports its state with OSC 7501 instead. An unreadable version gets nothing.
pub fn opencode_takes_plugin(version: &str) -> bool {
    let major = version
        .split_whitespace()
        .find_map(|word| word.trim_start_matches('v').split('.').next()?.parse::<u32>().ok());
    major == Some(1)
}

/// cozzle's OpenCode plugin (`plugins/cozzle.js` in the folder `OPENCODE_CONFIG_DIR` names). It sends
/// the events of top-level sessions to `agent-hook`; subagent (child) sessions are skipped so they do
/// not flip the tab's state. Errors are swallowed: a missing app must not break the session.
///
/// A permission request waits for the hook's answer (`{"reply":"once"|"reject"}`, `decision`) and passes
/// it to the documented reply call of the plugin's SDK client. An OpenCode whose client lacks that call
/// gets no card (`reply: false`) and asks in its terminal as before. The terminal prompt stays up
/// meanwhile; when it is answered there, the waiting hook is stopped so its card goes.
pub fn opencode_plugin(exe: &str) -> String {
    let exe = Value::from(exe);
    format!(
        r#"// Written by cozzle for this launch. Reports this OpenCode session's state to the cozzle app.
const CLI = {exe};
const FORWARD = new Set(["session.status", "session.idle", "permission.asked", "permission.replied",
  "question.asked", "question.replied", "question.rejected"]);
export const CozzleState = async ({{ client }}) => {{
  const children = new Set();
  const limits = new Map();
  const asking = new Map();
  const canReply = typeof client?.postSessionIdPermissionsPermissionId === "function";
  const spawn = (event, stdout) => {{
    const proc = Bun.spawn([CLI, "agent-hook", "--agent", "opencode", String(process.pid)],
      {{ stdin: "pipe", stdout, stderr: "ignore" }});
    proc.stdin.write(JSON.stringify(event));
    proc.stdin.end();
    return proc;
  }};
  const send = (event) => {{
    try {{ spawn(event, "ignore"); }} catch {{}}
  }};
  const ask = async (event, id) => {{
    try {{
      const proc = spawn(event, "pipe");
      asking.set(id, proc);
      const out = (await new Response(proc.stdout).text()).trim();
      if (asking.get(id) !== proc) return;
      asking.delete(id);
      const reply = out ? JSON.parse(out).reply : undefined;
      if (reply !== "once" && reply !== "reject") return;
      await client.postSessionIdPermissionsPermissionId({{
        path: {{ id: event.session_id, permissionID: id }}, body: {{ response: reply }} }});
    }} catch {{}}
  }};
  const limit = async (provider, model) => {{
    const key = provider + "/" + model;
    if (!limits.has(key)) {{
      let found = null;
      try {{
        const res = await client.config.providers();
        const list = res?.data?.providers ?? res?.providers ?? [];
        found = list.find((p) => p.id === provider)?.models?.[model]?.limit?.context ?? null;
      }} catch {{}}
      limits.set(key, found);
    }}
    return limits.get(key);
  }};
  return {{
    event: async ({{ event }}) => {{
      const p = event.properties ?? {{}};
      const info = p.info ?? {{}};
      if (event.type === "session.created" || event.type === "session.updated") {{
        if (info.parentID) children.add(info.id);
        return;
      }}
      const session = p.sessionID ?? info.sessionID;
      if (!session || children.has(session)) return;
      if (event.type === "permission.replied") {{
        const id = p.requestID ?? p.permissionID;
        asking.get(id)?.kill();
        asking.delete(id);
      }}
      if (FORWARD.has(event.type)) {{
        const q = p.questions?.[0];
        const out = {{ type: event.type, session_id: session, status: p.status?.type,
          permission: p.permission ?? p.title, pattern: (p.patterns ?? []).join(" ") || p.pattern,
          question: q?.question ?? q?.header }};
        if (event.type === "permission.asked" && typeof p.id === "string" && canReply) {{
          out.id = p.id;
          out.patterns = p.patterns ?? [p.pattern];
          out.metadata = p.metadata;
          out.reply = true;
          ask(out, p.id);
        }} else {{
          send(out);
        }}
      }} else if (event.type === "message.updated" && info.role === "assistant" && info.time?.completed && info.tokens) {{
        send({{ type: event.type, session_id: session, model: info.modelID, tokens: info.tokens,
          limit: await limit(info.providerID, info.modelID) }});
      }}
    }},
  }};
}};
"#
    )
}

/// The parent's session when a GitHub Copilot CLI subagent sent this event. Its subagents run as
/// sessions of their own, so `session_id` is the subagent's and would replace the tab's session
/// (seen in 1.0.127). Other agents keep the parent's `session_id`.
fn copilot_parent<'a>(agent: &str, input: &'a Value) -> Option<&'a str> {
    let child = input["agent_id"].as_str()?;
    let parent = input["parent_agent_id"].as_str()?;
    (agent == "copilot" && input["session_id"] == child).then_some(parent)
}

/// A permission request the agent lets its hook answer, as the Claude Code `PermissionRequest` input
/// `agent_ask::summarize` reads. None for other events, for malformed input, and for requests a
/// decision cannot answer: questions (they collect answers the card does not pass on) and GitHub
/// Copilot CLI sandbox escapes (an allow there is ignored by design).
pub fn permission_request(agent: &str, input: &Value) -> Option<Value> {
    let (session, tool, mut tool_input) = match agent {
        "qwen" | "copilot" if input["hook_event_name"] == "PermissionRequest" => (
            copilot_parent(agent, input).or_else(|| input["session_id"].as_str())?,
            input["tool_name"].as_str()?,
            input["tool_input"].clone(),
        ),
        // Only when the plugin can pass the answer on (`opencode_plugin`).
        "opencode" if input["type"] == "permission.asked" && input["reply"] == true => {
            input["id"].as_str().filter(|id| safe_id(id))?;
            // With nothing to show, OpenCode asks in its terminal only.
            let shown = input["patterns"].as_array().filter(|p| !p.is_empty())?;
            let text: Option<Vec<&str>> =
                shown.iter().map(|p| p.as_str().filter(|p| !p.trim().is_empty())).collect();
            let mut what = json!({ "pattern": text?.join("\n") });
            if !input["metadata"].is_null() {
                what["metadata"] = input["metadata"].clone();
            }
            (
                input["session_id"].as_str()?,
                input["permission"].as_str()?,
                what,
            )
        }
        _ => return None,
    };
    let tool_ok = !tool.is_empty()
        && tool.len() <= TOOL_MAX
        && tool.chars().all(|c| c.is_ascii_alphanumeric() || "_-.:/".contains(c));
    if !safe_id(session) || !tool_ok || !tool_input.is_object() {
        return None;
    }
    // The Copilot hooks reference names it under `toolInput`, the camelCase payload.
    let sandbox_bypass = tool_input["requestSandboxBypass"] == true
        || input["toolInput"]["requestSandboxBypass"] == true;
    if matches!(tool, "AskUserQuestion" | "ask_user_question" | "ask_user" | "question")
        || sandbox_bypass
    {
        return None;
    }
    if tool_input["requestSandboxBypass"] == false
        && let Some(map) = tool_input.as_object_mut()
    {
        map.remove("requestSandboxBypass");
    }
    let mut out = json!({
        "session_id": session,
        "hook_event_name": "PermissionRequest",
        "tool_name": tool,
        "tool_input": tool_input,
    });
    if let Some(id) = input["agent_id"].as_str().filter(|id| safe_id(id)) {
        out["agent_id"] = id.into();
    }
    // The request id keeps two asks with the same pattern apart.
    if agent == "opencode" {
        out["request_id"] = input["id"].clone();
    }
    Some(out)
}

/// The hook output that answers a permission request, in each agent's documented format.
/// - Qwen Code: `hookSpecificOutput.decision.behavior` (docs/users/features/hooks.md, PermissionRequest).
/// - GitHub Copilot CLI: `behavior` (hooks reference, "permissionRequest decision control"); the
///   Claude-format `hookSpecificOutput` it also carries says the same, for plugins read as Claude ones.
/// - OpenCode: cozzle's own plugin reads `reply` and passes it to the SDK (`once` or `reject`).
pub fn decision(agent: &str, allow: bool) -> Option<Value> {
    let behavior = if allow { "allow" } else { "deny" };
    let claude = json!({
        "hookEventName": "PermissionRequest",
        "decision": { "behavior": behavior },
    });
    match agent {
        "qwen" => Some(json!({ "hookSpecificOutput": claude })),
        "copilot" => Some(json!({ "behavior": behavior, "hookSpecificOutput": claude })),
        "opencode" => Some(json!({ "reply": if allow { "once" } else { "reject" } })),
        _ => None,
    }
}

/// The flags that make GitHub Copilot CLI allow tools by its own rules. Its permission hook runs before
/// those rules, so a card would ask about calls the user already allowed: cozzle leaves them to Copilot.
pub fn copilot_allows_itself(args: &[String]) -> bool {
    args.iter().any(|a| {
        let flag = a.split('=').next().unwrap_or_default();
        matches!(
            flag,
            "--allow-all" | "--yolo" | "--allow-all-tools" | "--allow-tool" | "--allow-all-paths"
                | "--allow-all-urls" | "--allow-url"
        )
    })
}

/// Whether one of `pids` is a Qwen Code with its terminal UI, which can ask there itself. That UI lists
/// itself in `<Qwen folder>/sessions/<pid>.json` (packages/core/src/services/session-registry.ts, no
/// `kind` means `tui`); a one-shot run (`qwen -p`, a pipe) has no entry. Since 0.32.0 such a run asks
/// the permission hook too (QwenLM/qwen-code#22109), and a held request would stop it for minutes.
pub fn qwen_has_terminal_ui(qwen_dir: &Path, pids: &[u32]) -> bool {
    pids.iter().any(|pid| {
        std::fs::read(qwen_dir.join(format!("sessions/{pid}.json")))
            .ok()
            .and_then(|text| serde_json::from_slice::<Value>(&text).ok())
            .is_some_and(|entry| entry.is_object() && entry["kind"].as_str().is_none_or(|kind| kind == "tui"))
    })
}

fn safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 128
        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Model and context left of the latest reply.
#[derive(Debug, PartialEq)]
pub struct Usage {
    pub model: Option<String>,
    pub context_left: Option<f64>,
}

impl Usage {
    fn to_json(&self) -> Value {
        json!({ "model": self.model, "context_left": self.context_left })
    }
}

fn left(used: f64, window: f64) -> Option<f64> {
    (window > 0.).then(|| (100. * (1. - used / window)).clamp(0., 100.))
}

/// The agent's hook or plugin event as Claude Code hook input, or `None` for an event that changes
/// nothing. `read` returns the end of a chat record (the agent names it in the event).
pub fn normalize(
    agent: &str,
    input: &Value,
    read: impl Fn(&Path) -> Option<String>,
) -> Option<Value> {
    let session = input["session_id"]
        .as_str()
        .or_else(|| input["sessionId"].as_str())?;
    let event = input["hook_event_name"].as_str().unwrap_or_default();
    let session = match copilot_parent(agent, input) {
        // Only a question of a subagent is the tab's; its turns and tools are not.
        Some(parent) if event == "Notification" => parent,
        Some(_) => return None,
        None => session,
    };
    let mut out = json!({ "session_id": session });
    let name = match agent {
        "gemini" => match event {
            "BeforeAgent" => "UserPromptSubmit",
            "BeforeTool" => "PreToolUse",
            "AfterTool" => "PostToolUse",
            "Notification" if input["notification_type"] == "ToolPermission" => {
                out["notification_type"] = "permission_prompt".into();
                out["message"] = message(&input["message"]);
                "Notification"
            }
            "AfterAgent" => {
                out["last_assistant_message"] = input["prompt_response"].clone();
                if let Some(text) = input["transcript_path"]
                    .as_str()
                    .map(Path::new)
                    .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
                    .and_then(&read)
                    && let Some(usage) = gemini_usage(&text)
                {
                    out["usage"] = usage.to_json();
                }
                "Stop"
            }
            "SessionStart" | "SessionEnd" => event,
            _ => return None,
        },
        "qwen" | "copilot" => match event {
            "UserPromptSubmit" | "PreToolUse" | "PostToolUse" | "SessionStart" | "SessionEnd" => {
                event
            }
            "PostToolUseFailure" => "PostToolUse",
            // Qwen Code asks this hook only when it would prompt (GitHub Copilot CLI asks before its
            // rules, so there it says nothing about waiting).
            "PermissionRequest" if agent == "qwen" => {
                out["notification_type"] = "permission_prompt".into();
                out["message"] = message(&input["tool_name"]);
                "Notification"
            }
            "Notification" => {
                // Background shells and subagents also notify; only a prompt waits for the user.
                let kind = match input["notification_type"].as_str()? {
                    "permission_prompt" => "permission_prompt",
                    "elicitation_dialog" => "elicitation_dialog",
                    // GitHub Copilot CLI says `agent_idle` where Claude Code says `idle_prompt`.
                    "idle_prompt" | "agent_idle" => "idle_prompt",
                    _ => return None,
                };
                out["notification_type"] = kind.into();
                out["message"] = message(&input["message"]);
                "Notification"
            }
            "Stop" | "StopFailure" => {
                out["last_assistant_message"] = input["last_assistant_message"].clone();
                out["background_tasks"] = input["background_tasks"].clone();
                if let Some(ratio) = input["context_usage"].as_f64() {
                    out["usage"] = Usage {
                        model: None,
                        context_left: left(ratio, 1.),
                    }
                    .to_json();
                }
                "Stop"
            }
            _ => return None,
        },
        "opencode" => match input["type"].as_str()? {
            "session.status" => match input["status"].as_str()? {
                "busy" | "retry" => "UserPromptSubmit",
                _ => return None,
            },
            "permission.replied" | "question.replied" | "question.rejected" => "PostToolUse",
            "permission.asked" => {
                out["notification_type"] = "permission_prompt".into();
                let what = [&input["permission"], &input["pattern"]]
                    .iter()
                    .filter_map(|v| v.as_str())
                    .collect::<Vec<_>>()
                    .join(" ");
                out["message"] = message(&Value::from(what));
                "Notification"
            }
            "question.asked" => {
                out["notification_type"] = "elicitation_dialog".into();
                out["message"] = message(&input["question"]);
                "Notification"
            }
            "session.idle" => "Stop",
            // Usage only: `apply_hook` keeps the state and updates `usage`.
            "message.updated" => {
                out["usage"] = opencode_usage(input).to_json();
                "Usage"
            }
            _ => return None,
        },
        _ => return None,
    };
    // The agent's subagents: their turn ends are not the tab's.
    if input["agent_id"].is_string() {
        out["agent_id"] = input["agent_id"].clone();
    }
    if let Some(cwd) = input["cwd"].as_str() {
        out["cwd"] = cwd.into();
    }
    out["hook_event_name"] = name.into();
    Some(out)
}

/// Agent notification text: untrusted, so one trimmed line of at most `MESSAGE_MAX` characters.
fn message(value: &Value) -> Value {
    let text: String = value
        .as_str()
        .unwrap_or_default()
        .trim()
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .take(MESSAGE_MAX)
        .collect();
    if text.is_empty() {
        Value::Null
    } else {
        text.into()
    }
}

/// Context windows of Gemini models by name prefix, from the model pages at ai.google.dev. A model not
/// listed shows its name without a context gauge.
const GEMINI_WINDOWS: &[(&str, f64)] = &[
    ("gemini-1.5-pro", 2_097_152.),
    ("gemini-1.5-flash", 1_048_576.),
    ("gemini-2.", 1_048_576.),
    ("gemini-3", 1_048_576.),
];

/// The last Gemini reply with token counts in a chat record's JSON lines.
pub fn gemini_usage(text: &str) -> Option<Usage> {
    let reply = text
        .lines()
        .rev()
        .filter(|l| l.contains("\"tokens\""))
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v["type"] == "gemini" && v["tokens"]["input"].as_f64().is_some_and(|n| n > 0.))?;
    let model = reply["model"].as_str().map(str::to_owned);
    let window = model.as_deref().and_then(|m| {
        GEMINI_WINDOWS
            .iter()
            .find(|(prefix, _)| m.starts_with(prefix))
            .map(|(_, w)| *w)
    });
    let used = reply["tokens"]["input"].as_f64()?;
    Some(Usage {
        model,
        context_left: window.and_then(|w| left(used, w)),
    })
}

/// A finished OpenCode reply: the next request carries all of its tokens.
fn opencode_usage(input: &Value) -> Usage {
    let t = &input["tokens"];
    let n = |v: &Value| v.as_f64().unwrap_or(0.);
    let used = n(&t["input"])
        + n(&t["output"])
        + n(&t["reasoning"])
        + n(&t["cache"]["read"])
        + n(&t["cache"]["write"]);
    Usage {
        model: input["model"].as_str().map(str::to_owned),
        context_left: input["limit"].as_f64().and_then(|w| left(used, w)),
    }
}

/// The last `TAIL_BYTES` of a file, from a line start.
pub fn tail(path: &Path) -> Option<String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    let start = len.saturating_sub(TAIL_BYTES);
    file.seek(SeekFrom::Start(start)).ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    Some(match (start > 0, text.split_once('\n')) {
        (true, Some((_, rest))) => rest.to_owned(),
        _ => text,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let text = match name {
            "gemini" => include_str!("../tests/fixtures/agent-hooks/gemini.json"),
            "qwen" => include_str!("../tests/fixtures/agent-hooks/qwen.json"),
            "copilot" => include_str!("../tests/fixtures/agent-hooks/copilot.json"),
            "opencode" => include_str!("../tests/fixtures/agent-hooks/opencode.json"),
            _ => unreachable!(),
        };
        serde_json::from_str(text).unwrap()
    }

    const GEMINI_CHAT: &str = include_str!("../tests/fixtures/agent-hooks/gemini-chat.jsonl");

    /// Each fixture holds one agent's events, keyed by a name, with the input the agent sends.
    fn run(agent: &str, key: &str) -> Option<Value> {
        let events = fixture(agent);
        normalize(agent, &events[key], |_| Some(GEMINI_CHAT.to_owned()))
    }

    fn name(v: &Option<Value>) -> Option<&str> {
        v.as_ref()?["hook_event_name"].as_str()
    }

    #[test]
    fn maps_gemini_events() {
        assert_eq!(
            name(&run("gemini", "BeforeAgent")),
            Some("UserPromptSubmit")
        );
        assert_eq!(name(&run("gemini", "BeforeTool")), Some("PreToolUse"));
        assert_eq!(name(&run("gemini", "AfterTool")), Some("PostToolUse"));
        let ask = run("gemini", "Notification").unwrap();
        assert_eq!(ask["notification_type"], "permission_prompt");
        assert_eq!(ask["message"], "Action required: Run `npm test`?");
        assert_eq!(ask["session_id"], "4b1f0c52-9a1e-4c55-8f53-2a6b1e0c7d11");
        let stop = run("gemini", "AfterAgent").unwrap();
        assert_eq!(stop["hook_event_name"], "Stop");
        assert_eq!(stop["last_assistant_message"], "All tests pass.");
        assert_eq!(stop["usage"]["model"], "gemini-2.5-pro");
        // 104857 of 1048576 tokens used.
        assert_eq!(
            stop["usage"]["context_left"].as_f64().map(f64::round),
            Some(90.)
        );
        assert_eq!(name(&run("gemini", "SessionEnd")), Some("SessionEnd"));
        // Model calls fire many times a turn and are not hooked; unknown events change nothing.
        assert_eq!(run("gemini", "BeforeModel"), None);
    }

    #[test]
    fn reads_the_last_gemini_reply() {
        let usage = gemini_usage(GEMINI_CHAT).unwrap();
        assert_eq!(usage.model.as_deref(), Some("gemini-2.5-pro"));
        // A record with no reply yet, or only patches, gives nothing.
        assert_eq!(gemini_usage("{\"sessionId\":\"x\"}\n{\"$set\":{}}"), None);
        let unknown = r#"{"id":"m","type":"gemini","model":"x-model","tokens":{"input":5}}"#;
        assert_eq!(
            gemini_usage(unknown),
            Some(Usage {
                model: Some("x-model".into()),
                context_left: None
            })
        );
    }

    #[test]
    fn maps_qwen_events() {
        assert_eq!(
            name(&run("qwen", "UserPromptSubmit")),
            Some("UserPromptSubmit")
        );
        assert_eq!(
            name(&run("qwen", "PostToolUseFailure")),
            Some("PostToolUse")
        );
        let ask = run("qwen", "Notification").unwrap();
        assert_eq!(ask["notification_type"], "permission_prompt");
        assert_eq!(
            ask["message"],
            "Qwen Code needs your permission to use run_shell_command"
        );
        let stop = run("qwen", "Stop").unwrap();
        assert_eq!(stop["hook_event_name"], "Stop");
        assert_eq!(stop["last_assistant_message"], "Done: the build is green.");
        assert_eq!(
            stop["usage"]["context_left"].as_f64().map(f64::round),
            Some(58.)
        );
        assert_eq!(stop["usage"]["model"], Value::Null);
        // A subagent's events keep its id so its turn end is not the tab's.
        assert_eq!(
            run("qwen", "SubagentPreToolUse").unwrap()["agent_id"],
            "agent-7"
        );
        let asked = run("qwen", "PermissionRequest").unwrap();
        assert_eq!(asked["notification_type"], "permission_prompt");
        assert_eq!(asked["message"], "run_shell_command");
    }

    #[test]
    fn maps_copilot_events() {
        assert_eq!(
            name(&run("copilot", "UserPromptSubmit")),
            Some("UserPromptSubmit")
        );
        assert_eq!(name(&run("copilot", "PreToolUse")), Some("PreToolUse"));
        // The notification payload names the session in camelCase.
        let ask = run("copilot", "Notification").unwrap();
        assert_eq!(ask["session_id"], "0c9a4e7e-5d55-4d3f-a7d1-6f3c8c0b2e19");
        assert_eq!(ask["notification_type"], "permission_prompt");
        assert_eq!(name(&run("copilot", "Stop")), Some("Stop"));
        assert_eq!(
            run("copilot", "AgentIdle").unwrap()["notification_type"],
            "idle_prompt"
        );
        // A finished background shell is not a question for the user.
        assert_eq!(run("copilot", "ShellCompleted"), None);
    }

    #[test]
    fn maps_opencode_events() {
        assert_eq!(name(&run("opencode", "busy")), Some("UserPromptSubmit"));
        assert_eq!(run("opencode", "idle_status"), None);
        let ask = run("opencode", "permission").unwrap();
        assert_eq!(ask["notification_type"], "permission_prompt");
        assert_eq!(ask["message"], "bash git push");
        let question = run("opencode", "question").unwrap();
        assert_eq!(question["notification_type"], "elicitation_dialog");
        assert_eq!(question["message"], "Which database should I use?");
        assert_eq!(name(&run("opencode", "replied")), Some("PostToolUse"));
        assert_eq!(name(&run("opencode", "idle")), Some("Stop"));
        let usage = run("opencode", "message").unwrap();
        assert_eq!(usage["hook_event_name"], "Usage");
        assert_eq!(usage["usage"]["model"], "claude-sonnet-4-5");
        // 50000 of 200000 tokens.
        assert_eq!(usage["usage"]["context_left"].as_f64(), Some(75.));
    }

    fn request(agent: &str, key: &str) -> Option<Value> {
        permission_request(agent, &fixture(agent)[key])
    }

    #[test]
    fn reads_permission_requests() {
        // Qwen Code: its own tool names; the card shows the command or the file.
        let bash = request("qwen", "PermissionRequest").unwrap();
        assert_eq!(bash["tool_name"], "run_shell_command");
        assert_eq!(bash["hook_event_name"], "PermissionRequest");
        let ask = crate::agent_ask::summarize(&bash, true).unwrap();
        assert_eq!(ask.detail, "npm run build");
        let write = request("qwen", "PermissionRequestWrite").unwrap();
        assert_eq!(
            crate::agent_ask::summarize(&write, true).unwrap().detail,
            "/home/dev/example-app/src/health.ts\ncontent:\n  export const ok = true;"
        );
        // A subagent's request keeps its id; questions stay in the terminal.
        assert_eq!(request("qwen", "SubagentPermissionRequest").unwrap()["agent_id"], "agent-7");
        assert_eq!(request("qwen", "PermissionRequestQuestion"), None);
        // GitHub Copilot CLI: Claude tool names with its runtime arguments.
        let publish = request("copilot", "PermissionRequest").unwrap();
        assert_eq!(crate::agent_ask::summarize(&publish, true).unwrap().detail, "npm publish");
        let edit = request("copilot", "PermissionRequestEdit").unwrap();
        assert_eq!(
            crate::agent_ask::summarize(&edit, true).unwrap().detail,
            "/home/dev/example-app/src/app.ts\nold_str: a\nnew_str: b"
        );
        // An allow cannot approve a sandbox escape, so no card offers one.
        assert_eq!(request("copilot", "SandboxBypass"), None);
        assert_eq!(request("copilot", "SandboxBypassCamel"), None);
        // OpenCode: only when cozzle's plugin can pass the answer on.
        let push = request("opencode", "permission_reply").unwrap();
        let ask = crate::agent_ask::summarize(&push, true).unwrap();
        assert_eq!((ask.tool.as_str(), ask.detail.as_str()), ("bash", "git push origin main"));
        assert_eq!(request("opencode", "permission"), None);
        // State events, other agents and malformed input ask nothing.
        assert_eq!(request("qwen", "Stop"), None);
        assert_eq!(permission_request("gemini", &fixture("gemini")["BeforeTool"]), None);
        let mut bad = fixture("qwen")["PermissionRequest"].clone();
        bad["session_id"] = "../../x".into();
        assert_eq!(permission_request("qwen", &bad), None);
        let mut bad = fixture("qwen")["PermissionRequest"].clone();
        bad["tool_input"] = "rm -rf /".into();
        assert_eq!(permission_request("qwen", &bad), None);
        let mut bad = fixture("qwen")["PermissionRequest"].clone();
        bad["tool_name"] = "\u{1b}[2Jx".into();
        assert_eq!(permission_request("qwen", &bad), None);
        let mut bad = fixture("opencode")["permission_reply"].clone();
        bad["id"] = "a b".into();
        assert_eq!(permission_request("opencode", &bad), None);
        // Nothing to show: no card.
        for patterns in [json!(null), json!([]), json!([null]), json!(["ls", " "])] {
            let mut bad = fixture("opencode")["permission_reply"].clone();
            bad["patterns"] = patterns;
            assert_eq!(permission_request("opencode", &bad), None);
        }
        let mut edit = fixture("opencode")["permission_reply"].clone();
        edit["metadata"] = json!({"diff": "-a"});
        let ask = crate::agent_ask::summarize(&permission_request("opencode", &edit).unwrap(), true).unwrap();
        assert!(ask.detail.ends_with(r#"metadata: {"diff":"-a"}"#), "{}", ask.detail);
    }

    #[test]
    fn decision_formats() {
        assert_eq!(
            decision("qwen", true),
            Some(json!({"hookSpecificOutput": {"hookEventName": "PermissionRequest", "decision": {"behavior": "allow"}}}))
        );
        assert_eq!(
            decision("qwen", false).unwrap()["hookSpecificOutput"]["decision"]["behavior"],
            "deny"
        );
        let copilot = decision("copilot", false).unwrap();
        assert_eq!(copilot["behavior"], "deny");
        assert_eq!(copilot["hookSpecificOutput"]["decision"]["behavior"], "deny");
        assert_eq!(decision("copilot", true).unwrap()["behavior"], "allow");
        assert_eq!(decision("opencode", true), Some(json!({"reply": "once"})));
        assert_eq!(decision("opencode", false), Some(json!({"reply": "reject"})));
        assert_eq!(decision("gemini", true), None);
    }

    /// Shapes from a run of GitHub Copilot CLI 1.0.127 with one subagent; ids changed.
    #[test]
    fn copilot_subagents_do_not_take_over_the_tab() {
        let event = |name: &str| {
            json!({
                "hook_event_name": name, "session_id": "child", "agent_id": "child",
                "parent_agent_id": "lead", "tool_name": "bash", "tool_input": { "command": "ls" },
                "notification_type": "permission_prompt", "message": "Run ls?",
            })
        };
        let state = |name: &str| normalize("copilot", &event(name), |_| None);
        for name in ["UserPromptSubmit", "PreToolUse", "PostToolUse", "Stop"] {
            assert_eq!(state(name), None, "{name}");
        }
        assert_eq!(state("Notification").unwrap()["session_id"], "lead");
        let ask = permission_request("copilot", &event("PermissionRequest")).unwrap();
        assert_eq!((&ask["session_id"], &ask["agent_id"]), (&json!("lead"), &json!("child")));
    }

    #[test]
    fn only_a_qwen_with_its_terminal_ui_gets_cards() {
        let dir = std::env::temp_dir().join(format!("cozzle-qwen-ui-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sessions")).unwrap();
        let entry = |pid: u32, text: &str| std::fs::write(dir.join(format!("sessions/{pid}.json")), text).unwrap();
        entry(1, r#"{"schemaVersion":1,"pid":1,"sessionId":"s","kind":"tui"}"#);
        entry(2, r#"{"schemaVersion":1,"pid":2,"sessionId":"s"}"#);
        entry(3, r#"{"schemaVersion":1,"pid":3,"sessionId":"s","kind":"headless"}"#);
        entry(4, "{");
        let ui = |pids: &[u32]| qwen_has_terminal_ui(&dir, pids);
        assert!(ui(&[1]) && ui(&[2]) && ui(&[9, 1]));
        // A one-shot run has no entry.
        assert!(!ui(&[9]) && !ui(&[3]) && !ui(&[4]) && !ui(&[]));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn copilot_allow_flags() {
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert!(copilot_allows_itself(&args(&["copilot", "--yolo"])));
        assert!(copilot_allows_itself(&args(&["copilot", "--allow-tool=shell(git)"])));
        assert!(!copilot_allows_itself(&args(&["copilot", "--continue"])));
    }

    #[test]
    fn notification_text_is_one_short_line() {
        let long = format!("{}\nsecond line", "x".repeat(400));
        assert_eq!(
            message(&Value::from(long)).as_str().map(str::len),
            Some(MESSAGE_MAX)
        );
        assert_eq!(message(&Value::from("  ")), Value::Null);
        assert_eq!(message(&Value::from("a\u{1b}[31mb")), Value::from("a[31mb"));
    }

    #[test]
    fn builds_hook_files() {
        let cmd = command("'/x/cozzle-cli'", "gemini");
        assert_eq!(cmd, "'/x/cozzle-cli' agent-hook --agent gemini \"$PPID\"");
        let gemini = settings_file("gemini", &cmd);
        assert_eq!(
            gemini["hooks"]["AfterAgent"][0]["hooks"][0]["timeout"],
            5000
        );
        assert_eq!(
            gemini["hooks"].as_object().unwrap().len(),
            GEMINI_EVENTS.len()
        );
        let qwen = settings_file("qwen", &cmd);
        assert_eq!(qwen["hooks"]["Stop"][0]["hooks"][0]["timeout"], 5);
        // The permission hook waits for the user; Gemini CLI gets none (its hooks cannot approve).
        assert_eq!(qwen["hooks"]["PermissionRequest"][0]["hooks"][0]["timeout"], 960);
        assert!(gemini["hooks"].get("PermissionRequest").is_none());
        let copilot = copilot_hooks(&cmd);
        assert_eq!(copilot["version"], 1);
        assert_eq!(copilot["hooks"]["PermissionRequest"][0]["timeoutSec"], 960);
        assert_eq!(copilot["hooks"]["Stop"][0]["bash"], cmd.as_str());
        let plugin = opencode_plugin("/x/it's/cozzle-cli");
        assert!(plugin.contains(r#"const CLI = "/x/it's/cozzle-cli";"#));
        assert!(plugin.contains("postSessionIdPermissionsPermissionId"));
    }

    #[test]
    fn opencode_plugin_only_for_1x() {
        assert!(opencode_takes_plugin("1.19.6\n"));
        assert!(opencode_takes_plugin("opencode v1.17.20"));
        assert!(!opencode_takes_plugin("2.5.1"));
        assert!(!opencode_takes_plugin("0.3.0"));
        assert!(!opencode_takes_plugin(""));
        assert!(!opencode_takes_plugin("error: unknown"));
    }
}
