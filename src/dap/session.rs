//! One debug session: initialize, launch or attach, breakpoints, configurationDone, then run control,
//! and the stack, variables, watches and console of the last stop.
//!
//! Everything here runs on plain threads; the app reads the state under its lock and is woken through
//! `notify` after each change.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Value, json};

use super::breakpoints::Breakpoints;
use super::client::{self, Client, GONE, Reply};
use super::config::{Adapter, Launch};

const SHORT: Duration = Duration::from_secs(if cfg!(test) { 60 } else { 10 });
/// Launching can build or load a large program first.
const LAUNCH: Duration = Duration::from_secs(60);
const MAX_CONSOLE: usize = 5000;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Starting,
    Running,
    Stopped,
    Ended,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Phase::Starting => "starting",
            Phase::Running => "running",
            Phase::Stopped => "stopped",
            Phase::Ended => "ended",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub id: i64,
    pub name: String,
    pub path: Option<PathBuf>,
    /// 0-based.
    pub line: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Var {
    pub name: String,
    pub value: String,
    /// Non-zero when it has children to expand.
    pub reference: i64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Output {
    Program,
    Error,
    /// What the user typed in the console.
    Input,
    /// An answer to the console, or a note from the adapter.
    Info,
}

#[derive(Debug, Default)]
pub struct State {
    pub phase: Phase,
    /// Why it stopped: `breakpoint`, `step`, `exception`, `pause`, ...
    pub reason: String,
    pub thread: Option<i64>,
    pub frames: Vec<Frame>,
    /// The frame whose scopes are shown.
    pub frame: usize,
    pub scopes: Vec<Var>,
    /// Loaded children by variables reference.
    pub children: HashMap<i64, Vec<Var>>,
    pub watches: Vec<(String, Option<Reply>)>,
    pub console: Vec<(Output, String)>,
    /// The last console line has no line end yet.
    open_line: bool,
    pub error: Option<String>,
    /// Goes up at every stop, so the app shows each stop's place once.
    pub stops: u64,
    pub exit_code: Option<i64>,
}

impl State {
    pub fn print(&mut self, kind: Output, text: &str) {
        for (i, piece) in text.split_inclusive('\n').enumerate() {
            let line = piece.trim_end_matches(['\n', '\r']);
            match self.console.last_mut() {
                Some((k, last)) if i == 0 && self.open_line && *k == kind => last.push_str(line),
                _ => self.console.push((kind, line.to_owned())),
            }
            self.open_line = !piece.ends_with('\n');
        }
        if self.console.len() > MAX_CONSOLE {
            self.console.drain(..self.console.len() - MAX_CONSOLE);
        }
    }

    pub fn top(&self) -> Option<&Frame> {
        self.frames.get(self.frame)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Continue,
    Pause,
    StepOver,
    StepInto,
    StepOut,
}

impl Control {
    fn command(self) -> &'static str {
        match self {
            Control::Continue => "continue",
            Control::Pause => "pause",
            Control::StepOver => "next",
            Control::StepInto => "stepIn",
            Control::StepOut => "stepOut",
        }
    }
}

pub type Notify = Arc<dyn Fn() + Send + Sync>;

pub struct Session {
    pub name: String,
    pub adapter: Adapter,
    launched: bool,
    client: Arc<Client>,
    state: Mutex<State>,
    /// Console lines not run yet, oldest first.
    typed: Mutex<VecDeque<String>>,
    /// Held while a console line runs, so its answer comes before the next line.
    console_turn: Mutex<()>,
    pub breakpoints: Arc<Mutex<Breakpoints>>,
    initialized: Mutex<Option<mpsc::Sender<()>>>,
    notify: Notify,
}

impl Session {
    /// Starts the adapter and the session in the background. Failures land in `state().error`.
    pub fn start(
        command: &[String],
        cwd: &Path,
        path_env: &str,
        launch: &Launch,
        breakpoints: Arc<Mutex<Breakpoints>>,
        watches: Vec<String>,
        notify: Notify,
    ) -> Result<Arc<Session>, String> {
        let (events, incoming) = mpsc::channel();
        let client = Client::spawn(command, cwd, path_env, events)?;
        let session = Arc::new(Session {
            name: launch.name.clone(),
            adapter: launch.adapter,
            launched: launch.is_launch(),
            client,
            typed: Mutex::default(),
            console_turn: Mutex::default(),
            state: Mutex::new(State {
                watches: watches.into_iter().map(|w| (w, None)).collect(),
                ..State::default()
            }),
            breakpoints,
            initialized: Mutex::new(None),
            notify,
        });
        let events = session.clone();
        std::thread::Builder::new()
            .name("dap-events".into())
            .spawn(move || {
                for (event, body) in incoming {
                    let done = event == GONE;
                    events.on_event(&event, &body);
                    if done {
                        break;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        let starter = session.clone();
        let arguments = launch.arguments();
        std::thread::spawn(move || {
            if let Err(error) = starter.handshake(arguments) {
                starter.fail(error);
            }
        });
        Ok(session)
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    fn changed(&self) {
        (self.notify)();
    }

    fn fail(&self, error: String) {
        let tail = self.client.last_stderr.lock().unwrap().clone();
        {
            let mut state = self.state();
            if state.error.is_none() {
                state.error = Some(if tail.is_empty() { error } else { format!("{error}: {tail}") });
            }
            state.phase = Phase::Ended;
        }
        self.client.close();
        self.changed();
    }

    fn handshake(&self, arguments: Value) -> Result<(), String> {
        let (tx, initialized) = mpsc::channel();
        *self.initialized.lock().unwrap() = Some(tx);
        let caps = self.client.call(
            "initialize",
            json!({
                "clientID": "cozzle", "clientName": "cozzle", "adapterID": self.adapter.id(),
                "pathFormat": "path", "linesStartAt1": true, "columnsStartAt1": true,
                "supportsVariableType": true, "supportsRunInTerminalRequest": false, "locale": "en",
            }),
            SHORT,
        )?;
        let started = self
            .client
            .request(if self.launched { "launch" } else { "attach" }, arguments);
        // Some adapters answer launch only after configurationDone, so wait for `initialized`, or for
        // a launch that failed early.
        loop {
            match initialized.recv_timeout(Duration::from_millis(100)) {
                Ok(()) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err("adapter stopped".into()),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
            match started.try_recv() {
                Ok(Err(error)) => return Err(error),
                Err(mpsc::TryRecvError::Disconnected) => return Err("adapter stopped".into()),
                _ => {}
            }
            if self.client.is_dead() {
                return Err("adapter stopped".into());
            }
        }
        let files: Vec<PathBuf> = self.breakpoints.lock().unwrap().files().map(Path::to_path_buf).collect();
        for file in files {
            self.send_breakpoints(&file);
        }
        let _ = self.client.call("setExceptionBreakpoints", json!({ "filters": [] }), SHORT);
        if caps["supportsConfigurationDoneRequest"].as_bool() == Some(true) {
            self.client.call("configurationDone", json!({}), SHORT)?;
        }
        client::wait(&started, LAUNCH, "launch")?;
        {
            let mut state = self.state();
            if state.phase == Phase::Starting {
                state.phase = Phase::Running;
            }
        }
        self.changed();
        Ok(())
    }

    fn send_breakpoints(&self, file: &Path) {
        let request = self.breakpoints.lock().unwrap().request(file);
        if let Ok(reply) = self.client.call("setBreakpoints", request, SHORT) {
            self.breakpoints.lock().unwrap().verified(file, &reply);
        }
    }

    /// Sends `file`'s breakpoints again after the user changed them.
    pub fn sync_breakpoints(self: &Arc<Self>, file: &Path) {
        if self.state().phase == Phase::Starting || self.client.is_dead() {
            // The handshake sends them all.
            return;
        }
        let (this, file) = (self.clone(), file.to_path_buf());
        std::thread::spawn(move || {
            this.send_breakpoints(&file);
            this.changed();
        });
    }

    fn on_event(self: &Arc<Self>, event: &str, body: &Value) {
        match event {
            "initialized" => {
                if let Some(tx) = self.initialized.lock().unwrap().take() {
                    let _ = tx.send(());
                }
            }
            "stopped" => self.on_stopped(body),
            "continued" => {
                self.running();
                self.changed();
            }
            "output" => {
                let kind = match body["category"].as_str() {
                    Some("telemetry") => return,
                    Some("stderr") => Output::Error,
                    Some("stdout") => Output::Program,
                    _ => Output::Info,
                };
                self.state().print(kind, body["output"].as_str().unwrap_or_default());
                self.changed();
            }
            "exited" => {
                self.state().exit_code = body["exitCode"].as_i64();
                self.changed();
            }
            "terminated" => {
                self.state().phase = Phase::Ended;
                self.changed();
                self.stop();
            }
            GONE => {
                let starting = self.state().phase == Phase::Starting;
                if starting {
                    self.fail("adapter stopped".into());
                } else {
                    self.state().phase = Phase::Ended;
                    self.changed();
                }
            }
            _ => {}
        }
    }

    fn running(&self) {
        let mut state = self.state();
        if state.phase != Phase::Ended {
            state.phase = Phase::Running;
        }
        state.frames.clear();
        state.scopes.clear();
        state.children.clear();
    }

    fn on_stopped(&self, body: &Value) {
        let thread = body["threadId"].as_i64().or_else(|| self.state().thread).or_else(|| {
            let threads = self.client.call("threads", Value::Null, SHORT).ok()?;
            threads["threads"][0]["id"].as_i64()
        });
        {
            let mut state = self.state();
            state.phase = Phase::Stopped;
            state.reason = body["reason"].as_str().unwrap_or_default().to_owned();
            state.thread = thread;
            if let Some(text) = body["text"].as_str().or_else(|| body["description"].as_str())
                && state.reason == "exception"
            {
                state.print(Output::Error, &format!("{text}\n"));
            }
        }
        let frames = thread
            .and_then(|t| {
                let reply = self
                    .client
                    .call("stackTrace", json!({"threadId": t, "startFrame": 0, "levels": 100}), SHORT)
                    .ok()?;
                Some(parse_frames(&reply))
            })
            .unwrap_or_default();
        {
            let mut state = self.state();
            state.frames = frames;
            state.frame = 0;
            state.stops += 1;
        }
        self.load_frame();
        self.changed();
    }

    /// Scopes of the selected frame, the first cheap scope's variables, and the watches.
    fn load_frame(&self) {
        let Some(frame) = self.state().top().map(|f| f.id) else { return };
        let scopes = self
            .client
            .call("scopes", json!({ "frameId": frame }), SHORT)
            .map(|r| {
                r["scopes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|s| {
                        let var = Var {
                            name: s["name"].as_str().unwrap_or_default().to_owned(),
                            value: String::new(),
                            reference: s["variablesReference"].as_i64().unwrap_or(0),
                        };
                        (var, s["expensive"].as_bool() == Some(true))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let first = scopes.iter().find(|(v, expensive)| !expensive && v.reference > 0).map(|(v, _)| v.reference);
        {
            let mut state = self.state();
            state.scopes = scopes.into_iter().map(|(v, _)| v).collect();
            state.children.clear();
        }
        if let Some(reference) = first {
            self.load_children(reference);
        }
        self.evaluate_watches();
    }

    fn load_children(&self, reference: i64) {
        if let Ok(reply) = self.client.call("variables", json!({ "variablesReference": reference }), SHORT) {
            self.state().children.insert(reference, parse_vars(&reply));
        }
    }

    /// Loads the children of a variable or scope in the background.
    pub fn expand(self: &Arc<Self>, reference: i64) {
        if reference <= 0 || self.state().children.contains_key(&reference) {
            return;
        }
        let this = self.clone();
        std::thread::spawn(move || {
            this.load_children(reference);
            this.changed();
        });
    }

    pub fn select_frame(self: &Arc<Self>, index: usize) {
        {
            let mut state = self.state();
            if index >= state.frames.len() {
                return;
            }
            state.frame = index;
        }
        let this = self.clone();
        std::thread::spawn(move || {
            this.load_frame();
            this.changed();
        });
    }

    pub fn control(self: &Arc<Self>, control: Control) {
        let thread = self.state().thread;
        let before = self.state().phase;
        if before == Phase::Ended || (control != Control::Pause && before != Phase::Stopped) {
            return;
        }
        if control != Control::Pause {
            // Before sending: a quick step's `stopped` event can arrive before this reply.
            self.running();
            self.changed();
        }
        let this = self.clone();
        std::thread::spawn(move || {
            let thread = thread.or_else(|| {
                let threads = this.client.call("threads", Value::Null, SHORT).ok()?;
                threads["threads"][0]["id"].as_i64()
            });
            if let Err(error) = this.client.call(control.command(), json!({ "threadId": thread }), SHORT) {
                let mut state = this.state();
                state.print(Output::Error, &format!("{error}\n"));
                if control != Control::Pause && state.phase == Phase::Running {
                    state.phase = before;
                }
                drop(state);
                this.changed();
            }
        });
    }

    /// Ends the session: a launched program is stopped, an attached one keeps running.
    pub fn stop(self: &Arc<Self>) {
        let this = self.clone();
        std::thread::spawn(move || {
            if !this.client.is_dead() {
                let _ = this.client.call(
                    "disconnect",
                    json!({ "terminateDebuggee": this.launched }),
                    Duration::from_secs(3),
                );
            }
            this.client.close();
            this.state().phase = Phase::Ended;
            this.changed();
        });
    }

    /// Evaluates in the selected frame. Blocks; call it off the UI thread.
    pub fn evaluate(&self, expression: &str, context: &str) -> Reply {
        let frame = {
            let state = self.state();
            (state.phase == Phase::Stopped).then(|| state.top().map(|f| f.id)).flatten()
        };
        let mut arguments = json!({ "expression": expression, "context": context });
        if let Some(frame) = frame {
            arguments["frameId"] = json!(frame);
        }
        let reply = self.client.call("evaluate", arguments, SHORT)?;
        Ok(json!(reply["result"].as_str().unwrap_or_default()))
    }

    /// Runs a console line and prints it with its answer. Lines run in the order they were typed.
    pub fn console(self: &Arc<Self>, expression: String) {
        self.typed.lock().unwrap().push_back(expression);
        let this = self.clone();
        std::thread::spawn(move || {
            // The threads can get their turn in any order, so each takes the oldest line.
            let _turn = this.console_turn.lock().unwrap();
            let oldest = this.typed.lock().unwrap().pop_front();
            if let Some(expression) = oldest {
                let _ = this.answer(&expression);
            }
        });
    }

    /// Evaluates like the console and prints both lines there, so the user sees what an agent ran.
    /// Blocks; call it off the UI thread.
    pub fn run_console(&self, expression: &str) -> Reply {
        let _turn = self.console_turn.lock().unwrap();
        self.answer(expression)
    }

    /// Prints `expression` and its answer. The caller holds `console_turn`.
    fn answer(&self, expression: &str) -> Reply {
        self.state().print(Output::Input, &format!("> {expression}\n"));
        self.changed();
        let answer = self.evaluate(expression, "repl");
        {
            let mut state = self.state();
            match &answer {
                Ok(value) => state.print(Output::Info, &format!("{}\n", value.as_str().unwrap_or_default())),
                Err(error) => state.print(Output::Error, &format!("{error}\n")),
            }
        }
        self.changed();
        answer
    }

    pub fn set_watches(self: &Arc<Self>, watches: Vec<String>) {
        self.state().watches = watches.into_iter().map(|w| (w, None)).collect();
        let this = self.clone();
        std::thread::spawn(move || {
            this.evaluate_watches();
            this.changed();
        });
    }

    fn evaluate_watches(&self) {
        if self.state().phase != Phase::Stopped {
            return;
        }
        let expressions: Vec<String> = self.state().watches.iter().map(|(w, _)| w.clone()).collect();
        let values: Vec<(String, Option<Reply>)> = expressions
            .into_iter()
            .map(|w| {
                let value = self.evaluate(&w, "watch");
                (w, Some(value))
            })
            .collect();
        self.state().watches = values;
    }

    pub fn is_over(&self) -> bool {
        self.state().phase == Phase::Ended
    }

    /// The state for `cozzle debug status`.
    pub fn status_json(&self) -> Value {
        let state = self.state();
        json!({
            "name": self.name,
            "adapter": self.adapter.id(),
            "state": state.phase.name(),
            "reason": (state.phase == Phase::Stopped).then_some(&state.reason),
            "at": state.top().map(frame_json),
            "exitCode": state.exit_code,
            "error": state.error,
        })
    }

    pub fn stack_json(&self) -> Value {
        Value::Array(self.state().frames.iter().map(frame_json).collect())
    }

    /// The selected frame's scopes with their loaded variables, one level deep.
    pub fn vars_json(&self) -> Value {
        let state = self.state();
        let vars = |reference: i64| -> Value {
            state.children.get(&reference).map_or(Value::Null, |list| {
                Value::Array(list.iter().map(|v| json!({"name": v.name, "value": v.value})).collect())
            })
        };
        Value::Array(
            state
                .scopes
                .iter()
                .map(|s| json!({ "scope": s.name, "variables": vars(s.reference) }))
                .collect(),
        )
    }
}

fn frame_json(frame: &Frame) -> Value {
    json!({ "name": frame.name, "path": frame.path, "line": frame.line + 1 })
}

pub fn parse_frames(reply: &Value) -> Vec<Frame> {
    reply["stackFrames"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| Frame {
            id: f["id"].as_i64().unwrap_or(0),
            name: f["name"].as_str().unwrap_or_default().to_owned(),
            path: f["source"]["path"].as_str().map(PathBuf::from),
            line: f["line"].as_u64().unwrap_or(1).saturating_sub(1) as u32,
        })
        .collect()
}

pub fn parse_vars(reply: &Value) -> Vec<Var> {
    reply["variables"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| Var {
            name: v["name"].as_str().unwrap_or_default().to_owned(),
            value: v["value"].as_str().unwrap_or_default().to_owned(),
            reference: v["variablesReference"].as_i64().unwrap_or(0),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_joins_partial_lines_and_parses_replies() {
        let mut state = State::default();
        state.print(Output::Program, "a");
        state.print(Output::Program, "b\nc\n");
        state.print(Output::Error, "err");
        state.print(Output::Program, "d\n");
        let lines: Vec<&str> = state.console.iter().map(|(_, l)| l.as_str()).collect();
        assert_eq!(lines, ["ab", "c", "err", "d"]);
        let frames = parse_frames(&json!({"stackFrames": [
            {"id": 3, "name": "main", "line": 7, "source": {"path": "/w/a.py"}},
            {"id": 4, "name": "<module>", "line": 1},
        ]}));
        assert_eq!(frames[0], Frame { id: 3, name: "main".into(), path: Some("/w/a.py".into()), line: 6 });
        assert_eq!(frames[1].path, None);
        let vars = parse_vars(&json!({"variables": [{"name": "x", "value": "1", "variablesReference": 0}]}));
        assert_eq!(vars, [Var { name: "x".into(), value: "1".into(), reference: 0 }]);
    }
}
