//! Relay: hands one job back and forth between a Codex session and a Claude Code session the user
//! picked, in a fixed order the code controls: Codex analyzes → Claude implements → Codex reviews,
//! and only a REWORK verdict sends Claude back, up to a set number of times.
//!
//! The agents only analyze, implement and review. They never decide the order: each step ends only
//! when both hold
//! 1. the agent's own turn-complete signal arrived after this run was sent (Claude Code: the `Stop`
//!    hook record with a prompt sent after the run; Codex: `task_complete` in its session record after
//!    the byte offset the run started at), and
//! 2. the run's result file parses as JSON, names this run's id and step, and has the fields that step
//!    needs.
//! Anything else (no result, bad JSON, another run's id, an interrupted or failed turn, the agent
//! process gone, a turn that never started) pauses the job and shows why. Nothing is sent twice for one
//! run: a run's completion is consumed once (`handled`) and every send makes a new run id.
//!
//! State and handoff files live in `<work folder>/.ade/<job id>/` (`state.json`, `request.md`, the role
//! briefs, `prompts/<step>.md`, the artifact list `artifacts.json` and `runs/<run id>.*`). Messages are
//! the step's prompt template with only its `{{variables}}` filled in, and name files by absolute path. The folder ignores itself for Git (`.ade/.gitignore` is `*`). The
//! project's own analysis, design and flow documents stay where they are and are only referenced.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub const DIR: &str = ".ade";
pub const SHARED: &str = "SHARED.md";
pub const MAX_REWORK: u32 = 3;
/// Correction messages a run gets for a refused result before the job pauses.
pub const MAX_FIXES: u32 = 1;
/// After a send, how long a session may stay idle without starting a turn (the paste was not taken).
const NO_START_MS: u64 = 90_000;
/// A session cozzle started takes its first message as the launch prompt; the user may first have to
/// trust the folder there, so its turn may start much later.
const LAUNCH_START_MS: u64 = 600_000;
/// After work, how long a session may stay idle without a completion signal (Esc, a crash in the turn).
const QUIET_END_MS: u64 = 30_000;
/// File times can trail the send by the clock's rounding.
const CLOCK_SLACK_MS: u64 = 2_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Codex,
    Claude,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Step {
    Analyze,
    Implement,
    Review,
}

impl Step {
    pub fn name(self) -> &'static str {
        match self {
            Step::Analyze => "analyze",
            Step::Implement => "implement",
            Step::Review => "review",
        }
    }

    fn parse(text: &str) -> Option<Step> {
        [Step::Analyze, Step::Implement, Step::Review]
            .into_iter()
            .find(|s| s.name() == text)
    }

    pub fn role(self) -> Role {
        match self {
            Step::Implement => Role::Claude,
            Step::Analyze | Step::Review => Role::Codex,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    /// A request saved while another job in the worktree is running.
    Queued,
    /// Running: the code sends and watches.
    Running,
    /// Something needs the user (see `note`); nothing is sent until Resume.
    Paused,
    /// Stopped by the user or at the rework limit; nothing is sent.
    Stopped,
    /// An agent reported BLOCKED; Resume sends that step again.
    Blocked,
    Passed,
}

impl Status {
    pub fn name(self) -> &'static str {
        match self {
            Status::Queued => "queued",
            Status::Running => "running",
            Status::Paused => "paused",
            Status::Stopped => "stopped",
            Status::Blocked => "blocked",
            Status::Passed => "passed",
        }
    }

    fn parse(text: &str) -> Status {
        match text {
            "queued" => Status::Queued,
            "running" => Status::Running,
            "stopped" => Status::Stopped,
            "blocked" => Status::Blocked,
            "passed" => Status::Passed,
            _ => Status::Paused,
        }
    }
}

/// A session the user picked. The tab id changes when the app restarts; the agent process (kept alive by
/// the terminal host) does not, so the pid is what the job keeps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    pub tab: Option<usize>,
    pub pid: Option<u32>,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub id: String,
    pub step: Step,
    pub round: u32,
    /// When the message was typed (ms). None: waiting for the session to be idle.
    pub sent_at: Option<u64>,
    /// Codex session record and its length when sent; only events after it count.
    pub log: Option<(PathBuf, u64)>,
    /// The session worked (or asked) after the send.
    pub saw_busy: bool,
    pub quiet_since: Option<u64>,
    /// The completion signal arrived; the result file is what remains to check.
    pub ended: bool,
    /// Sent as the launch prompt of a session cozzle started (`Job::launch`).
    pub launched: bool,
    /// Correction messages sent for this run.
    pub fixes: u32,
    /// A correction waiting to be sent in place of the step message.
    pub fix: Option<String>,
}

/// What the app saw of one session this tick.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Seen {
    /// The agent process in front of the session's tab. None: the tab or the agent is gone.
    pub pid: Option<u32>,
    pub busy: bool,
    /// A permission request or question the user must answer.
    pub asking: Option<String>,
    /// Claude Code: the last `Stop` hook record.
    pub done: Option<Done>,
    /// Codex: the session record (`rollout-*.jsonl`) the process has open.
    pub log: Option<PathBuf>,
    /// Claude Code: no cozzle hook record yet, so it may still show a dialog (folder trust) that a typed
    /// message would answer.
    pub starting: bool,
    /// The agent process's own working folder, when it could be read.
    pub cwd: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Done {
    pub at: u64,
    /// When the prompt that led to the turn was sent (ms), 0 if unknown.
    pub prompt: u64,
    /// The turn ended only to wait for background agents.
    pub waits: bool,
}

#[derive(Clone, Debug, PartialEq)]
enum End {
    Done,
    Aborted,
    Failed(String),
}

/// A message for one session.
#[derive(Clone, Debug, PartialEq)]
pub struct Send {
    pub role: Role,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub id: String,
    pub name: String,
    pub request: String,
    pub criteria: String,
    pub root: PathBuf,
    pub codex: Session,
    pub claude: Session,
    pub analysis: String,
    pub design: String,
    pub flow: String,
    /// New jobs use the worktree's SHARED.md; older saved jobs keep their original prompts.
    pub shared: bool,
    /// The instruction Claude implements next (from the analysis or a REWORK review).
    pub instruction: String,
    pub max_rework: u32,
    /// 0 is the first implementation; 1.. are rework rounds.
    pub round: u32,
    seq: u32,
    pub status: Status,
    /// Why the job paused, stopped or blocked, or what it waits for.
    pub note: Option<Note>,
    pub run: Option<Run>,
    pub last_implement: Option<String>,
    pub last_review: Option<String>,
    /// Whether the last implementation reported its external apply state as unknown.
    apply_unknown: bool,
    pub open_items: Vec<String>,
    /// Agent processes that already got their role brief.
    briefed: Vec<u32>,
    /// Runs whose completion was consumed.
    handled: Vec<String>,
    pub history: Vec<Value>,
    /// Correction budget per run (`MAX_FIXES`); not saved.
    pub max_fixes: u32,
}

/// What the job tells the user: a `locales` key (`relay.note.*`) and the detail it shows (`{detail}`).
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub key: &'static str,
    pub detail: String,
}

/// Every note key, so a saved note maps back to its static key.
pub const NOTES: &[&str] = &[
    "relay.note.wait_free",
    "relay.note.asking",
    "relay.note.gone",
    "relay.note.interrupted",
    "relay.note.failed",
    "relay.note.no_end",
    "relay.note.no_start",
    "relay.note.result_missing",
    "relay.note.result_old",
    "relay.note.result_json",
    "relay.note.result_run",
    "relay.note.result_invalid",
    "relay.note.fixing",
    "relay.note.blocked",
    "relay.note.stopped",
    "relay.note.limit",
    "relay.note.apply_unknown",
    "relay.note.restarted",
    "relay.note.policy",
    "relay.note.launching",
    "relay.note.shared_conflict",
    "relay.note.queued",
    "relay.note.pick",
    "relay.err.id",
    "relay.err.request",
    "relay.err.sessions",
    "relay.err.same",
    "relay.err.exists",
    "relay.err.write",
    "relay.err.folder",
    "relay.err.cwd",
    "relay.err.busy",
    "relay.err.in_use",
    "relay.err.open",
    "relay.err.choose",
    "relay.err.launch",
];

pub fn note(key: &'static str, detail: impl Into<String>) -> Note {
    Note { key, detail: detail.into() }
}

/// A job id is a folder name: letters, digits, `_`, `-`, `.`, not starting with a dot.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && !id.starts_with('.')
        && id.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

pub fn default_shared() -> Value {
    json!({
        "version": 1,
        "resources": [],
        "prompts": {
            "analyze": ".ade/prompts/analyze.md",
            "implement": ".ade/prompts/implement.md",
            "review": ".ade/prompts/review.md",
            "rework": ".ade/prompts/rework.md"
        },
        "sessions": {"codex_pid": null, "claude_pid": null},
        "max_rework": MAX_REWORK,
        "jobs": {}
    })
}

/// SHARED.md keeps a machine-readable block so external edits can be loaded without losing notes.
pub fn read_shared(root: &Path) -> Result<(String, Value), String> {
    let path = root.join(SHARED);
    if path.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("{} is a symlink", path.display()));
    }
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((String::new(), default_shared())),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let start = text.find("```json\n").ok_or_else(|| format!("{} has no Relay JSON block", path.display()))? + 8;
    let end = text[start..].find("\n```").ok_or_else(|| format!("{} has no closing JSON fence", path.display()))? + start;
    let mut value: Value = serde_json::from_str(&text[start..end]).map_err(|e| format!("{}: {e}", path.display()))?;
    // Older files kept pre-analysis, design and flow apart from the rest; they are one list now.
    if let Some(old) = value["resources"].as_object() {
        let mut list: Vec<Value> = ["analysis", "design", "flow"].iter().map(|k| &old[*k])
            .filter(|item| item["path"].as_str().is_some_and(|p| !p.trim().is_empty()))
            .cloned().collect();
        list.extend(old.get("other").and_then(Value::as_array).cloned().unwrap_or_default());
        value["resources"] = json!(list);
    }
    if value["version"] != 1 || !value["resources"].is_array() || !value["prompts"].is_object() {
        return Err(format!("{} has an unsupported Relay configuration", path.display()));
    }
    Ok((text, value))
}

pub fn write_shared(root: &Path, expected: &str, value: &Value) -> Result<String, String> {
    let (current, _) = read_shared(root)?;
    if current != expected {
        return Err(format!("{} changed outside cozzle; reload the connection settings", root.join(SHARED).display()));
    }
    let json = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    let text = if current.is_empty() {
        format!("# Relay shared resources\n\nPaths are relative to this worktree root. Edit the JSON block to change the saved connection.\n\n```json\n{json}\n```\n")
    } else {
        let start = current.find("```json\n").unwrap() + 8;
        let end = current[start..].find("\n```").unwrap() + start;
        format!("{}{}{}", &current[..start], json, &current[end..])
    };
    if text != current {
        let part = root.join(format!("{SHARED}.{}.part", std::process::id()));
        fs::write(&part, &text)
            .and_then(|()| fs::rename(&part, root.join(SHARED)))
            .map_err(|e| format!("{}: {e}", root.join(SHARED).display()))?;
    }
    Ok(text)
}

/// Existing shared material and prompt files must resolve inside the worktree.
pub fn resource_path(root: &Path, path: &str) -> Result<PathBuf, String> {
    let candidate = if Path::new(path).is_absolute() { PathBuf::from(path) } else { root.join(path) };
    let resolved = dunce::canonicalize(&candidate).map_err(|e| format!("{}: {e}", candidate.display()))?;
    let root = dunce::canonicalize(root).map_err(|e| e.to_string())?;
    if !resolved.starts_with(&root) {
        return Err(format!("{} is outside the worktree", candidate.display()));
    }
    Ok(resolved)
}

pub fn ensure_prompt_files(root: &Path, config: &Value) -> Result<(), String> {
    let defaults = root.join(DIR).join("prompts");
    fs::create_dir_all(&defaults).map_err(|e| e.to_string())?;
    if !dunce::canonicalize(&defaults).map_err(|e| e.to_string())?.starts_with(dunce::canonicalize(root).map_err(|e| e.to_string())?) {
        return Err(format!("{} is outside the worktree", defaults.display()));
    }
    for (name, builtin) in SHARED_TEMPLATES {
        let configured = config["prompts"][*name].as_str().unwrap_or_default();
        if configured.is_empty() { return Err(format!("prompt path missing: {name}")); }
        let path = root.join(configured);
        if configured == format!(".ade/prompts/{name}.md") && !path.exists() {
            fs::write(&path, builtin).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        let resolved = resource_path(root, configured)?;
        if !resolved.is_file() {
            return Err(format!("prompt is not a file: {configured}"));
        }
        if !fs::read_to_string(&resolved).map_err(|e| e.to_string())?.contains("{{shared}}") {
            return Err(format!("prompt must include {{{{shared}}}}: {configured}"));
        }
    }
    Ok(())
}

pub fn update_shared_job(job: &Job) -> Result<(), String> {
    if !job.shared { return Ok(()); }
    let (raw, mut shared) = read_shared(&job.root)?;
    let artifacts = job.read_manifest(false).unwrap_or_default().into_iter().map(|item| item["path"].clone()).collect::<Vec<_>>();
    let results = job.history.iter().filter_map(|h| h["run"].as_str().map(|run| format!(".ade/{}/runs/{run}.json", job.id))).collect::<Vec<_>>();
    let rework = job.history.iter().filter(|h| h["outcome"] == "REWORK")
        .filter_map(|h| h["run"].as_str().map(|run| format!(".ade/{}/runs/{run}.rework.md", job.id))).collect::<Vec<_>>();
    let current_result = job.run.as_ref().map(|run| format!(".ade/{}/runs/{}.json", job.id, run.id));
    let current_rework = job.run.as_ref().filter(|run| run.step == Step::Review)
        .map(|run| format!(".ade/{}/runs/{}.rework.md", job.id, run.id));
    shared["jobs"][&job.id] = json!({
        "request": format!(".ade/{}/request.md", job.id),
        "artifacts_list": format!(".ade/{}/artifacts.json", job.id),
        "artifacts": artifacts,
        "results": results,
        "rework_instructions": rework,
        "current_result": current_result,
        "current_rework_instruction": current_rework,
        "status": job.status.name()
    });
    if job.codex.pid.is_some() { shared["sessions"]["codex_pid"] = json!(job.codex.pid); }
    if job.claude.pid.is_some() { shared["sessions"]["claude_pid"] = json!(job.claude.pid); }
    write_shared(&job.root, &raw, &shared)?;
    Ok(())
}

/// Drops job `id` from SHARED.md's job list. A file without that job is left untouched.
pub fn remove_shared_job(root: &Path, id: &str) -> Result<(), String> {
    let (raw, mut shared) = read_shared(root)?;
    let removed = shared["jobs"].as_object_mut().and_then(|jobs| jobs.remove(id)).is_some();
    if removed {
        write_shared(root, &raw, &shared)?;
    }
    Ok(())
}

/// At least one check passed and none failed. Agents write the past tense too ("passed").
fn verified(results: &[&str]) -> bool {
    results.iter().any(|r| matches!(*r, "pass" | "passed")) && !results.iter().any(|r| matches!(*r, "fail" | "failed"))
}

fn mtime_ms(path: &Path) -> Option<u64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    modified
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as u64)
}

impl Job {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: &str,
        name: &str,
        request: &str,
        criteria: &str,
        root: PathBuf,
        codex: Session,
        claude: Session,
        paths: [&str; 3],
        max_rework: u32,
    ) -> Job {
        Job {
            id: id.trim().to_owned(),
            name: name.trim().to_owned(),
            request: request.trim().to_owned(),
            criteria: criteria.trim().to_owned(),
            root,
            codex,
            claude,
            analysis: paths[0].trim().to_owned(),
            design: paths[1].trim().to_owned(),
            flow: paths[2].trim().to_owned(),
            shared: false,
            instruction: String::new(),
            max_rework,
            round: 0,
            seq: 0,
            status: Status::Paused,
            note: None,
            run: None,
            last_implement: None,
            last_review: None,
            apply_unknown: false,
            open_items: Vec::new(),
            briefed: Vec::new(),
            handled: Vec::new(),
            max_fixes: MAX_FIXES,
            history: Vec::new(),
        }
    }

    /// `<work folder>/.ade/<id>` as an absolute path: how paths appear in messages, so both sessions
    /// read the same files whatever folder they are in.
    pub fn rel(&self) -> String {
        self.dir().to_string_lossy().into_owned()
    }

    /// The artifact list Codex writes and both agents keep current (absolute path).
    pub fn manifest_path(&self) -> String {
        format!("{}/artifacts.json", self.rel())
    }

    pub fn dir(&self) -> PathBuf {
        self.root.join(DIR).join(&self.id)
    }

    fn run_path(&self, run: &str, suffix: &str) -> String {
        format!("{}/runs/{run}{suffix}", self.rel())
    }

    pub fn result_path(&self, run: &str) -> String {
        self.run_path(run, ".json")
    }

    /// A path from a message or a result, inside the work folder unless absolute.
    pub fn abs(&self, path: &str) -> PathBuf {
        let p = Path::new(path);
        if p.is_absolute() { p.to_path_buf() } else { self.root.join(p) }
    }

    pub fn session(&self, role: Role) -> &Session {
        match role {
            Role::Codex => &self.codex,
            Role::Claude => &self.claude,
        }
    }

    pub fn session_mut(&mut self, role: Role) -> &mut Session {
        match role {
            Role::Codex => &mut self.codex,
            Role::Claude => &mut self.claude,
        }
    }

    pub fn pause(&mut self, status: Status, key: &'static str, detail: impl Into<String>) {
        self.status = status;
        self.note = Some(note(key, detail));
    }

    /// Checks the form and writes the request and briefs, then queues the first analysis.
    pub fn start(&mut self) -> Result<(), Note> {
        if !valid_id(&self.id) {
            return Err(note("relay.err.id", ""));
        }
        if self.request.is_empty() {
            return Err(note("relay.err.request", ""));
        }
        // A session cozzle starts for the job has a tab but no agent process yet.
        let bound = |s: &Session| s.pid.is_some() || s.tab.is_some();
        if !bound(&self.codex) || !bound(&self.claude) {
            return Err(note("relay.err.sessions", ""));
        }
        if self.codex.pid.is_some() && self.codex.pid == self.claude.pid {
            return Err(note("relay.err.same", ""));
        }
        if self.dir().join("state.json").exists() {
            return Err(note("relay.err.exists", self.id.clone()));
        }
        self.write_files().map_err(|e| note("relay.err.write", e))?;
        self.status = Status::Running;
        self.note = None;
        self.queue(Step::Analyze);
        self.save().map_err(|e| note("relay.err.write", e))
    }

    pub fn queue_request(&mut self) -> Result<(), Note> {
        self.start()?;
        self.status = Status::Queued;
        self.save().map_err(|e| note("relay.err.write", e))
    }

    /// A running, paused or blocked job keeps its worktree: a request queued there waits for it.
    pub fn holds_worktree(&self) -> bool {
        matches!(self.status, Status::Running | Status::Paused | Status::Blocked)
    }

    /// Notes the job a queued request waits for. True when the note changed (and needs saving).
    pub fn wait_behind(&mut self, other: &Job, status: &str) -> bool {
        let waiting = Some(note("relay.note.queued", format!("{} · {status}", other.id)));
        let changed = self.note != waiting;
        self.note = waiting;
        changed
    }

    /// Resume of a queued job that paused before its first message: it queues again so its sessions are
    /// picked again (the ones the user picked on it first). False once anything was sent.
    pub fn requeue(&mut self) -> bool {
        let unsent = self.run.as_ref().is_some_and(|r| r.sent_at.is_none() && !r.launched);
        if self.status != Status::Paused || !self.history.is_empty() || !unsent {
            return false;
        }
        self.status = Status::Queued;
        self.note = None;
        true
    }

    pub fn activate(&mut self, codex: Session, claude: Session) -> Result<(), String> {
        self.codex = codex;
        self.claude = claude;
        self.status = Status::Running;
        self.note = None;
        self.save()
    }

    fn write_files(&self) -> Result<(), String> {
        let dir = self.dir();
        fs::create_dir_all(self.root.join(DIR)).map_err(|e| e.to_string())?;
        fs::create_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        fs::create_dir(dir.join("runs")).map_err(|e| format!("{}: {e}", dir.display()))?;
        // The run files hold a real job's data: keep them out of every commit.
        let ignore = self.root.join(DIR).join(".gitignore");
        if !ignore.exists() {
            fs::write(&ignore, "*\n").map_err(|e| e.to_string())?;
        }
        let line = |label: &str, value: &str| {
            if value.is_empty() {
                format!("- {label}: (not given; follow the project's rules)\n")
            } else {
                format!("- {label}: {value}\n")
            }
        };
        let request = if self.shared {
            format!("# {} {}\n\n## Request\n\n{}\n", self.id, self.name, self.request)
        } else {
            format!(
                "# {} {}\n\n## Request\n\n{}\n\n## Done when\n\n{}\n\n## Documents\n\n{}{}{}- max rework rounds: {}\n",
                self.id, self.name, self.request,
                if self.criteria.is_empty() { "(not given: derive them from the request in the analysis)" } else { &self.criteria },
                line("pre-analysis", &self.analysis), line("design", &self.design), line("flow", &self.flow), self.max_rework,
            )
        };
        fs::write(dir.join("request.md"), request).map_err(|e| e.to_string())?;
        if self.shared { fs::write(dir.join("artifacts.json"), "[]\n").map_err(|e| e.to_string())?; }
        let codex_brief = if self.shared { SHARED_CODEX_BRIEF } else { CODEX_BRIEF };
        let claude_brief = if self.shared { SHARED_CLAUDE_BRIEF } else { CLAUDE_BRIEF };
        fs::write(dir.join("brief-codex.md"), codex_brief)
            .map_err(|e| e.to_string())?;
        fs::write(dir.join("brief-claude.md"), claude_brief)
            .map_err(|e| e.to_string())?;
        // The prompts are fixed for the job when it starts: the project's own, else the built-in ones.
        fs::create_dir_all(dir.join("prompts")).map_err(|e| e.to_string())?;
        for (name, builtin) in TEMPLATES {
            let own = if self.shared {
                let (_, config) = read_shared(&self.root)?;
                let configured = config["prompts"][*name].as_str().unwrap_or_default();
                if configured.is_empty() { return Err(format!("prompt path missing: {name}")); }
                resource_path(&self.root, configured)?
            } else {
                self.root.join(PROMPTS).join(format!("{name}.md"))
            };
            let text = if self.shared {
                fs::read_to_string(&own).map_err(|e| format!("{}: {e}", own.display()))?
            } else {
                fs::read_to_string(&own)
                    .ok()
                    .filter(|t| !t.trim().is_empty() && t.len() <= 64 * 1024)
                    .unwrap_or_else(|| (*builtin).to_owned())
            };
            fs::write(dir.join("prompts").join(format!("{name}.md")), text).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn queue(&mut self, step: Step) {
        self.seq += 1;
        let nonce = now_ms() & 0xffff;
        self.run = Some(Run {
            id: format!("{:02}-{}-r{}-{nonce:04x}", self.seq, step.name(), self.round),
            step,
            round: self.round,
            sent_at: None,
            log: None,
            saw_busy: false,
            quiet_since: None,
            ended: false,
            launched: false,
            fixes: 0,
            fix: None,
        });
    }

    /// The current run goes in as the launch prompt of a session cozzle starts in a new tab; its agent
    /// process is bound when it shows up there (`tick`).
    pub fn launch(&mut self, now: u64) -> String {
        let text = self.message(true);
        if let Some(run) = &mut self.run {
            run.sent_at = Some(now);
            run.launched = true;
        }
        text
    }

    /// Stops sending. A turn already running is not cancelled; its result is checked on Resume.
    pub fn stop(&mut self) {
        if matches!(self.status, Status::Running | Status::Paused | Status::Blocked) {
            self.pause(Status::Stopped, "relay.note.stopped", "");
        }
    }

    /// Goes on after a pause or stop: the current run is watched again (and its result checked if its
    /// turn already ended). A blocked step is sent again as a new run. The caller first checks that the
    /// sessions are still the same processes (`rebind`).
    /// False when there is nothing to resume (passed, or stopped at the rework limit).
    pub fn resume(&mut self) -> bool {
        match self.status {
            Status::Queued => return false,
            Status::Passed => return false,
            Status::Running => return true,
            Status::Stopped if self.run.is_none() => return false,
            Status::Blocked => {
                let step = self.run.as_ref().map_or(Step::Analyze, |r| r.step);
                self.queue(step);
            }
            Status::Paused | Status::Stopped => {
                if let Some(run) = &mut self.run {
                    // Watch the session afresh: a pause can be long.
                    run.quiet_since = None;
                }
            }
        }
        self.status = Status::Running;
        self.note = None;
        true
    }

    /// One look at both sessions. Returns the message to type, if the current run should be sent now.
    pub fn tick(&mut self, codex: &Seen, claude: &Seen, now: u64) -> Option<Send> {
        if self.status != Status::Running {
            return None;
        }
        let run = self.run.clone()?;
        let role = run.step.role();
        let seen = match role {
            Role::Codex => codex,
            Role::Claude => claude,
        };
        // A session cozzle started is bound to its agent process once that shows up in its tab.
        for (r, s) in [(Role::Codex, codex), (Role::Claude, claude)] {
            if self.session(r).pid.is_none()
                && let Some(pid) = s.pid
            {
                self.session_mut(r).pid = Some(pid);
                if r == role && run.launched {
                    self.briefed.push(pid);
                }
            }
        }
        if run.ended {
            self.finish(now);
            return None;
        }
        let launching = run.launched && !run.saw_busy;
        let waited = now.saturating_sub(run.sent_at.unwrap_or(now));
        if launching && seen.pid.is_none() && self.session(role).pid.is_none() && waited < LAUNCH_START_MS {
            self.note = Some(note("relay.note.launching", self.session(role).title.clone()));
            return None;
        }
        if seen.pid.is_none() || seen.pid != self.session(role).pid {
            self.pause(Status::Paused, "relay.note.gone", "");
            return None;
        }
        // Both sessions must work in the job's folder, so they read and write the same files.
        for s in [codex, claude] {
            if let Some(cwd) = &s.cwd
                && dunce::canonicalize(cwd).ok().as_deref() != Some(self.root.as_path())
            {
                self.pause(Status::Paused, "relay.err.cwd", cwd.to_string_lossy());
                return None;
            }
        }
        let other = match role {
            Role::Codex => claude,
            Role::Claude => codex,
        };
        let Some(sent_at) = run.sent_at else {
            // One agent works at a time: the other session must be idle too.
            if seen.busy || seen.asking.is_some() || seen.starting || other.busy || other.asking.is_some() {
                self.note = Some(note("relay.note.wait_free", ""));
                return None;
            }
            return Some(self.send(seen, now));
        };
        let (started, end) = match role {
            Role::Claude => (false, claude_end(seen.done, sent_at)),
            Role::Codex => codex_turn(&run, seen.log.as_deref()),
        };
        // Codex writes its own end or abort event, so a turn it started is working until then. A session
        // cozzle launched first shows its own dialogs (folder trust, hook review): until its turn starts,
        // only the start event counts as work there.
        let active = started || (!launching && (seen.busy || seen.asking.is_some()));
        let run = self.run.as_mut()?;
        if active {
            run.saw_busy = true;
            run.quiet_since = None;
        }
        let quiet = (!active && run.saw_busy).then(|| now.saturating_sub(*run.quiet_since.get_or_insert(now)));
        match end {
            Some(End::Done) => {
                run.ended = true;
                self.finish(now);
            }
            Some(End::Aborted) => self.pause(Status::Paused, "relay.note.interrupted", ""),
            Some(End::Failed(why)) => self.pause(Status::Paused, "relay.note.failed", why),
            None if active => {
                self.note = seen.asking.as_ref().map(|what| note("relay.note.asking", what.clone()));
            }
            None if quiet.is_some_and(|q| q >= QUIET_END_MS) => {
                self.pause(Status::Paused, "relay.note.no_end", "");
            }
            None if quiet.is_none() && waited >= if launching { LAUNCH_START_MS } else { NO_START_MS } => {
                self.pause(Status::Paused, "relay.note.no_start", "");
            }
            None if launching && quiet.is_none() => {
                self.note = Some(note("relay.note.launching", self.session(role).title.clone()));
            }
            None => self.note = None,
        }
        None
    }

    fn send(&mut self, seen: &Seen, now: u64) -> Send {
        let role = self.run.as_ref().map_or(Role::Codex, |r| r.step.role());
        let pid = seen.pid.unwrap_or(0);
        let brief = !self.briefed.contains(&pid);
        if brief {
            self.briefed.push(pid);
        }
        let text = match self.run.as_mut().and_then(|r| r.fix.take()) {
            Some(fix) => fix,
            None => self.message(brief),
        };
        if let Some(run) = &mut self.run {
            run.sent_at = Some(now);
            run.log = seen
                .log
                .clone()
                .map(|p| (p.clone(), fs::metadata(&p).map_or(0, |m| m.len())));
        }
        self.note = None;
        Send { role, text }
    }

    /// The message for the current run: the job's prompt template for the step with only its variables
    /// filled in. Only the first message to a session points at its brief.
    pub fn message(&self, brief: bool) -> String {
        let Some(run) = &self.run else { return String::new() };
        let rel = self.rel();
        let name = match run.step {
            Step::Implement if run.round > 0 => "rework",
            step => step.name(),
        };
        let template = fs::read_to_string(self.dir().join("prompts").join(format!("{name}.md")))
            .ok()
            .or_else(|| TEMPLATES.iter().find(|(n, _)| *n == name).map(|(_, t)| (*t).to_owned()))
            .unwrap_or_default();
        let who = match run.step.role() {
            Role::Codex => "codex",
            Role::Claude => "claude",
        };
        let path = |p: &str| self.abs(p).to_string_lossy().into_owned();
        let instruction = match run.step {
            Step::Analyze => self.run_path(&run.id, ".instruction.md"),
            _ => path(&self.instruction),
        };
        let vars = [
            ("job", self.id.clone()),
            ("run", run.id.clone()),
            ("round", run.round.to_string()),
            ("workdir", self.root.to_string_lossy().into_owned()),
            ("request", format!("{rel}/request.md")),
            (
                "brief",
                if brief {
                    format!("brief (read once, it has your role and the result format): {rel}/brief-{who}.md")
                } else {
                    String::new()
                },
            ),
            ("artifacts", self.manifest_path()),
            ("shared", if self.shared {
                format!("read SHARED.md and only the relevant current files under its paths: {}", self.root.join(SHARED).display())
            } else { String::new() }),
            ("instruction", instruction),
            ("implementation", self.last_implement.as_deref().map(path).unwrap_or_default()),
            (
                "previous_review",
                self.last_review
                    .as_deref()
                    .map(|p| format!("your previous review (do not repeat resolved items): {}", path(p)))
                    .unwrap_or_default(),
            ),
            ("rework", self.run_path(&run.id, ".rework.md")),
            ("result", self.result_path(&run.id)),
        ];
        render(&template, &vars)
    }

    /// The run's turn ended: check its result once and move on, or pause with the reason.
    fn finish(&mut self, now: u64) {
        let Some(run) = self.run.clone() else { return };
        if self.handled.contains(&run.id) {
            return;
        }
        let result = match self.read_result(&run) {
            Ok(result) => result,
            // The checker, not the prompt, enforces the format: the agent gets the refusal back once.
            Err(why) if run.fixes < self.max_fixes => {
                let path = self.abs(&self.result_path(&run.id)).to_string_lossy().into_owned();
                let kind = why.key.trim_start_matches("relay.note.");
                let r = self.run.as_mut().expect("run checked above");
                r.fixes += 1;
                r.fix = Some(format!(
                    "[cozzle relay] job {} · run {} · step {}: your result was refused ({kind}): {}\n\
                     Rewrite {path} for this run (run_id \"{}\", step \"{}\") in the format your brief gives, \
                     change nothing else, then end your turn.\n",
                    self.id, run.id, run.step.name(), why.detail, run.id, run.step.name(),
                ));
                (r.sent_at, r.log, r.saw_busy, r.quiet_since, r.ended, r.launched) = (None, None, false, None, false, false);
                self.note = Some(note("relay.note.fixing", why.detail));
                return;
            }
            Err(why) => {
                self.status = Status::Paused;
                self.note = Some(why);
                return;
            }
        };
        self.handled.push(run.id.clone());
        let path = self.result_path(&run.id);
        let outcome = match run.step {
            Step::Review => result["verdict"].as_str().unwrap_or_default().to_owned(),
            _ => result["status"].as_str().unwrap_or_default().to_owned(),
        };
        self.history.push(json!({
            "run": run.id, "step": run.step.name(), "round": run.round, "outcome": outcome, "at": now,
        }));
        let reason = || result["reason"].as_str().unwrap_or("blocked").to_owned();
        match run.step {
            Step::Analyze => {
                if outcome == "blocked" {
                    return self.pause(Status::Blocked, "relay.note.blocked", reason());
                }
                self.take_artifacts(&result);
                self.take_manifest();
                if !self.shared && self.criteria.is_empty() {
                    self.criteria = criteria_of(&result);
                }
                self.instruction = instruction_of(&result, &self.run_path(&run.id, ".instruction.md"));
                self.queue(Step::Implement);
            }
            Step::Implement => {
                self.last_implement = Some(path);
                self.take_artifacts(&result);
                self.take_manifest();
                self.open_items = strings(&result["open_items"]);
                if let Ok(items) = self.read_manifest(false) {
                    for path in planned_of(&items) {
                        let item = format!("planned: {path}");
                        if !self.open_items.contains(&item) {
                            self.open_items.push(item);
                        }
                    }
                }
                self.apply_unknown = result["apply"]["status"] == "unknown";
                if outcome == "blocked" {
                    return self.pause(Status::Blocked, "relay.note.blocked", reason());
                }
                self.queue(Step::Review);
            }
            Step::Review => {
                self.last_review = Some(path);
                match outcome.as_str() {
                    "PASS" => {
                        self.status = Status::Passed;
                        self.note = None;
                        self.open_items.clear();
                        self.run = None;
                    }
                    "BLOCKED" => self.pause(Status::Blocked, "relay.note.blocked", reason()),
                    _ => {
                        self.open_items = findings(&result);
                        if self.round >= self.max_rework {
                            self.run = None;
                            return self.pause(Status::Stopped, "relay.note.limit", self.max_rework.to_string());
                        }
                        self.round += 1;
                        self.instruction = instruction_of(&result, &self.run_path(&run.id, ".rework.md"));
                        self.queue(Step::Implement);
                        // An apply nobody could confirm is not repeated without the user.
                        if self.apply_unknown {
                            self.pause(Status::Paused, "relay.note.apply_unknown", "");
                        }
                    }
                }
            }
        }
    }

    /// Document paths a result reports (the agents keep them current) replace the ones the job knew.
    fn take_artifacts(&mut self, result: &Value) {
        for (key, slot) in [
            ("analysis", &mut self.analysis),
            ("design", &mut self.design),
            ("flow", &mut self.flow),
        ] {
            if let Some(p) = result["artifacts"][key].as_str().filter(|p| !p.trim().is_empty()) {
                *slot = p.to_owned();
            }
        }
    }

    /// The analysis, design and flow entries of the artifact list, for the job view.
    fn take_manifest(&mut self) {
        let Ok(items) = self.read_manifest(false) else { return };
        for item in items {
            let slot = match item["kind"].as_str() {
                Some("analysis") => &mut self.analysis,
                Some("design") => &mut self.design,
                Some("flow") => &mut self.flow,
                _ => continue,
            };
            if slot.is_empty() {
                *slot = item["path"].as_str().unwrap_or_default().to_owned();
            }
        }
    }

    /// The artifact list: a JSON array of `{"path", "kind", "note", "planned"}`. Documents (kind
    /// analysis, design or flow) and every entry not `planned` must exist. A file the implementation is
    /// still to write is `"planned": true`; it stays planned until it is written, and while one is,
    /// the work is not finished (`finished`: an implementation reported done, or a review PASS).
    fn read_manifest(&self, finished: bool) -> Result<Vec<Value>, String> {
        let rel = self.manifest_path();
        let text = fs::read_to_string(&rel).map_err(|_| format!("artifact list missing: {rel}"))?;
        let items = serde_json::from_str::<Value>(&text)
            .map_err(|e| format!("{rel}: {e}"))?
            .as_array()
            .cloned()
            .filter(|a| self.shared || !a.is_empty())
            .ok_or_else(|| format!("{rel}: must be a {}list", if self.shared { "" } else { "non-empty " }))?;
        for item in &items {
            let p = item["path"].as_str().unwrap_or_default();
            if p.trim().is_empty() {
                return Err(format!("{rel}: an entry has no path"));
            }
            let document = matches!(item["kind"].as_str(), Some("analysis" | "design" | "flow"));
            let planned = item["planned"] == true;
            if document && planned {
                return Err(format!("{rel}: a document cannot be planned: {p:?}"));
            }
            if !planned && !self.abs(p).exists() {
                return Err(format!("{rel}: file not found: {p:?}"));
            }
        }
        let open = planned_of(&items);
        if finished && !open.is_empty() {
            return Err(format!("{rel}: planned files not written yet: {}", open.join(", ")));
        }
        Ok(items)
    }

    /// The run's result file, checked for this run and step. Every failure says what to fix.
    fn read_result(&self, run: &Run) -> Result<Value, Note> {
        let rel = self.result_path(&run.id);
        let path = self.abs(&rel);
        let text = fs::read_to_string(&path).map_err(|_| note("relay.note.result_missing", rel.clone()))?;
        if let (Some(sent), Some(at)) = (run.sent_at, mtime_ms(&path))
            && at + CLOCK_SLACK_MS < sent
        {
            return Err(note("relay.note.result_old", rel));
        }
        let value: Value =
            serde_json::from_str(&text).map_err(|e| note("relay.note.result_json", format!("{rel}: {e}")))?;
        let id = value["run_id"].as_str().unwrap_or_default();
        if id != run.id {
            return Err(note("relay.note.result_run", format!("{rel}: {} ≠ {id:?}", run.id)));
        }
        if value["step"].as_str().and_then(Step::parse) != Some(run.step) {
            return Err(note("relay.note.result_invalid", format!("{rel}: step ≠ {}", run.step.name())));
        }
        let missing = |what: &str| Err(note("relay.note.result_invalid", format!("{rel}: {what}")));
        let has_reason = value["reason"].as_str().is_some_and(|r| !r.trim().is_empty());
        let fresh_file = |rel: &str| {
            let p = self.abs(rel);
            fs::metadata(&p).is_ok_and(|m| m.len() > 0)
                && run.sent_at.is_none_or(|s| mtime_ms(&p).is_some_and(|at| at + CLOCK_SLACK_MS >= s))
        };
        match run.step {
            Step::Analyze => match value["status"].as_str() {
                Some("blocked") if !has_reason => missing("blocked needs a reason"),
                Some("blocked") => Ok(value),
                Some("done") => {
                    let instruction = instruction_of(&value, &self.run_path(&run.id, ".instruction.md"));
                    if !fresh_file(&instruction) {
                        return missing(&format!("instruction file missing or not written in this run: {instruction}"));
                    }
                    if !self.shared && !fresh_file(&self.manifest_path()) {
                        return missing(&format!("artifact list not written in this run: {}", self.manifest_path()));
                    }
                    if let Err(why) = self.read_manifest(false) {
                        return missing(&why);
                    }
                    for key in ["analysis", "design", "flow"] {
                        if let Some(p) = value["artifacts"][key].as_str().filter(|p| !p.is_empty())
                            && !self.abs(p).exists()
                        {
                            return missing(&format!("artifact {key} not found: {p}"));
                        }
                    }
                    Ok(value)
                }
                _ => missing("status must be done or blocked"),
            },
            Step::Implement => {
                let status = value["status"].as_str();
                if !matches!(status, Some("done" | "partial" | "blocked")) {
                    return missing("status must be done, partial or blocked");
                }
                if status == Some("blocked") && !has_reason {
                    return missing("blocked needs a reason");
                }
                if status != Some("blocked")
                    && let Err(why) = self.read_manifest(status == Some("done"))
                {
                    return missing(&why);
                }
                for key in ["changes", "verification", "open_items"] {
                    if !value[key].is_array() {
                        return missing(&format!("{key} must be a list"));
                    }
                }
                // Done means checked: at least one check passed and none failed.
                let results: Vec<&str> =
                    value["verification"].as_array().into_iter().flatten().filter_map(|v| v["result"].as_str()).collect();
                if status == Some("done") && !verified(&results) {
                    return missing("done needs a verification that passed and none that failed");
                }
                if !matches!(
                    value["apply"]["status"].as_str(),
                    Some("applied" | "not_applied" | "failed" | "unknown" | "none")
                ) {
                    return missing("apply.status must be applied, not_applied, failed, unknown or none");
                }
                Ok(value)
            }
            Step::Review => match value["verdict"].as_str() {
                Some("PASS") => match self.read_manifest(true) {
                    Ok(_) => Ok(value),
                    Err(why) => missing(&why),
                },
                Some("BLOCKED") if has_reason => Ok(value),
                Some("BLOCKED") => missing("BLOCKED needs a reason"),
                Some("REWORK") => {
                    let complete = value["findings"].as_array().is_some_and(|items| {
                        !items.is_empty()
                            && items.iter().all(|f| {
                                ["evidence", "target", "change", "check"]
                                    .iter()
                                    .all(|k| f[*k].as_str().is_some_and(|s| !s.trim().is_empty()))
                            })
                    });
                    if !complete {
                        return missing("REWORK needs findings, each with evidence, target, change and check");
                    }
                    let instruction = instruction_of(&value, &self.run_path(&run.id, ".rework.md"));
                    if !fresh_file(&instruction) {
                        return missing(&format!("rework instruction missing or not written in this run: {instruction}"));
                    }
                    Ok(value)
                }
                _ => missing("verdict must be PASS, REWORK or BLOCKED"),
            },
        }
    }

    /// Ties the sessions to tabs again after a restart (tab ids change; agent pids do not).
    /// `tabs` lists (tab id, agent process in front). False when a session's process is not found.
    pub fn rebind(&mut self, tabs: &[(usize, Option<u32>)]) -> bool {
        let mut all = true;
        for role in [Role::Codex, Role::Claude] {
            let session = self.session_mut(role);
            session.tab = tabs
                .iter()
                .find(|(_, pid)| pid.is_some() && *pid == session.pid)
                .map(|(tab, _)| *tab);
            all &= session.tab.is_some();
        }
        all
    }

    pub fn to_json(&self) -> Value {
        let session = |s: &Session| json!({ "pid": s.pid, "title": s.title });
        let run = self.run.as_ref().map(|r| {
            json!({
                "id": r.id, "step": r.step.name(), "round": r.round, "sent_at": r.sent_at,
                "log": r.log.as_ref().map(|(p, len)| json!({ "path": p, "len": len })),
                "saw_busy": r.saw_busy, "ended": r.ended, "launched": r.launched,
                "fixes": r.fixes, "fix": r.fix,
            })
        });
        json!({
            "version": 1,
            "id": self.id, "name": self.name, "request": self.request, "criteria": self.criteria,
            "root": self.root, "codex": session(&self.codex), "claude": session(&self.claude),
            "artifacts": { "analysis": self.analysis, "design": self.design, "flow": self.flow },
            "shared": self.shared,
            "instruction": self.instruction, "max_rework": self.max_rework, "round": self.round,
            "seq": self.seq, "status": self.status.name(), "run": run,
            "note": self.note.as_ref().map(|n| json!({ "key": n.key, "detail": n.detail })),
            "last_implement": self.last_implement, "last_review": self.last_review,
            "apply_unknown": self.apply_unknown, "open_items": self.open_items,
            "briefed": self.briefed, "handled": self.handled, "history": self.history,
        })
    }

    pub fn from_json(v: &Value) -> Option<Job> {
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let session = |v: &Value| Session {
            tab: None,
            pid: v["pid"].as_u64().map(|p| p as u32),
            title: text(&v["title"]),
        };
        let run = v["run"].as_object().and_then(|r| {
            Some(Run {
                id: r.get("id")?.as_str()?.to_owned(),
                step: Step::parse(r.get("step")?.as_str()?)?,
                round: r.get("round")?.as_u64()? as u32,
                sent_at: r.get("sent_at").and_then(Value::as_u64),
                log: r.get("log").and_then(|l| {
                    Some((PathBuf::from(l["path"].as_str()?), l["len"].as_u64()?))
                }),
                saw_busy: r.get("saw_busy").and_then(Value::as_bool).unwrap_or(false),
                quiet_since: None,
                ended: r.get("ended").and_then(Value::as_bool).unwrap_or(false),
                launched: r.get("launched").and_then(Value::as_bool).unwrap_or(false),
                fixes: r.get("fixes").and_then(Value::as_u64).unwrap_or(0) as u32,
                fix: r.get("fix").and_then(Value::as_str).map(str::to_owned),
            })
        });
        let id = text(&v["id"]);
        if !valid_id(&id) {
            return None;
        }
        Some(Job {
            id,
            name: text(&v["name"]),
            request: text(&v["request"]),
            criteria: text(&v["criteria"]),
            root: PathBuf::from(v["root"].as_str()?),
            codex: session(&v["codex"]),
            claude: session(&v["claude"]),
            analysis: text(&v["artifacts"]["analysis"]),
            design: text(&v["artifacts"]["design"]),
            flow: text(&v["artifacts"]["flow"]),
            shared: v["shared"].as_bool().unwrap_or(false),
            instruction: text(&v["instruction"]),
            max_rework: v["max_rework"].as_u64().unwrap_or(MAX_REWORK as u64) as u32,
            round: v["round"].as_u64().unwrap_or(0) as u32,
            seq: v["seq"].as_u64().unwrap_or(0) as u32,
            status: Status::parse(v["status"].as_str().unwrap_or_default()),
            note: NOTES
                .iter()
                .find(|k| v["note"]["key"] == **k)
                .map(|k| note(k, v["note"]["detail"].as_str().unwrap_or_default())),
            run,
            last_implement: v["last_implement"].as_str().map(str::to_owned),
            last_review: v["last_review"].as_str().map(str::to_owned),
            apply_unknown: v["apply_unknown"].as_bool().unwrap_or(false),
            open_items: strings(&v["open_items"]),
            briefed: v["briefed"]
                .as_array()
                .map(|a| a.iter().filter_map(|p| p.as_u64().map(|p| p as u32)).collect())
                .unwrap_or_default(),
            handled: strings(&v["handled"]),
            history: v["history"].as_array().cloned().unwrap_or_default(),
            max_fixes: MAX_FIXES,
        })
    }

    pub fn save(&self) -> Result<(), String> {
        let dir = self.dir();
        let text = serde_json::to_string_pretty(&self.to_json()).map_err(|e| e.to_string())?;
        let part = dir.join(format!("state.json.{}.part", std::process::id()));
        fs::write(&part, text)
            .and_then(|()| fs::rename(&part, dir.join("state.json")))
            .map_err(|e| format!("{}: {e}", dir.display()))
    }
}

/// Jobs saved under `<root>/.ade/`. A job that was running when the app stopped comes back paused:
/// its sessions are checked again on Resume.
pub fn load_all(root: &Path) -> Vec<Job> {
    let Ok(entries) = fs::read_dir(root.join(DIR)) else { return Vec::new() };
    let mut jobs: Vec<Job> = entries
        .flatten()
        .filter_map(|e| {
            let text = fs::read_to_string(e.path().join("state.json")).ok()?;
            let mut job = Job::from_json(&serde_json::from_str(&text).ok()?)?;
            // The folder it was found in is the truth, not the path written inside.
            job.root = root.to_path_buf();
            if job.status == Status::Running {
                job.pause(Status::Paused, "relay.note.restarted", "");
            }
            Some(job)
        })
        .collect();
    jobs.sort_by(|a, b| a.id.cmp(&b.id));
    jobs
}

/// Claude Code's turn ended when a `Stop` record newer than the send names a prompt sent after it.
fn claude_end(done: Option<Done>, sent_at: u64) -> Option<End> {
    let done = done?;
    (done.at > sent_at && done.prompt >= sent_at && !done.waits).then_some(End::Done)
}

/// Codex's turn: whether one started since the send, and how it ended, from the events written to its
/// session record since then. A different record (the session started over) is read from its start.
fn codex_turn(run: &Run, log: Option<&Path>) -> (bool, Option<End>) {
    let Some(log) = log else { return (false, None) };
    let from = match &run.log {
        Some((path, len)) if path == log => *len,
        _ => 0,
    };
    let mut text = String::new();
    let read = fs::File::open(log).and_then(|mut file| {
        std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(from))?;
        std::io::Read::read_to_string(&mut file, &mut text)
    });
    if read.is_err() {
        return (false, None);
    }
    let mut started = false;
    let mut end = None;
    // A line still being written has no newline yet; it is read next time.
    for line in text.split_inclusive('\n').filter(|l| l.ends_with('\n')) {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        if v["type"] != "event_msg" {
            continue;
        }
        match v["payload"]["type"].as_str() {
            Some("task_started" | "turn_started") => {
                started = true;
                end = None;
            }
            Some("task_complete" | "turn_complete") if started => {
                end = Some(end.unwrap_or(End::Done));
            }
            Some("turn_aborted") if started => end = Some(End::Aborted),
            Some("error") if started => {
                let why = v["payload"]["message"].as_str().unwrap_or("error").to_owned();
                end = Some(End::Failed(why));
            }
            _ => {}
        }
    }
    (started, end)
}

fn instruction_of(result: &Value, default: &str) -> String {
    result["instruction"]
        .as_str()
        .filter(|p| !p.trim().is_empty())
        .unwrap_or(default)
        .to_owned()
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .map(|x| x.as_str().map_or_else(|| x.to_string(), str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn findings(result: &Value) -> Vec<String> {
    result["findings"]
        .as_array()
        .map(|a| {
            a.iter()
                .map(|f| format!("{}: {}", f["target"].as_str().unwrap_or("?"), f["change"].as_str().unwrap_or("?")))
                .collect()
        })
        .unwrap_or_default()
}

/// Fills `{{name}}` for the names in `vars` only; other text, unknown names included, stays as written.
/// A line that is a single variable with no value is left out (an optional line such as the brief).
fn render(template: &str, vars: &[(&str, String)]) -> String {
    let mut out = Vec::new();
    for line in template.lines() {
        let lone = vars.iter().find(|(name, _)| line.trim() == format!("{{{{{name}}}}}"));
        if lone.is_some_and(|(_, value)| value.is_empty()) {
            continue;
        }
        let mut text = line.to_owned();
        for (name, value) in vars {
            text = text.replace(&format!("{{{{{name}}}}}"), value);
        }
        out.push(text);
    }
    out.join("\n").trim_end().to_owned()
}

/// Paths of the artifact list entries still planned (not written yet).
fn planned_of(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .filter(|i| i["planned"] == true)
        .filter_map(|i| i["path"].as_str().map(str::to_owned))
        .collect()
}

/// The done-when criteria an analysis stated (`criteria`: text or a list).
fn criteria_of(result: &Value) -> String {
    match &result["criteria"] {
        Value::String(text) => text.trim().to_owned(),
        list => strings(list).join("\n"),
    }
}

/// New IDs include queued jobs because each request claims its directory before it runs.
pub fn next_id(root: &Path) -> String {
    let highest = fs::read_dir(root.join(DIR))
        .map(|dir| {
            dir.flatten()
                .filter_map(|e| e.file_name().to_str()?.strip_prefix("TASK")?.parse::<u64>().ok())
                .max()
                .unwrap_or(0)
        })
        .unwrap_or(0);
    format!("TASK{:03}", highest + 1)
}

pub fn task_name(id: &str) -> String {
    format!("작업 {:03}", id.strip_prefix("TASK").and_then(|n| n.parse::<u64>().ok()).unwrap_or(0))
}

/// An agent session of one kind in the work folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub tab: usize,
    pub pid: u32,
    /// Idle, not asking, ready, and not in a running job.
    pub free: bool,
    /// Never took a turn and was not resumed: nobody's work is in it.
    pub fresh: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Pick {
    One(usize, u32),
    /// None fits: start a new session.
    Launch,
    /// Several fit: the user picks.
    Choose,
}

/// Which session a job takes without asking: a free one that holds nobody's work (fresh, or used only by
/// Relay jobs, `relay_pids`). A session someone works in, such as the user's main one, is never taken.
pub fn auto_pick(candidates: &[Candidate], relay_pids: &[u32]) -> Pick {
    let usable: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| c.free && (c.fresh || relay_pids.contains(&c.pid)))
        .collect();
    match usable.as_slice() {
        [] => Pick::Launch,
        [one] => Pick::One(one.tab, one.pid),
        _ => Pick::Choose,
    }
}

/// Where a project keeps its own step prompts (`<name>.md` for each of `TEMPLATES`).
pub const PROMPTS: &str = ".cozzle/relay";

/// The built-in step prompts. Variables: job, run, round, workdir, request, brief, artifacts,
/// instruction, implementation, previous_review, rework, result.
const TEMPLATES: &[(&str, &str)] = &[
    (
        "analyze",
        "[cozzle relay] job {{job}} · run {{run}} · step analyze · round {{round}}
{{brief}}
{{shared}}
work folder: {{workdir}}
request: {{request}}
write the artifact list (every file you wrote or that the work needs): {{artifacts}}
write instruction for Claude: {{instruction}}
write result: {{result}}
",
    ),
    (
        "implement",
        "[cozzle relay] job {{job}} · run {{run}} · step implement · round {{round}}
{{brief}}
{{shared}}
work folder: {{workdir}}
read again now (they may have changed): the artifact list {{artifacts}} and every file in it
read instruction: {{instruction}}
write result: {{result}}
",
    ),
    (
        "review",
        "[cozzle relay] job {{job}} · run {{run}} · step review · round {{round}}
{{brief}}
{{shared}}
work folder: {{workdir}}
request: {{request}}
read again now (they may have changed): the artifact list {{artifacts}} and every file in it
implementation result: {{implementation}}
{{previous_review}}
write rework instruction if REWORK: {{rework}}
write result: {{result}}
",
    ),
    (
        "rework",
        "[cozzle relay] job {{job}} · run {{run}} · step implement · round {{round}} (rework)
{{brief}}
{{shared}}
work folder: {{workdir}}
read again now (they may have changed): the artifact list {{artifacts}} and every file in it
read rework instruction: {{instruction}}
your last implementation result: {{implementation}}
write result: {{result}}
",
    ),
];

const SHARED_TEMPLATES: &[(&str, &str)] = &[
    ("analyze", "[cozzle relay] job {{job}} · run {{run}} · step analyze · round {{round}}
{{brief}}
{{shared}}
request: {{request}}
artifact list: {{artifacts}}
write instruction for Claude: {{instruction}}
write result: {{result}}
"),
    ("implement", "[cozzle relay] job {{job}} · run {{run}} · step implement · round {{round}}
{{brief}}
{{shared}}
read instruction: {{instruction}}
artifact list: {{artifacts}}
write result: {{result}}
"),
    ("review", "[cozzle relay] job {{job}} · run {{run}} · step review · round {{round}}
{{brief}}
{{shared}}
request: {{request}}
implementation result: {{implementation}}
artifact list: {{artifacts}}
{{previous_review}}
write rework instruction if REWORK: {{rework}}
write result: {{result}}
"),
    ("rework", "[cozzle relay] job {{job}} · run {{run}} · step implement · round {{round}} (rework)
{{brief}}
{{shared}}
read rework instruction: {{instruction}}
your last implementation result: {{implementation}}
artifact list: {{artifacts}}
write result: {{result}}
"),
];

const SHARED_CODEX_BRIEF: &str = r#"# Relay brief: Codex

The worktree's fixed prompt defines this job's analysis and review. At every step, read SHARED.md and only the current files relevant to the request under its resource paths. Do not move shared files. Keep artifacts.json current when outputs appear. Relay sends the next step; do not message Claude directly. Write the result JSON last.

Analysis: write an instruction file for Claude and a result with the run id, step `analyze`, status `done` or `blocked`, and a reason if blocked. The artifact list may be empty. No separate completion-criteria field or mandatory document creation is required.

Review: write a result with the run id, step `review`, and verdict `PASS`, `REWORK`, or `BLOCKED`. BLOCKED needs a reason. REWORK needs a rework instruction file and at least one finding with nonempty `evidence`, `target`, `change`, and `check`. Follow the configured review prompt when deciding the verdict.
"#;

const SHARED_CLAUDE_BRIEF: &str = r#"# Relay brief: Claude Code

Follow the worktree's fixed implementation or rework prompt. At every step, read SHARED.md, the instruction, and only the current files relevant to the request under its resource paths. Do not move shared files. Keep artifacts.json current when outputs appear. Relay sends the next step; do not message Codex directly. Write the result JSON last.

Report the run id, step `implement`, status `done`, `partial`, or `blocked`, `changes`, `verification` (a list of `{"check": "...", "result": "pass" | "fail" | "not_run"}`), `open_items`, and `apply.status` (`applied`, `not_applied`, `failed`, `unknown`, or `none`). BLOCKED needs a reason. `done` needs a check that passed and none that failed. Record only checks and external applies that really occurred.
"#;

const CODEX_BRIEF: &str = r#"# Relay brief: Codex

You and a Claude Code session share this work folder. cozzle passes the job between you in a fixed
order; you only analyze and review. Do not message the other session; cozzle sends the next step. Each
message names the job, run id, step and the paths to read and write. Follow this repository's own rules (AGENTS.md, CLAUDE.md and the rules they point to) for where
documents go, their format, gates and language. Read only what the step needs; do not re-read the
whole project each run.

## Step analyze
- Read the request file. Write or update the pre-analysis, design and flow documents where the project's
  rules put them. If they already exist, check they are current and update only what changed.
- When the request gives no done-when criteria, derive checkable ones from the request; put them in
  the instruction and list them in the result's "criteria".
- Write the artifact list at the path the message gives: a JSON array of
  {"path": "<absolute path>", "kind": "analysis" | "design" | "flow" | "other", "note": "<what it is>"}
  with every file you wrote or that the implementation must use, so nothing is handed over by copy.
  The documents (analysis, design, flow) must exist when you finish. List the files the implementation
  is to create too, with "planned": true.
- Write the instruction for Claude at the path the message gives: what to change, which documents to
  follow, how to verify, what to record. Claude does the development, applying and committing.
- Then write the result JSON.

## Step review
- Read the artifact list and every file in it again, then review them and the implementation result
  against the done-when criteria (the request's, or the ones your analysis stated).
  Check the evidence (external apply responses, read-back, commits, checks) the result points to.
- Verdict: PASS (criteria met), REWORK (concrete fixes needed), or BLOCKED (cannot go on; say why).
- For REWORK, write the rework instruction at the path the message gives. Each finding has the
  evidence, the target, the change and the check that proves it. Do not invent problems without
  evidence and do not repeat items your previous review already saw resolved.
- Then write the result JSON.

## Result JSON (write it last, at the "write result" path)
analyze:
{"run_id": "<run id>", "step": "analyze", "status": "done" | "blocked", "reason": "<if blocked>",
 "artifacts": {"analysis": "<path>", "design": "<path>", "flow": "<path>"},
 "criteria": ["<done-when criterion>"], "instruction": "<instruction path>", "summary": "<one paragraph>"}
review:
{"run_id": "<run id>", "step": "review", "verdict": "PASS" | "REWORK" | "BLOCKED", "reason": "<if BLOCKED>",
 "findings": [{"evidence": "...", "target": "...", "change": "...", "check": "..."}],
 "instruction": "<rework instruction path, if REWORK>", "summary": "<one paragraph>"}
Paths are relative to the work folder. Copy the run id exactly. Do not write the result before the work
is finished.
"#;

const CLAUDE_BRIEF: &str = r#"# Relay brief: Claude Code

You and a Codex session share this work folder. cozzle passes the job between you in a fixed order;
you implement. Do not message the other session; cozzle sends the next step. Each message names the
job, run id, round (0 is the first implementation, 1 and up are
rework) and the instruction to follow. Follow this repository's own rules (AGENTS.md, CLAUDE.md and the
rules they point to) for permissions, commits and records. Use the MCP servers and permissions this
session already has. Read only what the instruction needs.

## Step implement
0. Read the artifact list the message names and every file in it again: the other session may have
   changed them since you last read them.
1. Read the current implementation the instruction concerns (for example through the project's MCP
   servers) and check the responses.
2. Look up connected systems the instruction names, when needed, and check the responses.
3. Make the change. When a change is applied to an external system through an MCP server, keep the
   call's response and check the real state afterwards.
4. Run the checks the instruction and the project require. Commit within the job's scope when the
   project's rules allow it.
5. Update the pre-analysis, design and flow documents to match what was really built, and add any new
   file to the artifact list. Set "planned" to false on each planned file you wrote; leave it true on
   any you did not, and then report "partial", not "done", with those files in open_items.
6. Write the result JSON.

Report "done" only when a check you ran passed and none failed.
Record a repository commit and an external apply separately. Never record a check you did not run, or
an apply that failed or that you could not confirm, as a success. If you cannot go on, say so with
status "blocked" and a reason.

## Result JSON (write it last, at the "write result" path)
{"run_id": "<run id>", "step": "implement", "status": "done" | "partial" | "blocked", "reason": "<if blocked>",
 "changes": ["<object or file changed>"],
 "artifacts": {"analysis": "<path>", "design": "<path>", "flow": "<path>"},
 "apply": {"status": "applied" | "not_applied" | "failed" | "unknown" | "none", "evidence": "<response, read-back>"},
 "verification": [{"check": "...", "result": "pass" | "fail" | "not_run", "detail": "..."}],
 "commits": ["<sha> <subject>"],
 "open_items": ["..."], "summary": "<one paragraph>"}
Paths are relative to the work folder. Copy the run id exactly. Do not write the result before the work
is finished.
"#;

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture {
        job: Job,
        rollout: PathBuf,
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-relay-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    const CODEX_PID: u32 = 100;
    const CLAUDE_PID: u32 = 200;

    fn fixture(name: &str, max: u32) -> Fixture {
        let root = temp_dir(name);
        let rollout = root.join("rollout-test.jsonl");
        fs::write(&rollout, "{\"type\":\"session_meta\"}\n").unwrap();
        let session = |pid, title: &str| Session { tab: Some(pid as usize), pid: Some(pid), title: title.into() };
        let mut job = Job::new(
            "SR_TEST_001",
            "fake job",
            "add a button",
            "button shows",
            root,
            session(CODEX_PID, "codex"),
            session(CLAUDE_PID, "claude"),
            ["", "", ""],
            max,
        );
        job.start().unwrap();
        // The pause paths below are what a run reaches once its corrections are used up.
        job.max_fixes = 0;
        Fixture { job, rollout }
    }

    impl Fixture {
        fn codex(&self, busy: bool) -> Seen {
            Seen { pid: Some(CODEX_PID), busy, log: Some(self.rollout.clone()), ..Seen::default() }
        }
        fn claude_seen(&self, busy: bool, done: Option<Done>) -> Seen {
            Seen { pid: Some(CLAUDE_PID), busy, done, ..Seen::default() }
        }
        fn key(&self) -> &'static str {
            self.job.note.as_ref().map_or("", |n| n.key)
        }
        fn run(&self) -> Run {
            self.job.run.clone().unwrap()
        }
        fn codex_event(&self, kind: &str) {
            let mut text = fs::read_to_string(&self.rollout).unwrap();
            text.push_str(&format!("{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"{kind}\"}}}}\n"));
            fs::write(&self.rollout, text).unwrap();
        }
        fn write(&self, rel: &str, text: &str) {
            let path = self.job.abs(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        /// Codex's artifact list naming one document it wrote.
        fn manifest(&self) {
            self.write("docs/design.md", "# design");
            let doc = self.job.abs("docs/design.md");
            self.write(&self.job.manifest_path(), &json!([{"path": doc, "kind": "design", "note": "d"}]).to_string());
        }
        fn result(&self, value: Value) {
            let run = self.run();
            self.write(&self.job.result_path(&run.id), &value.to_string());
        }
        /// Sends the current Codex step and returns its message.
        fn send_codex(&mut self, now: u64) -> String {
            let (codex, claude) = (self.codex(false), self.claude_seen(false, None));
            let send = self.job.tick(&codex, &claude, now).expect("a message to Codex");
            assert_eq!(send.role, Role::Codex);
            send.text
        }
        /// Runs a Codex turn to its end: started, (result written by `write`), complete.
        fn finish_codex(&mut self, now: u64, write: impl FnOnce(&Self)) {
            self.codex_event("task_started");
            write(self);
            self.codex_event("task_complete");
            let (codex, claude) = (self.codex(false), self.claude_seen(false, None));
            assert_eq!(self.job.tick(&codex, &claude, now), None);
        }
        fn analyze_ok(&mut self, now: u64) {
            self.send_codex(now);
            self.finish_codex(now + 1000, |f| {
                let run = f.run();
                f.write(&f.job.run_path(&run.id, ".instruction.md"), "do it");
                f.manifest();
                f.result(json!({"run_id": run.id, "step": "analyze", "status": "done"}));
            });
        }
        fn implement_ok(&mut self, now: u64, apply: &str) {
            let send = self.job.tick(&self.codex(false), &self.claude_seen(false, None), now).unwrap();
            assert_eq!(send.role, Role::Claude);
            let run = self.run();
            self.result(json!({"run_id": run.id, "step": "implement", "status": "done", "changes": ["a"],
                "apply": {"status": apply}, "verification": [{"check": "k", "result": "pass"}], "open_items": []}));
            let done = Done { at: now + 500, prompt: now + 10, waits: false };
            assert_eq!(self.job.tick(&self.codex(false), &self.claude_seen(false, Some(done)), now + 600), None);
        }
        fn review(&mut self, now: u64, verdict: &str) {
            self.send_codex(now);
            self.finish_codex(now + 1000, |f| {
                let run = f.run();
                let mut v = json!({"run_id": run.id, "step": "review", "verdict": verdict});
                if verdict == "REWORK" {
                    f.write(&f.job.run_path(&run.id, ".rework.md"), "fix it");
                    v["findings"] = json!([{"evidence": "e", "target": "t", "change": "c", "check": "k"}]);
                }
                if verdict == "BLOCKED" {
                    v["reason"] = json!("no access");
                }
                f.result(v);
            });
        }
    }

    #[test]
    fn analyze_implement_review_pass() {
        let mut f = fixture("pass", 3);
        assert!(f.job.root.join(".ade/.gitignore").exists());
        let first = f.send_codex(1_000);
        assert!(first.contains("brief-codex.md") && first.contains("step analyze"));
        f.finish_codex(2_000, |f| {
            let run = f.run();
            f.write(&f.job.run_path(&run.id, ".instruction.md"), "do it");
                f.manifest();
            f.write("docs/analysis.html", "<html>");
            f.result(json!({"run_id": run.id, "step": "analyze", "status": "done",
                "artifacts": {"analysis": "docs/analysis.html"}}));
        });
        assert_eq!(f.job.analysis, "docs/analysis.html");
        assert_eq!(f.run().step, Step::Implement);
        f.implement_ok(3_000, "applied");
        assert_eq!(f.run().step, Step::Review);
        let review = f.send_codex(5_000);
        // The same Codex process got its brief already: later messages stay short.
        assert!(!review.contains("brief"));
        assert!(review.contains("implementation result"));
        f.finish_codex(6_000, |f| {
            let run = f.run();
            f.result(json!({"run_id": run.id, "step": "review", "verdict": "PASS"}));
        });
        assert_eq!(f.job.status, Status::Passed);
        assert_eq!(f.job.history.len(), 3);
        // Saved and loaded back the same.
        f.job.save().unwrap();
        let loaded = load_all(&f.job.root);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].status, Status::Passed);
        assert_eq!(loaded[0].history, f.job.history);
    }

    #[test]
    fn rework_runs_claude_again_with_the_review_instruction() {
        let mut f = fixture("rework", 3);
        f.analyze_ok(1_000);
        f.implement_ok(3_000, "applied");
        f.review(5_000, "REWORK");
        let run = f.run();
        assert_eq!((run.step, run.round, f.job.round), (Step::Implement, 1, 1));
        assert!(f.job.instruction.ends_with(".rework.md"));
        let send = f.job.tick(&f.codex(false), &f.claude_seen(false, None), 8_000).unwrap();
        assert!(send.text.contains("round 1 (rework)") && send.text.contains(".rework.md"));
        assert_eq!(f.job.open_items, vec!["t: c".to_owned()]);
    }

    #[test]
    fn blocked_review_pauses_and_resume_sends_the_step_again() {
        let mut f = fixture("blocked", 3);
        f.analyze_ok(1_000);
        f.implement_ok(3_000, "applied");
        f.review(5_000, "BLOCKED");
        assert_eq!(f.job.status, Status::Blocked);
        assert_eq!(f.job.note, Some(note("relay.note.blocked", "no access")));
        assert_eq!(f.job.tick(&f.codex(false), &f.claude_seen(false, None), 9_000), None);
        let before = f.run().id;
        assert!(f.job.resume());
        let run = f.run();
        assert_eq!(run.step, Step::Review);
        assert_ne!(run.id, before);
    }

    #[test]
    fn rework_limit_stops_with_open_items() {
        let mut f = fixture("limit", 1);
        f.analyze_ok(1_000);
        f.implement_ok(3_000, "applied");
        f.review(5_000, "REWORK");
        f.implement_ok(8_000, "applied");
        f.review(10_000, "REWORK");
        assert_eq!(f.job.status, Status::Stopped);
        assert!(f.job.run.is_none());
        assert!(!f.job.open_items.is_empty());
        assert!(!f.job.resume());
    }

    #[test]
    fn unknown_apply_state_waits_for_the_user_before_rework() {
        let mut f = fixture("unknown", 3);
        f.analyze_ok(1_000);
        f.implement_ok(3_000, "unknown");
        f.review(5_000, "REWORK");
        assert_eq!(f.job.status, Status::Paused);
        assert_eq!(f.job.tick(&f.codex(false), &f.claude_seen(false, None), 9_000), None);
        assert!(f.job.resume());
        assert!(f.job.tick(&f.codex(false), &f.claude_seen(false, None), 9_500).is_some());
    }

    #[test]
    fn one_completion_moves_the_job_once() {
        let mut f = fixture("dup", 3);
        f.analyze_ok(1_000);
        let send = f.job.tick(&f.codex(false), &f.claude_seen(false, None), 3_000).unwrap();
        assert_eq!(send.role, Role::Claude);
        let run = f.run();
        f.result(json!({"run_id": run.id, "step": "implement", "status": "done", "changes": [],
            "apply": {"status": "none"}, "verification": [{"check": "k", "result": "pass"}], "open_items": []}));
        let done = Some(Done { at: 3_500, prompt: 3_010, waits: false });
        f.job.tick(&f.codex(false), &f.claude_seen(false, done), 3_600);
        let review = f.run().id;
        // The same Stop record seen again, and again: no second send to Claude, one review queued.
        for now in [3_700, 3_800] {
            let send = f.job.tick(&f.codex(true), &f.claude_seen(false, done), now);
            assert_eq!(send, None);
        }
        assert_eq!(f.run().id, review);
        assert_eq!(f.job.history.len(), 2);
    }

    #[test]
    fn an_old_turn_or_old_result_is_not_taken() {
        let mut f = fixture("stale", 3);
        f.analyze_ok(1_000);
        f.job.tick(&f.codex(false), &f.claude_seen(false, None), 3_000).unwrap();
        // A Stop record from before the send, or led by an older prompt, is not this run's end.
        for done in [Done { at: 2_000, prompt: 1_500, waits: false }, Done { at: 3_500, prompt: 2_900, waits: false }] {
            f.job.tick(&f.codex(false), &f.claude_seen(true, Some(done)), 3_600);
            assert_eq!(f.job.status, Status::Running);
            assert_eq!(f.run().step, Step::Implement);
        }
        // Waiting on background agents is not the end either.
        let waits = Done { at: 3_700, prompt: 3_010, waits: true };
        f.job.tick(&f.codex(false), &f.claude_seen(true, Some(waits)), 3_800);
        assert_eq!(f.run().step, Step::Implement);
        // A result with an earlier run's id is refused even after a real end.
        f.result(json!({"run_id": "01-analyze-r0-0000", "step": "implement", "status": "done",
            "changes": [], "apply": {"status": "none"}, "verification": [], "open_items": []}));
        let done = Some(Done { at: 4_000, prompt: 3_010, waits: false });
        f.job.tick(&f.codex(false), &f.claude_seen(false, done), 4_100);
        assert_eq!(f.job.status, Status::Paused);
        assert_eq!(f.key(), "relay.note.result_run");
    }

    #[test]
    fn codex_events_before_the_send_do_not_count() {
        let mut f = fixture("codex-old", 3);
        f.codex_event("task_started");
        f.codex_event("task_complete");
        f.send_codex(1_000);
        let (codex, claude) = (f.codex(false), f.claude_seen(false, None));
        f.job.tick(&codex, &claude, 1_500);
        assert_eq!(f.job.status, Status::Running);
        assert!(!f.run().ended);
        // A turn Codex started is working even when its screen is quiet, until its own end event.
        f.codex_event("task_started");
        f.job.tick(&f.codex(false), &f.claude_seen(false, None), 1_000 + NO_START_MS + QUIET_END_MS);
        assert_eq!(f.job.status, Status::Running);
    }

    #[test]
    fn missing_or_broken_results_pause_and_resume_checks_again() {
        let mut f = fixture("broken", 3);
        f.send_codex(1_000);
        f.finish_codex(2_000, |_| {});
        assert_eq!(f.key(), "relay.note.result_missing");
        assert!(f.run().ended);
        let run = f.run();
        f.write(&f.job.result_path(&run.id), "{not json");
        assert!(f.job.resume());
        f.job.tick(&f.codex(false), &f.claude_seen(false, None), 3_000);
        assert_eq!(f.key(), "relay.note.result_json");
        // The user had the agent fix the result: Resume moves on without sending the step again.
        f.write(&f.job.run_path(&run.id, ".instruction.md"), "do it");
                f.manifest();
        f.result(json!({"run_id": run.id, "step": "analyze", "status": "done"}));
        assert!(f.job.resume());
        assert_eq!(f.job.tick(&f.codex(false), &f.claude_seen(false, None), 4_000), None);
        assert_eq!(f.run().step, Step::Implement);
    }

    #[test]
    fn the_artifact_list_keeps_documents_planned_and_built_files_apart() {
        let mut f = fixture("manifest", 3);
        let list = |f: &Fixture, sum_planned: bool| {
            f.write("docs/design.md", "# design");
            let (doc, sum) = (f.job.abs("docs/design.md"), f.job.abs("sum.js"));
            f.write(&f.job.manifest_path(), &json!([
                {"path": doc, "kind": "design"},
                {"path": sum, "kind": "other", "planned": sum_planned},
            ]).to_string());
        };
        // A document cannot be planned: it must exist when the analysis finishes.
        f.send_codex(1_000);
        f.finish_codex(2_000, |f| {
            let run = f.run();
            f.write(&f.job.run_path(&run.id, ".instruction.md"), "do it");
            let doc = f.job.abs("docs/flow.md");
            f.write(&f.job.manifest_path(), &json!([{"path": doc, "kind": "flow", "planned": true}]).to_string());
            f.result(json!({"run_id": run.id, "step": "analyze", "status": "done"}));
        });
        assert!(f.job.note.as_ref().unwrap().detail.contains("document cannot be planned"));
        // A file the implementation is to write may be planned.
        list(&f, true);
        assert!(f.job.resume());
        f.job.tick(&f.codex(false), &f.claude_seen(false, None), 2_100);
        assert_eq!(f.run().step, Step::Implement);
        f.job.tick(&f.codex(false), &f.claude_seen(false, None), 3_000).unwrap();
        let run = f.run();
        let implement = |f: &Fixture, status: &str, verification: Value| {
            f.result(json!({"run_id": run.id, "step": "implement", "status": status, "changes": ["sum.js"],
                "apply": {"status": "none"}, "verification": verification, "open_items": []}));
        };
        let done = Done { at: 3_500, prompt: 3_010, waits: false };
        let mut try_tick = |f: &mut Fixture, now| {
            f.job.resume();
            f.job.tick(&f.codex(false), &f.claude_seen(false, Some(done)), now);
        };
        // Done while the file is still planned (not written): refused.
        implement(&f, "done", json!([{"check": "node", "result": "pass"}]));
        try_tick(&mut f, 3_600);
        assert!(f.job.note.as_ref().unwrap().detail.contains("planned files not written yet"));
        // Written and no longer planned, but nothing checked: refused.
        f.write("sum.js", "module.exports = a => a.reduce((s, x) => s + x, 0);");
        list(&f, false);
        implement(&f, "done", json!([]));
        try_tick(&mut f, 3_700);
        assert!(f.job.note.as_ref().unwrap().detail.contains("verification"));
        // A partial implementation keeps the unwritten file planned and open.
        fs::remove_file(f.job.abs("sum.js")).unwrap();
        list(&f, true);
        implement(&f, "partial", json!([]));
        try_tick(&mut f, 3_800);
        assert_eq!(f.run().step, Step::Review);
        assert!(f.job.open_items.iter().any(|i| i.starts_with("planned: ") && i.ends_with("sum.js")));
        // A review cannot pass while a planned file is not written.
        f.send_codex(4_000);
        f.finish_codex(5_000, |f| {
            let run = f.run();
            f.result(json!({"run_id": run.id, "step": "review", "verdict": "PASS"}));
        });
        assert_eq!((f.job.status, f.key()), (Status::Paused, "relay.note.result_invalid"));
        assert!(f.job.note.as_ref().unwrap().detail.contains("planned files not written yet"));
    }

    #[test]
    fn rework_without_complete_findings_is_refused() {
        let mut f = fixture("findings", 3);
        f.analyze_ok(1_000);
        f.implement_ok(3_000, "applied");
        f.send_codex(5_000);
        f.finish_codex(6_000, |f| {
            let run = f.run();
            f.write(&f.job.run_path(&run.id, ".rework.md"), "fix it");
            f.result(json!({"run_id": run.id, "step": "review", "verdict": "REWORK",
                "findings": [{"target": "t", "change": "c"}]}));
        });
        assert_eq!(f.job.status, Status::Paused);
        assert_eq!(f.key(), "relay.note.result_invalid");
        assert!(f.job.note.as_ref().unwrap().detail.contains("findings"));
    }

    #[test]
    fn asking_failing_and_vanishing_sessions_are_not_success() {
        let mut f = fixture("waits", 3);
        f.send_codex(1_000);
        let asking = Seen { asking: Some("Codex wants to edit 2 files".into()), ..f.codex(false) };
        f.job.tick(&asking, &f.claude_seen(false, None), 1_500);
        assert_eq!(f.job.status, Status::Running);
        assert_eq!(f.key(), "relay.note.asking");
        f.codex_event("task_started");
        f.codex_event("error");
        f.job.tick(&f.codex(false), &f.claude_seen(false, None), 2_000);
        assert_eq!(f.job.status, Status::Paused);
        assert_eq!(f.key(), "relay.note.failed");

        let mut g = fixture("aborted", 3);
        g.send_codex(1_000);
        g.codex_event("task_started");
        g.codex_event("turn_aborted");
        g.job.tick(&g.codex(false), &g.claude_seen(false, None), 2_000);
        assert_eq!(g.key(), "relay.note.interrupted");

        let mut h = fixture("gone", 3);
        h.send_codex(1_000);
        let gone = Seen { pid: None, ..h.codex(false) };
        h.job.tick(&gone, &h.claude_seen(false, None), 2_000);
        assert_eq!(h.job.status, Status::Paused);

        // Claude worked, then went quiet with no Stop record (Esc): paused, not success.
        let mut k = fixture("quiet", 3);
        k.analyze_ok(1_000);
        k.job.tick(&k.codex(false), &k.claude_seen(false, None), 3_000).unwrap();
        k.job.tick(&k.codex(false), &k.claude_seen(true, None), 4_000);
        k.job.tick(&k.codex(false), &k.claude_seen(false, None), 5_000);
        assert_eq!(k.job.status, Status::Running);
        k.job.tick(&k.codex(false), &k.claude_seen(false, None), 5_000 + QUIET_END_MS);
        assert_eq!(k.key(), "relay.note.no_end");
    }

    #[test]
    fn a_busy_session_gets_nothing_and_stop_blocks_sends() {
        let mut f = fixture("busy", 3);
        assert_eq!(f.job.tick(&f.codex(true), &f.claude_seen(false, None), 1_000), None);
        assert!(f.run().sent_at.is_none());
        f.job.stop();
        assert_eq!(f.job.tick(&f.codex(false), &f.claude_seen(false, None), 2_000), None);
        assert!(f.run().sent_at.is_none());
        assert!(f.job.resume());
        assert!(f.job.tick(&f.codex(false), &f.claude_seen(false, None), 3_000).is_some());
        // Stopped mid-turn: the turn is not cancelled; Resume picks up its end without sending again.
        f.job.stop();
        f.finish_codex(4_000, |f| {
            let run = f.run();
            f.write(&f.job.run_path(&run.id, ".instruction.md"), "do it");
                f.manifest();
            f.result(json!({"run_id": run.id, "step": "analyze", "status": "done"}));
        });
        assert_eq!(f.run().step, Step::Analyze);
        assert!(f.job.resume());
        assert_eq!(f.job.tick(&f.codex(false), &f.claude_seen(false, None), 5_000), None);
        assert_eq!(f.run().step, Step::Implement);
    }

    #[test]
    fn a_restart_pauses_running_jobs_and_rebinds_by_process() {
        let mut f = fixture("restart", 3);
        f.send_codex(1_000);
        f.job.save().unwrap();
        let mut loaded = load_all(&f.job.root).pop().unwrap();
        assert_eq!(loaded.status, Status::Paused);
        assert_eq!(loaded.run, f.job.run.clone().map(|r| Run { quiet_since: None, ..r }));
        assert_eq!(loaded.codex.tab, None);
        // New tab ids after the restart; the Codex process is found, the Claude one is not.
        assert!(!loaded.rebind(&[(7, Some(CODEX_PID)), (8, Some(999))]));
        assert_eq!((loaded.codex.tab, loaded.claude.tab), (Some(7), None));
        assert!(loaded.rebind(&[(7, Some(CODEX_PID)), (9, Some(CLAUDE_PID))]));
        assert!(loaded.resume());
        // The run sent before the restart is watched, not sent again.
        assert_eq!(loaded.tick(&f.codex(false), &f.claude_seen(false, None), 1_500), None);
    }

    #[test]
    fn every_note_has_its_text() {
        let en: Value = serde_json::from_str(include_str!("../locales/en.json")).unwrap();
        for key in NOTES {
            assert!(en[*key].is_string(), "{key} missing in locales/en.json");
        }
    }

    #[test]
    fn start_checks_the_form() {
        let root = temp_dir("form");
        let s = |pid| Session { tab: None, pid: Some(pid), title: String::new() };
        let job = |id: &str, a, b| Job::new(id, "", "req", "", root.clone(), s(a), s(b), ["", "", ""], 3);
        assert!(job("../x", 1, 2).start().is_err());
        assert!(job("ok", 1, 1).start().is_err());
        assert!(job("ok", 1, 2).start().is_ok());
        assert!(job("ok", 1, 2).start().is_err(), "an existing job is not overwritten");
        assert!(valid_id("20261201_CSR_001") && !valid_id(".hidden") && !valid_id("a/b"));
    }

    #[test]
    fn ids_and_names_need_no_input() {
        let root = temp_dir("ids");
        assert_eq!(next_id(&root), "TASK001");
        for dir in ["R-001", "SR001", "TASK001", "TASK007", "TASKx"] {
            fs::create_dir_all(root.join(DIR).join(dir)).unwrap();
        }
        assert_eq!(next_id(&root), "TASK008");
        assert_eq!(task_name(&next_id(&root)), "작업 008");
        fs::create_dir_all(root.join(DIR).join("TASK999")).unwrap();
        assert_eq!(next_id(&root), "TASK1000");
        assert_eq!(task_name(&next_id(&root)), "작업 1000");
        assert!(valid_id(&next_id(&root)));
    }

    #[test]
    fn shared_settings_preserve_external_notes_and_refuse_stale_writes() {
        let root = temp_dir("shared");
        let (raw, mut config) = read_shared(&root).unwrap();
        assert!(raw.is_empty());
        ensure_prompt_files(&root, &config).unwrap();
        config["resources"] = json!([{"path": ".ade/prompts", "purpose": "Pre-analysis context"}]);
        let saved = write_shared(&root, &raw, &config).unwrap();
        assert!(saved.contains(".ade/prompts"));
        let path = root.join(SHARED);
        fs::write(&path, format!("{saved}\nExternal note\n")).unwrap();
        assert!(write_shared(&root, &saved, &config).is_err());
        let (current, mut updated) = read_shared(&root).unwrap();
        updated["resources"][0]["path"] = json!(".ade/prompts/review.md");
        assert!(write_shared(&root, &current, &updated).unwrap().contains("External note"));
        assert!(resource_path(&root, ".ade/prompts").unwrap().is_dir());
        assert!(resource_path(&root, "/").is_err());
    }

    #[test]
    fn older_shared_resources_become_one_list() {
        let root = temp_dir("shared-old");
        let old = json!({
            "version": 1,
            "resources": {
                "analysis": {"path": "docs/a.md", "purpose": "Pre-analysis context"},
                "design": {"path": "", "purpose": "Design context"},
                "flow": {"path": "docs/f.md", "purpose": "Flow context"},
                "other": [{"path": "spec", "purpose": "API spec"}]
            },
            "prompts": {}
        });
        fs::write(root.join(SHARED), format!("# notes\n\n```json\n{old}\n```\n")).unwrap();
        let (_, config) = read_shared(&root).unwrap();
        let paths: Vec<_> = config["resources"].as_array().unwrap().iter().map(|r| r["path"].as_str().unwrap()).collect();
        assert_eq!(paths, ["docs/a.md", "docs/f.md", "spec"]);
    }

    #[test]
    fn a_queued_request_survives_reload_without_starting() {
        let root = temp_dir("queued");
        let s = |tab, pid| Session { tab: Some(tab), pid: Some(pid), title: String::new() };
        let mut job = Job::new("TASK001", "작업 001", "next request", "", root.clone(), s(1, 41), s(2, 42), ["", "", ""], 3);
        job.queue_request().unwrap();
        assert_eq!(job.status, Status::Queued);
        assert!(job.run.as_ref().unwrap().sent_at.is_none());
        let mut loaded = load_all(&root).pop().unwrap();
        assert_eq!(loaded.status, Status::Queued);
        assert_eq!(next_id(&root), "TASK002");
        loaded.activate(s(3, 41), s(4, 42)).unwrap();
        assert_eq!(loaded.status, Status::Running);
        assert_eq!(loaded.codex.tab, Some(3));
    }

    #[test]
    fn a_queued_request_says_which_job_holds_the_worktree_until_it_stops() {
        let root = temp_dir("queued-behind");
        let s = |pid| Session { tab: None, pid: Some(pid), title: String::new() };
        let mut held = Job::new("SR002", "old", "old request", "", root.clone(), s(41), s(42), ["", "", ""], 3);
        held.start().unwrap();
        held.pause(Status::Paused, "relay.note.no_start", "");
        let mut job = Job::new("TASK001", "작업 001", "next", "", root, s(41), s(42), ["", "", ""], 3);
        job.queue_request().unwrap();
        assert!(held.holds_worktree());
        assert!(job.wait_behind(&held, "paused"));
        assert!(!job.wait_behind(&held, "paused"), "the same reason is not saved again");
        assert_eq!(job.note, Some(note("relay.note.queued", "SR002 · paused")));
        assert_eq!(job.status, Status::Queued);
        held.stop();
        assert!(!held.holds_worktree(), "a stopped job lets the queue go on");
        job.pause(Status::Paused, "relay.note.pick", "Claude Code");
        assert!(job.requeue(), "a job that never sent goes back to the queue on Resume");
        assert_eq!((job.status, job.note.clone()), (Status::Queued, None));
        assert!(!held.requeue(), "only a paused job that never sent is queued again");
    }

    #[test]
    fn a_refused_result_goes_back_to_the_agent_once_then_pauses() {
        let mut f = fixture("fix", 3);
        f.job.max_fixes = 1;
        f.send_codex(1_000);
        f.finish_codex(2_000, |_| {});
        assert_eq!((f.job.status, f.key()), (Status::Running, "relay.note.fixing"));
        let run = f.run();
        let text = f.send_codex(3_000);
        assert!(text.contains("refused (result_missing)") && text.contains(&run.id), "{text}");
        assert_eq!(f.run().id, run.id);
        f.finish_codex(4_000, |_| {});
        assert_eq!((f.job.status, f.key()), (Status::Paused, "relay.note.result_missing"));
    }

    #[test]
    fn verification_accepts_pass_or_passed_and_refuses_any_failure() {
        assert!(verified(&["pass"]));
        assert!(verified(&["passed", "not_run"]));
        assert!(!verified(&["not_run"]));
        assert!(!verified(&["passed", "failed"]));
        assert!(!verified(&[]));
    }

    #[test]
    fn removing_a_shared_job_keeps_the_others() {
        let root = temp_dir("remove-shared");
        let mut config = default_shared();
        config["jobs"] = json!({"TASK001": {"status": "stopped"}, "TASK002": {"status": "queued"}});
        write_shared(&root, "", &config).unwrap();
        remove_shared_job(&root, "TASK001").unwrap();
        let (_, after) = read_shared(&root).unwrap();
        assert!(after["jobs"].get("TASK001").is_none());
        assert_eq!(after["jobs"]["TASK002"]["status"], "queued");
        // Unknown job: no write, no error.
        let (before, _) = read_shared(&root).unwrap();
        remove_shared_job(&root, "TASK009").unwrap();
        assert_eq!(read_shared(&root).unwrap().0, before);
    }

    #[test]
    fn shared_job_needs_no_separate_criteria_or_documents() {
        let root = temp_dir("shared-no-criteria");
        let (_, config) = read_shared(&root).unwrap();
        ensure_prompt_files(&root, &config).unwrap();
        write_shared(&root, "", &config).unwrap();
        let rollout = root.join("rollout.jsonl");
        fs::write(&rollout, "").unwrap();
        let session = |tab, pid| Session { tab: Some(tab), pid: Some(pid), title: String::new() };
        let mut job = Job::new("TASK001", "작업 001", "pass a greeting", "", root, session(1, 41), session(2, 42), ["", "", ""], 3);
        job.shared = true;
        job.start().unwrap();
        assert_eq!(fs::read_to_string(job.manifest_path()).unwrap().trim(), "[]");
        let codex = Seen { pid: Some(41), log: Some(rollout.clone()), ..Seen::default() };
        let claude = Seen { pid: Some(42), ..Seen::default() };
        assert!(job.tick(&codex, &claude, 1_000).unwrap().text.contains("SHARED.md"));
        let run = job.run.as_ref().unwrap().id.clone();
        fs::write(job.run_path(&run, ".instruction.md"), "append a greeting").unwrap();
        fs::write(job.result_path(&run), json!({"run_id":run,"step":"analyze","status":"done"}).to_string()).unwrap();
        fs::write(&rollout, "{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_started\"}}\n{\"type\":\"event_msg\",\"payload\":{\"type\":\"task_complete\"}}\n").unwrap();
        job.tick(&codex, &claude, 2_000);
        assert_eq!(job.run.as_ref().unwrap().step, Step::Implement);
        assert!(job.criteria.is_empty());
    }

    #[test]
    fn auto_pick_takes_only_free_sessions_nobody_works_in() {
        let c = |tab, free, fresh| Candidate { tab, pid: tab as u32 * 10, free, fresh };
        assert_eq!(auto_pick(&[], &[]), Pick::Launch);
        assert_eq!(auto_pick(&[c(1, true, true)], &[]), Pick::One(1, 10));
        // The user's own session (took turns) or a busy one is not taken: a new session starts instead.
        assert_eq!(auto_pick(&[c(1, true, false), c(2, false, true)], &[]), Pick::Launch);
        // A session an earlier Relay job used is fine to reuse.
        assert_eq!(auto_pick(&[c(1, true, false)], &[10]), Pick::One(1, 10));
        assert_eq!(auto_pick(&[c(1, true, true), c(2, true, true)], &[]), Pick::Choose);
    }

    #[test]
    fn a_launched_session_gets_its_message_once_and_binds_its_process() {
        let root = temp_dir("launch");
        let rollout = root.join("rollout-launch.jsonl");
        fs::write(&rollout, "").unwrap();
        let codex = Session { tab: Some(5), pid: None, title: "R-001 Codex".into() };
        let claude = Session { tab: Some(6), pid: None, title: "R-001 Claude".into() };
        let mut job = Job::new("R-001", "", "sum", "", root, codex, claude, ["", "", ""], 3);
        job.start().unwrap();
        let text = job.launch(1_000);
        assert!(text.contains("brief-codex.md") && text.contains("step analyze"));
        let none = Seen::default();
        // No agent process in the tab yet: wait, do not send again or pause.
        assert_eq!(job.tick(&none, &none, 5_000), None);
        assert_eq!((job.status, job.note.as_ref().map(|n| n.key)), (Status::Running, Some("relay.note.launching")));
        // The process shows up (the user trusted the folder): bound, and its brief counts as given.
        let seen = Seen { pid: Some(41), log: Some(rollout.clone()), ..Seen::default() };
        let claude_starting = Seen { pid: Some(42), starting: true, ..Seen::default() };
        assert_eq!(job.tick(&seen, &claude_starting, 200_000), None);
        assert_eq!((job.codex.pid, job.claude.pid), (Some(41), Some(42)));
        assert_eq!(job.status, Status::Running, "a launch may wait longer than a typed message");
        // A dialog before the turn (asking, then quiet) is not a turn that ended without a signal.
        let dialog = Seen { asking: Some("Hooks need review".into()), ..seen.clone() };
        assert_eq!(job.tick(&dialog, &claude_starting, 201_000), None);
        assert_eq!(job.tick(&seen, &claude_starting, 202_000 + QUIET_END_MS), None);
        assert_eq!((job.status, job.note.as_ref().map(|n| n.key)), (Status::Running, Some("relay.note.launching")));
        let event = |kind: &str| format!("{{\"type\":\"event_msg\",\"payload\":{{\"type\":\"{kind}\"}}}}\n");
        let run = job.run.clone().unwrap();
        fs::write(job.abs(&job.run_path(&run.id, ".instruction.md")), "add sum()").unwrap();
        fs::write(job.abs("sum.md"), "# design").unwrap();
        fs::write(job.manifest_path(), json!([{"path": job.abs("sum.md"), "kind": "design"}]).to_string()).unwrap();
        fs::write(job.abs(&job.result_path(&run.id)), json!({"run_id": run.id, "step": "analyze", "status": "done",
            "criteria": ["sum([]) is 0", "the example runs"]}).to_string()).unwrap();
        fs::write(&rollout, event("task_started") + &event("task_complete")).unwrap();
        assert_eq!(job.tick(&seen, &claude_starting, 210_000), None);
        assert_eq!(job.criteria, "sum([]) is 0\nthe example runs");
        assert_eq!(job.run.as_ref().unwrap().step, Step::Implement);
        // Claude still starting (no hook record): nothing is typed into it yet.
        assert_eq!(job.tick(&seen, &claude_starting, 211_000), None);
        assert_eq!(job.note.as_ref().map(|n| n.key), Some("relay.note.wait_free"));
        let ready = Seen { starting: false, ..claude_starting };
        let send = job.tick(&seen, &ready, 212_000).unwrap();
        assert_eq!(send.role, Role::Claude);
        assert!(send.text.contains("brief-claude.md"));
        // Codex got its brief in the launch prompt, so later messages to it leave it out.
        assert!(job.briefed.contains(&41));
    }
}
