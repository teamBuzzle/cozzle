//! Whether the agent in front of a terminal runs every command without asking its user.
//!
//! Then cozzle's own request cards for what its shell could do anyway only add clicks (`approval`).
//! The answer comes only from what the agent's own process left, never from the `cozzle` command that asks:
//! - Claude Code: its launch arguments allow bypassing permissions, and its newest hook event says
//!   `bypassPermissions`. `PreToolUse` writes that record just before each shell command runs, and the record
//!   is in cozzle's state folder, so an agent that still asks cannot forge it without its user's approval. A
//!   child process cannot change the launch arguments.
//! - Codex: the newest `turn_context` of the session record it keeps open says no approvals and no sandbox.
//!   A sandboxed Codex cannot write its own record.

use serde_json::Value;

/// How much of the end of a Codex record to read for its newest `turn_context`.
// ponytail: a turn that wrote more than this after its context reads as "asks"; read further back if that bites.
const CODEX_TAIL: u64 = 4 << 20;

/// Whether `agent` (an `agent_cli` id) running as `pid` currently runs any command without asking.
pub fn skips_prompts(agent: &str, pid: u32) -> bool {
    match agent {
        crate::agent_cli::CLAUDE => {
            let args = crate::sessions::process_args(pid).unwrap_or_default();
            claude_skips(&args, crate::agent_state::hook_mode(pid).as_deref())
        }
        crate::agent_cli::CODEX => crate::sessions::codex_pid_session(pid)
            .is_some_and(|record| codex_skips(&crate::subagents::tail_lines(&record, CODEX_TAIL))),
        _ => false,
    }
}

/// Claude Code bypasses only when it was started able to (a mode set in a settings file alone does not count)
/// and its newest hook event says so: the user can leave the mode at any time.
fn claude_skips(args: &[String], mode: Option<&str>) -> bool {
    const BYPASS: &str = "bypassPermissions";
    let may = args.iter().enumerate().any(|(i, arg)| match arg.as_str() {
        "--dangerously-skip-permissions" | "--allow-dangerously-skip-permissions" => true,
        "--permission-mode" => args.get(i + 1).is_some_and(|m| m == BYPASS),
        other => other.strip_prefix("--permission-mode=") == Some(BYPASS),
    });
    may && mode == Some(BYPASS)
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
    fn claude_needs_both_the_launch_and_the_current_mode() {
        let bypass = Some("bypassPermissions");
        for line in [
            "claude --permission-mode bypassPermissions",
            "claude --permission-mode=bypassPermissions",
            "claude --dangerously-skip-permissions",
            "claude --allow-dangerously-skip-permissions",
        ] {
            assert!(claude_skips(&args(line), bypass), "{line}");
            // The user switched to another mode; only the hook knows.
            assert!(!claude_skips(&args(line), Some("default")), "{line}");
            assert!(!claude_skips(&args(line), None), "{line}");
        }
        // A forged record does not help a session that was not started able to bypass.
        assert!(!claude_skips(&args("claude --permission-mode acceptEdits"), bypass));
        assert!(!claude_skips(&args("claude --permission-mode"), bypass));
        assert!(!claude_skips(&args("claude"), bypass));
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
