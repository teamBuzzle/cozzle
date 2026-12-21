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
            let lines = claude_transcript(pid).map(|t| crate::subagents::tail_lines(&t, TAIL));
            claude_skips(&args, lines.as_deref())
        }
        crate::agent_cli::CODEX => crate::sessions::codex_pid_session(pid)
            .is_some_and(|record| codex_skips(&crate::subagents::tail_lines(&record, TAIL))),
        _ => false,
    }
}

/// The transcript the live `pid` writes, or None when that link cannot be shown: the session record Claude Code
/// keeps for that pid names it, in the project folder of the record's `cwd` (no search elsewhere), and it was
/// written since the process started.
fn claude_transcript(pid: u32) -> Option<std::path::PathBuf> {
    let info = crate::sessions::claude_pid_info(pid)?;
    let path = crate::sessions::claude_own_session(&info, std::path::Path::new(info["cwd"].as_str()?))?;
    let written = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
    let written_ms = written.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    bound_to(&info, pid, u64::try_from(written_ms).ok()?).then_some(path)
}

/// The session record is this pid's, and its transcript was written at `written_ms` or later than the start.
fn bound_to(info: &Value, pid: u32, written_ms: u64) -> bool {
    let started = info["startedAt"].as_u64();
    info["pid"].as_u64() == Some(u64::from(pid)) && started.is_some_and(|at| at <= written_ms)
}

/// Claude Code bypasses when it was started in the bypass mode (a mode set in a settings file, or a launch that
/// only allows switching to it, does not count), its live transcript is known, and that transcript shows no
/// newer mode the user switched to.
// Accepted tradeoff: Claude Code logs a mode with each prompt and in a metadata block it appends now and then, not
// at the moment the user switches (Shift+Tab). So right after leaving the mode, requests can pass at once until
// the new mode is logged.
fn claude_skips(args: &[String], transcript: Option<&[Value]>) -> bool {
    const BYPASS: &str = "bypassPermissions";
    let started = args.iter().enumerate().any(|(i, arg)| match arg.as_str() {
        "--dangerously-skip-permissions" => true,
        "--permission-mode" => args.get(i + 1).is_some_and(|m| m == BYPASS),
        other => other.strip_prefix("--permission-mode=") == Some(BYPASS),
    });
    let Some(transcript) = transcript else {
        return false;
    };
    let left = transcript.iter().rev().find_map(|line| line["permissionMode"].as_str()).is_some_and(|m| m != BYPASS);
    started && !left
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

    use super::{bound_to, claude_skips, codex_skips};

    fn args(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn claude_follows_the_launch_until_the_user_leaves_the_mode() {
        let mode = |m: &str| json!({"type": "permission-mode", "permissionMode": m});
        let turn = |m: &str| json!({"type": "user", "permissionMode": m});
        let tool = json!({"type": "assistant", "message": {"content": [{"type": "tool_use"}]}});
        let bypass = [turn("default"), mode("bypassPermissions"), tool.clone()];
        for line in [
            "claude --permission-mode bypassPermissions",
            "claude --permission-mode=bypassPermissions",
            "claude --dangerously-skip-permissions",
        ] {
            assert!(claude_skips(&args(line), Some(&bypass)), "{line}");
            // No mode logged yet: the launch decides.
            assert!(claude_skips(&args(line), Some(std::slice::from_ref(&tool))), "{line}");
            // The user switched to another mode.
            assert!(!claude_skips(&args(line), Some(&[mode("bypassPermissions"), turn("acceptEdits")])), "{line}");
            // No transcript bound to the live process.
            assert!(!claude_skips(&args(line), None), "{line}");
        }
        // A session that started asking never counts, whatever a record says.
        for line in [
            "claude --allow-dangerously-skip-permissions",
            "claude --permission-mode acceptEdits",
            "claude --permission-mode",
            "claude",
        ] {
            assert!(!claude_skips(&args(line), Some(&bypass)), "{line}");
        }
    }

    #[test]
    fn a_transcript_counts_only_for_the_live_process() {
        let info = json!({"pid": 42, "startedAt": 1000, "sessionId": "s", "cwd": "/p"});
        assert!(bound_to(&info, 42, 1000));
        // Another process's record, a transcript from before this process started, or no start at all.
        assert!(!bound_to(&info, 43, 2000));
        assert!(!bound_to(&info, 42, 999));
        assert!(!bound_to(&json!({"pid": 42}), 42, 2000));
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
