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
//! briefs and `runs/<run id>.*`). The folder ignores itself for Git (`.ade/.gitignore` is `*`). The
//! project's own analysis, design and flow documents stay where they are and are only referenced.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

pub const DIR: &str = ".ade";
pub const MAX_REWORK: u32 = 3;
/// After a send, how long a session may stay idle without starting a turn (the paste was not taken).
const NO_START_MS: u64 = 90_000;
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
            Status::Running => "running",
            Status::Paused => "paused",
            Status::Stopped => "stopped",
            Status::Blocked => "blocked",
            Status::Passed => "passed",
        }
    }

    fn parse(text: &str) -> Status {
        match text {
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
    "relay.note.blocked",
    "relay.note.stopped",
    "relay.note.limit",
    "relay.note.apply_unknown",
    "relay.note.restarted",
    "relay.note.policy",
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
            history: Vec::new(),
        }
    }

    /// `.ade/<id>` relative to the work folder: how paths appear in messages.
    pub fn rel(&self) -> String {
        format!("{DIR}/{}", self.id)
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
        if self.codex.pid.is_none() || self.claude.pid.is_none() {
            return Err(note("relay.err.sessions", ""));
        }
        if self.codex.pid == self.claude.pid {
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

    fn write_files(&self) -> Result<(), String> {
        let dir = self.dir();
        fs::create_dir_all(dir.join("runs")).map_err(|e| format!("{}: {e}", dir.display()))?;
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
        let request = format!(
            "# {} {}\n\n## Request\n\n{}\n\n## Done when\n\n{}\n\n## Documents\n\n{}{}{}- max rework rounds: {}\n",
            self.id,
            self.name,
            self.request,
            if self.criteria.is_empty() { "(not given)" } else { &self.criteria },
            line("pre-analysis", &self.analysis),
            line("design", &self.design),
            line("flow", &self.flow),
            self.max_rework,
        );
        fs::write(dir.join("request.md"), request).map_err(|e| e.to_string())?;
        fs::write(dir.join("brief-codex.md"), CODEX_BRIEF).map_err(|e| e.to_string())?;
        fs::write(dir.join("brief-claude.md"), CLAUDE_BRIEF).map_err(|e| e.to_string())?;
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
        });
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
        if run.ended {
            self.finish(now);
            return None;
        }
        if seen.pid.is_none() || seen.pid != self.session(role).pid {
            self.pause(Status::Paused, "relay.note.gone", "");
            return None;
        }
        let Some(sent_at) = run.sent_at else {
            if seen.busy || seen.asking.is_some() {
                self.note = Some(note("relay.note.wait_free", ""));
                return None;
            }
            return Some(self.send(seen, now));
        };
        let (started, end) = match role {
            Role::Claude => (false, claude_end(seen.done, sent_at)),
            Role::Codex => codex_turn(&run, seen.log.as_deref()),
        };
        // Codex writes its own end or abort event, so a turn it started is working until then.
        let active = seen.busy || seen.asking.is_some() || started;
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
            None if quiet.is_none() && now.saturating_sub(sent_at) >= NO_START_MS => {
                self.pause(Status::Paused, "relay.note.no_start", "");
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
        let text = self.message(brief);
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

    /// The short message for the current run. Only the first message to a session points at its brief.
    pub fn message(&self, brief: bool) -> String {
        let Some(run) = &self.run else { return String::new() };
        let rel = self.rel();
        let mut lines = vec![format!(
            "[cozzle relay] job {} · run {} · step {} · round {}{}",
            self.id,
            run.id,
            run.step.name(),
            run.round,
            if run.round == 0 { "" } else { " (rework)" },
        )];
        if brief {
            let who = match run.step.role() {
                Role::Codex => "codex",
                Role::Claude => "claude",
            };
            lines.push(format!("brief (read once, it has your role and the result format): {rel}/brief-{who}.md"));
        }
        match run.step {
            Step::Analyze => {
                lines.push(format!("request: {rel}/request.md"));
                lines.push(format!("write instruction for Claude: {}", self.run_path(&run.id, ".instruction.md")));
            }
            Step::Implement => {
                lines.push(format!("read instruction: {}", self.instruction));
            }
            Step::Review => {
                lines.push(format!("request: {rel}/request.md"));
                if let Some(done) = &self.last_implement {
                    lines.push(format!("implementation result: {done}"));
                }
                if let Some(last) = &self.last_review {
                    lines.push(format!("your previous review (do not repeat resolved items): {last}"));
                }
                lines.push(format!("write rework instruction if REWORK: {}", self.run_path(&run.id, ".rework.md")));
            }
        }
        lines.push(format!("write result: {}", self.result_path(&run.id)));
        lines.join("\n")
    }

    /// The run's turn ended: check its result once and move on, or pause with the reason.
    fn finish(&mut self, now: u64) {
        let Some(run) = self.run.clone() else { return };
        if self.handled.contains(&run.id) {
            return;
        }
        let result = match self.read_result(&run) {
            Ok(result) => result,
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
                self.instruction = instruction_of(&result, &self.run_path(&run.id, ".instruction.md"));
                self.queue(Step::Implement);
            }
            Step::Implement => {
                self.last_implement = Some(path);
                self.take_artifacts(&result);
                self.open_items = strings(&result["open_items"]);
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
                for key in ["changes", "verification", "open_items"] {
                    if !value[key].is_array() {
                        return missing(&format!("{key} must be a list"));
                    }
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
                Some("PASS") => Ok(value),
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
                "saw_busy": r.saw_busy, "ended": r.ended,
            })
        });
        json!({
            "version": 1,
            "id": self.id, "name": self.name, "request": self.request, "criteria": self.criteria,
            "root": self.root, "codex": session(&self.codex), "claude": session(&self.claude),
            "artifacts": { "analysis": self.analysis, "design": self.design, "flow": self.flow },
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

/// Proposes the analysis, design and flow paths for a job: files in the first folder under `root` whose
/// name holds the job id (a common way to file work by request id). The user checks them in the form.
pub fn suggest(root: &Path, id: &str) -> [Option<String>; 3] {
    let mut found = [None, None, None];
    if id.trim().is_empty() {
        return found;
    }
    let Some(dir) = find_dir(root, id.trim(), 6) else { return found };
    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .map(|e| e.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect())
        .unwrap_or_default();
    files.sort();
    let rel = |p: &Path| p.strip_prefix(root).unwrap_or(p).to_string_lossy().into_owned();
    let ext = |p: &Path| p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let named = |p: &Path, words: &[&str]| {
        let name = p.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        words.iter().any(|w| name.contains(w))
    };
    found[0] = files.iter().find(|p| ext(p) == "html" || ext(p) == "htm").map(|p| rel(p));
    let docs: Vec<&PathBuf> = files.iter().filter(|p| ext(p) == "md").collect();
    found[1] = docs
        .iter()
        .find(|p| named(p, &["design", "설계", "spec"]))
        .or_else(|| (docs.len() == 1).then(|| &docs[0]))
        .map(|p| rel(p));
    found[2] = files
        .iter()
        .find(|p| ext(p) == "json" && named(p, &["flow", "흐름"]))
        .or_else(|| files.iter().find(|p| ext(p) == "json"))
        .map(|p| rel(p));
    found
}

/// Breadth-first, so the shallowest match wins; skips hidden, dependency and build folders.
fn find_dir(root: &Path, id: &str, depth: usize) -> Option<PathBuf> {
    let mut level = vec![root.to_path_buf()];
    for _ in 0..depth {
        let mut next = Vec::new();
        for dir in level {
            let Ok(entries) = fs::read_dir(&dir) else { continue };
            let mut subs: Vec<PathBuf> = entries
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.path())
                .filter(|p| {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    !name.starts_with('.') && !matches!(name.as_str(), "node_modules" | "target" | "dist" | "build")
                })
                .collect();
            subs.sort();
            if let Some(hit) = subs.iter().find(|p| p.file_name().is_some_and(|n| n.to_string_lossy().contains(id))) {
                return Some(hit.clone());
            }
            next.extend(subs);
        }
        if next.is_empty() {
            break;
        }
        level = next;
    }
    None
}

const CODEX_BRIEF: &str = r#"# Relay brief: Codex

You and a Claude Code session share this work folder. cozzle passes the job between you in a fixed
order; you only analyze and review. Do not message the other session; cozzle sends the next step. Each
message names the job, run id, step and the paths to read and write. Follow this repository's own rules (AGENTS.md, CLAUDE.md and the rules they point to) for where
documents go, their format, gates and language. Read only what the step needs; do not re-read the
whole project each run.

## Step analyze
- Read the request file. Write or update the pre-analysis, design and flow documents where the project's
  rules put them. If they already exist, check they are current and update only what changed.
- Write the instruction for Claude at the path the message gives: what to change, which documents to
  follow, how to verify, what to record. Claude does the development, applying and committing.
- Then write the result JSON.

## Step review
- Review the latest documents and the implementation result against the request's done-when criteria.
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
 "instruction": "<instruction path>", "summary": "<one paragraph>"}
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
1. Read the current implementation the instruction concerns (for example through the project's MCP
   servers) and check the responses.
2. Look up connected systems the instruction names, when needed, and check the responses.
3. Make the change. When a change is applied to an external system through an MCP server, keep the
   call's response and check the real state afterwards.
4. Run the checks the instruction and the project require. Commit within the job's scope when the
   project's rules allow it.
5. Update the pre-analysis, design and flow documents to match what was really built.
6. Write the result JSON.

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
                f.result(json!({"run_id": run.id, "step": "analyze", "status": "done"}));
            });
        }
        fn implement_ok(&mut self, now: u64, apply: &str) {
            let send = self.job.tick(&self.codex(false), &self.claude_seen(false, None), now).unwrap();
            assert_eq!(send.role, Role::Claude);
            let run = self.run();
            self.result(json!({"run_id": run.id, "step": "implement", "status": "done", "changes": ["a"],
                "apply": {"status": apply}, "verification": [], "open_items": []}));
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
            "apply": {"status": "none"}, "verification": [], "open_items": []}));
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
        f.result(json!({"run_id": run.id, "step": "analyze", "status": "done"}));
        assert!(f.job.resume());
        assert_eq!(f.job.tick(&f.codex(false), &f.claude_seen(false, None), 4_000), None);
        assert_eq!(f.run().step, Step::Implement);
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
    fn suggests_documents_from_the_folder_named_by_the_job() {
        let root = temp_dir("suggest");
        let dir = root.join("analysis/area/20990101_SR_001_some_work");
        fs::create_dir_all(&dir).unwrap();
        for name in ["20990101_pre.html", "20990101_design.md", "20990101_reply.md", "20990101_flow.json"] {
            fs::write(dir.join(name), "x").unwrap();
        }
        fs::create_dir_all(root.join(".ade/20990101_SR_001")).unwrap();
        let [a, d, fl] = suggest(&root, "20990101_SR_001");
        assert_eq!(a.as_deref(), Some("analysis/area/20990101_SR_001_some_work/20990101_pre.html"));
        assert_eq!(d.as_deref(), Some("analysis/area/20990101_SR_001_some_work/20990101_design.md"));
        assert_eq!(fl.as_deref(), Some("analysis/area/20990101_SR_001_some_work/20990101_flow.json"));
        assert_eq!(suggest(&root, "nothing"), [None, None, None]);
    }
}
