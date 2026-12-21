//! Whether the agent in front of a terminal runs every command without asking its user.
//!
//! Then cozzle's own request cards for what its shell could do anyway only add clicks (`approval`).
//! The answer comes only from what the agent's own process left, never from the `cozzle` command that asks, and
//! never from cozzle's hook records, which any local process can write:
//! - Claude Code: it was started in the bypass mode (a child cannot change its launch arguments), and the newest
//!   mode its session transcript records is still that mode (the user can leave it at any time).
//! - Codex: the newest `turn_context` of the session record it keeps open says no approvals and no sandbox.
//!   A sandboxed Codex cannot write its own record.

use serde_json::Value;

/// How much of the end of a session record to read for its newest mode.
// ponytail: a turn that wrote more than this after its mode reads as "asks"; read further back if that bites.
const TAIL: u64 = 4 << 20;

/// Whether `agent` (an `agent_cli` id) running as `pid` currently runs any command without asking.
pub fn skips_prompts(agent: &str, pid: u32) -> bool {
    match agent {
        crate::agent_cli::CLAUDE => {
            let args = crate::sessions::process_args(pid).unwrap_or_default();
            // The session the process owns now; its `cwd` finds the folder, "/" only starts the search.
            let transcript = crate::sessions::claude_pid_info(pid)
                .and_then(|info| crate::sessions::claude_pid_session(&info, std::path::Path::new("/")));
            let lines = transcript.map(|t| crate::subagents::tail_lines(&t, TAIL)).unwrap_or_default();
            claude_skips(&args, &lines)
        }
        crate::agent_cli::CODEX => crate::sessions::codex_pid_session(pid)
            .is_some_and(|record| codex_skips(&crate::subagents::tail_lines(&record, TAIL))),
        _ => false,
    }
}

/// Claude Code bypasses only when it was started in the bypass mode (a mode set in a settings file, or a launch
/// that only allows switching to it, does not count) and its transcript's newest mode is still that mode.
fn claude_skips(args: &[String], transcript: &[Value]) -> bool {
    const BYPASS: &str = "bypassPermissions";
    let started = args.iter().enumerate().any(|(i, arg)| match arg.as_str() {
        "--dangerously-skip-permissions" => true,
        "--permission-mode" => args.get(i + 1).is_some_and(|m| m == BYPASS),
        other => other.strip_prefix("--permission-mode=") == Some(BYPASS),
    });
    let mode = transcript.iter().rev().find_map(|line| line["permissionMode"].as_str());
    started && mode == Some(BYPASS)
}

/// The newest turn runs with no approvals and no sandbox.
fn codex_skips(lines: &[Value]) -> bool {
    lines.iter().rev().find(|line| line["type"] == "turn_context").is_some_and(|line| {
        let context = &line["payload"];
        context["approval_policy"] == "never" && context["sandbox_policy"]["type"] == "danger-full-access"
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{claude_skips, codex_skips};

    fn args(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn claude_needs_the_launch_and_its_transcript() {
        let mode = |m: &str| json!({"type": "permission-mode", "permissionMode": m});
        let turn = |m: &str| json!({"type": "user", "permissionMode": m});
        let other = json!({"type": "assistant"});
        let bypass = [turn("default"), mode("bypassPermissions"), other.clone()];
        for line in [
            "claude --permission-mode bypassPermissions",
            "claude --permission-mode=bypassPermissions",
            "claude --dangerously-skip-permissions",
        ] {
            assert!(claude_skips(&args(line), &bypass), "{line}");
            // The user switched to another mode.
            assert!(!claude_skips(&args(line), &[mode("bypassPermissions"), turn("acceptEdits")]), "{line}");
            assert!(!claude_skips(&args(line), &[other.clone()]), "{line}");
        }
        // A session that started asking never counts, whatever a record says.
        for line in [
            "claude --allow-dangerously-skip-permissions",
            "claude --permission-mode acceptEdits",
            "claude --permission-mode",
            "claude",
        ] {
            assert!(!claude_skips(&args(line), &bypass), "{line}");
        }
    }

    #[test]
    fn codex_follows_its_newest_turn() {
        let turn = |approval: &str, sandbox: &str| {
            json!({"type": "turn_context", "payload": {"approval_policy": approval, "sandbox_policy": {"type": sandbox}}})
        };
        let open = turn("never", "danger-full-access");
        let other = json!({"type": "event_msg", "payload": {"type": "token_count"}});
        assert!(codex_skips(&[turn("on-request", "workspace-write"), open.clone(), other.clone()]));
        assert!(!codex_skips(&[open.clone(), turn("on-request", "danger-full-access")]));
        // Never asking but sandboxed: it cannot do what the card is about.
        assert!(!codex_skips(&[turn("never", "workspace-write")]));
        assert!(!codex_skips(&[other]));
    }
}
