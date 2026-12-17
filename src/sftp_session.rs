//! The connection of one Files tab: a thread that starts ssh, speaks SFTP with it and reports to the view.
//!
//! The thread does one thing at a time, but a transfer looks at new requests between two pieces, so the
//! user can open folders and cancel while a large file is on its way. Dropping the `Session` ends it.

use std::io::{BufRead as _, BufReader};
use std::process::{Child, ChildStdin, ChildStdout, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::i18n::tr;
use crate::remote::Target;
use crate::sftp::{Entry, Error, Kind, Sftp};
use crate::sftp_transfer::{self, By, Clash, Progress, Report, Watch, Way};
use crate::ssh_auth::{self, Files, Route};
use crate::ssh_logins::SshLogin;

/// Progress is shown this often at most.
const SHOW_EVERY: Duration = Duration::from_millis(100);
/// How long a closed tab's connection may take to remove an unfinished upload, and ssh to end by itself.
const CLOSE_WITHIN: Duration = Duration::from_secs(5);
/// How often an idle connection is looked at, so that the tab shows when it is lost.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// How long a folder may take to list. A server could send names without an end, or none.
const ANSWER_WITHIN: Duration = Duration::from_secs(120);

/// The tabs whose connection has not ended. `ssh_auth` knows a connection by its tab, so the next one of a
/// tab starts after the last one ended.
static BUSY: Mutex<Vec<usize>> = Mutex::new(Vec::new());

fn busy() -> MutexGuard<'static, Vec<usize>> {
    BUSY.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps `tab` in `BUSY`.
struct Turn(usize);

impl Turn {
    /// None if the last connection does not end.
    fn wait(tab: usize) -> Option<Self> {
        let until = Instant::now() + CLOSE_WITHIN * 3;
        loop {
            let mut busy = busy();
            if !busy.contains(&tab) {
                busy.push(tab);
                return Some(Self(tab));
            }
            drop(busy);
            if Instant::now() > until {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// A tab of its own for each test.
#[cfg(test)]
pub fn test_tab() -> usize {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);
    NEXT.fetch_sub(1, Ordering::SeqCst)
}

impl Drop for Turn {
    fn drop(&mut self) {
        busy().retain(|tab| *tab != self.0);
    }
}

pub enum Ask {
    List(String),
    /// `List` for a `cozzle` command, which gets the answer itself.
    ListFor(String, crate::ipc::Reply),
    Copy(Way, By, Clash),
    /// Answers `Event::Clash`, for this file or every one after it too.
    Clash(Clash, bool),
    /// Stops the copy under way.
    Cancel,
}

pub enum Event {
    /// Signed in. The absolute path of the folder it starts in, and the saved login's route it took.
    Open(String, Option<Route>),
    Listed(String, Result<Vec<Entry>, Error>),
    Progress(Progress),
    /// A file with this name is there. The copy waits for `Ask::Clash`.
    Clash(String),
    Done(Result<Report, Error>),
    /// A card has to allow the sign-in first (`ssh_auth::Files::Ask`).
    NeedsCard(Route, bool),
    /// The connection did not start or is gone: why, and the unfinished file it left on the server.
    Closed(String, Option<String>),
}

/// What starts a connection. A test starts a local server instead.
pub type Start = Box<dyn FnOnce() -> Files + Send>;

pub fn over_ssh(tab: usize, target: Target, login: Option<SshLogin>) -> Start {
    Box::new(move || ssh_auth::files(tab, &target, login.as_ref()))
}

#[derive(Default)]
struct Shared {
    child: Mutex<Option<Child>>,
    /// The tab does not want the connection any more.
    is_closed: AtomicBool,
    /// Signed in, so closing it waits for an unfinished upload.
    is_open: AtomicBool,
    has_ended: AtomicBool,
}

impl Shared {
    fn child(&self) -> MutexGuard<'_, Option<Child>> {
        self.child.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn kill(&self) {
        if let Some(child) = self.child().as_mut() {
            let _ = child.kill();
        }
    }
}

pub struct Session {
    asks: Option<mpsc::Sender<Ask>>,
    shared: Arc<Shared>,
}

impl Session {
    /// Starts the connection of `tab`. `leftover`: an unfinished file of the last one, removed first.
    pub fn new(tab: usize, start: Start, leftover: Option<String>) -> (Self, smol::channel::Receiver<Event>) {
        let (asks, asked) = mpsc::channel();
        let (events, seen) = smol::channel::unbounded();
        let shared = Arc::new(Shared::default());
        let worker = Worker { tab, asked, events, shared: shared.clone(), temp: leftover };
        let thread = std::thread::Builder::new().name("cozzle-files".into());
        if let Err(e) = thread.spawn(move || worker.run(start)) {
            // The channel closed with the worker, and the view reads that as an end without a reason.
            eprintln!("cozzle: files thread: {e}");
        }
        (Self { asks: Some(asks), shared }, seen)
    }

    /// False once the connection is gone.
    pub fn ask(&self, ask: Ask) -> bool {
        self.asks.as_ref().is_some_and(|asks| asks.send(ask).is_ok())
    }

    /// Ends a connection that does not answer any more.
    pub fn kill(&self) {
        self.shared.kill();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shared.is_closed.store(true, Ordering::SeqCst);
        // The worker sees this between two pieces, stops and tidies up.
        self.asks = None;
        if !self.shared.is_open.load(Ordering::SeqCst) {
            return self.shared.kill();
        }
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            let until = Instant::now() + CLOSE_WITHIN;
            while !shared.has_ended.load(Ordering::SeqCst) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(50));
            }
            shared.kill();
        });
    }
}

type Client = Sftp<ChildStdout, ChildStdin>;

struct Worker {
    tab: usize,
    asked: mpsc::Receiver<Ask>,
    events: smol::channel::Sender<Event>,
    shared: Arc<Shared>,
    /// The unfinished file on the server.
    temp: Option<String>,
}

impl Worker {
    fn tell(&self, event: Event) {
        self.events.try_send(event).ok();
    }

    fn run(mut self, start: Start) {
        let Some(_turn) = Turn::wait(self.tab) else {
            return self.close(tr("remote.error.connect").into());
        };
        if self.shared.is_closed.load(Ordering::SeqCst) {
            return;
        }
        let (command, route) = match start() {
            Files::Go(command, route) => (command, route),
            Files::Ask(route, clicked) => return self.tell(Event::NeedsCard(route, clicked)),
            Files::Off => return self.close(tr("policy.off").into()),
            Files::Failed(reason) => return self.close(reason),
        };
        let mut said = None;
        let lost = match self.connect(*command, &mut said) {
            Ok(mut sftp) => self.serve(&mut sftp, route),
            Err(Error::Local(_)) => return self.close(tr("remote.error.no_ssh").into()),
            Err(e) => Some(e),
        };
        // The pipes are closed now, at which ssh ends by itself.
        let code = self.wait();
        let said = said.and_then(|s: std::thread::JoinHandle<String>| s.join().ok()).unwrap_or_default();
        let was_open = self.shared.is_open.load(Ordering::SeqCst);
        // Later it only says in its own words that the connection broke.
        let why = ssh_auth::why_not(self.tab).or((!was_open && !said.is_empty()).then_some(said));
        // After `why_not`, and before the view can start the next connection of this tab.
        ssh_auth::ended(self.tab, code);
        self.shared.has_ended.store(true, Ordering::SeqCst);
        if lost.is_some() {
            let plain = if was_open { "remote.error.closed" } else { "remote.error.connect" };
            self.close(why.unwrap_or_else(|| tr(plain).into()));
        }
    }

    fn close(&self, reason: String) {
        self.tell(Event::Closed(reason, self.temp.clone()));
    }

    /// Starts ssh and greets the server. `said` gets a thread that returns ssh's last line.
    fn connect(
        &self,
        mut command: std::process::Command,
        said: &mut Option<std::thread::JoinHandle<String>>,
    ) -> Result<Client, Error> {
        let here = |e: std::io::Error| Error::Local(e.to_string());
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(here)?;
        ssh_auth::child_started(self.tab, child.id());
        let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        *self.shared.child() = Some(child);
        if self.shared.is_closed.load(Ordering::SeqCst) {
            self.shared.kill();
        }
        let (Some(to), Some(from), Some(errors)) = pipes else { return Err(Error::Lost(String::new())) };
        *said = Some(std::thread::spawn(move || last_line(errors)));
        Sftp::start(from, to)
    }

    /// Waits for ssh, and ends it if it stays.
    fn wait(&self) -> Option<i32> {
        let until = Instant::now() + CLOSE_WITHIN;
        loop {
            let mut child = self.shared.child();
            let child = child.as_mut()?;
            match child.try_wait() {
                Ok(Some(status)) => return status.code(),
                Ok(None) if Instant::now() < until => {}
                _ => {
                    let _ = child.kill();
                    return child.wait().ok()?.code();
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Does what the view asks until the tab closes (None) or the connection is gone.
    fn serve(&mut self, sftp: &mut Client, route: Option<Route>) -> Option<Error> {
        let home = match sftp.realpath(".") {
            Ok(home) => home,
            Err(e) => return Some(e),
        };
        self.shared.is_open.store(true, Ordering::SeqCst);
        self.tell(Event::Open(home, route));
        if let Some(temp) = self.temp.take() {
            let _limit = self.limit();
            sftp.remove(&temp).ok();
        }
        loop {
            let ask = match self.asked.recv_timeout(LOOK_EVERY) {
                Ok(ask) => ask,
                Err(mpsc::RecvTimeoutError::Timeout) if self.has_exited() => return Some(Error::Lost(String::new())),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(mpsc::RecvTimeoutError::Disconnected) => return None,
            };
            let lost = match ask {
                Ask::Copy(way, by, clash) => self.copy(sftp, &way, by, clash),
                ask => self.answer(sftp, ask),
            };
            if lost.is_some() {
                return lost;
            }
        }
    }

    /// Ends the connection unless the result is dropped in time.
    fn limit(&self) -> mpsc::Sender<()> {
        let (done, waits) = mpsc::channel();
        let shared = self.shared.clone();
        std::thread::spawn(move || {
            if waits.recv_timeout(ANSWER_WITHIN) == Err(mpsc::RecvTimeoutError::Timeout) {
                shared.kill();
            }
        });
        done
    }

    /// ssh ended by itself.
    fn has_exited(&self) -> bool {
        self.shared.child().as_mut().is_none_or(|child| !matches!(child.try_wait(), Ok(None)))
    }

    /// Lists a folder. Gives the error if the connection is gone.
    fn answer(&self, sftp: &mut Client, ask: Ask) -> Option<Error> {
        let (path, reply) = match ask {
            Ask::List(path) => (path, None),
            Ask::ListFor(path, reply) => (path, Some(reply)),
            // Nothing is under way.
            Ask::Copy(..) | Ask::Clash(..) | Ask::Cancel => return None,
        };
        let limit = self.limit();
        // Every link in the path resolved, so that "up" leads where the user came from.
        let real = sftp.realpath(&path);
        let path = real.clone().unwrap_or(path);
        let list = real.and_then(|real| sftp.list(&real));
        drop(limit);
        let lost = list.as_ref().err().filter(|e| matches!(e, Error::Lost(_))).cloned();
        match reply {
            Some(reply) => {
                let answer = list.map(|list| list_json(&path, &list)).map_err(|e| error_text(&e));
                reply.try_send(answer).ok();
            }
            None => self.tell(Event::Listed(path, list)),
        }
        lost
    }

    fn copy(&mut self, sftp: &mut Client, way: &Way, by: By, clash: Clash) -> Option<Error> {
        let mut temp = self.temp.take();
        let mut watch = CopyWatch { worker: self, shown: None, for_all: None, is_stopped: false };
        let done = sftp_transfer::run(sftp, way, by, clash, &mut watch, &mut temp);
        self.temp = temp;
        let lost = done.as_ref().err().filter(|e| matches!(e, Error::Lost(_))).cloned();
        // `Closed` ends the copy then, and the next one must not start on this connection.
        if lost.is_none() {
            self.tell(Event::Done(done));
        }
        lost
    }
}

struct CopyWatch<'a> {
    worker: &'a Worker,
    shown: Option<Instant>,
    /// What the user said for every file.
    for_all: Option<Clash>,
    is_stopped: bool,
}

impl CopyWatch<'_> {
    /// Handles one request during the copy. Gives the answer to a clash.
    fn handle(&mut self, sftp: &mut Client, ask: Ask) -> Option<Clash> {
        match ask {
            Ask::Cancel => self.is_stopped = true,
            Ask::Clash(clash, for_all) => {
                self.for_all = for_all.then_some(clash);
                return Some(clash);
            }
            // A lost connection shows at the next piece.
            ask => _ = self.worker.answer(sftp, ask),
        }
        None
    }
}

impl Watch<ChildStdout, ChildStdin> for CopyWatch<'_> {
    fn go_on(&mut self, sftp: &mut Client, progress: &Progress) -> bool {
        if self.shown.is_none_or(|at| at.elapsed() >= SHOW_EVERY) {
            self.shown = Some(Instant::now());
            self.worker.tell(Event::Progress(*progress));
        }
        loop {
            match self.worker.asked.try_recv() {
                Ok(ask) => _ = self.handle(sftp, ask),
                Err(mpsc::TryRecvError::Empty) => return !self.is_stopped,
                Err(mpsc::TryRecvError::Disconnected) => return false,
            }
        }
    }

    fn clash(&mut self, sftp: &mut Client, name: &str) -> Option<Clash> {
        if self.for_all.is_some() {
            return self.for_all;
        }
        self.worker.tell(Event::Clash(name.to_owned()));
        while !self.is_stopped {
            let ask = self.worker.asked.recv().ok()?;
            if let Some(clash) = self.handle(sftp, ask) {
                return Some(clash);
            }
        }
        None
    }
}

/// The last line ssh wrote, for a message.
fn last_line(from: impl std::io::Read) -> String {
    const MAX: usize = 200;
    let mut last = String::new();
    let mut from = BufReader::new(from);
    let mut line = Vec::new();
    // Text from a server's login message can have any length.
    while std::io::Read::take(&mut from, 64 * 1024).read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        let text = crate::app::one_line(&String::from_utf8_lossy(&line), MAX);
        if !text.is_empty() {
            last = text;
        }
        line.clear();
    }
    last
}

fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Folder => "folder",
        Kind::File => "file",
        Kind::Link => "link",
        Kind::Special => "special",
    }
}

fn list_json(path: &str, list: &[Entry]) -> serde_json::Value {
    let entry = |e: &Entry| json!({ "name": e.name, "kind": kind_name(e.kind), "size": e.attrs.size, "modified": e.attrs.mtime });
    json!({ "path": path, "entries": list.iter().map(entry).collect::<Vec<_>>() })
}

/// An error in the user's words. What a server said is shown as one plain line.
pub fn error_text(error: &Error) -> String {
    let key = match error {
        Error::Lost(_) => "remote.error.closed",
        Error::NotFound => "files.error.not_found",
        Error::Permission => "files.error.permission",
        Error::TooMany => "files.error.too_many",
        Error::Exists(_) => "files.skip.exists",
        Error::Cancelled => "files.cancelled",
        Error::Server(text) | Error::Local(text) => return crate::app::one_line(text, 200),
    };
    tr(key).to_owned()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::sftp::test_server;

    #[test]
    fn a_tab_has_one_connection_at_a_time() {
        let tab = test_tab();
        let first = Turn::wait(tab).unwrap();
        let (done, waits) = mpsc::channel();
        let next = std::thread::spawn(move || {
            let turn = Turn::wait(tab);
            waits.recv().unwrap();
            turn.is_some()
        });
        assert!(busy().contains(&tab) && Turn::wait(test_tab()).is_some());
        drop(first);
        done.send(()).unwrap();
        assert!(next.join().unwrap() && !busy().contains(&tab));
    }

    /// A session with the system's own `sftp-server` in place of ssh.
    fn session(leftover: Option<String>) -> Option<(Session, smol::channel::Receiver<Event>)> {
        let program = test_server::program()?;
        let start = Box::new(move || Files::Go(crate::background::command(program).into(), None));
        Some(Session::new(test_tab(), start, leftover))
    }

    fn next(events: &smol::channel::Receiver<Event>) -> Event {
        loop {
            match events.recv_blocking().expect("the session goes on") {
                Event::Progress(_) => {}
                event => return event,
            }
        }
    }

    struct Dir(std::path::PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("cozzle-files-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("here")).unwrap();
            std::fs::create_dir_all(dir.join("there")).unwrap();
            Self(dir.canonicalize().unwrap())
        }
        fn path(&self, name: &str) -> String {
            self.0.join(name).to_str().unwrap().to_owned()
        }
        fn up(&self, name: &str) -> Way {
            Way::Up { from: self.0.join("here").join(name), to: self.path("there") }
        }
        fn names(&self, dir: &str) -> Vec<String> {
            let mut names: Vec<_> = std::fs::read_dir(self.0.join(dir)).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
            names.sort();
            names
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn lists_while_a_copy_waits_for_an_answer_and_remembers_it_for_all() {
        let dir = Dir::new("ask");
        for name in ["a", "b"] {
            std::fs::create_dir_all(dir.0.join("here/app")).unwrap();
            std::fs::create_dir_all(dir.0.join("there/app")).unwrap();
            std::fs::write(dir.0.join("here/app").join(name), "new").unwrap();
            std::fs::write(dir.0.join("there/app").join(name), "old").unwrap();
        }
        let leftover = dir.path("there/.cozzle-x.part");
        std::fs::write(&leftover, "half").unwrap();
        let Some((session, events)) = session(Some(leftover)) else { return };
        assert!(matches!(next(&events), Event::Open(home, None) if home.starts_with('/')));
        session.ask(Ask::Copy(dir.up("app"), By::User, Clash::Ask));
        assert!(matches!(next(&events), Event::Clash(name) if name.starts_with("app/")));
        session.ask(Ask::List(dir.path("there/app/..")));
        let Event::Listed(path, Ok(list)) = next(&events) else { panic!("listed") };
        // The file the last connection left is gone, and the path is the plain one.
        assert_eq!((path, list.len(), list[0].name.as_str()), (dir.path("there"), 1, "app"));
        session.ask(Ask::Clash(Clash::Replace, true));
        let Event::Done(Ok(report)) = next(&events) else { panic!("copied, asking once") };
        assert_eq!(report.files, 2);
        assert_eq!(std::fs::read_to_string(dir.0.join("there/app/b")).unwrap(), "new");
        let (reply, answer) = smol::channel::bounded(1);
        session.ask(Ask::ListFor(dir.path("there"), reply));
        let json = answer.recv_blocking().unwrap().unwrap();
        assert_eq!((json["entries"][0]["name"].as_str(), json["entries"][0]["kind"].as_str()), (Some("app"), Some("folder")));
        session.ask(Ask::List(dir.path("none")));
        assert!(matches!(next(&events), Event::Listed(_, Err(Error::NotFound))));
    }

    #[test]
    fn closing_the_tab_removes_the_unfinished_upload() {
        let dir = Dir::new("close");
        std::fs::write(dir.0.join("here/f"), "new").unwrap();
        std::fs::write(dir.0.join("there/f"), "old").unwrap();
        // A sparse file of a terabyte keeps the copy going until the tab closes.
        std::fs::File::create(dir.0.join("here/big")).unwrap().set_len(1 << 40).unwrap();
        let Some((session, events)) = session(None) else { return };
        assert!(matches!(next(&events), Event::Open(..)));
        session.ask(Ask::Copy(dir.up("big"), By::User, Clash::Ask));
        while !matches!(events.recv_blocking(), Ok(Event::Progress(p)) if p.bytes > 0) {}
        assert_eq!(dir.names("there").len(), 2);
        let shared = session.shared.clone();
        drop(session);
        let start = Instant::now();
        while !shared.has_ended.load(Ordering::SeqCst) {
            assert!(start.elapsed() < Duration::from_secs(60), "the connection ends");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(dir.names("there"), ["f"]);
    }

    #[test]
    fn a_dead_connection_says_why_and_what_it_left() {
        let dir = Dir::new("dead");
        std::fs::File::create(dir.0.join("here/big")).unwrap().set_len(1 << 40).unwrap();
        let Some((session, events)) = session(None) else { return };
        assert!(matches!(next(&events), Event::Open(..)));
        session.ask(Ask::Copy(dir.up("big"), By::User, Clash::Ask));
        while !matches!(events.recv_blocking(), Ok(Event::Progress(p)) if p.bytes > 0) {}
        session.kill();
        let Event::Closed(_, Some(left)) = next(&events) else { panic!("closed") };
        assert!(std::path::Path::new(&left).exists());
        // What ssh said is the reason.
        let mut command = crate::background::command("/bin/sh");
        command.args(["-c", "echo first >&2; printf 'no \\033[8mway\\n\\n' >&2; exit 255"]);
        let (_session, events) = Session::new(test_tab(), Box::new(move || Files::Go(command.into(), None)), None);
        assert!(matches!(next(&events), Event::Closed(reason, None) if reason == "no [8mway"));
    }
}
