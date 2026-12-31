//! cozzle's side of computer use: which mode is in force, and the line to the helper that serves one confirmation.
//!
//! The mode is not cozzle's to say. macOS holds it as the permission of one of two helpers (`computer::mac_identity`),
//! and it is read from there each time. cozzle keeps only a lower limit in a file, for when the user turned the mode down
//! and macOS kept the permission. Writing that file can take away, never give.

use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Write as _};
use std::net::Shutdown;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::computer_mode::{Mode, STOP_TAKES_PERMISSION};
use crate::ipc::Reply;

pub use crate::pty_proto::UnixStream as Stream;

/// For agents, where the desktop cannot be used.
#[cfg(any(test, not(any(target_os = "macos", target_os = "linux", windows))))]
pub const NOT_HERE: &str = "computer use does not work on this system yet; ask the user to do this step, or use `cozzle browser` for a page";
pub const OFF: &str = "computer use is off. Only the user can turn it on, in Settings > Permissions; `cozzle computer settings` shows it to them";
const BY_POLICY: &str = "the organization's policy (computerUse) forbids computer use; ask the user to do this step";
/// macOS gave cozzle itself the permission, and every program in its terminals has it too.
pub const LEAKS: &str = "cozzle itself has the Accessibility permission, so any program in a cozzle terminal could use the desktop without asking. Computer use stays off until the user removes cozzle and cozzle-cli under System Settings > Privacy & Security > Accessibility";
const NO_CONFIRMATION: &str = "no app is confirmed for you; run `cozzle computer use <app> --reason \"<why>\"` and wait for the user";
/// How long a helper may take to start and say hello.
const HELLO: Duration = Duration::from_secs(10);

fn lock<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a helper says first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hello {
    /// macOS lets it use other apps.
    pub allowed: bool,
    /// macOS lets it take pictures.
    pub pictures: bool,
}

/// A started helper.
pub struct Helper {
    pub hello: Hello,
    from: BufReader<Stream>,
    to: Stream,
}

/// What of the computer this file needs. Tests put a made-up one in its place, so none starts a helper or changes a
/// permission.
pub trait System: Send + Sync {
    /// Starts the helper that stands for `mode` and connects to it.
    fn start(&self, mode: Mode) -> Result<Stream, String>;
    /// Asks macOS to take the permission of that helper away, and the one for pictures too when the user chose another
    /// mode. Does not wait for ever: the helper says whether it worked.
    fn reset(&self, mode: Mode, with_pictures: bool);
    /// Whether macOS gave cozzle itself, or the host of its terminals, the permission.
    fn has_leak(&self) -> bool;
    /// The host of the terminals is older than cozzle and does not say whether it has the permission.
    fn is_host_unknown(&self) -> bool {
        false
    }
}

/// macOS still lists a helper that asks less than the user chose. Only a file would hold it back then, and a file is no
/// guard: nothing runs until the user removes the entry.
pub const STUCK: &str = if cfg!(target_os = "linux") {
    "computer use stays off: a permission above what the user chose is still in /var/lib/cozzle-computer-use. Only an administrator can remove it"
} else if cfg!(windows) {
    "computer use stays off: a permission above what the user chose is still in the registry under HKEY_LOCAL_MACHINE\\SOFTWARE\\cozzle\\ComputerUse. Only an administrator can remove it"
} else {
    "computer use stays off: macOS kept a permission above what the user chose. Only the user can remove it, under System Settings > Privacy & Security > Accessibility"
};
/// The user said no or stop. An agent that asks again and again would wear them down.
pub const STOPPED: &str = "the user stopped or declined computer use for you. It stays that way until they press Allow Again in Settings > Permissions; do not ask for it, and tell them what is left to do";
const SILENT: &str = "the computer use helper did not answer; ask the user to restart cozzle, and to install it again if that does not help";

fn hello(system: &dyn System, mode: Mode) -> Result<Helper, String> {
    let to = system.start(mode)?;
    to.set_read_timeout(Some(HELLO)).ok();
    let mut from = BufReader::new(to.try_clone().map_err(|e| e.to_string())?);
    let mut line = String::new();
    from.read_line(&mut line).ok().filter(|n| *n > 0).ok_or(SILENT)?;
    let said: Value = serde_json::from_str(&line).map_err(|_| SILENT)?;
    // A helper that stands for another mode is not the one that was started.
    if said["hello"]["mode"] != mode.name() {
        return Err(SILENT.into());
    }
    to.set_read_timeout(None).ok();
    let hello = Hello { allowed: said["hello"]["allowed"] == true, pictures: said["hello"]["pictures"] == true };
    Ok(Helper { hello, from, to })
}

/// The file with the limit, and the mode that was in force last, to tell a permission macOS dropped from one that
/// never was.
fn file() -> Option<PathBuf> {
    // The settings folder of a test belongs to its thread, and the line has threads of its own.
    #[cfg(test)]
    if let Some(file) = lock(&TEST_FILE).clone() {
        return Some(file);
    }
    Some(crate::settings::config_dir()?.join("computer-use.json"))
}

/// The choice made in this run of cozzle. It counts over the file, which any program can change.
static CHOSEN: Mutex<Option<Mode>> = Mutex::new(None);

/// Who may not start again, after the user said no or stop. This, `CHOSEN` and the file change only while `LINE` is
/// locked, so a confirmation that is about to start sees each change.
#[derive(Default)]
struct Stopped {
    /// By the tab that opened the others (`open`): a new process or tab is not somebody else.
    roots: Vec<usize>,
    /// Without questions another tab would simply go on, so all are held.
    is_all: bool,
}

static HELD: Mutex<Stopped> = Mutex::new(Stopped { roots: Vec::new(), is_all: false });

/// The apps the user allowed by the question that "On, without asking" asks the first time (`engine::identity`), and how
/// far. It counts for every agent, as the card says, until the user presses Stop or changes the setting.
/// Kept in memory, so cozzle asks once after each start. Not in a file or the keychain: any program of the user can write
/// there, the agent included, and allow itself an app that way. macOS keeps nothing for a program without a team of its
/// own that others cannot write.
static KNOWN: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

/// Holds whoever used the line that the user ended. `has_stopped`: with Stop, and not with a no to one app.
fn hold(system: &dyn System, line: &Line, has_stopped: bool, path: Option<&Path>) {
    let is_all = line.mode == Mode::Bypass && has_stopped;
    {
        let _line = lock(&LINE);
        if has_stopped {
            lock(&KNOWN).clear();
        }
        lock(&HELD).roots.push(line.root);
        lock(&HELD).is_all |= is_all;
        if is_all && STOP_TAKES_PERMISSION {
            // Not seen any more: the user took it away and not macOS.
            keep(path, kept(path).0, Mode::Off).ok();
        }
    }
    if is_all && STOP_TAKES_PERMISSION {
        // The helper takes its permission away when it leaves. This sees to it, also when it could not.
        let _ = ask_both(system, path);
    }
}

fn is_held(root: usize, path: Option<&Path>) -> bool {
    kept(path).2 || lock(&HELD).roots.contains(&root)
}

fn release(path: Option<&Path>) {
    let _line = lock(&LINE);
    let (limit, seen, _) = kept(path);
    *lock(&HELD) = Stopped::default();
    keep(path, limit, seen).ok();
}

/// The limit the user chose last, the mode seen last, and whether all agents are held. No file: no choice was made, so
/// nothing is on. A file that cannot be read or understood means off and held. It is a reminder and no guard: what
/// holds after a restart is what macOS took away.
fn kept(path: Option<&Path>) -> (Mode, Mode, bool) {
    let text = path.and_then(|p| std::fs::read_to_string(p).ok());
    let is_stopped = |value: &Value| STOP_TAKES_PERMISSION && text.is_some() && value["stopped"] != false;
    let value: Value = text.as_deref().and_then(|text| serde_json::from_str(text).ok()).unwrap_or_default();
    let mode = |key: &str| value[key].as_str().and_then(Mode::parse).unwrap_or_default();
    let limit = lock(&CHOSEN).map_or_else(|| mode("limit"), |chosen| chosen.min(mode("limit")));
    (limit, mode("seen"), is_stopped(&value) || lock(&HELD).is_all)
}

/// The most that macOS may permit now: the user's choice, and not more than asking after a stop that took the
/// permission.
fn ceiling(path: Option<&Path>) -> Mode {
    let (chosen, _, is_all) = kept(path);
    if is_all && STOP_TAKES_PERMISSION { chosen.min(Mode::Ask) } else { chosen }
}

/// Asks both helpers what macOS gave them. What it kept above the `ceiling` it is told to take away again.
fn ask_both(system: &dyn System, path: Option<&Path>) -> [(Mode, Result<Helper, String>); 2] {
    [Mode::Ask, Mode::Bypass].map(|mode| {
        let mut said = hello(system, mode);
        // The limit is read after the answer: the user may have raised it meanwhile.
        if said.as_ref().is_ok_and(|helper| helper.hello.allowed) && mode > ceiling(path) {
            system.reset(mode, false);
            said = hello(system, mode);
        }
        (mode, said)
    })
}

fn keep(path: Option<&Path>, limit: Mode, seen: Mode) -> Result<(), String> {
    let text = format!("{}\n", json!({ "limit": limit.name(), "seen": seen.name(), "stopped": lock(&HELD).is_all }));
    if let Some((path, folder, name)) = path.and_then(|p| Some((p, p.parent()?, p.file_name()?))) {
        crate::agent_state::write_private(folder, &name.to_string_lossy(), text.as_bytes());
        if std::fs::read_to_string(path).is_ok_and(|now| now == text) {
            return Ok(());
        }
    }
    Err("could not save the setting for computer use".into())
}

/// What the settings and `cozzle computer status` show, read from the system just now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// In force.
    pub mode: Mode,
    /// What the user chose. Above `mode` while macOS has not given the permission.
    pub chosen: Mode,
    /// The most the organization allows.
    pub policy: Mode,
    pub pictures: bool,
    /// macOS dropped the permission that was in force, as after an update with another signature.
    pub is_lost: bool,
    /// macOS still lists a permission above what the user chose. Nothing runs (`STUCK`).
    pub is_stuck: bool,
    pub has_leak: bool,
    /// `System::is_host_unknown`. Holds nothing up: after an update that is the normal case until the terminals end.
    pub is_host_unknown: bool,
    /// The user stopped an agent or said no, and has not allowed it again.
    pub is_stopped: bool,
    /// A helper did not start or answer.
    pub is_broken: bool,
}

impl Found {
    /// Why nothing runs. None: it does.
    pub fn problem(&self) -> Option<&'static str> {
        match self {
            _ if self.policy == Mode::Off => Some(BY_POLICY),
            _ if self.has_leak => Some(LEAKS),
            _ if self.is_stuck => Some(STUCK),
            Found { mode: Mode::Off, chosen: Mode::Bypass, is_stopped: true, .. } => Some(STOPPED),
            Found { mode: Mode::Off, is_broken: true, .. } => Some(SILENT),
            Found { mode: Mode::Off, .. } => Some(OFF),
            _ => None,
        }
    }
}

fn is_stuck(allowed: &[Mode], chosen: Mode) -> bool {
    allowed.iter().any(|m| *m > chosen)
}

/// Reads the state from both helpers.
fn look(system: &dyn System, policy: Mode, path: Option<&Path>) -> Found {
    let is_stopped = {
        let _line = lock(&LINE);
        // The file of an earlier run may say so.
        let is_all = kept(path).2;
        let mut held = lock(&HELD);
        held.is_all |= is_all;
        is_all || !held.roots.is_empty()
    };
    let hellos = ask_both(system, path).map(|(mode, said)| (mode, said.map(|helper| helper.hello)));
    let is_broken = hellos.iter().any(|(_, said)| said.is_err());
    let hellos = hellos.map(|(mode, said)| (mode, said.unwrap_or_default()));
    let allowed: Vec<Mode> = hellos.iter().filter(|(_, h)| h.allowed).map(|(m, _)| *m).collect();
    let _line = lock(&LINE);
    let (chosen, seen, is_all) = kept(path);
    let is_stuck = is_stuck(&allowed, ceiling(path));
    let mode = if is_stuck { Mode::Off } else { Mode::in_force(&allowed, policy.min(chosen)) };
    let pictures = hellos.iter().any(|(m, h)| *m == mode && h.pictures);
    let is_lost = !is_all && mode == Mode::Off && allowed.is_empty() && chosen != Mode::Off && seen != Mode::Off;
    if mode != Mode::Off && seen != mode {
        // Only for the message of a later loss.
        keep(path, chosen, mode).ok();
    }
    Found { mode, chosen, policy, pictures, is_lost, is_stuck, has_leak: system.has_leak(), is_host_unknown: system.is_host_unknown(), is_stopped, is_broken }
}

/// Carries out the user's choice in the settings. Lowering counts at once, whatever macOS says to the rest.
fn choose(system: &dyn System, mode: Mode, path: Option<&Path>) -> Result<(), String> {
    let (line, before, saved) = {
        let mut now = lock(&LINE);
        let before = kept(path).0;
        *lock(&CHOSEN) = Some(mode);
        *lock(&HELD) = Stopped::default();
        lock(&KNOWN).clear();
        (now.take(), before, keep(path, mode, Mode::Off))
    };
    if let Some(line) = line {
        close(&line, "the user changed the setting");
    }
    if mode > before {
        saved.clone()?;
    }
    // One helper at most may hold the permission: with both, taking one away could raise the mode.
    let others = [Mode::Ask, Mode::Bypass].into_iter().filter(|m| *m != mode);
    // macOS reports a failure also for a helper that never had the permission, so the helper itself says how it is.
    let is_reset = |other: Mode| {
        system.reset(other, true);
        hello(system, other).is_ok_and(|helper| !helper.hello.allowed)
    };
    // Each of them, also after one that stayed.
    let reset: Vec<bool> = others.map(is_reset).collect();
    if reset.contains(&false) && mode <= before {
        // `look` tells the user, and nothing runs meanwhile.
        return saved;
    }
    if reset.contains(&false) {
        // Raising on top of a permission that stays would leave two.
        let _line = lock(&LINE);
        *lock(&CHOSEN) = Some(before);
        keep(path, before, Mode::Off)?;
        return Err("macOS did not take the other permission away; turn it off under System Settings > Privacy & Security > Accessibility and choose again".into());
    }
    Ok(())
}

/// A request under way.
struct Waiting {
    reply: Reply,
    /// For the audit log: the command, and for a mark with a question true.
    what: String,
    is_question: bool,
    is_cancelled: bool,
}

/// Who may use the line: the agent the person confirmed, in its tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub tab: usize,
    /// The agent in front of the tab and its process. None: the shell itself or a program cozzle does not know.
    pub agent: Option<(&'static str, u32)>,
}

impl Session {
    fn name(&self) -> String {
        match self.agent {
            Some((id, pid)) => format!("{}:{id}:{pid}", self.tab),
            None => format!("{}", self.tab),
        }
    }
}

/// Records what happened for the audit log. Without typed text, titles, answers or pictures.
pub type Audit = Arc<dyn Fn(&str, Value) + Send + Sync>;

struct Line {
    session: Session,
    /// The tab that opened this one, or that one's, and so on.
    root: usize,
    mode: Mode,
    /// The app's bundle id, once confirmed.
    app: Mutex<Option<String>>,
    to: Mutex<Stream>,
    waiting: Mutex<HashMap<u64, Waiting>>,
    last: std::sync::atomic::AtomicU64,
    audit: Audit,
}

impl Line {
    fn send(&self, line: &Value) {
        let mut to = lock(&self.to);
        writeln!(to, "{line}").and_then(|()| to.flush()).ok();
    }

    fn request(&self, mut request: Value, what: &str, is_question: bool, reply: Reply) {
        let id = self.last.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        request["id"] = json!(id);
        let waiting = Waiting { reply, what: what.to_owned(), is_question, is_cancelled: false };
        lock(&self.waiting).insert(id, waiting);
        self.send(&request);
    }

    /// One line of the helper.
    fn hear(&self, said: &Value) {
        let Some(waiting) = said["id"].as_u64().and_then(|id| lock(&self.waiting).remove(&id)) else { return };
        let result = match said["error"].as_str() {
            Some(error) => Err(error.to_owned()),
            None => Ok(said["ok"].clone()),
        };
        self.record(&waiting, result.as_ref().ok());
        waiting.reply.try_send(result).ok();
    }

    fn record(&self, waiting: &Waiting, ok: Option<&Value>) {
        if waiting.what == "use" {
            let decision = match ok {
                None => "refused",
                Some(ok) if ok["asked"] == false => "allowed_without_asking",
                Some(_) => "allowed",
            };
            *lock(&self.app) = ok.and_then(|ok| ok["id"].as_str()).map(str::to_owned);
            let allowed = ok.filter(|ok| self.mode == Mode::Bypass && ok["asked"] == true);
            if let Some((app, level)) = allowed.and_then(|ok| ok["identity"].as_str().zip(ok["level"].as_str())) {
                lock(&KNOWN).push((app.to_owned(), level.to_owned()));
            }
            let level = ok.map(|ok| ok["level"].clone());
            (self.audit)("computer.use", json!({ "app": *lock(&self.app), "level": level, "decision": decision }));
            return;
        }
        let app = lock(&self.app).clone();
        (self.audit)("computer.act", json!({ "app": app, "what": waiting.what, "ok": ok.is_some() }));
        if waiting.is_question {
            let result = ok.map(|ok| ok["result"].clone());
            (self.audit)("mark.end", json!({ "mark": ok.map(|ok| ok["mark"].clone()), "result": result }));
        }
    }
}

/// The one confirmation there can be.
static LINE: Mutex<Option<Arc<Line>>> = Mutex::new(None);

/// Ends the confirmation: the helper leaves when the line closes.
pub fn end(why: &str) {
    let line = lock(&LINE).take();
    if let Some(line) = line {
        close(&line, why);
    }
}

/// Ends the confirmation unless another one took its place.
fn end_this(line: &Arc<Line>, why: &str) {
    let is_mine = lock(&LINE).take_if(|now| Arc::ptr_eq(now, line)).is_some();
    if is_mine {
        close(line, why);
    }
}

fn close(line: &Arc<Line>, why: &str) {
    // `listen` reads on until the helper is gone: the user may press Stop at this very moment.
    lock(&line.to).shutdown(Shutdown::Write).ok();
    for (_, waiting) in std::mem::take(&mut *lock(&line.waiting)) {
        if waiting.what == "use" {
            line.record(&waiting, None);
        }
        waiting.reply.try_send(Err(why.to_owned())).ok();
    }
    if lock(&line.app).take().is_some() {
        (line.audit)("computer.end", json!({}));
    }
}

/// Whose confirmation is under way: its tab, and whether it runs without asking.
pub fn in_use() -> Option<(Session, Mode)> {
    lock(&LINE).as_ref().map(|line| (line.session.clone(), line.mode))
}

fn listen(line: &Arc<Line>, mut from: BufReader<Stream>) {
    let mut why = "the confirmation ended".to_owned();
    loop {
        let mut text = String::new();
        if !from.read_line(&mut text).is_ok_and(|n| n > 0) {
            break;
        }
        let Ok(said) = serde_json::from_str::<Value>(&text) else { break };
        if said["event"] == "ended" {
            why = said["why"].as_str().unwrap_or(&why).to_owned();
            // Before the line is free for the next request.
            if said["by_person"] == true {
                hold(&*system(), line, said["stopped"] == true, file().as_deref());
            }
            break;
        }
        line.hear(&said);
    }
    end_this(line, &why);
}

/// `cozzle computer use`: finds the mode, starts its helper and lets it ask the person. Runs in the background.
/// Returns why it did not get as far as that. `root`: the tab that opened the one of `session`, or that one's, and so on.
pub fn open(system: &dyn System, policy: Policy, request: Value, session: Session, root: usize, audit: Audit, reply: Reply) -> Option<String> {
    let path = file();
    let result = connect(system, policy, path.as_deref(), &session, root, audit);
    match result {
        Ok((line, from)) => {
            let mut request = request;
            request["op"] = json!("open");
            request["known"] = lock(&KNOWN).iter().map(|(app, level)| json!({ "app": app, "level": level })).collect();
            request["session"] = json!(session.name());
            line.request(request, "use", false, reply);
            std::thread::spawn(move || listen(&line, from));
            None
        }
        Err(error) => {
            reply.try_send(Err(error.clone())).ok();
            Some(error)
        }
    }
}

type Connected = (Arc<Line>, BufReader<Stream>);
/// The most the organization allows, as it is when asked.
type Policy<'a> = &'a dyn Fn() -> Mode;

/// Whether `root` may start now. What it answers holds for as long as the caller keeps `LINE` locked.
fn may_start(now: Option<&Arc<Line>>, policy: Mode, path: Option<&Path>, root: usize) -> Result<(), String> {
    if policy == Mode::Off {
        return Err(BY_POLICY.into());
    }
    if is_held(root, path) {
        return Err(STOPPED.into());
    }
    if now.is_some() {
        return Err("computer control is already in use; end yours with `cozzle computer done`, or try again when the other agent is done".into());
    }
    Ok(())
}

fn connect(system: &dyn System, policy: Policy, path: Option<&Path>, session: &Session, root: usize, audit: Audit) -> Result<Connected, String> {
    if system.has_leak() && policy() != Mode::Off {
        return Err(LEAKS.into());
    }
    let first = may_start(lock(&LINE).as_ref(), policy(), path, root);
    if let Err(why) = first {
        // A permission that macOS kept after a stop: told to take it away again, and the user hears of it.
        let is_kept = || kept(path).2 && ask_both(system, path).iter().any(|(m, said)| *m > ceiling(path) && said.as_ref().is_ok_and(|h| h.hello.allowed));
        return Err(if why == STOPPED && is_kept() { STUCK.into() } else { why });
    }
    // Both, also when only one can come in question: a permission above the choice stops everything.
    let [(ask, asks), (bypass, goes)] = ask_both(system, path);
    let helpers = [(ask, asks?), (bypass, goes?)];
    let allowed: Vec<Mode> = helpers.iter().filter(|(_, helper)| helper.hello.allowed).map(|(mode, _)| *mode).collect();
    // The helpers took a moment. Whatever the user or the organization changed meanwhile counts, and nothing can change
    // from here until the line is there for a stop to end.
    let mut now = lock(&LINE);
    may_start(now.as_ref(), policy(), path, root)?;
    let (chosen, seen, _) = kept(path);
    if is_stuck(&allowed, chosen) {
        return Err(STUCK.into());
    }
    let limit = policy().min(chosen);
    let mode_now = Mode::in_force(&allowed, limit);
    if let Some((mode, helper)) = helpers.into_iter().find(|(mode, _)| *mode == mode_now) {
        let line = Arc::new(Line {
            session: session.clone(),
            root,
            mode,
            app: Mutex::default(),
            to: Mutex::new(helper.to),
            waiting: Mutex::default(),
            last: 0.into(),
            audit,
        });
        *now = Some(line.clone());
        return Ok((line, helper.from));
    }
    Err(if chosen != Mode::Off && seen != Mode::Off {
        "the system no longer has the permission for computer use, as after an update. The user has to choose it again in Settings > Permissions".into()
    } else {
        OFF.into()
    })
}

/// Passes a command of `session` on to its helper.
pub fn run(session: &Session, command: &str, args: &Value, reply: Reply) -> Result<(), String> {
    let line = lock(&LINE).clone().filter(|line| line.session == *session).ok_or(NO_CONFIRMATION)?;
    let is_question = command == "draw" && args["ask"].is_string();
    if is_question {
        (line.audit)("mark.ask", json!({}));
    }
    let request = json!({ "op": "run", "session": session.name(), "command": command, "args": args });
    line.request(request, command, is_question, reply);
    Ok(())
}

/// One beat: tells the helper that cozzle lives, and which commands nobody waits for any more. Called on the app's main
/// thread, so a cozzle that hangs is silent and the helper leaves.
pub fn beat() {
    let Some(line) = lock(&LINE).clone() else { return };
    let gone: Vec<u64> = lock(&line.waiting)
        .iter_mut()
        .filter_map(|(id, w)| (w.reply.is_closed() && !std::mem::replace(&mut w.is_cancelled, true)).then_some(*id))
        .collect();
    // Never waits: a full pipe means that the helper hangs, and then it hears no ping either.
    let Ok(mut to) = line.to.try_lock() else { return };
    let cancels = gone.into_iter().map(|id| json!({ "op": "cancel", "of": id }));
    let is_sent = cancels.chain([json!({ "op": "ping" })]).all(|op| writeln!(to, "{op}").is_ok());
    drop(to);
    if !is_sent {
        // Once: a helper that does not read must not hold up the app at every beat.
        end_this(&line, "the computer use helper stopped answering, so the confirmation ended");
    }
}

/// The user presses Allow Again in the settings.
pub fn allow_again() -> Found {
    release(file().as_deref());
    found()
}

/// Whether computer use was ever chosen here.
pub fn is_known() -> bool {
    file().is_some_and(|file| file.exists())
}

/// Reads the state from the system.
pub fn found() -> Found {
    look(&*system(), crate::policy::current().computer_use(), file().as_deref())
}

/// The user's choice in the settings window. `ask_macos`: then lets macOS ask for the permission of that helper and
/// waits until it is given, `until` it is not wanted any more.
pub fn choose_mode(mode: Mode, until: impl Fn() -> bool) -> Result<Found, String> {
    const WAIT: Duration = Duration::from_secs(300);
    let system = system();
    if mode > crate::policy::current().computer_use() {
        return Err(BY_POLICY.into());
    }
    choose(&*system, mode, file().as_deref())?;
    if cfg!(target_os = "linux") && mode == Mode::Ask {
        // Also when it was on: a program can press in cozzle's window there, so only the card of the helper counts.
        system.reset(mode, false);
    }
    if mode != Mode::Off {
        permit(&*system, mode, "accessibility", WAIT, &until)?;
    }
    Ok(found())
}

/// Lets macOS ask for pictures too.
pub fn allow_pictures(until: impl Fn() -> bool) -> Result<Found, String> {
    let system = system();
    let mode = found().mode;
    if mode != Mode::Off {
        // macOS tells a running program nothing about this one, so it is read again later.
        permit(&*system, mode, "pictures", Duration::ZERO, &until)?;
    }
    Ok(found())
}

fn permit(system: &dyn System, mode: Mode, what: &str, wait: Duration, until: &impl Fn() -> bool) -> Result<(), String> {
    let mut helper = hello(system, mode)?;
    if what == "accessibility" && helper.hello.allowed {
        return Ok(());
    }
    helper.to.set_read_timeout(Some(Duration::from_secs(1))).ok();
    let mut say = |line: Value| writeln!(helper.to, "{line}").is_ok();
    say(json!({ "id": 1, "op": "permit", "what": what }));
    let started = Instant::now();
    // The helper tells when the switch is on.
    while started.elapsed() < wait && until() && say(json!({ "op": "ping" })) {
        let mut line = String::new();
        match helper.from.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) if line.contains("\"allowed\":true") => break,
            Ok(_) => {}
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => break,
        }
    }
    Ok(())
}

#[cfg(test)]
static TEST_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
#[cfg(test)]
static FAKE: Mutex<Option<Arc<dyn System>>> = Mutex::new(None);

pub fn system() -> Arc<dyn System> {
    #[cfg(test)]
    return lock(&FAKE).clone().unwrap_or_else(|| Arc::new(Nothing));
    #[cfg(all(not(test), target_os = "macos"))]
    return Arc::new(mac::Mac);
    #[cfg(all(not(test), target_os = "linux"))]
    return Arc::new(linux::Linux);
    #[cfg(all(not(test), windows))]
    return Arc::new(win::Windows);
    #[cfg(all(not(test), not(any(target_os = "macos", target_os = "linux", windows))))]
    return Arc::new(Nothing);
}

/// No helper: other systems, and tests that did not make one up.
#[cfg(any(test, not(any(target_os = "macos", target_os = "linux", windows))))]
struct Nothing;

#[cfg(any(test, not(any(target_os = "macos", target_os = "linux", windows))))]
impl System for Nothing {
    fn start(&self, _: Mode) -> Result<Stream, String> {
        Err(NOT_HERE.into())
    }
    fn reset(&self, _: Mode, _: bool) {}
    fn has_leak(&self) -> bool {
        false
    }
}

#[cfg(all(not(test), target_os = "macos"))]
mod mac {
    use std::os::unix::fs::DirBuilderExt as _;
    use std::os::unix::net::UnixListener;

    use super::*;
    use crate::computer::{mac_helper, mac_identity};
    use crate::pty_client::{Accessibility, host_accessibility};
    use crate::update::succeeds_within;

    /// How long a tool of macOS may take to take a permission away. Then the helper still has it, and nothing runs.
    const TOOL: Duration = Duration::from_secs(5);

    pub struct Mac;

    /// `cozzle.app`, and its bundle id. None: cozzle runs outside of a bundle.
    fn own_app() -> Option<(PathBuf, String)> {
        let app = std::env::current_exe().ok()?.canonicalize().ok()?.ancestors().nth(3)?.to_path_buf();
        let id = objc2_foundation::NSBundle::mainBundle();
        // SAFETY: a getter without arguments.
        let id: Option<objc2::rc::Retained<objc2_foundation::NSString>> = unsafe { objc2::msg_send![&*id, bundleIdentifier] };
        let id = id?.to_string();
        app.extension().is_some_and(|e| e == "app").then_some((app, id))
    }

    /// A debug build tells in the file `COZZLE_COMPUTER_LOG` names why a helper left (scripts/check-computer.sh).
    fn log() -> Vec<std::ffi::OsString> {
        let file = std::env::var_os("COZZLE_COMPUTER_LOG").filter(|_| cfg!(debug_assertions));
        file.map(|file| vec!["--stderr".into(), file]).unwrap_or_default()
    }

    /// Deletes what a helper that was killed left behind, pictures of apps among them.
    fn sweep() {
        /// No confirmation lasts that long.
        const OLD: Duration = Duration::from_secs(60 * 60);
        let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) else { return };
        for entry in entries.flatten().filter(|e| e.file_name().to_string_lossy().starts_with("cozzle-cu-")) {
            let is_old = |meta: std::fs::Metadata| meta.modified().ok()?.elapsed().ok().map(|age| age > OLD);
            // A link is not followed.
            let meta = std::fs::symlink_metadata(entry.path()).ok().filter(std::fs::Metadata::is_dir);
            if meta.and_then(is_old) == Some(true) {
                std::fs::remove_dir_all(entry.path()).ok();
            }
        }
    }

    impl System for Mac {
        fn start(&self, mode: Mode) -> Result<Stream, String> {
            const MISSING: &str = "this cozzle has no computer use helper; install cozzle.app";
            let (app, id) = own_app().ok_or(MISSING)?;
            let helper = mac_identity::helper_path(&app, mode).filter(|p| p.is_dir()).ok_or(MISSING)?;
            let helper_id = mac_identity::helper_id(&id, mode).ok_or(MISSING)?;
            sweep();
            let folder = std::env::temp_dir().join(format!("cozzle-cu-{}", &crate::ipc::token()[..16]));
            std::fs::DirBuilder::new().mode(0o700).create(&folder).map_err(|e| e.to_string())?;
            let socket = folder.join("s");
            let result = (|| {
                let listener = UnixListener::bind(&socket).map_err(|e| e.to_string())?;
                listener.set_nonblocking(true).map_err(|e| e.to_string())?;
                // Through Launch Services, so that macOS holds the helper and not cozzle responsible for what it does.
                // Never as a child: then the permission would be cozzle's, and every terminal's.
                let mut open = crate::background::command("/usr/bin/open");
                open.args(["-g", "-n"]).args(log()).arg("-a").arg(&helper).arg("--args").arg(&socket).arg(crate::i18n::current());
                if !succeeds_within(&mut open, HELLO) {
                    return Err("macOS did not start the computer use helper".to_owned());
                }
                let until = Instant::now() + HELLO;
                while Instant::now() < until {
                    match listener.accept() {
                        Ok((stream, _)) if mac_identity::is_own_helper(&stream, &helper_id) => {
                            stream.set_nonblocking(false).map_err(|e| e.to_string())?;
                            // The app's main thread writes here. A helper that hangs must not hang it.
                            stream.set_write_timeout(Some(Duration::from_millis(500))).ok();
                            return Ok(stream);
                        }
                        // Somebody else: not answered.
                        Ok(_) => {}
                        Err(_) => std::thread::sleep(Duration::from_millis(20)),
                    }
                }
                Err("the computer use helper did not answer; restart cozzle".to_owned())
            })();
            if result.is_err() {
                std::fs::remove_dir_all(&folder).ok();
            }
            result
        }

        fn reset(&self, mode: Mode, with_pictures: bool) {
            let Some(id) = own_app().and_then(|(_, id)| mac_identity::helper_id(&id, mode)) else { return };
            succeeds_within(&mut mac_identity::reset(&id, mac_identity::ACCESSIBILITY), TOOL);
            if with_pictures {
                succeeds_within(&mut mac_identity::reset(&id, mac_identity::PICTURES), TOOL);
            }
        }

        fn has_leak(&self) -> bool {
            mac_helper::is_trusted() || host_accessibility() == Accessibility::Yes
        }

        fn is_host_unknown(&self) -> bool {
            host_accessibility() == Accessibility::Unknown
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::ffi::OsString;
    use std::os::fd::OwnedFd;
    use std::process::Stdio;

    use super::*;
    use crate::computer::{linux_grant, linux_helper, linux_session};

    pub struct Linux;

    /// All the helper hears of the user's surroundings: where the desktop and the buses are. The libraries that draw its
    /// windows look in the home for settings, themes and more libraries, so it is told of a home that is not there and that
    /// only an administrator could make.
    fn surroundings(of: impl Fn(&str) -> Option<OsString>) -> Vec<(&'static str, OsString)> {
        const KEPT: [&str; 8] =
            ["DISPLAY", "XDG_SESSION_TYPE", "XDG_RUNTIME_DIR", "XDG_SESSION_ID", "DBUS_SESSION_BUS_ADDRESS", "LANG", "LC_ALL", "LC_CTYPE"];
        const FIXED: [(&str, &str); 7] = [
            ("PATH", "/usr/bin:/bin"), ("HOME", "/nonexistent"), ("XDG_CONFIG_DIRS", "/etc/xdg"), ("XDG_DATA_DIRS", "/usr/share"),
            ("GTK_THEME", "Adwaita"), ("GTK_IM_MODULE", "gtk-im-context-simple"), ("GSETTINGS_BACKEND", "memory"),
        ];
        // The key to the display lies in the home unless this says otherwise.
        let key = of("XAUTHORITY").or_else(|| Some(PathBuf::from(of("HOME")?).join(".Xauthority").into_os_string()));
        let kept = KEPT.iter().filter_map(|name| Some((*name, of(name)?)));
        let fixed = FIXED.iter().map(|(name, value)| (*name, OsString::from(value)));
        kept.chain(fixed).chain(key.map(|key| ("XAUTHORITY", key))).collect()
    }

    impl System for Linux {
        /// The helper is this program once more, on a socket that nobody else can reach: it has no name.
        fn start(&self, mode: Mode) -> Result<Stream, String> {
            linux_session::fit().map_err(linux_session::Unfit::text)?;
            let (own, its) = Stream::pair().map_err(|e| e.to_string())?;
            // The app's main thread writes here. A helper that hangs must not hang it.
            own.set_write_timeout(Some(Duration::from_millis(500))).ok();
            // The file of this very process, also when an update put another in its place.
            let mut helper = crate::background::command("/proc/self/exe");
            helper.args([linux_helper::ARG, mode.name(), crate::i18n::current()]);
            helper.arg(crate::settings::config_dir().ok_or("no home folder")?);
            helper.env_clear().envs(surroundings(|name| std::env::var_os(name)));
            helper.stdin(Stdio::from(OwnedFd::from(its))).stdout(Stdio::null());
            let mut helper = helper.spawn().map_err(|e| format!("the computer use helper did not start: {e}"))?;
            std::thread::spawn(move || helper.wait());
            Ok(own)
        }

        fn reset(&self, mode: Mode, _: bool) {
            linux_grant::take(mode);
        }

        /// Linux has no permission that a program in a terminal could inherit.
        fn has_leak(&self) -> bool {
            false
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_helper_hears_of_no_folder_of_the_user() {
            let user = |name: &str| Some(OsString::from(format!("/home/me/{name}")));
            let told = surroundings(user);
            let of = |name: &str| told.iter().find(|(own, _)| *own == name).map(|(_, value)| value.to_str().unwrap());
            assert_eq!((of("HOME"), of("GTK_THEME"), of("PATH")), (Some("/nonexistent"), Some("Adwaita"), Some("/usr/bin:/bin")));
            for name in ["XDG_CONFIG_HOME", "XDG_DATA_HOME", "GTK_MODULES", "GTK_PATH", "GTK_EXE_PREFIX", "GTK3_MODULES", "LD_PRELOAD", "LD_LIBRARY_PATH", "GTK_DEBUG", "GDK_PIXBUF_MODULE_FILE", "GTK_IM_MODULE_FILE", "WAYLAND_DISPLAY"] {
                assert_eq!(of(name), None, "{name}");
            }
            assert_eq!(of("XAUTHORITY"), Some("/home/me/XAUTHORITY"));
            let without = surroundings(|name| (name == "HOME").then(|| "/home/me".into()));
            assert!(without.contains(&("XAUTHORITY", "/home/me/.Xauthority".into())));
            assert!(!without.iter().any(|(name, _)| *name == "DISPLAY"));
        }
    }
}

#[cfg(windows)]
pub mod win {
    use std::process::Stdio;

    use super::*;
    use crate::computer::{win_grant, win_helper};
    use crate::pty_proto::UnixListener;
    use crate::ssh_peer;

    /// The first argument that makes cozzle its helper. After it come the mode, the language and the socket.
    pub const ARG: &str = "--computer-helper";

    #[cfg_attr(test, allow(dead_code))]
    pub struct Windows;

    impl System for Windows {
        /// The helper is this program once more. Each end asks Windows who the other one is.
        fn start(&self, mode: Mode) -> Result<Stream, String> {
            let folder = std::env::temp_dir().join(format!("cozzle-cu-{}", &crate::ipc::token()[..16]));
            std::fs::create_dir(&folder).map_err(|e| e.to_string())?;
            let socket = folder.join("s");
            let result = std::env::current_exe().map_err(|e| e.to_string()).and_then(|own| {
                let mut helper = crate::background::command(own);
                helper.args([ARG, mode.name(), crate::i18n::current()]).arg(&socket);
                connect(helper, &socket)
            });
            // Its name is of no use once both ends have it.
            std::fs::remove_dir_all(&folder).ok();
            result
        }

        fn reset(&self, mode: Mode, _: bool) {
            win_grant::take(mode);
        }

        /// Windows has no permission that a program in a terminal could inherit.
        fn has_leak(&self) -> bool {
            false
        }
    }

    fn connect(mut helper: std::process::Command, socket: &Path) -> Result<Stream, String> {
        const START: Duration = Duration::from_secs(if cfg!(test) { 60 } else { HELLO.as_secs() });
        let listener = UnixListener::bind(socket).map_err(|e| e.to_string())?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        helper.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let mut helper = helper.spawn().map_err(|e| format!("the computer use helper did not start: {e}"))?;
        let until = Instant::now() + START;
        while Instant::now() < until && matches!(helper.try_wait(), Ok(None)) {
            match listener.accept() {
                Ok((stream, _)) if ssh_peer::peer_pid(&stream) == Some(helper.id()) => {
                    stream.set_nonblocking(false).map_err(|e| e.to_string())?;
                    // The app's main thread writes here. A helper that hangs must not hang it.
                    stream.set_write_timeout(Some(Duration::from_millis(500))).ok();
                    return Ok(stream);
                }
                // Somebody else: not answered.
                Ok(_) => {}
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        helper.kill().ok();
        Err("the computer use helper did not answer; restart cozzle".into())
    }

    /// This process is the helper. It serves only the cozzle that started it and runs from the same file.
    pub fn run_helper() {
        let mut args = std::env::args().skip(2);
        let mode = args.next().and_then(|mode| Mode::parse(&mode)).filter(|mode| *mode != Mode::Off);
        if let Some(language) = args.next() {
            crate::i18n::set(&language);
        }
        if let Some((mode, socket)) = mode.zip(args.next())
            && let Err(why) = serve(mode, Path::new(&socket))
        {
            eprintln!("cozzle: computer use: {why}");
        }
    }

    fn serve(mode: Mode, socket: &Path) -> Result<(), &'static str> {
        let stream = Stream::connect(socket).map_err(|_| "nobody listens")?;
        let own = ssh_peer::proc(std::process::id()).ok_or("Windows does not say who this is")?;
        let cozzle = ssh_peer::parent(own).ok_or("whoever started it is gone")?;
        let is_same_program = ssh_peer::exe(cozzle.pid).is_some_and(|exe| ssh_peer::exe(own.pid) == Some(exe));
        if !is_same_program || ssh_peer::peer_pid(&stream) != Some(cozzle.pid) {
            return Err("the other end is not the cozzle that started it");
        }
        win_helper::run(mode, &stream, move || ssh_peer::proc(cozzle.pid) == Some(cozzle))
    }

    #[cfg(test)]
    mod tests {
        use std::process::Command;

        use super::*;

        const SOCKET: &str = "COZZLE_TEST_HELPER";
        const HELPER: &str = "computer_link::win::tests::the_helper";

        /// Not a test of its own: the helper that the test below starts.
        #[test]
        fn the_helper() {
            if let Some(socket) = std::env::var_os(SOCKET) {
                serve(Mode::Ask, Path::new(&socket)).unwrap();
            }
        }

        #[test]
        fn a_helper_serves_only_the_cozzle_that_started_it() {
            let folder = std::env::temp_dir().join(format!("cozzle-cu-test-{}", std::process::id()));
            std::fs::create_dir_all(&folder).unwrap();
            let own = std::env::current_exe().unwrap();
            let socket = folder.join("a");
            let mut helper = Command::new(&own);
            helper.args([HELPER, "--exact"]).env(SOCKET, &socket);
            let stream = connect(helper, &socket).unwrap();
            let pid = ssh_peer::peer_pid(&stream).unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
            let mut from = BufReader::new(stream.try_clone().unwrap());
            let mut line = || {
                let mut line = String::new();
                from.read_line(&mut line).unwrap();
                serde_json::from_str::<Value>(&line).unwrap()
            };
            let hello = line();
            assert_eq!((&hello["hello"]["mode"], &hello["hello"]["allowed"]), (&json!("ask"), &json!(false)), "nobody turned it on");
            writeln!(&stream, "{}", json!({ "id": 1, "op": "open", "app": "notepad", "level": "see", "agent": "a", "session": "1", "reason": "r" })).unwrap();
            let end = line();
            assert_eq!(end["event"], "ended", "{end}");
            assert!(end["why"].as_str().unwrap().contains("not turned this on"), "{end}");
            let until = Instant::now() + Duration::from_secs(60);
            while crate::computer::win_identity::started(pid.cast_signed()).is_some() {
                assert!(Instant::now() < until, "the helper stays");
                std::thread::sleep(Duration::from_millis(20));
            }

            // Another program in between: the helper does not answer it.
            let socket = folder.join("b");
            let mut stranger = Command::new("cmd.exe");
            stranger.arg("/c").arg(&own).args([HELPER, "--exact"]).env(SOCKET, &socket);
            assert!(connect(stranger, &socket).is_err());
            std::fs::remove_dir_all(&folder).unwrap();
        }
    }
}

#[cfg(all(test, unix))]
#[path = "computer_link_tests.rs"]
pub mod tests;
