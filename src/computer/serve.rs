//! The helper's side of the socket to cozzle: one JSON object per line each way.
//!
//! cozzle sends `{"id", "op", …}` and gets `{"id", "ok"}` or `{"id", "error"}`; `{"op": "ping"}` keeps the helper alive
//! and `{"op": "cancel", "of"}` says that whoever asked is gone. Every request runs on a thread of its own, so one that
//! waits for the person holds up no other, and the engine lets one at a time in. `end` is the way out for all: it takes
//! the confirmation away and then ends the process.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::engine::{Desktop, Engine, NOT_ALLOWED, Open, Person, Question, Said};
use super::marks::ASK_FOR;
use super::rules::{Level, asks_for_secret, plain_line};

/// cozzle pings every second. Without one for so long it hangs or is gone.
pub const SILENCE: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 100 });
/// How long a waiting command has to hear of the end.
const GOODBYE: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 200 });
/// Longest text of `computer ask`.
const MAX_REQUEST: usize = 500;
const LONGEST_LINE: u64 = 1024 * 1024;

/// What the person sees of cozzle, in windows of the helper.
pub trait Ui: Send + Sync {
    /// Asks and waits. `is_gone`: nobody waits for the answer any more.
    fn ask(&self, question: &Question, is_gone: &dyn Fn() -> bool) -> Said;
    /// Shows what only the person can do, with Done and Not now.
    fn show_request(&self, agent: &str, text: &str);
    /// Which of the two they pressed.
    fn request_answer(&self) -> Option<bool>;
    fn hide_request(&self);
    /// Shows from now on who uses which app, with Stop.
    fn show_sign(&self, agent: &str, app: &str, level: Level);
    /// Lets the system ask the person for a permission. Only a button in cozzle's settings leads here.
    fn permit(&self, what: &str);
}

struct Asker<'a> {
    ui: &'a dyn Ui,
    is_gone: &'a AtomicBool,
}

impl Person for Asker<'_> {
    fn ask(&self, question: &Question) -> Said {
        self.ui.ask(question, &|| self.is_gone.load(Ordering::Relaxed))
    }
}

pub struct Server<D> {
    engine: Mutex<Engine<D>>,
    ui: Box<dyn Ui>,
    out: Mutex<Box<dyn Write + Send>>,
    heard: Mutex<Instant>,
    /// Requests under way, to cancel them.
    under_way: Mutex<HashMap<u64, Arc<AtomicBool>>>,
    has_request: AtomicBool,
    /// The agent ended the request to the person itself: true for done.
    request_end: Mutex<Option<bool>>,
    has_ended: AtomicBool,
    /// `Engine::halt`: reaches a command that holds the engine.
    halt: Arc<AtomicBool>,
    /// `Engine::declined_app`: the person said no to the app.
    has_declined: Arc<AtomicBool>,
    /// The person pressed Stop.
    has_stopped: AtomicBool,
    /// `open` succeeded. Before that no command reaches the engine.
    is_open: AtomicBool,
    /// Ends the process. True: the person pressed Stop. A no to one app says nothing about the others.
    leave: Leave,
}

pub type Leave = Box<dyn Fn(bool) + Send + Sync>;

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

impl<D: Desktop + Send + 'static> Server<D> {
    pub fn new(engine: Engine<D>, ui: Box<dyn Ui>, out: Box<dyn Write + Send>, leave: Leave) -> Arc<Self> {
        Arc::new(Self {
            halt: engine.halt.clone(),
            has_declined: engine.has_declined.clone(),
            has_stopped: AtomicBool::new(false),
            is_open: AtomicBool::new(false),
            engine: Mutex::new(engine),
            ui,
            out: Mutex::new(out),
            heard: Mutex::new(Instant::now()),
            under_way: Mutex::default(),
            has_request: AtomicBool::new(false),
            request_end: Mutex::default(),
            has_ended: AtomicBool::new(false),
            leave,
        })
    }

    pub fn say(&self, line: &Value) {
        let mut out = lock(&self.out);
        // cozzle is gone when this fails, and `listen` ends then.
        writeln!(out, "{line}").and_then(|()| out.flush()).ok();
    }

    /// Runs `f` with the engine, unless a command holds it: the clock and the overlay do not wait.
    pub fn try_engine<R>(&self, f: impl FnOnce(&mut Engine<D>) -> R) -> Option<R> {
        self.engine.try_lock().ok().map(|mut engine| f(&mut engine))
    }

    /// Runs `f` with the engine. For what the person did on a mark.
    pub fn engine<R>(&self, f: impl FnOnce(&mut Engine<D>) -> R) -> R {
        f(&mut lock(&self.engine))
    }

    /// Ends everything: no command starts after this, and the process goes. A command that hangs in an app does not
    /// hold it up.
    pub fn end(&self, why: &str) {
        self.halt.store(true, Ordering::SeqCst);
        if self.has_ended.swap(true, Ordering::SeqCst) {
            return;
        }
        // First of all: cozzle must know of a stop before the agent can do anything about the end.
        self.say(&json!({ "event": "ended", "why": why, "by_person": self.is_by_person(), "stopped": self.has_stopped.load(Ordering::SeqCst) }));
        let until = Instant::now() + GOODBYE;
        while self.try_engine(|engine| engine.end(why)).is_none() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(GOODBYE);
        // Asked again: Stop can also be pressed during the goodbye.
        (self.leave)(self.has_stopped.load(Ordering::SeqCst));
    }

    /// The person pressed Stop: cozzle starts nothing for this agent again until they allow it. Noted before anything
    /// else, so it counts also when something else ends the confirmation at the same moment.
    pub fn end_by_person(&self, why: &str) {
        self.has_stopped.store(true, Ordering::SeqCst);
        self.end(why);
    }

    fn is_by_person(&self) -> bool {
        self.has_stopped.load(Ordering::SeqCst) || self.has_declined.load(Ordering::SeqCst)
    }

    /// Looks after the time. Called about once a second.
    pub fn tick(&self) {
        if lock(&self.heard).elapsed() >= SILENCE {
            return self.end("cozzle stopped answering, so the confirmation ended");
        }
        let is_over = self.try_engine(|engine| {
            engine.check().ok();
            engine.why_ended().map(str::to_owned)
        });
        if let Some(why) = is_over.flatten() {
            self.end(&why);
        }
    }

    /// Reads requests until cozzle closes the socket, which ends the confirmation. `is_cozzle`: whether the
    /// process that was cozzle at the first look is who used the other end last. Asked for each line, because a socket
    /// can be handed on, and a process can become another program.
    pub fn listen(self: &Arc<Self>, mut from: impl BufRead, is_cozzle: impl Fn() -> bool) {
        loop {
            let mut line = String::new();
            let read = std::io::Read::take(&mut from, LONGEST_LINE).read_line(&mut line);
            if !read.is_ok_and(|n| n > 0) || !line.ends_with('\n') || !is_cozzle() {
                break;
            }
            let Ok(request) = serde_json::from_str::<Value>(&line) else { break };
            *lock(&self.heard) = Instant::now();
            let id = request["id"].as_u64().unwrap_or_default();
            match request["op"].as_str() {
                Some("ping") => {}
                Some("cancel") => {
                    if let Some(flag) = request["of"].as_u64().and_then(|of| lock(&self.under_way).get(&of).cloned()) {
                        flag.store(true, Ordering::Relaxed);
                    }
                }
                _ => {
                    let is_gone = Arc::new(AtomicBool::new(false));
                    lock(&self.under_way).insert(id, is_gone.clone());
                    let me = self.clone();
                    std::thread::spawn(move || me.answer(id, &request, &is_gone));
                }
            }
        }
        self.end("cozzle closed");
    }

    fn answer(&self, id: u64, request: &Value, is_gone: &AtomicBool) {
        let opens = request["op"] == "open";
        let result = if self.has_ended.load(Ordering::SeqCst) {
            Err(self.why_ended())
        } else {
            self.handle(request, is_gone)
        };
        lock(&self.under_way).remove(&id);
        if let Some(why) = result.as_ref().err().filter(|_| opens) {
            // One process, one confirmation: a request that got none ends it too. The end carries the answer, so the
            // agent never hears of a no before cozzle does.
            return self.end(why);
        }
        self.say(&match result {
            Ok(ok) => json!({ "id": id, "ok": ok }),
            Err(error) => json!({ "id": id, "error": error }),
        });
        // Otherwise `tick` sees it.
        if let Some(why) = self.try_engine(|e| e.why_ended().map(str::to_owned)).flatten() {
            self.end(&why);
        }
    }

    fn why_ended(&self) -> String {
        let why = self.try_engine(|e| e.why_ended().map(str::to_owned)).flatten();
        why.unwrap_or_else(|| "the confirmation ended".into())
    }

    fn handle(&self, request: &Value, is_gone: &AtomicBool) -> Result<Value, String> {
        let text = |key: &str| request[key].as_str().unwrap_or_default().to_owned();
        let session = text("session");
        let person = Asker { ui: &*self.ui, is_gone };
        match request["op"].as_str().unwrap_or_default() {
            "open" => {
                let level = Level::parse(&text("level")).ok_or("no such level")?;
                let agent = plain_line(&text("agent"), 60);
                let known = request["known"].as_array().into_iter().flatten();
                let known = known.filter_map(|k| Some((k["app"].as_str()?.to_owned(), Level::parse(k["level"].as_str()?)?))).collect();
                let open = Open { session, agent, app: text("app"), level, reason: text("reason"), known };
                self.engine(|engine| {
                    let answer = engine.open(open, &person)?;
                    // Before the agent knows that it may start.
                    if let Some((app, level, agent)) = engine.in_use() {
                        self.ui.show_sign(agent, &app.name, level);
                    }
                    self.is_open.store(true, Ordering::SeqCst);
                    Ok(answer)
                })
            }
            "run" if !self.is_open.load(Ordering::SeqCst) => Err(NOT_ALLOWED.into()),
            "run" => {
                let (command, args) = (text("command"), &request["args"]);
                match command.as_str() {
                    "wait" => self.wait(&session, args, is_gone),
                    "ask" => self.request(&session, args, is_gone),
                    "ask-end" => {
                        self.is_met(&session, "text:", false)?;
                        if !self.has_request.load(Ordering::SeqCst) {
                            return Err("no request waits for the user".into());
                        }
                        *lock(&self.request_end) = Some(args["done"] == true);
                        Ok(json!({ "ended": if args["done"] == true { "done" } else { "cancelled" } }))
                    }
                    _ => {
                        let answer = self.engine(|engine| engine.run(&session, &command, args, &person))?;
                        // A mark with a question answers when the question ends.
                        match answer["mark"].as_u64().filter(|_| args["ask"].is_string()) {
                            Some(mark) => self.wait_for_mark(mark, is_gone),
                            None => Ok(answer),
                        }
                    }
                }
            }
            "permit" => {
                self.ui.permit(&text("what"));
                Ok(Value::Null)
            }
            other => Err(format!("unknown request: {other}")),
        }
    }

    fn wait_for_mark(&self, mark: u64, is_gone: &AtomicBool) -> Result<Value, String> {
        loop {
            let end = self.engine(|engine| {
                if is_gone.load(Ordering::Relaxed) {
                    engine.marks.clear(Some(mark)).ok();
                }
                engine.marks.sweep(Instant::now(), |_| true);
                let mut end = engine.marks.take_end(mark);
                if let Some(end) = &mut end {
                    engine.marks.tell_removed(end);
                }
                end
            });
            if let Some(end) = end {
                return Ok(end);
            }
            std::thread::sleep(POLL);
        }
    }

    /// Whether the target of `--until`, `--gone` or `wait` is as wanted.
    fn is_met(&self, session: &str, target: &str, wants_gone: bool) -> Result<bool, String> {
        struct Nobody;
        impl Person for Nobody {
            fn ask(&self, _: &Question) -> Said {
                Said::Nothing
            }
        }
        let answer = self.engine(|engine| engine.run(session, "exists", &json!({ "target": target }), &Nobody))?;
        Ok((answer["exists"] == true) != wants_gone)
    }

    fn wait(&self, session: &str, args: &Value, is_gone: &AtomicBool) -> Result<Value, String> {
        let wants_gone = args["gone"].is_string();
        let target = args["target"].as_str().or(args["gone"].as_str()).ok_or("wait <ref|text:label> | --gone <ref|text:label>")?;
        let until = Instant::now() + Duration::from_millis(args["timeout"].as_u64().unwrap_or(15_000)).min(ASK_FOR);
        while !self.is_met(session, target, wants_gone)? {
            if Instant::now() >= until || is_gone.load(Ordering::Relaxed) {
                return Err(format!("not {} in time; see `cozzle computer snapshot`", if wants_gone { "gone" } else { "there" }));
            }
            std::thread::sleep(POLL);
        }
        Ok(json!({ "met": true }))
    }

    /// `cozzle computer ask`: what only the person can do in the app. The counterpart of `browser ask`, with its answers.
    fn request(&self, session: &str, args: &Value, is_gone: &AtomicBool) -> Result<Value, String> {
        let text = plain_line(args["text"].as_str().unwrap_or_default(), MAX_REQUEST);
        if text.is_empty() {
            return Err("ask \"<what the user must do>\" [--until <target> | --gone <target>] [--timeout ms]".into());
        }
        let (until_target, gone_target) = (args["until"].as_str(), args["gone"].as_str());
        let condition = until_target.map(|t| (t, false)).or(gone_target.map(|t| (t, true)));
        // Also the check of the confirmation.
        let is_met = |target: &str, gone: bool| self.is_met(session, target, gone);
        if is_met(condition.map_or("text:", |c| c.0), condition.is_some_and(|c| c.1))? && condition.is_some() {
            return Err("the condition was already true when the ask started; pick one that becomes true only after the user acts".into());
        }
        if self.has_request.swap(true, Ordering::SeqCst) {
            return Err("a request already waits for the user; wait for that answer first".into());
        }
        let agent = self.engine(|engine| engine.in_use().map(|(_, _, agent)| agent.to_owned())).unwrap_or_default();
        *lock(&self.request_end) = None;
        self.ui.show_request(&agent, &text);
        let until = Instant::now() + args["timeout"].as_u64().map_or(ASK_FOR, Duration::from_millis).min(ASK_FOR);
        let result = loop {
            match self.ui.request_answer() {
                Some(true) => break Ok("done"),
                Some(false) => break Ok("skipped"),
                None if lock(&self.request_end).is_some() => {
                    break Ok(if lock(&self.request_end).take() == Some(true) { "done" } else { "cancelled" });
                }
                None if is_gone.load(Ordering::Relaxed) => break Ok("cancelled"),
                None if Instant::now() >= until => break Ok("timeout"),
                None => {}
            }
            match condition.map(|(target, gone)| is_met(target, gone)) {
                Some(Ok(true)) => break Ok("met"),
                Some(Err(error)) if self.has_ended.load(Ordering::SeqCst) => break Err(error),
                _ if self.has_ended.load(Ordering::SeqCst) => break Err(self.why_ended()),
                _ => std::thread::sleep(POLL),
            }
        };
        self.ui.hide_request();
        self.has_request.store(false, Ordering::SeqCst);
        let mut answer = json!({ "result": result?, "request": text });
        if answer["result"] == "skipped" {
            answer["reason"] = json!("the user pressed Not now: they cannot or will not do it now");
        }
        if asks_for_secret(&text) {
            answer["note"] = json!("what the user typed stays in the app; do not read it");
        }
        self.engine(|engine| engine.marks.tell_removed(&mut answer));
        Ok(answer)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Read};
    use std::sync::mpsc;

    use super::super::engine::{Entry, Node, NodeId, Rect, Tree, Window};
    use super::super::rules::{App, Traits};
    use super::*;

    /// An app with one window and one button.
    #[derive(Clone, Default)]
    struct Desk {
        pressed: Arc<Mutex<Vec<NodeId>>>,
        /// The app hangs in an action until this is false.
        hangs: Arc<AtomicBool>,
        has_done: Arc<AtomicBool>,
    }

    impl Desktop for Desk {
        fn now(&self) -> Instant {
            Instant::now()
        }
        fn find(&self, name: &str) -> Result<App, String> {
            let traits = Traits { is_identified: true, ..Traits::default() };
            (name == "Notes").then(|| App { pid: 7, started: 1, id: "com.example.notes".into(), name: name.into(), traits }).ok_or_else(|| "not running".into())
        }
        fn is_same(&self, _: &App) -> bool {
            true
        }
        fn runs_terminal(&self, _: &App) -> bool {
            false
        }
        fn is_away(&self) -> bool {
            false
        }
        fn is_in_use(&self, _: &App) -> bool {
            false
        }
        fn windows(&self, _: &App) -> Vec<Window> {
            vec![Window { id: 1, title: "Draft".into(), frame: Rect { x: 0., y: 0., w: 100., h: 100. } }]
        }
        fn has_window(&self, _: &App, window: u32) -> bool {
            window == 1
        }
        fn tree(&mut self, app: &App, _: usize) -> Tree {
            let names = if self.has_done.load(Ordering::SeqCst) { vec!["Bold", "Finished"] } else { vec!["Bold"] };
            let node = |(id, name): (usize, &str)| Node { id: id as NodeId, name: name.into(), ..self.node(app, 0).unwrap() };
            Tree { nodes: names.into_iter().enumerate().map(node).collect(), is_whole: true }
        }
        fn node(&self, _: &App, id: NodeId) -> Option<Node> {
            Some(Node { id, role: "button".into(), name: "Bold".into(), is_control: true, actions: vec!["AXPress".into()], ..Node::default() })
        }
        fn menus(&mut self, _: &App) -> Vec<Entry> {
            Vec::new()
        }
        fn perform(&mut self, _: &App, id: NodeId, _: &str) -> Result<(), String> {
            while self.hangs.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
            self.pressed.lock().unwrap().push(id);
            Ok(())
        }
        fn focus(&mut self, _: &App, _: NodeId) -> Result<(), String> {
            unreachable!()
        }
        fn set_text(&mut self, _: &App, _: NodeId, _: &str) -> Result<(), String> {
            unreachable!()
        }
        fn insert_text(&mut self, _: &App, _: NodeId, _: &str) -> Result<(), String> {
            unreachable!()
        }
        fn picture(&mut self, _: &App, _: u32) -> Result<String, String> {
            unreachable!()
        }
    }

    /// Answers `says`, or waits for nobody.
    #[derive(Clone, Default)]
    struct Screen {
        says: Arc<Mutex<Option<Said>>>,
        shown: Arc<Mutex<Option<String>>>,
        request: Arc<Mutex<Option<bool>>>,
        sign: Arc<Mutex<String>>,
    }

    impl Ui for Screen {
        fn ask(&self, _: &Question, is_gone: &dyn Fn() -> bool) -> Said {
            loop {
                if let Some(said) = *self.says.lock().unwrap() {
                    return said;
                }
                if is_gone() {
                    return Said::Nothing;
                }
                std::thread::sleep(Duration::from_millis(1));
            }
        }
        fn show_request(&self, agent: &str, text: &str) {
            *self.shown.lock().unwrap() = Some(format!("{agent}: {text}"));
        }
        fn request_answer(&self) -> Option<bool> {
            *self.request.lock().unwrap()
        }
        fn hide_request(&self) {
            *self.shown.lock().unwrap() = None;
        }
        fn show_sign(&self, agent: &str, app: &str, _: Level) {
            *self.sign.lock().unwrap() = format!("{agent}: {app}");
        }
        fn permit(&self, _: &str) {}
    }

    struct Line(mpsc::Sender<Vec<u8>>);
    impl Write for Line {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.send(bytes.to_vec()).map_err(|_| std::io::ErrorKind::BrokenPipe)?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    struct Lines(mpsc::Receiver<Vec<u8>>, Vec<u8>);
    impl Read for Lines {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            if self.1.is_empty() {
                self.1 = self.0.recv().unwrap_or_default();
            }
            let n = into.len().min(self.1.len());
            into[..n].copy_from_slice(&self.1[..n]);
            self.1.drain(..n);
            Ok(n)
        }
    }

    /// cozzle's end.
    struct Talk {
        server: Arc<Server<Desk>>,
        desk: Desk,
        screen: Screen,
        to: Option<Line>,
        from: BufReader<Lines>,
        left: Arc<AtomicBool>,
        /// What `leave` was told.
        by_person: Arc<AtomicBool>,
        is_cozzle: Arc<AtomicBool>,
    }

    impl Talk {
        fn new(says: Option<Said>) -> Self {
            let (desk, screen, left) = (Desk::default(), Screen::default(), Arc::new(AtomicBool::new(false)));
            *screen.says.lock().unwrap() = says;
            let ((to, requests), (answers, from)) = (mpsc::channel(), mpsc::channel());
            let by_person = Arc::new(AtomicBool::new(false));
            let leave = { let (left, by) = (left.clone(), by_person.clone()); Box::new(move |by_person: bool| { by.store(by_person, Ordering::SeqCst); left.store(true, Ordering::SeqCst) }) };
            let engine = Engine::new(desk.clone(), false);
            let server = Server::new(engine, Box::new(screen.clone()), Box::new(Line(answers)), leave);
            let me = server.clone();
            let is_cozzle = Arc::new(AtomicBool::new(true));
            let is_it = is_cozzle.clone();
            std::thread::spawn(move || me.listen(BufReader::new(Lines(requests, Vec::new())), || is_it.load(Ordering::SeqCst)));
            Self { server, desk, screen, to: Some(Line(to)), from: BufReader::new(Lines(from, Vec::new())), left, by_person, is_cozzle }
        }

        fn confirmed() -> Self {
            let mut talk = Self::new(Some(Said::Yes));
            talk.send(json!({ "id": 1, "op": "open", "session": "s", "agent": "A", "app": "Notes", "level": "control", "reason": "Try" }));
            assert_eq!(talk.read()["ok"]["app"], "Notes");
            assert_eq!(*talk.screen.sign.lock().unwrap(), "A: Notes", "the sign is there before the agent starts");
            talk
        }

        fn send(&mut self, line: Value) {
            writeln!(self.to.as_mut().unwrap(), "{line}").unwrap();
        }

        fn run(&mut self, id: u64, command: &str, args: Value) {
            self.send(json!({ "id": id, "op": "run", "session": "s", "command": command, "args": args }));
        }

        fn read(&mut self) -> Value {
            let mut line = String::new();
            // `writeln!` can come in parts.
            while !line.ends_with('\n') {
                assert!(self.from.read_line(&mut line).unwrap() > 0, "closed after {line:?}");
            }
            serde_json::from_str(&line).unwrap()
        }

        fn has_left(&self) {
            while !self.left.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    #[test]
    fn a_confirmed_command_runs_and_a_refused_one_ends_the_helper() {
        let mut talk = Talk::confirmed();
        talk.run(2, "click", json!({ "target": "text:Bold" }));
        assert_eq!(talk.read()["ok"]["clicked"], "e1");
        assert_eq!(*talk.desk.pressed.lock().unwrap(), [0]);
        for says in [Said::No, Said::Nothing] {
            let mut talk = Talk::new(Some(says));
            talk.send(json!({ "id": 1, "op": "open", "session": "s", "agent": "A", "app": "Notes", "level": "control", "reason": "Try" }));
            // The end is the answer, so nobody hears of the no before cozzle does.
            let end = talk.read();
            assert_eq!((&end["event"], &end["by_person"]), (&json!("ended"), &json!(says == Said::No)));
            assert!(end["why"].as_str().unwrap().starts_with("the user "), "{end}");
            assert!(talk.screen.sign.lock().unwrap().is_empty());
            talk.has_left();
            assert!(!talk.by_person.load(Ordering::SeqCst), "no stop");
        }
    }

    #[test]
    fn it_leaves_when_cozzle_closes_or_is_silent_or_the_person_stops_it() {
        let mut talk = Talk::confirmed();
        talk.to = None;
        assert_eq!(talk.read(), json!({ "event": "ended", "why": "cozzle closed", "by_person": false, "stopped": false }));
        talk.has_left();

        let mut talk = Talk::confirmed();
        talk.server.tick();
        assert!(!talk.left.load(Ordering::SeqCst), "it just spoke");
        *lock(&talk.server.heard) = Instant::now().checked_sub(SILENCE).unwrap();
        talk.server.tick();
        assert!(talk.read()["why"].as_str().unwrap().contains("stopped answering"));
        talk.has_left();

        let mut talk = Talk::confirmed();
        talk.server.end("the user pressed Stop");
        assert_eq!(talk.read()["why"], "the user pressed Stop");
        talk.has_left();
        talk.run(3, "click", json!({ "target": "text:Bold" }));
        assert!(talk.read()["error"].is_string());
        assert!(talk.desk.pressed.lock().unwrap().is_empty());
    }

    #[test]
    fn a_stop_does_not_wait_for_an_app_that_hangs() {
        let mut talk = Talk::confirmed();
        talk.desk.hangs.store(true, Ordering::SeqCst);
        talk.run(2, "click", json!({ "target": "text:Bold" }));
        while talk.server.try_engine(|_| ()).is_some() {
            std::thread::sleep(Duration::from_millis(1));
        }
        talk.server.end_by_person("the user pressed Stop");
        assert_eq!(talk.read()["by_person"], true);
        assert!(talk.left.load(Ordering::SeqCst), "while the app still hangs");
        talk.desk.hangs.store(false, Ordering::SeqCst);
    }

    /// Another thread holds the engine all the time, as the overlay and the clock do in turns.
    #[test]
    fn a_no_is_not_lost_while_the_engine_is_busy() {
        let mut talk = Talk::new(None);
        talk.send(json!({ "id": 1, "op": "open", "session": "s", "agent": "A", "app": "Notes", "level": "see", "reason": "Try" }));
        while talk.server.try_engine(|_| ()).is_some() {
            std::thread::sleep(Duration::from_millis(1));
        }
        let (server, is_over) = (talk.server.clone(), Arc::new(AtomicBool::new(false)));
        let over = is_over.clone();
        // Takes the engine as soon as the question gives it back.
        let busy = std::thread::spawn(move || server.engine(|_| while !over.load(Ordering::SeqCst) { std::thread::yield_now() }));
        // A command meanwhile does not wait for the engine either.
        talk.run(2, "click", json!({ "target": "text:Bold" }));
        assert_eq!(talk.read(), json!({ "id": 2, "error": NOT_ALLOWED }));
        *talk.screen.says.lock().unwrap() = Some(Said::No);
        let end = talk.read();
        assert_eq!((&end["event"], &end["by_person"]), (&json!("ended"), &json!(true)));
        talk.has_left();
        assert!(!talk.by_person.load(Ordering::SeqCst), "no stop");
        is_over.store(true, Ordering::SeqCst);
        busy.join().unwrap();
    }

    /// The clock notices the end, or cozzle closes, right when the person presses.
    #[test]
    fn a_stop_counts_whatever_else_ends_it() {
        for _ in 0..50 {
            let talk = Talk::confirmed();
            let (one, other) = (talk.server.clone(), talk.server.clone());
            let threads = [
                std::thread::spawn(move || one.end("cozzle closed")),
                std::thread::spawn(move || other.end_by_person("the user pressed Stop")),
            ];
            threads.into_iter().for_each(|t| t.join().unwrap());
            talk.has_left();
            // `leave` hears of a stop that came before it.
            assert!(talk.server.is_by_person());
        }
        let mut talk = Talk::confirmed();
        talk.server.has_stopped.store(true, Ordering::SeqCst);
        talk.server.end("cozzle closed");
        assert_eq!(talk.read()["by_person"], true);
        assert!(talk.by_person.load(Ordering::SeqCst));
    }

    #[test]
    fn a_question_nobody_waits_for_is_taken_away() {
        let mut talk = Talk::new(None);
        talk.send(json!({ "id": 1, "op": "open", "session": "s", "agent": "A", "app": "Notes", "level": "see", "reason": "Try" }));
        while !lock(&talk.server.under_way).contains_key(&1) {
            std::thread::sleep(Duration::from_millis(1));
        }
        talk.send(json!({ "op": "cancel", "of": 1 }));
        assert!(talk.read()["why"].as_str().unwrap().contains("did not answer"));
        talk.has_left();
    }

    #[test]
    fn a_mark_with_a_question_answers_when_it_ends_and_others_go_on() {
        let mut talk = Talk::confirmed();
        talk.run(2, "draw", json!({ "shape": "rect", "x": 1.0, "y": 1.0, "w": 9.0, "h": 9.0, "ask": "Which?", "choices": "A|B" }));
        talk.run(3, "exists", json!({ "target": "text:Bold" }));
        let first = talk.read();
        assert_eq!((&first["id"], &first["ok"]["exists"]), (&json!(3), &json!(true)));
        while talk.server.engine(|e| e.marks.all().is_empty()) {
            std::thread::sleep(Duration::from_millis(1));
        }
        use super::super::marks::End;
        talk.server.engine(|e| e.marks.answer(1, End::Answered { answer: "B".into(), choice: Some(2) }));
        let said = talk.read();
        assert_eq!((&said["id"], &said["ok"]["result"], &said["ok"]["choice"]), (&json!(2), &json!("answered"), &json!(2)));
        // Whoever asked is gone.
        talk.run(4, "draw", json!({ "shape": "rect", "x": 1.0, "y": 1.0, "w": 9.0, "h": 9.0, "ask": "Which?" }));
        while talk.server.engine(|e| e.marks.all().is_empty()) {
            std::thread::sleep(Duration::from_millis(1));
        }
        talk.send(json!({ "op": "cancel", "of": 4 }));
        assert_eq!(talk.read()["ok"]["result"], "cleared");
    }

    #[test]
    fn a_request_to_the_person_ends_as_in_the_browser() {
        let mut talk = Talk::confirmed();
        for (says, result) in [(true, "done"), (false, "skipped")] {
            *talk.screen.request.lock().unwrap() = Some(says);
            talk.run(2, "ask", json!({ "text": "Pick a file" }));
            assert_eq!(talk.read()["ok"]["result"], result);
        }
        *talk.screen.request.lock().unwrap() = None;
        talk.run(3, "ask", json!({ "text": "Pick a file", "timeout": 1 }));
        assert_eq!(talk.read()["ok"]["result"], "timeout");
        talk.run(4, "ask", json!({ "text": "Pick a file", "until": "text:Bold" }));
        assert!(talk.read()["error"].as_str().unwrap().contains("already true"));
        talk.run(5, "ask", json!({ "text": "Pick a file", "until": "text:Finished" }));
        while talk.screen.shown.lock().unwrap().is_none() {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(talk.screen.shown.lock().unwrap().as_deref(), Some("A: Pick a file"));
        talk.run(50, "ask-end", json!({ "done": true }));
        let mut said = [talk.read(), talk.read()];
        said.sort_by_key(|s| s["id"].as_u64());
        assert_eq!((&said[0]["ok"]["result"], &said[1]["ok"]["ended"]), (&json!("done"), &json!("done")));
        talk.run(51, "ask-end", json!({ "done": false }));
        assert!(talk.read()["error"].is_string(), "nothing waits");
        talk.run(5, "ask", json!({ "text": "Pick a file", "until": "text:Finished" }));
        while talk.screen.shown.lock().unwrap().is_none() {
            std::thread::sleep(Duration::from_millis(1));
        }
        talk.desk.has_done.store(true, Ordering::SeqCst);
        assert_eq!(talk.read()["ok"]["result"], "met");
        assert!(talk.screen.shown.lock().unwrap().is_none());
        talk.run(6, "wait", json!({ "gone": "text:Finished", "timeout": 1 }));
        assert!(talk.read()["error"].is_string());
        talk.run(7, "wait", json!({ "target": "text:Finished" }));
        assert_eq!(talk.read()["ok"]["met"], true);
    }

    #[test]
    fn a_line_from_anybody_else_ends_it() {
        let mut talk = Talk::confirmed();
        talk.is_cozzle.store(false, Ordering::SeqCst);
        talk.run(2, "click", json!({ "target": "text:Bold" }));
        assert_eq!(talk.read()["event"], "ended");
        talk.has_left();
        assert!(talk.desk.pressed.lock().unwrap().is_empty());
    }

    #[test]
    fn lines_that_are_no_requests_end_it() {
        for bad in ["not json\n".to_owned(), "x".repeat(10), format!("\"{}\"\n", "x".repeat(LONGEST_LINE as usize))] {
            let mut talk = Talk::confirmed();
            talk.to.as_mut().unwrap().write_all(bad.as_bytes()).unwrap();
            talk.to = None;
            assert_eq!(talk.read()["event"], "ended");
            talk.has_left();
        }
    }
}
