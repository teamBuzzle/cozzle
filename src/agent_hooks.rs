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
    json!({ "hooks": hooks })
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
    json!({ "version": 1, "hooks": hooks })
}

/// cozzle's OpenCode plugin (`plugins/cozzle.js` in the folder `OPENCODE_CONFIG_DIR` names). It sends
/// the events of top-level sessions to `agent-hook`; subagent (child) sessions are skipped so they do
/// not flip the tab's state. Errors are swallowed: a missing app must not break the session.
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
  const send = (event) => {{
    try {{
      const proc = Bun.spawn([CLI, "agent-hook", "--agent", "opencode", String(process.pid)],
        {{ stdin: "pipe", stdout: "ignore", stderr: "ignore" }});
      proc.stdin.write(JSON.stringify(event));
      proc.stdin.end();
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
      if (FORWARD.has(event.type)) {{
        const q = p.questions?.[0];
        send({{ type: event.type, session_id: session, status: p.status?.type,
          permission: p.permission ?? p.title, pattern: p.patterns?.[0] ?? p.pattern,
          question: q?.question ?? q?.header }});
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
    let mut out = json!({ "session_id": session });
    let event = input["hook_event_name"].as_str().unwrap_or_default();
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
            "Notification" => {
                // Background shells and subagents also notify; only a prompt waits for the user.
                let kind = match input["notification_type"].as_str()? {
                    "permission_prompt" => "permission_prompt",
                    "elicitation_dialog" => "elicitation_dialog",
                    "idle_prompt" => "idle_prompt",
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
        assert_eq!(run("qwen", "PermissionRequest"), None);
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
        let copilot = copilot_hooks(&cmd);
        assert_eq!(copilot["version"], 1);
        assert_eq!(copilot["hooks"]["Stop"][0]["bash"], cmd.as_str());
        let plugin = opencode_plugin("/x/it's/cozzle-cli");
        assert!(plugin.contains(r#"const CLI = "/x/it's/cozzle-cli";"#));
    }
}
