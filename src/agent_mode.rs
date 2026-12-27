//! Whether the agent in front of a terminal runs every command without asking its user.
//!
//! Then cozzle's own request cards for what its shell could do anyway only add clicks (`approval`), and so do the
//! cards for most requests such an agent still raises itself (`allows`).
//! The answer comes only from what the agent's own process left, never from the `cozzle` command or hook that asks,
//! and never from cozzle's hook records, which any local process can write. Those, the screen and the keys that went to
//! the terminal can only speak against it (`left_mode`):
//! - Claude Code: it was started in the bypass mode, by the launch arguments the system tells for its process, and
//!   the newest mode its session transcript records is still that mode (the user can leave it at any time). No
//!   settings source turns on its Bash sandbox: a card must not be skipped for what the sandbox would stop.
//! - Codex: the newest `turn_context` of the session record it keeps open says no approvals and no sandbox.
//!   A sandboxed Codex cannot write its own record.

use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde_json::{Map, Value};

use crate::agent_ask::{Ask, POWERSHELL, SHELLS};
use crate::settings::Removals;

/// How much of the end of a Codex record to read for its newest `turn_context`.
// ponytail: a turn that wrote more than this after its context reads as "asks"; read further back if that bites.
const CODEX_TAIL: u64 = 4 << 20;

/// How much of a Claude Code transcript to read at a time, from its end back to its newest mode.
const STEP: u64 = 1 << 20;

/// The mode a Claude Code session has when it runs without permission prompts.
const BYPASS: &str = "bypassPermissions";

/// What the terminal of an agent says about its mode.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seen {
    /// Whether the line below the message box says `BYPASS` (`mode_line`).
    pub line: Option<bool>,
    /// The last key that switches the mode (`term_activity::Times`).
    pub switched: Option<SystemTime>,
}

/// Whether the mode line at the end of a Claude Code screen says that it runs without permission prompts. None without
/// such a line: a dialog, a selected subagent or another program is there. A narrow terminal cuts the line (measured on
/// 2.1.295, 2.1.307 and 2.1.358 down to 26 columns).
pub fn mode_line(screen: &str) -> Option<bool> {
    const MARKS: [&str; 2] = ["⏵⏵ ", "⏸ "];
    const SHOWN: &str = "bypass permissions on";
    /// Lines of the user's own status line that can be between the message box and the mode.
    const STATUS_LINES: usize = 8;
    let is_subagent = |line: &str| line.trim_start_matches("❯ ").starts_with(['⏺', '◯']);
    let is_box_edge = |line: &str| line.chars().count() > 2 && line.chars().all(|c| c == '─');
    let mut lines = screen.lines().rev().map(str::trim).filter(|line| !line.is_empty());
    let line = lines.by_ref().find(|line| !is_subagent(line))?;
    let words = MARKS.iter().find_map(|mark| line.strip_prefix(mark))?;
    // The agent can print such a line, but not below the message box.
    lines.take(STATUS_LINES + 1).find(|line| is_box_edge(line))?;
    let cut = words.trim_end_matches('…').trim_end();
    (!cut.is_empty()).then(|| words.starts_with(SHOWN) || SHOWN.starts_with(cut))
}

/// Whether `agent` (an `agent_cli` id) running as `pid` runs any command without asking, as far as its records say. Then
/// `is_still_on` has to say so too.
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
/// request, so it has to be of the session of `pid`. Codex sends none. `is_still_on` has to say so too. `step` says which
/// removals pass (`Settings::removals_in_use`).
pub fn allows(agent: &str, pid: u32, ask: &Ask, step: Removals) -> bool {
    if agent != crate::agent_cli::CLAUDE || needs_user(ask) {
        return false;
    }
    claude_session(pid).is_some_and(|session| {
        let asks: Says = |settings| turns_sandbox_on(settings) || asks_in_every_mode(settings);
        is_of(&session, ask)
            && (!removes(ask) || removes_only_inside(pid, &session, ask, step))
            && session_skips(pid, &session, asks)
    })
}

/// Whether what the terminal says (`seen`) leaves the mode that the records of `agent` name on. Codex keeps the mode of
/// a turn until its end.
pub fn is_still_on(agent: &str, pid: u32, seen: Seen) -> bool {
    agent != crate::agent_cli::CLAUDE || claude_session(pid).is_some_and(|(_, transcript)| !left_mode(&transcript, seen))
}

/// Whether only the user can answer `ask`: they or their hook want to be asked (`Ask::bypasses`), they have to choose,
/// an MCP server may not take the hook's answer, or some of the request is missing.
fn needs_user(ask: &Ask) -> bool {
    /// A question and a plan.
    const TOOLS: &[&str] = &["AskUserQuestion", "ExitPlanMode"];
    let tool = ask.tool.as_str();
    let may_its_mode_answer = ask.bypasses && !ask.release;
    !may_its_mode_answer || ask.truncated || TOOLS.contains(&tool) || tool.starts_with("mcp__")
}

/// Whether `ask` names a removal. The agent runs an ordinary one without asking, so one it asks about may take a whole
/// root, home or working folder. Any command of PowerShell counts: it has many other names for a removal.
fn removes(ask: &Ask) -> bool {
    if ask.tool == POWERSHELL {
        return true;
    }
    let texts = [Some(&ask.detail), ask.command.as_ref()];
    SHELLS.contains(&ask.tool.as_str()) && texts.into_iter().flatten().any(|text| names_removal(text, cfg!(windows)))
}

/// The command of `ask` as the shell gets it, when the card shows exactly that. Otherwise it has characters that the
/// app writes out, and it is not judged.
fn command_as_shown(ask: &Ask) -> Option<&str> {
    let command = ask.command.as_deref()?;
    if ask.tool == POWERSHELL {
        let shown = format!("command: {command}");
        return ask.detail.lines().any(|line| line == shown).then_some(command);
    }
    // The other fields of the request follow in lines of their own.
    let rest = ask.detail.strip_prefix(command.trim_end())?;
    (rest.is_empty() || rest.starts_with('\n')).then_some(command)
}

/// Whether all that `ask` removes is for sure inside the folders of its session, in a form that `step` allows. On
/// Windows, whose shells write paths in several ways, only the last step allows any.
fn removes_only_inside(pid: u32, (cwd, transcript): &(PathBuf, PathBuf), ask: &Ask, step: Removals) -> bool {
    use crate::removal::{Places, stays_inside, wide};
    let least = if cfg!(windows) { Removals::Wider } else { Removals::Basic };
    let Some((home, at)) = crate::sessions::home_dir().zip(ask.cwd.as_deref()).filter(|_| step >= least) else {
        return false;
    };
    let Some(command) = command_as_shown(ask) else {
        return false;
    };
    let mut folders = vec![cwd.clone()];
    // Not `launch_args`, whose words could come from inside a start prompt. Windows gives none, so added folders ask.
    let args = i32::try_from(pid).ok().and_then(crate::process_info::describe).map(|(_, args, _)| args);
    folders.extend(added_folders(&args.unwrap_or_default(), cwd));
    folders.extend(settings_folders(&crate::sessions::claude_dir(&home).join("settings.json"), &home));
    folders.extend(scratchpad(transcript));
    let Some(places) = Places::new(Path::new(at), &folders, &home) else {
        return false;
    };
    let names_removal = |text: &str| names_removal(text, cfg!(windows));
    match (step, ask.tool.as_str()) {
        (Removals::Ask, _) => false,
        (_, POWERSHELL) => cfg!(windows) && wide::powershell_stays_inside(command, &places),
        (Removals::Basic, _) => stays_inside(command, &places, names_removal),
        (Removals::Wider, _) => {
            let git_top = |dir: &Path| git_top(dir).filter(|_| !ask.moves_git);
            let tools = wide::Tools { names_removal: &names_removal, git_top: &git_top };
            let is_plain = cfg!(not(windows)) && stays_inside(command, &places, names_removal);
            is_plain || wide::stays_inside(command, &places, &tools, cfg!(windows))
        }
    }
}

/// The top folder of the repository that Git uses in `dir`, also when its settings name another one. Without cozzle's
/// own environment: `Ask::moves_git` speaks for the agent's.
fn git_top(dir: &Path) -> Option<PathBuf> {
    let mut git = crate::workspace::quiet_git(dir);
    for name in crate::agent_ask::GIT_PLACES {
        git.env_remove(name);
    }
    let out = git.args(["rev-parse", "--show-toplevel"]).output().ok()?;
    let top = String::from_utf8(out.stdout).ok().filter(|_| out.status.success())?;
    PathBuf::from(top.trim_end_matches(['\r', '\n'])).canonicalize().ok()
}

/// The folder after each `--add-dir` in the whole arguments of a process. Only the first one: what follows can be the
/// start prompt.
fn added_folders(args: &[String], cwd: &Path) -> Vec<PathBuf> {
    let options = &args[..args.iter().position(|arg| arg == "--").unwrap_or(args.len())];
    let value = |(i, arg): (usize, &String)| match arg.strip_prefix("--add-dir")? {
        "" => options.get(i + 1).filter(|value| !value.starts_with('-')).cloned(),
        value => value.strip_prefix('=').map(str::to_owned),
    };
    let values = options.iter().enumerate().filter_map(value).filter(|value| !value.is_empty());
    values.map(|folder| cwd.join(folder)).collect()
}

/// `permissions.additionalDirectories` with a whole path. Only of the user's own settings: a repository can bring
/// project settings along.
fn settings_folders(file: &Path, home: &Path) -> Vec<PathBuf> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let settings: Value = serde_json::from_str(&text).unwrap_or_default();
    let listed = settings["permissions"]["additionalDirectories"].as_array().into_iter().flatten();
    let resolve = |folder: &str| folder.strip_prefix("~/").map_or_else(|| PathBuf::from(folder), |rest| home.join(rest));
    listed.filter_map(Value::as_str).map(resolve).filter(|folder| folder.is_absolute()).collect()
}

/// The scratchpad of the session: `/tmp/claude-<user id>/<project>/<session id>/scratchpad`. Newer versions can use a
/// folder that does not name the session. That one does not count.
#[cfg(unix)]
fn scratchpad(transcript: &Path) -> Option<PathBuf> {
    // SAFETY: it always succeeds.
    let user = unsafe { libc::getuid() };
    let own = format!("claude-{user}");
    let parts = [own.as_ref(), transcript.parent()?.file_name()?, transcript.file_stem()?, "scratchpad".as_ref()];
    own_folder(Path::new("/tmp"), &parts, user)
}

/// The folder `parts` below `base`, where any user can write, when nobody else can have put it there: each part is a
/// folder of `user`, not a link, and only they can write in it.
#[cfg(unix)]
fn own_folder(base: &Path, parts: &[&std::ffi::OsStr], user: u32) -> Option<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    const WRITABLE_BY_OTHERS: u32 = 0o022;
    parts.iter().try_fold(base.canonicalize().ok()?, |folder, part| {
        let folder = folder.join(part);
        let info = std::fs::symlink_metadata(&folder).ok()?;
        (info.is_dir() && info.uid() == user && info.mode() & WRITABLE_BY_OTHERS == 0).then_some(folder)
    })
}

#[cfg(windows)]
fn scratchpad(_: &Path) -> Option<PathBuf> {
    None
}

/// Why the user gets a request although its agent runs without permission prompts. The card says it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// It can remove something outside the folders of the session (`removes_only_inside`).
    Removal,
    /// The transcript names that mode, but something says that the session left it (`left_mode`).
    Switched,
    /// Any other reason of `needs_user`, or a setting that asks in every mode.
    Other,
}

/// The reason for a request that `allows` refused. None when the session does not run without permission prompts, and
/// for a question or a plan, which are plainly the user's.
pub fn why_it_asks(agent: &str, pid: u32, ask: &Ask, step: Removals) -> Option<Why> {
    let is_choice = matches!(ask.tool.as_str(), "AskUserQuestion" | "ExitPlanMode");
    if agent != crate::agent_cli::CLAUDE || !ask.bypasses || is_choice {
        return None;
    }
    let session = claude_session(pid).filter(|session| is_of(session, ask))?;
    // With the first step every removal asks, wherever it leads.
    let may_reach_out = step > Removals::Ask && ask.tool != POWERSHELL;
    let is_removal = may_reach_out && removes(ask) && !removes_only_inside(pid, &session, ask, step);
    let why = if is_removal { Why::Removal } else { Why::Other };
    if session_skips(pid, &session, turns_sandbox_on) { Some(why) } else { why_it_stopped(agent, pid) }
}

/// `Why::Switched` when that is why `skips_prompts` said no.
pub fn why_it_stopped(agent: &str, pid: u32) -> Option<Why> {
    let (_, transcript) = claude_session(pid).filter(|_| agent == crate::agent_cli::CLAUDE)?;
    let has_left = records_bypass(&launch_args(pid), &transcript) && left_mode(&transcript, Seen::default());
    has_left.then_some(Why::Switched)
}

/// Whether `ask` comes from the Claude Code `session` (`claude_session`).
fn is_of((_, transcript): &(PathBuf, PathBuf), ask: &Ask) -> bool {
    transcript.file_stem().is_some_and(|id| id == ask.session_id())
}

/// Whether a command has the word `rm`, `rmdir` or `unlink`, also as a path, in quotes or in another letter case, which
/// macOS and Windows ignore, `-delete` of `find`, or `git` and then `clean`. On Windows a program can end in `.exe`, and
/// the shells that have other names for a removal count too.
pub(crate) fn names_removal(command: &str, on_windows: bool) -> bool {
    const REMOVALS: &[&str] = &["rm", "rmdir", "unlink"];
    const OTHER_SHELLS: &[&str] = &["cmd", "powershell", "pwsh"];
    let ends_word = |c: char| !(c.is_alphanumeric() || "_-./".contains(c));
    let name_of = |word: &str| {
        let name = word.rsplit('/').next().unwrap_or_default().to_lowercase();
        name.strip_suffix(".exe").filter(|_| on_windows).map(str::to_owned).unwrap_or(name)
    };
    let is_it = |word: &str| {
        let name = name_of(word);
        let is_other_shell = on_windows && OTHER_SHELLS.contains(&name.as_str());
        word == "-delete" || REMOVALS.contains(&name.as_str()) || is_other_shell
    };
    let cleans = |one: &str| one.split(ends_word).skip_while(|word| name_of(word) != "git").any(|word| word == "clean");
    let has_it = |text: &str| text.split(ends_word).any(is_it) || text.split([';', '&', '|', '\n']).any(cleans);
    // A written line break or tab ends a word too, while the `r` of `\rm` belongs to its word.
    let with_breaks = command.replace("\\n", " ").replace("\\t", " ").replace("\\r", " ");
    // The shell joins what quotes divide.
    let without_quotes = command.replace("\\\n", "").replace(['\'', '"', '\\'], "");
    [command, &with_breaks, &without_quotes].into_iter().any(has_it)
}

/// Whether the Claude Code `session` (`claude_session`) of `pid` runs without prompts, no hook says that it left that
/// mode, and none of its settings sources says `asks`.
fn session_skips(pid: u32, (cwd, transcript): &(PathBuf, PathBuf), asks: Says) -> bool {
    let args = launch_args(pid);
    records_bypass(&args, transcript) && !left_mode(transcript, Seen::default()) && !any_settings(&args, cwd, asks)
}

fn launch_args(pid: u32) -> Vec<String> {
    #[cfg(windows)]
    let args = crate::agent_sender::args(pid);
    #[cfg(not(windows))]
    let args = crate::sessions::process_args(pid);
    args.unwrap_or_default()
}

fn records_bypass(args: &[String], transcript: &Path) -> bool {
    claude_skips(args, newest_mode(transcript, STEP).ok().flatten().as_deref())
}

/// Whether anything says that the session left the mode its transcript still records. Claude Code logs a mode with each
/// prompt and in a block it appends now and then, not when the user switches (Shift+Tab). It draws it at once and tells
/// it to the next hook (`agent_state::asks_user`). A pressed key counts until a prompt sent since then names the mode:
/// nobody can tell from the screen whether the line on it is already the one after the key.
fn left_mode(transcript: &Path, seen: Seen) -> bool {
    left_mode_by(transcript, seen, crate::sessions::statusline_dir().as_deref())
}

fn left_mode_by(transcript: &Path, seen: Seen, marks: Option<&Path>) -> bool {
    let id = transcript.file_stem().and_then(|id| id.to_str()).unwrap_or_default();
    let is_unconfirmed = |key| !prompted_since(transcript, key).unwrap_or(false);
    seen.line == Some(false)
        || marks.is_some_and(|dir| crate::agent_state::asks_user(dir, id))
        || seen.switched.is_some_and(is_unconfirmed)
}

/// Whether the newest prompt in a transcript was sent after `at`, in the bypass mode. The other lines with a mode have
/// no time.
fn prompted_since(transcript: &Path, at: SystemTime) -> io::Result<bool> {
    let newest = newest_line(transcript, STEP, |line| {
        let Some(line) = mode_entry(line)? else {
            return Ok(None);
        };
        let sent = line["timestamp"].as_str().and_then(crate::sessions::parse_time);
        Ok(sent.map(|sent| sent > at && line["permissionMode"] == BYPASS))
    })?;
    Ok(newest.unwrap_or(false))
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
    newest_line(path, step, |line| Ok(mode_entry(line)?.and_then(|line| line["permissionMode"].as_str().map(str::to_owned))))
}

/// What `pick` takes from the newest line it wants.
fn newest_line<T>(path: &Path, step: u64, pick: impl Fn(&[u8]) -> io::Result<Option<T>>) -> io::Result<Option<T>> {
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
            if let Some(picked) = pick(line)? {
                return Ok(Some(picked));
            }
        }
        bytes.truncate(whole);
        rest = bytes;
        end = start;
    }
    Ok(None)
}

/// A transcript line that names a mode. One that cannot be read is an error, not "no mode".
fn mode_entry(line: &[u8]) -> io::Result<Option<Value>> {
    const KEY: &[u8] = b"\"permissionMode\"";
    if !line.windows(KEY.len()).any(|w| w == KEY) {
        return Ok(None);
    }
    Ok(Some(serde_json::from_slice(line)?))
}

/// Claude Code bypasses when it was started in the bypass mode (a mode set in a settings file, or a launch that
/// only allows switching to it, does not count) and the newest `mode` in its live transcript is that mode. No
/// known mode means it asks. The transcript can be behind (`left_mode`).
fn claude_skips(args: &[String], mode: Option<&str>) -> bool {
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
    use std::path::{Path, PathBuf};

    use serde_json::json;

    use super::{
        Seen, added_folders, asks_in_every_mode, bound_to, claude_skips, codex_skips, command_as_shown, file_says,
        launch_says, left_mode_by, mode_line, names_removal, needs_user, newest_mode, project_settings, removes, removes_only_inside,
        settings_folders, text_says, turns_sandbox_on,
    };
    use crate::agent_ask::{Ask, summarize};
    use crate::settings::Removals;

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

    /// Recorded in every mode in terminals of 80, 40 and 26 columns, with a status line that names the mode falsely,
    /// and with a subagent.
    #[test]
    fn the_screen_says_the_mode_at_every_width() {
        use crate::sessions::fixtures::text;
        for version in ["2.1.295", "2.1.307", "2.1.358"] {
            let recorded = text(&format!("claude-code/modes/{version}.txt"));
            let screens: Vec<_> = recorded.split("== ").skip(1).filter_map(|part| part.split_once('\n')).collect();
            assert_eq!(screens.len(), 33, "{version}");
            for (name, screen) in screens {
                let expected = match name.split(' ').nth(1).expect("the mode") {
                    "none" => None,
                    mode => Some(mode == super::BYPASS),
                };
                assert_eq!(mode_line(screen), expected, "{name}\n{screen}");
            }
        }
        let edge = "─".repeat(20);
        // Too narrow for the words, and nothing left of them.
        assert_eq!(mode_line(&format!("{edge}\n❯\n{edge}\n  ⏵⏵ bypass per…")), Some(true));
        assert_eq!(mode_line(&format!("{edge}\n❯\n{edge}\n  ⏵⏵ …")), None);
        // Text of the agent, a prompt, and a shell say nothing.
        assert_eq!(mode_line("⏺ It says:\n  ⏵⏵ bypass permissions on"), None);
        assert_eq!(mode_line(&text("claude-code/prompts/permission.txt")), None);
        assert_eq!(mode_line("$ ls\n$ "), None);
        assert_eq!(mode_line(""), None);
    }

    #[test]
    fn whatever_says_that_the_mode_was_left_counts_before_the_transcript_does() {
        use std::time::{Duration, SystemTime};
        let root = std::env::temp_dir().join(format!("cozzle-left-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("the temp folder is writable");
        let transcript = root.join("s.jsonl");
        let key = SystemTime::now();
        let log = |sent: SystemTime| {
            let prompt = json!({"type": "user", "timestamp": crate::audit::rfc3339(sent), "permissionMode": super::BYPASS});
            // Claude Code appends such a line now and then, also with the old mode after the key.
            let block = json!({"type": "permission-mode", "permissionMode": super::BYPASS});
            std::fs::write(&transcript, format!("{prompt}\n{block}\n")).expect("writes");
        };
        log(key - Duration::from_secs(5));
        let left = |line, switched| left_mode_by(&transcript, Seen { line, switched }, Some(&root));
        assert!(!left(Some(true), None) && !left(None, None), "nothing speaks against it");
        assert!(left(Some(false), None) && left(None, Some(key)) && left(Some(true), Some(key)));
        log(key + Duration::from_secs(5));
        assert!(!left(None, Some(key)), "the user sent a prompt in that mode since");
        assert!(left(Some(false), Some(key)));

        let hook = |event: &str, agent: Option<&str>, mode: &str| {
            let input = json!({"session_id": "s", "hook_event_name": event, "agent_id": agent, "permission_mode": mode});
            crate::agent_state::apply_hook(&root, &input, &[]);
            left(None, None)
        };
        assert!(!hook("PreToolUse", None, super::BYPASS));
        assert!(hook("PreToolUse", None, "auto") && !hook("PostToolUse", None, super::BYPASS));
        // A teammate has a mode of its own.
        assert!(hook("PreToolUse", Some("a1"), "plan") && hook("PreToolUse", None, super::BYPASS));
        assert!(!hook("SubagentStop", Some("a1"), "plan"));
        // One that was stopped tells nothing more. The next prompt starts over.
        assert!(hook("PreToolUse", Some("a2"), "default") && !hook("UserPromptSubmit", None, super::BYPASS));
        // Another session.
        crate::agent_state::apply_hook(
            &root,
            &json!({"session_id": "s2", "hook_event_name": "PreToolUse", "permission_mode": "default"}),
            &[],
        );
        assert!(!left(None, None));
        std::fs::remove_dir_all(&root).expect("the test wrote it");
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
        let asks = |tool: &str, input| {
            let ask = request(tool, input);
            needs_user(&ask) || removes(&ask)
        };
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
            "RM x",
            "/BIN/Rm x",
            "r''m x",
            "r\"m\" x",
            "r\\\nm x",
            "unlink x",
            "git clean -fdx",
            "cd a && git -C ../b clean -fdx",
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
            "git status; npm run clean",
            "cargo clean && git commit -m cleaned",
        ] {
            assert!(!asks("Bash", json!({"command": command})), "{command}");
        }
        for (command, only_on_windows) in [
            (r"/c/Program\ Files/Git/usr/bin/rm.exe -r x", true),
            (r"C:\\bin\\RM.EXE x", true),
            ("Rmdir x", false),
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
    fn only_folders_the_user_added_count() {
        let cwd = Path::new("/w");
        for (words, folders) in [
            (&["--add-dir", "/a", "--add-dir", "../b", "-c"][..], &["/a", "/w/../b"][..]),
            (&["--add-dir=/a b", "/c"], &["/a b"]),
            // The words after the first folder can be the start prompt.
            (&["--add-dir", "/a", "/"], &["/a"]),
            // They are in the start prompt.
            (&["read about --add-dir /a"], &[]),
            (&["--", "--add-dir", "/a"], &[]),
            (&["--add-dir", "--verbose"], &[]),
            (&["--add-dir", ""], &[]),
            (&["--add-dir="], &[]),
            (&["--add-dir"], &[]),
            (&["--add-dirs", "/a"], &[]),
        ] {
            let expected: Vec<_> = folders.iter().map(PathBuf::from).collect();
            let whole: Vec<_> = ["claude"].iter().chain(words).map(|word| (*word).to_owned()).collect();
            assert_eq!(added_folders(&whole, cwd), expected, "{words:?}");
        }
        // A path without a drive is not absolute on Windows.
        let drive = if cfg!(windows) { "C:" } else { "" };
        let home = PathBuf::from(format!("{drive}/home/me"));
        let file = std::env::temp_dir().join(format!("cozzle-folders-{}.json", std::process::id()));
        let read = |text: &str| {
            std::fs::write(&file, text).expect("the temp folder is writable");
            settings_folders(&file, &home)
        };
        let folders = json!([format!("{drive}/a"), "~/b", "../c", 1]);
        let listed = read(&json!({"permissions": {"additionalDirectories": folders}}).to_string());
        assert_eq!(listed, [PathBuf::from(format!("{drive}/a")), home.join("b")]);
        assert!(read(r#"{"permissions": {"additionalDirectories": "/a"}}"#).is_empty() && read("{").is_empty());
        std::fs::remove_file(&file).expect("the test wrote it");
    }

    #[cfg(unix)]
    #[test]
    fn a_scratchpad_that_somebody_else_can_change_does_not_count() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt, symlink};
        let root = std::env::temp_dir().join(format!("cozzle-scratchpad-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let parts = ["claude-1", "project", "session", "scratchpad"];
        let last = root.join(parts.join("/"));
        std::fs::create_dir_all(&last).expect("the temp folder is writable");
        let root = root.canonicalize().expect("it is there");
        let folders: Vec<_> = (1..=parts.len()).map(|n| root.join(parts[..n].join("/"))).collect();
        let allow = |folder: &Path, mode| {
            std::fs::set_permissions(folder, std::fs::Permissions::from_mode(mode)).expect("it is the test's");
        };
        folders.iter().for_each(|folder| allow(folder, 0o755));
        let user = std::fs::metadata(&root).expect("it is there").uid();
        let found = |user| super::own_folder(&root, &parts.map(std::ffi::OsStr::new), user);
        assert_eq!(found(user), Some(folders[3].clone()));
        assert_eq!(found(user + 1), None, "it belongs to somebody else");
        for folder in &folders {
            for mode in [0o775, 0o757] {
                allow(folder, mode);
                assert_eq!(found(user), None, "{mode:o} {}", folder.display());
            }
            allow(folder, 0o755);
            // A link in its place, also to the same folder.
            let moved = root.join("moved");
            std::fs::rename(folder, &moved).expect("moves");
            symlink(&moved, folder).expect("links");
            assert_eq!(found(user), None, "a link: {}", folder.display());
            std::fs::remove_file(folder).expect("the test's link");
            assert_eq!(found(user), None, "nothing there");
            std::fs::write(folder, "").expect("writes");
            assert_eq!(found(user), None, "a file");
            std::fs::remove_file(folder).expect("the test's file");
            std::fs::rename(&moved, folder).expect("moves back");
        }
        assert!(found(user).is_some());
        std::fs::remove_dir_all(&root).expect("the test wrote it");
    }

    #[test]
    fn a_command_is_judged_only_as_the_shell_gets_it() {
        let ask = |command: &str, shown: &str| {
            let event = json!({"tool_name": "Bash", "tool_input": {"command": command}});
            Ask { detail: shown.to_owned(), ..summarize(&event, true).expect("a tool") }
        };
        for (command, shown) in [("rm a", "rm a"), ("rm a\n", "rm a"), ("rm a", "rm a\ntimeout: 5"), ("ls\nrm a", "ls\nrm a")] {
            assert_eq!(command_as_shown(&ask(command, shown)), Some(command), "{command:?}");
        }
        for (command, shown) in [
            ("rm 'a\u{a0}b'", r"rm 'a\u{a0}b'"),
            ("rm 'a   b'", "rm 'a\u{2423}\u{2423}\u{2423}b'"),
            ("rm -rf /", "rm a"),
            ("rm a", "rm a b"),
        ] {
            assert_eq!(command_as_shown(&ask(command, shown)), None, "{command:?}");
        }
        assert_eq!(command_as_shown(&Ask { command: None, ..ask("rm a", "rm a") }), None, "an older hook");
        assert!(removes(&ask("rm a", "ls")) && removes(&ask("ls", "rm a")));
        let event = json!({"tool_name": "PowerShell", "tool_input": {"command": "del a", "description": "x"}});
        let ask = summarize(&event, true).expect("a tool");
        assert_eq!(command_as_shown(&ask), Some("del a"), "{}", ask.detail);
        assert_eq!(command_as_shown(&Ask { detail: "command: del b".into(), ..ask }), None);
    }

    #[test]
    fn each_step_allows_more_removals_in_the_working_folder() {
        let root = std::env::temp_dir().join(format!("cozzle-removal-steps-{}", std::process::id()));
        let work = root.join("work");
        std::fs::create_dir_all(work.join("dist")).expect("the temp folder is writable");
        let session = (work.clone(), root.join("session.jsonl"));
        let narrowest = |tool: &str, command: &str| {
            let event = json!({"tool_name": tool, "tool_input": {"command": command}, "cwd": work});
            let ask = summarize(&event, true).expect("a tool");
            assert!(removes(&ask), "{command}");
            let is_allowed = |step: &Removals| removes_only_inside(std::process::id(), &session, &ask, *step);
            let steps: Vec<_> = Removals::ALL.into_iter().filter(is_allowed).collect();
            // What one step allows, the wider ones allow too.
            assert!(Removals::ALL.ends_with(&steps), "{command}: {steps:?}");
            steps.first().copied()
        };
        let plain = if cfg!(windows) { Removals::Wider } else { Removals::Basic };
        assert_eq!(narrowest("Bash", "rm -rf dist"), Some(plain));
        assert_eq!(narrowest("Bash", "D=dist; rm -rf \"$D\"; ls"), Some(Removals::Wider));
        assert_eq!(narrowest("Bash", "find dist -delete"), cfg!(not(windows)).then_some(Removals::Wider));
        assert_eq!(narrowest("Bash", "rm -rf ../work"), None);
        assert_eq!(narrowest("PowerShell", "Remove-Item -Recurse dist"), cfg!(windows).then_some(Removals::Wider));
        assert_eq!(narrowest("PowerShell", "Get-Date"), None);
        std::fs::remove_dir_all(&root).expect("the test wrote it");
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
