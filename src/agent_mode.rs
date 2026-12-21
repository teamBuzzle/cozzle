//! Whether the agent in front of a terminal runs every command without asking its user.
//!
//! Then cozzle's own request cards for what its shell could do anyway only add clicks (`approval`).
//! The answer comes only from what the agent's own process left, never from the `cozzle` command that asks, and
//! never from cozzle's hook records, which any local process can write:
//! - Claude Code: it was started in the bypass mode (a child cannot change its launch arguments), and the newest
//!   mode its session transcript records is still that mode (the user can leave it at any time).
//! - Codex: the newest `turn_context` of the session record it keeps open says no approvals and no sandbox.
//!   A sandboxed Codex cannot write its own record.

use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::Path;

use serde_json::Value;

/// How much of the end of a Codex record to read for its newest `turn_context`.
// ponytail: a turn that wrote more than this after its context reads as "asks"; read further back if that bites.
const CODEX_TAIL: u64 = 4 << 20;

/// How much of a Claude Code transcript to read at a time, from its end back to its newest mode.
const STEP: u64 = 1 << 20;

/// Whether `agent` (an `agent_cli` id) running as `pid` currently runs any command without asking.
pub fn skips_prompts(agent: &str, pid: u32) -> bool {
    match agent {
        crate::agent_cli::CLAUDE => {
            let args = crate::sessions::process_args(pid).unwrap_or_default();
            let mode = claude_transcript(pid).and_then(|t| newest_mode(&t, STEP).ok().flatten());
            claude_skips(&args, mode.as_deref())
        }
        crate::agent_cli::CODEX => crate::sessions::codex_pid_session(pid)
            .is_some_and(|record| codex_skips(&crate::subagents::tail_lines(&record, CODEX_TAIL))),
        _ => false,
    }
}

/// The transcript the live `pid` writes, or None when that link cannot be shown: the session record Claude Code
/// keeps for that pid names it, in the project folder of the record's `cwd` (no search elsewhere), and it was
/// written since the process started.
fn claude_transcript(pid: u32) -> Option<std::path::PathBuf> {
    let info = crate::sessions::claude_pid_info(pid)?;
    let path = crate::sessions::claude_own_session(&info, Path::new(info["cwd"].as_str()?))?;
    let written = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
    let written_ms = written.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    bound_to(&info, pid, u64::try_from(written_ms).ok()?).then_some(path)
}

/// The session record is this pid's, and its transcript was written at `written_ms` or later than the start.
fn bound_to(info: &Value, pid: u32, written_ms: u64) -> bool {
    let started = info["startedAt"].as_u64();
    info["pid"].as_u64() == Some(u64::from(pid)) && started.is_some_and(|at| at <= written_ms)
}

/// The newest `permissionMode` in a transcript. Reads back `step` bytes at a time as far as it takes: a long turn
/// writes megabytes after its last mode, and stopping early would miss for good that the user left the mode.
fn newest_mode(path: &Path, step: u64) -> io::Result<Option<String>> {
    let mut file = std::fs::File::open(path)?;
    let mut end = file.metadata()?.len();
    // The start of a line whose beginning is in an earlier step.
    let mut rest = Vec::new();
    while end > 0 {
        let start = end.saturating_sub(step);
        let mut bytes = Vec::new();
        file.seek(SeekFrom::Start(start))?;
        file.by_ref().take(end - start).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != end - start {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        bytes.append(&mut rest);
        let whole = if start == 0 { 0 } else { bytes.iter().position(|b| *b == b'\n').map_or(bytes.len(), |i| i + 1) };
        for line in bytes[whole..].rsplit(|b| *b == b'\n') {
            if let Some(mode) = line_mode(line)? {
                return Ok(Some(mode));
            }
        }
        bytes.truncate(whole);
        rest = bytes;
        end = start;
    }
    Ok(None)
}

/// The mode a transcript line records. A line that names one but cannot be read is an error, not "no mode".
fn line_mode(line: &[u8]) -> io::Result<Option<String>> {
    const KEY: &[u8] = b"\"permissionMode\"";
    if !line.windows(KEY.len()).any(|w| w == KEY) {
        return Ok(None);
    }
    let line: Value = serde_json::from_slice(line)?;
    Ok(line["permissionMode"].as_str().map(str::to_owned))
}

/// Claude Code bypasses when it was started in the bypass mode (a mode set in a settings file, or a launch that
/// only allows switching to it, does not count) and the newest `mode` in its live transcript is that mode. No
/// known mode means it asks.
// Accepted tradeoff: Claude Code logs a mode with each prompt and in a metadata block it appends now and then, not
// at the moment the user switches (Shift+Tab). So right after leaving the mode, requests can pass at once until
// the new mode is logged.
fn claude_skips(args: &[String], mode: Option<&str>) -> bool {
    const BYPASS: &str = "bypassPermissions";
    let started = args.iter().enumerate().any(|(i, arg)| match arg.as_str() {
        "--dangerously-skip-permissions" => true,
        "--permission-mode" => args.get(i + 1).is_some_and(|m| m == BYPASS),
        other => other.strip_prefix("--permission-mode=") == Some(BYPASS),
    });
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

    use super::{bound_to, claude_skips, codex_skips, newest_mode};

    fn args(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    #[test]
    fn claude_needs_the_launch_and_a_known_mode() {
        let bypass = Some("bypassPermissions");
        for line in [
            "claude --permission-mode bypassPermissions",
            "claude --permission-mode=bypassPermissions",
            "claude --dangerously-skip-permissions",
        ] {
            assert!(claude_skips(&args(line), bypass), "{line}");
            // The user switched to another mode, or none is known.
            assert!(!claude_skips(&args(line), Some("acceptEdits")), "{line}");
            assert!(!claude_skips(&args(line), None), "{line}");
        }
        // A session that started asking never counts, whatever a record says.
        for line in [
            "claude --allow-dangerously-skip-permissions",
            "claude --permission-mode acceptEdits",
            "claude --permission-mode",
            "claude",
        ] {
            assert!(!claude_skips(&args(line), bypass), "{line}");
        }
    }

    #[test]
    fn the_newest_mode_is_found_however_far_back_it_is() {
        const STEP: u64 = 64;
        let path = std::env::temp_dir().join(format!("cozzle-agent-mode-{}.jsonl", std::process::id()));
        let read = |text: &str| {
            std::fs::write(&path, text).expect("the temp folder is writable");
            newest_mode(&path, STEP)
        };
        let mode = |m: &str| json!({"type": "permission-mode", "permissionMode": m}).to_string();
        let prompt = |m: &str| json!({"type": "user", "permissionMode": m}).to_string();
        // Many tool calls, and one line longer than several steps. Quoted text is not a mode.
        let quoted = r#"{"permissionMode":"default"}"#;
        let tool = json!({"type": "assistant", "message": {"content": [{"type": "tool_use", "input": quoted}]}});
        let turn = format!("{}\n{}\n", vec![tool.to_string(); 50].join("\n"), "x".repeat(1000));

        let entered = format!("{}\n{}\n{turn}", prompt("default"), mode("bypassPermissions"));
        assert_eq!(read(&entered).unwrap().as_deref(), Some("bypassPermissions"));
        let left = format!("{}\n{}\n{turn}", mode("bypassPermissions"), prompt("acceptEdits"));
        assert_eq!(read(&left).unwrap().as_deref(), Some("acceptEdits"));
        // No mode anywhere, an empty file, a mode line cut short, and no file at all.
        assert_eq!(read(&turn).unwrap(), None);
        assert_eq!(read("").unwrap(), None);
        assert!(read(&format!("{}\n{}", mode("bypassPermissions"), r#"{"permissionMode":"def"#)).is_err());
        std::fs::remove_file(&path).expect("the test wrote it");
        assert!(newest_mode(&path, STEP).is_err());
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
