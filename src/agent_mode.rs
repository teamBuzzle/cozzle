//! Whether the agent in front of a terminal runs every command without asking its user.
//!
//! Then cozzle's own request cards for what its shell could do anyway only add clicks (`approval`), and so do the
//! cards for most requests such an agent still raises itself (`allows`).
//! The answer comes only from what the agent's own process left, never from the `cozzle` command or hook that asks,
//! and never from cozzle's hook records, which any local process can write:
//! - Claude Code: it was started in the bypass mode, by the launch arguments the system tells for its process, and
//!   the newest mode its session transcript records is still that mode (the user can leave it at any time). No
//!   settings source turns on its Bash sandbox: a card must not be skipped for what the sandbox would stop.
//! - Codex: the newest `turn_context` of the session record it keeps open says no approvals and no sandbox.
//!   A sandboxed Codex cannot write its own record.

use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::agent_ask::{Ask, SHELLS};

/// How much of the end of a Codex record to read for its newest `turn_context`.
// ponytail: a turn that wrote more than this after its context reads as "asks"; read further back if that bites.
const CODEX_TAIL: u64 = 4 << 20;

/// How much of a Claude Code transcript to read at a time, from its end back to its newest mode.
const STEP: u64 = 1 << 20;

/// Whether `agent` (an `agent_cli` id) running as `pid` currently runs any command without asking.
pub fn skips_prompts(agent: &str, pid: u32) -> bool {
    match agent {
        crate::agent_cli::CLAUDE => claude_session(pid).is_some_and(|session| session_skips(pid, &session, turns_sandbox_on)),
        crate::agent_cli::CODEX => crate::sessions::codex_pid_session(pid)
            .is_some_and(|record| codex_skips(&crate::subagents::tail_lines(&record, CODEX_TAIL))),
        _ => false,
    }
}

/// Whether the tool request `ask`, sent while `agent` ran as `pid` in front of its terminal, is allowed without a card.
/// Claude Code asks about some tools in every mode. While it runs without permission prompts that only adds a click,
/// unless the user has to decide (`needs_user`) or their settings say to ask. Any program in the terminal can send a
/// request, so it has to be of the session of `pid`. Codex sends none.
pub fn allows(agent: &str, pid: u32, ask: &Ask) -> bool {
    if agent != crate::agent_cli::CLAUDE || needs_user(ask) {
        return false;
    }
    claude_session(pid).is_some_and(|session| {
        is_of(&session, ask) && session_skips(pid, &session, |settings| turns_sandbox_on(settings) || asks_in_every_mode(settings))
    })
}

/// Whether only the user can answer `ask`: they or their hook want to be asked (`Ask::bypasses`), they have to choose,
/// an MCP server may not take the hook's answer, some of the request is missing, or it names a removal. The agent runs
/// an ordinary removal without asking, so one it asks about may take a whole root, home or working folder.
fn needs_user(ask: &Ask) -> bool {
    /// A question, a plan, and a shell that has other names for a removal.
    const TOOLS: &[&str] = &["AskUserQuestion", "ExitPlanMode", "PowerShell"];
    let tool = ask.tool.as_str();
    let may_its_mode_answer = ask.bypasses && !ask.release;
    !may_its_mode_answer || ask.truncated || TOOLS.contains(&tool) || tool.starts_with("mcp__") || removes(ask)
}

fn removes(ask: &Ask) -> bool {
    SHELLS.contains(&ask.tool.as_str()) && names_removal(&ask.detail, cfg!(windows))
}

/// Why the user gets a request although its agent runs without permission prompts. The card says it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    Removal,
    /// Any other reason of `needs_user`, or a setting that asks in every mode.
    Other,
}

/// The reason for a request that `allows` refused. None when the session does not run without permission prompts, and
/// for a question or a plan, which are plainly the user's.
pub fn why_it_asks(agent: &str, pid: u32, ask: &Ask) -> Option<Why> {
    let is_choice = matches!(ask.tool.as_str(), "AskUserQuestion" | "ExitPlanMode");
    if agent != crate::agent_cli::CLAUDE || !ask.bypasses || is_choice {
        return None;
    }
    let session = claude_session(pid).filter(|session| is_of(session, ask))?;
    let why = if removes(ask) { Why::Removal } else { Why::Other };
    session_skips(pid, &session, turns_sandbox_on).then_some(why)
}

/// Whether `ask` comes from the Claude Code `session` (`claude_session`).
fn is_of((_, transcript): &(PathBuf, PathBuf), ask: &Ask) -> bool {
    transcript.file_stem().is_some_and(|id| id == ask.session_id())
}

/// Whether a command has the word `rm` or `rmdir`, also as a path or in quotes, or `-delete` of `find`. On Windows a
/// program runs under its name in any case and with `.exe`, and the shells that have other names for a removal count too.
fn names_removal(command: &str, on_windows: bool) -> bool {
    const OTHER_SHELLS: &[&str] = &["cmd", "powershell", "pwsh"];
    let ends_word = |c: char| !(c.is_alphanumeric() || "_-./".contains(c));
    let is_it = |word: &str| {
        let name = word.rsplit('/').next().unwrap_or_default();
        word == "-delete" || matches!(name, "rm" | "rmdir") || (on_windows && OTHER_SHELLS.contains(&name))
    };
    let has_it = |text: &str| {
        text.split(ends_word).any(|word| {
            let lower = word.to_lowercase();
            is_it(if on_windows { lower.strip_suffix(".exe").unwrap_or(&lower) } else { word })
        })
    };
    // A written line break or tab ends a word too, while the `r` of `\rm` belongs to its word.
    has_it(command) || has_it(&command.replace("\\n", " ").replace("\\t", " ").replace("\\r", " "))
}

/// Whether the Claude Code `session` (`claude_session`) of `pid` runs without prompts and none of its settings sources
/// says `asks`.
fn session_skips(pid: u32, (cwd, transcript): &(PathBuf, PathBuf), asks: Says) -> bool {
    #[cfg(windows)]
    let args = crate::agent_sender::args(pid).unwrap_or_default();
    #[cfg(not(windows))]
    let args = crate::sessions::process_args(pid).unwrap_or_default();
    let mode = newest_mode(transcript, STEP).ok().flatten();
    claude_skips(&args, mode.as_deref()) && !any_settings(&args, cwd, asks)
}

/// The folder of the live `pid` and the transcript it writes, or None when that link cannot be shown: the session record Claude Code
/// keeps for that pid names it, in the project folder of the record's `cwd` (no search elsewhere), and it was
/// written since the process started.
fn claude_session(pid: u32) -> Option<(PathBuf, PathBuf)> {
    let info = crate::sessions::claude_pid_info(pid)?;
    let cwd = PathBuf::from(info["cwd"].as_str()?);
    let path = crate::sessions::claude_own_session(&info, &cwd)?;
    let written = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
    let written_ms = written.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis();
    bound_to(&info, pid, u64::try_from(written_ms).ok()?).then_some((cwd, path))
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
// at the moment the user switches (Shift+Tab). So after leaving the mode, cozzle's own requests can pass at once
// until the new mode is logged. A request of Claude Code says the mode it is in (`Ask::bypasses`).
fn claude_skips(args: &[String], mode: Option<&str>) -> bool {
    const BYPASS: &str = "bypassPermissions";
    let started = args.iter().enumerate().any(|(i, arg)| match arg.as_str() {
        "--dangerously-skip-permissions" => true,
        "--permission-mode" => args.get(i + 1).is_some_and(|m| m == BYPASS),
        other => other.strip_prefix("--permission-mode=") == Some(BYPASS),
    });
    started && mode == Some(BYPASS)
}

/// What to look for in a settings source.
type Says = fn(&Map<String, Value>) -> bool;

/// Whether Claude Code's Bash sandbox is on.
fn turns_sandbox_on(settings: &Map<String, Value>) -> bool {
    match settings.get("sandbox") {
        None => false,
        Some(Value::Object(sandbox)) => sandbox.get("enabled").is_some_and(|on| *on != Value::Bool(false)),
        Some(_) => true,
    }
}

/// Whether a setting makes Claude Code ask in every mode: rules for some tools, shell reads outside the working
/// folders, or messages to a session on another computer.
fn asks_in_every_mode(settings: &Map<String, Value>) -> bool {
    let is_on = |value: Option<&Value>| value.is_some_and(|value| *value != Value::Bool(false));
    let asks = |permissions: &Map<String, Value>| {
        let has_rule = permissions.get("ask").is_some_and(|rules| *rules != Value::Array(vec![]));
        has_rule || is_on(permissions.get("blockReadsOutsideWorkingDirectories"))
    };
    is_on(settings.get("isolatePeerMachines"))
        || settings.get("permissions").is_some_and(|permissions| permissions.as_object().is_none_or(asks))
}

/// Whether any settings source of a Claude Code session in `cwd` `says` it, or a source cannot be read. A source counts
/// even where a stronger one says otherwise: that only asks more.
fn any_settings(args: &[String], cwd: &Path, says: Says) -> bool {
    let Some(home) = crate::sessions::home_dir() else {
        return true;
    };
    let user = crate::sessions::claude_dir(&home);
    let managed = crate::sessions::claude_managed_dir();
    let mut files = project_settings(cwd);
    // `remote-settings.json` is the policy Claude Code last got from its server.
    files.extend([user.join("settings.json"), user.join("remote-settings.json"), managed.join("managed-settings.json")]);
    match std::fs::read_dir(managed.join("managed-settings.d")) {
        Ok(entries) => files.extend(entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json"))),
        Err(error) if missing(&error) => {}
        Err(_) => return true,
    }
    launch_says(args, cfg!(windows), cwd, says) || files.iter().any(|file| file_says(file, says)) || device_policy_says(&home, says)
}

/// The project and local settings files that can apply in `cwd`. Claude Code keeps the local one at the repository
/// root, and for a worktree at the main checkout's root.
fn project_settings(cwd: &Path) -> Vec<PathBuf> {
    let main = crate::workspace::main_checkout(cwd);
    cwd.ancestors()
        .chain(main.as_deref())
        .flat_map(|dir| ["settings.json", "settings.local.json"].map(|name| dir.join(".claude").join(name)))
        .collect()
}

fn missing(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
}

fn file_says(path: &Path, says: Says) -> bool {
    match std::fs::read_to_string(path) {
        // Claude Code skips an empty settings file.
        Ok(text) => !text.trim().is_empty() && text_says(&text, says),
        Err(error) => !missing(&error),
    }
}

/// The first JSON value of `text` `says` it, or is not settings.
fn text_says(text: &str, says: Says) -> bool {
    let first = serde_json::Deserializer::from_str(text).into_iter::<Value>().next();
    first.and_then(Result::ok).is_none_or(|settings| settings.as_object().is_none_or(says))
}

/// `--settings <file or JSON>`. The arguments come split at spaces unless they are `whole`, so inline JSON is put
/// together again; a path with spaces is not found and asks.
fn launch_says(args: &[String], whole: bool, cwd: &Path, says: Says) -> bool {
    args.iter().enumerate().any(|(i, arg)| {
        let next = args.get(i + 1..).unwrap_or_default();
        let rest = if whole { next.first().cloned().unwrap_or_default() } else { next.join(" ") };
        let value = match arg.strip_prefix("--settings") {
            Some("") => rest,
            Some(value) if value.starts_with('=') && whole => value[1..].to_owned(),
            Some(value) if value.starts_with('=') => format!("{} {rest}", &value[1..]),
            _ => return false,
        };
        if value.starts_with('{') {
            return text_says(&value, says);
        }
        let file = if whole { &value } else { value.split(' ').next().unwrap_or_default() };
        std::fs::read_to_string(cwd.join(file)).map_or(true, |text| text_says(&text, says))
    })
}

/// The policy a device manager sets for Claude Code.
#[cfg(target_os = "macos")]
fn device_policy_says(home: &Path, says: Says) -> bool {
    let dir = Path::new("/Library/Managed Preferences");
    let user = home.file_name().map(|name| dir.join(name));
    std::iter::once(dir.to_path_buf()).chain(user).map(|d| d.join("com.anthropic.claudecode.plist")).any(|file| {
        if std::fs::metadata(&file).is_err_and(|error| missing(&error)) {
            return false;
        }
        crate::background::command("/usr/bin/plutil")
            .args(["-convert", "json", "-o", "-", "--"])
            .arg(&file)
            .output()
            .map_or(true, |out| !out.status.success() || text_says(&String::from_utf8_lossy(&out.stdout), says))
    })
}

/// On Windows it is in the registry. Claude Code takes the user's key only without one for the computer.
#[cfg(windows)]
fn device_policy_says(_: &Path, says: Says) -> bool {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    const KEY: &str = r"SOFTWARE\Policies\ClaudeCode";
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().any(|root| key_says(root, KEY, says))
}

/// Whether the settings in the text value `Settings` of a registry key say it, or the value is there but is no text
/// or cannot be read.
#[cfg(windows)]
fn key_says(root: windows_sys::Win32::System::Registry::HKEY, key: &str, says: Says) -> bool {
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
    use windows_sys::Win32::System::Registry::{RRF_NOEXPAND, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegGetValueW};
    let [key, name] = [key, "Settings"].map(|s| s.encode_utf16().chain([0]).collect::<Vec<u16>>());
    let kinds = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ | RRF_NOEXPAND;
    let read = |into: *mut u16, size: &mut u32| {
        // SAFETY: both strings end with a zero, and `into` is null or has room for `size` bytes.
        unsafe { RegGetValueW(root, key.as_ptr(), name.as_ptr(), kinds, std::ptr::null_mut(), into.cast(), size) }
    };
    let mut size = 0;
    match read(std::ptr::null_mut(), &mut size) {
        ERROR_SUCCESS => {}
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => return false,
        _ => return true,
    }
    let mut text = vec![0u16; size as usize / 2 + 1];
    // A value that grew since is not read.
    if read(text.as_mut_ptr(), &mut size) != ERROR_SUCCESS {
        return true;
    }
    text_says(String::from_utf16_lossy(&text).trim_end_matches('\0'), says)
}

#[cfg(not(any(target_os = "macos", windows)))]
fn device_policy_says(_: &Path, _: Says) -> bool {
    false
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

    use super::{
        asks_in_every_mode, bound_to, claude_skips, codex_skips, file_says, launch_says, names_removal, needs_user,
        newest_mode, project_settings, text_says, turns_sandbox_on,
    };
    use crate::agent_ask::{Ask, summarize};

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
    fn a_sandbox_in_any_settings_file_asks() {
        let root = std::env::temp_dir().join(format!("cozzle-sandbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (main, tree) = (root.join("main"), root.join("tree"));
        let cwd = tree.join("sub");
        for dir in [main.join(".claude"), main.join(".git/worktrees/tree"), tree.join(".claude"), cwd.join(".claude")] {
            std::fs::create_dir_all(dir).expect("the temp folder is writable");
        }
        // A linked worktree of `main`.
        std::fs::write(tree.join(".git"), format!("gitdir: {}\n", main.join(".git/worktrees/tree").display())).unwrap();
        std::fs::write(main.join(".git/worktrees/tree/commondir"), "../..\n").unwrap();
        let asks = || project_settings(&cwd).iter().any(|file| file_says(file, turns_sandbox_on));
        assert!(!asks());
        // The user's file is read the same way as these: project, local, and local at the main checkout.
        for file in [
            cwd.join(".claude/settings.json"),
            tree.join(".claude/settings.local.json"),
            main.join(".claude/settings.local.json"),
        ] {
            for (text, expected) in [
                (r#"{"sandbox": {"enabled": true}}"#, true),
                (r#"{"sandbox": {"enabled": "yes"}}"#, true),
                (r#"{"sandbox": {"enabled""#, true),
                ("[]", true),
                (r#"{"sandbox": {"enabled": false}}"#, false),
                (r#"{"model": "opus", "sandbox": {}}"#, false),
                ("{}", false),
                ("", false),
            ] {
                std::fs::write(&file, text).unwrap();
                assert_eq!(asks(), expected, "{} {text}", file.display());
            }
            std::fs::remove_file(&file).unwrap();
        }
        // It is there but cannot be read.
        std::fs::create_dir(cwd.join(".claude/settings.json")).unwrap();
        assert!(asks());

        let launch = |line: &str| launch_says(&args(line), false, &root, turns_sandbox_on);
        std::fs::write(root.join("on.json"), r#"{"sandbox": {"enabled": true}}"#).unwrap();
        std::fs::write(root.join("off.json"), "{}").unwrap();
        for line in [
            r#"claude --settings {"sandbox": {"enabled": true}} --verbose"#,
            r#"claude --settings={"sandbox":{"enabled":true}}"#,
            "claude --settings on.json",
            "claude --settings=on.json --verbose",
            "claude --settings gone.json",
            "claude --settings",
        ] {
            assert!(launch(line), "{line}");
        }
        for line in ["claude", r#"claude --settings {"hooks": {}} fix the sandbox"#, "claude --settings off.json -c"] {
            assert!(!launch(line), "{line}");
        }
        // Whole arguments, as Windows tells them. `a` alone is another file.
        std::fs::create_dir(root.join("a b")).unwrap();
        for (file, text) in [("a b/off.json", "{}"), ("a b/on.json", r#"{"sandbox": {"enabled": true}}"#), ("a", "{}")] {
            std::fs::write(root.join(file), text).unwrap();
        }
        let whole = |words: &[&str]| {
            let args: Vec<_> = words.iter().map(|word| (*word).to_owned()).collect();
            launch_says(&args, true, &root, turns_sandbox_on)
        };
        for value in [r#"{"hooks": {"Stop": []}}"#, "a b/off.json", "off.json"] {
            assert!(!whole(&["claude", "--settings", value, "on.json"]), "{value}");
            assert!(!whole(&["claude", &format!("--settings={value}"), "on.json"]), "{value}");
        }
        // The last one is JSON whose quotes the shell took.
        for value in [r#"{"sandbox": {"enabled": true}}"#, "a b/on.json", "a b/gone.json", "", "{sandbox: {enabled: false}}"] {
            assert!(whole(&["claude", "--settings", value, "--verbose"]), "{value}");
            assert!(whole(&["claude", &format!("--settings={value}"), "--verbose"]), "{value}");
        }
        assert!(whole(&["claude", "--settings"]));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_user_answers_questions_mcp_tools_and_removals() {
        let request = |tool: &str, input| {
            let event = json!({"tool_name": tool, "tool_input": input, "permission_mode": "bypassPermissions",
                "permission_suggestions": []});
            summarize(&event, true).unwrap()
        };
        let asks = |tool: &str, input| needs_user(&request(tool, input));
        for command in [
            "rm -rf build",
            "cd a && /bin/rm x;rmdir y",
            "ls | xargs rm",
            "bash -c 'rm x'",
            "echo \"$(rm)\"",
            "git rm x",
            "find . -name '*.pyc' -delete",
            r"bash -c $'cd build\nrm x'",
            r"printf 'cd build\r\n\trmdir x' | sh",
            r"\rm x",
        ] {
            assert!(asks("Bash", json!({"command": command})), "{command}");
            assert!(asks("Monitor", json!({"command": command})), "{command}");
            assert!(!asks("Edit", json!({"file_path": "a.sh", "new_string": command})), "{command}");
        }
        for command in [
            "for f in ${(f)\"$(git ls-files)\"}; do wc -l $f; done",
            "docker run --rm app; cat rm.md src/rm/mod.rs rm-old.sh",
            "rsync --delete a b; git push --delete origin x",
            "npm run confirm; alarm; rmdirs",
            r"printf 'a\nb\tform\n'",
        ] {
            assert!(!asks("Bash", json!({"command": command})), "{command}");
        }
        for (command, only_on_windows) in [
            (r"/c/Program\ Files/Git/usr/bin/rm.exe -r x", true),
            (r"C:\\bin\\RM.EXE x", true),
            ("Rmdir x", true),
            ("cmd //c del x", true),
            (r#"powershell.exe -NoProfile -c "ri x""#, true),
            ("rm x", false),
        ] {
            assert!(names_removal(command, true), "{command}");
            assert_ne!(names_removal(command, false), only_on_windows, "{command}");
        }
        assert!(!names_removal("go run ./cmd/app; cargo run -- --cmd x; cat rm.md", true));
        assert!(asks("AskUserQuestion", json!({"questions": []})) && asks("ExitPlanMode", json!({"plan": "Do it"})));
        assert!(asks("mcp__shop__buy", json!({"item": "hat"})) && asks("PowerShell", json!({"command": "ls"})));
        assert!(asks("Bash", serde_json::Value::Null), "nobody knows what it runs");
        let ls = request("Bash", json!({"command": "ls"}));
        assert!(!needs_user(&ls));
        // The mode was left, the user's hook asks, or another agent does.
        assert!(needs_user(&Ask { bypasses: false, ..ls.clone() }) && needs_user(&Ask { release: true, ..ls }));
    }

    #[test]
    fn a_setting_that_asks_in_every_mode_is_found() {
        for (text, expected) in [
            (r#"{"permissions": {"blockReadsOutsideWorkingDirectories": true}}"#, true),
            (r#"{"permissions": {"blockReadsOutsideWorkingDirectories": false}}"#, false),
            (r#"{"isolatePeerMachines": true}"#, true),
            (r#"{"isolatePeerMachines": false}"#, false),
            (r#"{"permissions": {"ask": ["Bash(git push:*)"]}}"#, true),
            (r#"{"permissions": {"ask": "Bash"}}"#, true),
            (r#"{"permissions": []}"#, true),
            (r#"{"permissions": {"ask""#, true),
            (r#"{"permissions": {"ask": [], "allow": ["Bash"]}}"#, false),
            (r#"{"permissions": {"defaultMode": "bypassPermissions"}}"#, false),
            ("{}", false),
        ] {
            assert_eq!(text_says(text, asks_in_every_mode), expected, "{text}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_policy_in_the_registry_is_found() {
        use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, REG_BINARY, RegDeleteKeyW, RegSetKeyValueW};
        // Not the key of a real policy, which would reach the user's Claude Code.
        let key = format!(r"Software\cozzle-test-{}", std::process::id());
        let says = || super::key_says(HKEY_CURRENT_USER, &key, asks_in_every_mode);
        assert!(!says(), "no key");
        let set = |text: &str| assert!(crate::notify::windows::set_value(&key, Some("Settings"), text));
        for (text, expected) in [
            (r#"{"permissions": {"ask": ["Bash(git push:*)"]}}"#, true),
            (r#"{"permissions": {"deny": ["Bash(%PATH%)"]}}"#, false),
            ("", true),
            ("{", true),
        ] {
            set(text);
            assert_eq!(says(), expected, "{text}");
        }
        let [wide, name] = [&key, "Settings"].map(|s| s.encode_utf16().chain([0]).collect::<Vec<u16>>());
        // SAFETY: both strings end with a zero, and the data is as long as the call is told.
        unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, wide.as_ptr(), name.as_ptr(), REG_BINARY, [123u8, 125].as_ptr().cast(), 2);
        }
        let is_no_text = says();
        crate::notify::windows::delete_value(&key, "Settings");
        assert!(is_no_text && !says(), "bytes, then a key without the value");
        // SAFETY: the string ends with a zero.
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide.as_ptr()) };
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
