//! Signs in to saved SSH logins through OpenSSH's own `SSH_ASKPASS`.
//!
//! The app itself starts the system's `ssh` (or `sftp`) for such a connection. ssh calls `cozzle-cli`
//! back for prompts and host keys over a private Unix socket, and the app answers only when all of
//! this holds:
//!
//! - the caller is a direct child of that one ssh process. The app knows the process because it started
//!   it, and compares the kernel's peer pid, parent pid and start time; a token alone opens nothing,
//!   and no other process (such as the terminal host) is asked which one it is. That `cozzle-cli` is the
//!   caller is not enough either: anybody can start it, on macOS also with a library of their own inside;
//! - that ssh runs without any config file (`-F none`), with options the app chose, so nothing in a
//!   config can start another child (`ProxyCommand`, `Match exec`, `LocalCommand`) that asks in its
//!   place, or point the host elsewhere (`HostName`, `HostKeyAlias`), and with `/bin/sh` as the shell
//!   that starts the jump host's ssh, so no shell startup file runs as ssh's child;
//! - ssh reported the server's host key for this connection, and it is the key the user trusted for
//!   this login (`Stored::host_key`), or the user trusts it now on a card. A prompt for a password
//!   comes only after ssh verified that key. On Windows ssh does not report keys, so it gets an empty
//!   known-hosts file, must ask about every key, and takes only the fingerprint the app trusts
//!   (`ssh_known`);
//! - the prompt is, letter for letter, the one ssh itself writes for this user and host. Text a server
//!   chooses always starts with `(user@host) ` (OpenSSH 8.5), so it can never match;
//! - the start of this very connection was allowed (`start`): the user's own click in the window opened
//!   it, or the user clicked Allow on a card that showed the login and the way to its host. A grant is
//!   for one tab, one route and one connection;
//! - the secret was not given to this connection before.
//!
//! Anything else is asked in the terminal as ssh would. The connection of a Files tab has no terminal, so
//! there the window asks (`Event::Question`), as it does for logins without a saved secret.
//!
//! On macOS and Linux the file list, search and Git of a remote folder share the terminal's connection
//! (ssh's ControlMaster). OpenSSH for Windows cannot share one, so there each of their commands signs in
//! again by the same rules (`ride`), for as long as the shared connection would last.

use std::cell::Cell;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

use crate::remote::Target;
use crate::ssh_kind::{self, Kind, Request};
use crate::ssh_logins::{self, SshLogin};

/// What the user decides on a card.
#[derive(Clone, Debug)]
pub enum Ask {
    /// Trust this host key fingerprint for the login.
    HostKey { login: SshLogin, fingerprint: String },
    /// Start one connection that the user did not start. An agent asked for it by name, or (`false`) a
    /// tab wants to sign in that a command showed or that cozzle restored.
    /// `runs`: a command that is typed on the server once it signed in.
    /// `clicked`: the user did open the tab just now, but the ssh config decides where it leads.
    Start { route: Route, agent: bool, clicked: bool, runs: Option<String> },
}

/// A card to show, a sign-in to log, or a warning.
pub enum Event {
    Ask {
        ask: Ask,
        tab: Option<usize>,
        reply: smol::channel::Sender<bool>,
    },
    SignedIn {
        login: SshLogin,
        tab: Option<usize>,
        agent: bool,
    },
    /// ssh or the server asks for something cozzle does not keep, such as a one-time code, and only the
    /// window can ask the user. `text` can be the server's. No reply ends the connection.
    Question { tab: usize, text: String, reply: smol::channel::Sender<Zeroizing<String>> },
    /// The connection ended for a reason the closing tab would hide, or the user has to sign in by hand.
    Warn { login: SshLogin, reason: String },
}

type Events = (smol::channel::Sender<Event>, smol::channel::Receiver<Event>);

fn channel() -> &'static Events {
    static EVENTS: OnceLock<Events> = OnceLock::new();
    EVENTS.get_or_init(smol::channel::unbounded)
}

/// Events for the window.
pub fn events() -> smol::channel::Receiver<Event> {
    channel().1.clone()
}

/// A program for a terminal, with the environment it needs.
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
    /// It may get a secret, so the app must start it itself, not the terminal host.
    pub in_app: bool,
    /// Join the terminal that still runs in the terminal host; never start the program.
    pub attach_only: bool,
    /// Where it must start, if ssh finds the helper only from there (`broker::askpass`).
    pub cwd: Option<PathBuf>,
}

impl Launch {
    /// The program without a terminal.
    pub fn command(self) -> std::process::Command {
        let mut command = crate::background::command(self.program);
        command.args(self.args).envs(self.env);
        if let Some(dir) = self.cwd {
            command.current_dir(dir);
        }
        command
    }
}

/// A saved login exactly as it is now, with everything the user's ssh config says about its host. A
/// grant for one route is none for another, so a changed login, jump host, proxy or other ssh setting
/// asks again.
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub login: SshLogin,
    resolved: ssh_logins::Resolved,
    /// The address asked for, unless it says user, host and port exactly as the login does. The ssh
    /// config decided where it leads, and that file may have changed since the user last looked.
    pub asked: Option<String>,
    /// It is another route than the last card of this tab showed. Only for the next card to say.
    pub changed: bool,
    /// `login` is in the list, and not just the name of another place (`elsewhere`).
    is_saved: bool,
}

impl Route {
    fn is_same(&self, other: &Route) -> bool {
        (&self.login, &self.resolved, &self.asked) == (&other.login, &other.resolved, &other.asked)
    }

    /// What differs from a plain direct connection, in the words of an ssh config, for the card.
    pub fn through(&self) -> Vec<String> {
        let jump = Some(self.login.jump.as_str()).filter(|j| !j.is_empty());
        let jump = jump.or(self.resolved.set("proxyjump")).map(|j| format!("ProxyJump {j}"));
        let agent = self.resolved.set("forwardagent").filter(|v| *v != "no").map(|v| format!("ForwardAgent {v}"));
        let all = |key: &'static str, name: &'static str| self.resolved.all(key).map(move |v| format!("{name} {v}"));
        let proxy = self.resolved.set("proxycommand").map(|c| format!("ProxyCommand {c}"));
        let asked = self.asked.as_ref().map(|a| format!("{a} → {}", self.login.dest()));
        let x11 = self.resolved.set("forwardx11").filter(|v| *v != "no").map(|v| format!("ForwardX11 {v}"));
        let check = self.resolved.set("stricthostkeychecking").filter(|v| !matches!(*v, "ask" | "true" | "yes"));
        let runs = self.resolved.set("localcommand").filter(|_| self.resolved.set("permitlocalcommand") == Some("yes"));
        asked.into_iter()
            .chain(jump)
            .chain(proxy)
            .chain(agent)
            .chain(x11)
            .chain(check.map(|v| format!("StrictHostKeyChecking {v}")))
            .chain(runs.map(|c| format!("LocalCommand {c}")))
            .chain(self.resolved.set("remotecommand").map(|c| format!("RemoteCommand {c}")))
            .chain(all("localforward", "LocalForward"))
            .chain(all("remoteforward", "RemoteForward"))
            .chain(all("dynamicforward", "DynamicForward"))
            .collect()
    }
}

/// Why the next start in one tab may use a saved login.
enum Grant {
    /// The user's click, menu or key in the window opened the tab just now, on this login if it named one.
    Click(Instant, Option<SshLogin>),
    /// The last card showed this route, and whether what the user allowed on it still waits.
    Card(Route, bool),
}

/// The right to start one connection. Made only by `permit`, not copied, and taken back when the
/// secret is handed over.
pub struct Permit {
    tab: Option<usize>,
    route: Route,
    /// A card allowed it, not the user's click.
    agent: bool,
}

/// What became of a start.
pub enum Start {
    Go(Launch),
    /// Show `Ask::Start` with this route. The flag is its `clicked`.
    Ask(Route, bool),
    /// The organization turned remote connections off.
    Off,
}

/// Every ssh and sftp of a tab starts here. `joined`: its terminal still runs in the terminal host.
/// Runs ssh to read its config and version, so never call it on the UI thread.
pub fn start(tab: usize, target: &Target, sftp: Option<&SshLogin>, joined: bool) -> Start {
    let on = crate::policy::current().remote_workspaces();
    if on && joined {
        return Start::Go(attach());
    }
    // Reading the ssh config can run its `Match exec` commands, so not before the policy.
    let route = on.then(|| find(target).or_else(|| elsewhere(tab, target))).flatten();
    match decide(on, tab, route) {
        Decision::Off => Start::Off,
        Decision::Ask(route, clicked) => Start::Ask(route, clicked),
        Decision::Plain => Start::Go(connect(target, sftp, None)),
        Decision::Permitted(permit) => Start::Go(connect(target, sftp, Some(permit))),
    }
}

enum Decision {
    Off,
    /// No saved login: the user's ssh runs as they set it up.
    Plain,
    Ask(Route, bool),
    Permitted(Permit),
}

fn decide(on: bool, tab: usize, route: Option<Route>) -> Decision {
    match route {
        _ if !on => Decision::Off,
        // ssh does not say where what the card showed leads now, so it is asked about again and not opened.
        None => match card(tab) {
            Some(shown) => {
                revoke(tab);
                Decision::Ask(Route { changed: true, ..shown }, false)
            }
            None => Decision::Plain,
        },
        Some(mut route) => {
            route.changed = card(tab).is_some_and(|shown| !shown.is_same(&route));
            match permit(tab, &route) {
                Ok(permit) => Decision::Permitted(permit),
                Err(clicked) => Decision::Ask(route, clicked),
            }
        }
    }
}

/// A tab starts on the frame after the click that opened it.
const CLICK_LASTS: Duration = Duration::from_secs(30);

/// Grants by tab. Each is for one start.
static GRANTS: Mutex<Vec<(usize, Grant)>> = Mutex::new(Vec::new());

thread_local! {
    static IN_COMMAND: Cell<bool> = const { Cell::new(false) };
}

/// Runs a `cozzle` command. Nothing it calls counts as the user's click.
pub fn in_command<T>(f: impl FnOnce() -> T) -> T {
    let before = IN_COMMAND.replace(true);
    let done = f();
    IN_COMMAND.set(before);
    done
}

fn grant(tab: usize, grant: Grant) {
    let mut grants = lock(&GRANTS);
    grants.retain(|(t, _)| *t != tab);
    grants.push((tab, grant));
}

/// The user's own action in the window opened `tab` and starts its connection, with `login` if the action
/// named one. Call it only from such a handler; every other start asks. So does an address that leaves
/// part of the login to the ssh config (`Route::asked`). `cozzle action run` reaches the same handlers after
/// its command returned; the caller it names for the audit log tells it from the user.
pub fn clicked(tab: usize, login: Option<&SshLogin>) {
    if !IN_COMMAND.get() && crate::audit::command_actor().is_none() {
        grant(tab, Grant::Click(Instant::now(), login.cloned()));
    }
}

#[cfg(test)]
pub fn is_granted(tab: usize) -> bool {
    lock(&GRANTS).iter().any(|(of, _)| *of == tab)
}

/// The user clicked Allow on the card that showed `route` for `tab`.
pub fn allowed(tab: usize, route: Route) {
    grant(tab, Grant::Card(route, true));
}

/// The user clicked Allow on that card, but the tab would run something else now. The next start asks.
pub fn outdated(tab: usize, route: Route) {
    grant(tab, Grant::Card(route, false));
}

/// Takes back what `clicked` or `allowed` gave `tab`.
pub fn revoke(tab: usize) {
    lock(&GRANTS).retain(|(t, _)| *t != tab);
}

/// The route on the last card of `tab`, if the user clicked Allow on it.
fn card(tab: usize) -> Option<Route> {
    lock(&GRANTS).iter().find(|(t, _)| *t == tab).and_then(|(_, grant)| match grant {
        Grant::Card(route, _) => Some(route.clone()),
        Grant::Click(..) => None,
    })
}

/// Turns the tab's grant, if it has one for this route, into the right to start once. The error says
/// whether the user did click just now.
fn permit(tab: usize, route: &Route) -> Result<Permit, bool> {
    let grant = {
        let mut grants = lock(&GRANTS);
        let at = grants.iter().position(|(t, _)| *t == tab).ok_or(false)?;
        grants.swap_remove(at).1
    };
    let agent = match grant {
        Grant::Click(at, login) if at.elapsed() < CLICK_LASTS => {
            if route.asked.is_some() || login.is_some_and(|l| l != route.login) {
                return Err(true);
            }
            false
        }
        Grant::Card(allowed, true) if allowed.is_same(route) => true,
        _ => return Err(false),
    };
    Ok(Permit { tab: Some(tab), route: route.clone(), agent })
}

#[cfg(test)]
pub fn test_route(login: SshLogin, config: &str) -> Route {
    Route { login, resolved: ssh_logins::Resolved::parse(config), asked: None, changed: false, is_saved: true }
}

/// Uses up the grant of `tab` and says whether it was for `route`.
#[cfg(test)]
pub fn granted(tab: usize, route: &Route) -> bool {
    permit(tab, route).is_ok()
}

/// The saved login that `target` leads to once ssh resolved its config: user, host and port must all
/// be equal.
/// Runs `ssh -G`, so never call it on the UI thread.
pub fn find(target: &Target) -> Option<Route> {
    let logins = ssh_logins::load();
    if logins.is_empty() {
        return None;
    }
    let resolved = ssh_logins::resolve(target)?;
    let login = match_login(&resolved, &logins)?;
    let asked = asked(target, &login);
    Some(Route { login, resolved, asked, changed: false, is_saved: true })
}

/// Where `target` leads if that is no saved login, although the last card of `tab` showed one.
/// Runs `ssh -G`, so never call it on the UI thread.
fn elsewhere(tab: usize, target: &Target) -> Option<Route> {
    let shown = card(tab)?;
    let resolved = ssh_logins::resolve(target)?;
    let (user, host, port) = resolved.dest()?;
    // It has no secret to give: the user's ssh signs in as they set it up.
    let login = SshLogin { name: shown.login.name, user, host, port, method: ssh_logins::Method::Agent, ..Default::default() };
    let asked = asked(target, &login);
    Some(Route { login, resolved, asked, changed: true, is_saved: false })
}

fn asked(target: &Target, login: &SshLogin) -> Option<String> {
    let exact = target.user.as_ref() == Some(&login.user)
        && target.host.eq_ignore_ascii_case(&login.host)
        && target.port.unwrap_or(22) == login.port;
    (!exact).then(|| {
        let user = target.user.as_ref().map(|u| format!("{u}@")).unwrap_or_default();
        let port = target.port.map(|p| format!(":{p}")).unwrap_or_default();
        format!("{user}{}{port}", target.host)
    })
}

fn match_login(resolved: &ssh_logins::Resolved, logins: &[SshLogin]) -> Option<SshLogin> {
    let (user, host, port) = resolved.dest()?;
    logins
        .iter()
        .find(|l| l.user == user && l.host == host && l.port == port)
        .cloned()
}

/// Logins whose secret the server or key refused. Not tried again until the login changes, so a wrong
/// password cannot lock the account however many terminals open.
static REFUSED: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

/// The login changed or went: try its secret again.
pub fn forget(dest: &str) {
    forget_refusal(dest);
    broker::forget_stored(dest);
    broker::stop_rides(dest);
    ssh_kind::forget(dest);
}

/// The way of the newest terminal on each address that a card or click allowed.
static SHOWN: Mutex<Vec<(String, Route)>> = Mutex::new(Vec::new());

/// None: the newest terminal started as the user's ssh config says.
fn show(target: &Target, route: Option<Route>) {
    let (mut all, address) = (lock(&SHOWN), target.destination());
    all.retain(|(of, _)| *of != address);
    all.extend(route.map(|route| (address, route)));
}

/// The login whose place a background command on `target` goes to, if a card or click said one. Err: that
/// login was saved, and is not any more.
fn follow(target: &Target, saved: &[SshLogin]) -> Result<Option<SshLogin>, String> {
    let shown = lock(&SHOWN).iter().find(|(of, _)| *of == target.destination()).map(|(_, route)| route.clone());
    match shown {
        Some(route) if route.is_saved && !saved.iter().any(|l| l.is_same_but_name(&route.login)) => {
            Err(crate::i18n::tr("ssh.note.signed_out").into())
        }
        shown => Ok(shown.map(|route| route.login)),
    }
}

/// The program and its last arguments: after cozzle's own options for a secret, and after the user's setup.
/// `is_allowed`: a card or click allowed this start, so it must not end up on a connection made elsewhere.
fn words(target: &Target, sftp: Option<&SshLogin>, is_allowed: bool) -> (PathBuf, Vec<String>, Vec<String>) {
    let own = is_allowed.then(|| match sftp {
        Some(_) => UNSHARED.map(str::to_owned),
        None => crate::remote::own_connection(target),
    });
    // ssh takes the first value of an option.
    let own: Vec<String> = own.into_iter().flatten().collect();
    let (program, ours, theirs) = match sftp {
        Some(to) => {
            let host = format!("{}@{}", to.user, to.host);
            let port = ["-P".to_owned(), to.port.to_string(), "--".into(), host.clone()];
            let ssh = ssh_logins::slashed(ssh_logins::ssh());
            (ssh_logins::sftp().into(), vec!["-S".to_owned(), ssh, "--".into(), host], port.to_vec())
        }
        None => {
            let (program, args) = crate::remote::terminal_command(target);
            (program, args.clone(), args)
        }
    };
    (program, [own.clone(), ours].concat(), [own, theirs].concat())
}

/// The program for a terminal on `target`, or for an `sftp` prompt on a login.
fn connect(target: &Target, sftp: Option<&SshLogin>, permit: Option<Permit>) -> Launch {
    let login = permit.as_ref().map(|p| p.route.login.clone());
    if sftp.is_none() {
        // A plain terminal may share, but not the connection of a login that is gone.
        if permit.is_none() && follow(target, &ssh_logins::load()).is_err() {
            crate::remote::stop_sharing(target);
        }
        show(target, permit.as_ref().map(|p| p.route.clone()));
        if let Some(Permit { tab: Some(tab), route, agent }) = permit.as_ref().filter(|p| p.route.is_saved) {
            ssh_kind::opened(*tab, route, *agent);
        }
    }
    let (program, ours, theirs) = words(target, sftp, login.is_some());
    let note = match permit.map_or(Ok(None), |p| secret_launch(p, sftp.is_some())) {
        Ok(Some(mut launch)) => {
            launch.args.extend(ours);
            return launch;
        }
        Ok(None) => None,
        // There is no shell to print it with.
        Err(reason) if cfg!(windows) => {
            if let Some(login) = login.clone() {
                channel().0.try_send(Event::Warn { login, reason }).ok();
            }
            None
        }
        Err(note) => Some(note),
    };
    let saved = login.as_ref().or(sftp).map(plain_args).unwrap_or_default();
    let host = login.as_ref().map(shown_host).unwrap_or_default();
    by_hand(program, [ssh_logins::config_args(), saved, host, theirs].concat(), note)
}

/// Goes to the place the card showed, whatever the ssh config says by now. A proxy added since is still used.
fn shown_host(login: &SshLogin) -> Vec<String> {
    let options = [format!("HostName={}", login.host), format!("Port={}", login.port), format!("User={}", login.user)];
    options.into_iter().flat_map(|option| ["-o".to_owned(), option]).collect()
}

/// A shared connection is found by the address asked for, so it may have been made when the ssh config led
/// elsewhere.
const UNSHARED: [&str; 2] = ["-o", "ControlPath=none"];

/// What became of the start of a Files tab's connection.
pub enum Files {
    /// ssh, to be started with pipes by the app itself, and the saved login's route if it leads there.
    Go(Box<std::process::Command>, Option<Route>),
    /// As `Start::Ask`.
    Ask(Route, bool),
    Off,
    Failed(String),
}

/// The one connection of Files tab `tab`: ssh that runs the server's SFTP program. It starts by the same
/// rules as a terminal (`start`), and the window asks what a terminal would. Without a
/// saved login it joins the shared connection of a terminal on `target`, if there is one. Never call it on the UI thread.
pub fn files(tab: usize, target: &Target, login: Option<&SshLogin>) -> Files {
    let on = crate::policy::current().remote_workspaces();
    let route = on.then(|| find(target).or_else(|| elsewhere(tab, target))).flatten();
    let tail = crate::remote::sftp_command(target);
    let by_hand = |login: Option<&SshLogin>, route: Option<Route>| {
        let mut args = [ssh_logins::config_args(), login.map(plain_args).unwrap_or_default()].concat();
        args.extend(["-o".to_owned(), "BatchMode=yes".into()]);
        if let Some(route) = &route {
            args.extend(shown_host(&route.login));
        }
        let mut command = crate::background::command(ssh_logins::ssh());
        command.args(args).args(route.is_some().then_some(UNSHARED).into_iter().flatten());
        broker::own_session(command.args(&tail));
        Files::Go(command.into(), route)
    };
    match decide(on, tab, route) {
        Decision::Off => Files::Off,
        Decision::Ask(route, clicked) => Files::Ask(route, clicked),
        Decision::Plain => by_hand(login, None),
        Decision::Permitted(permit) => {
            let route = permit.route.clone();
            match broker::launch(permit, Use::Files) {
                Ok((_, launch)) => {
                    let mut command = launch.command();
                    broker::own_session(command.args(UNSHARED).args(&tail));
                    Files::Go(command.into(), Some(route))
                }
                // Only a secret needs the closed connection.
                Err(_) if !route.login.has_secret() => by_hand(Some(&route.login), Some(route.clone())),
                Err(reason) => Files::Failed(reason),
            }
        }
    }
}

/// Joins the terminal that outlived the app. The program is not used and fails if it ever runs.
fn attach() -> Launch {
    Launch { program: "/usr/bin/false".into(), args: Vec::new(), env: Vec::new(), in_app: false, attach_only: true, cwd: None }
}

/// ssh as the user set it up, asking in the terminal. A note says first why a saved secret is not used.
fn by_hand(program: PathBuf, args: Vec<String>, note: Option<String>) -> Launch {
    let Some(note) = note else {
        return Launch { program, args, env: Vec::new(), in_app: false, attach_only: false, cwd: None };
    };
    let script = r#"printf 'cozzle: %s\n' "$0" >&2; exec "$@""#;
    let mut words = vec!["-c".to_owned(), script.into(), note, program.to_string_lossy().into_owned()];
    words.extend(args);
    Launch { program: "/bin/sh".into(), args: words, env: Vec::new(), in_app: false, attach_only: false, cwd: None }
}

/// ssh (or sftp) options for a connection that may get the secret. None: the login has no secret.
/// The error says why the user has to sign in by hand.
fn secret_launch(permit: Permit, sftp: bool) -> Result<Option<Launch>, String> {
    if !permit.route.login.has_secret() {
        broker::opened_without_secret(permit, sftp);
        return Ok(None);
    }
    broker::launch(permit, if sftp { Use::Sftp } else { Use::Terminal }).map(|(_, launch)| Some(launch))
}

/// What a connection that may get the secret is for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Use {
    Terminal,
    Sftp,
    /// One connection of a test (`ssh_kind::find_out`).
    Test,
    /// One command in the background of a remote folder whose terminal signed in (`ride`).
    Ride,
    /// The connection of a Files tab. The window asks what ssh asks.
    Files,
}

impl Use {
    /// No terminal shows a question of this connection, so the helper may not ask there.
    fn hidden(self) -> bool {
        matches!(self, Use::Test | Use::Ride | Use::Files)
    }
}

/// Names shared with the helper (`ssh_askpass`).
pub const GRANT: &str = "COZZLE_SSH_GRANT";
pub const SOCKET: &str = "COZZLE_SSH_SOCKET";
pub const STEP: &str = "COZZLE_SSH_STEP";
/// Set when nobody sees the terminal of the connection, so the helper must not ask there.
pub const HIDDEN: &str = "COZZLE_SSH_HIDDEN";

#[cfg(all(test, unix))]
pub use broker::TEST_LOCKED;
pub use broker::{child_started, ended, expects_child, locked_out, ride, stop, why_not};

/// What a test of a login that signs in found.
#[derive(Debug)]
pub struct Tested {
    /// None: more than that cannot be told.
    pub kind: Option<Kind>,
    /// What the user should know although it works.
    pub warning: Option<&'static str>,
}

/// Signs in without a terminal, up to three times, and finds out what the server allows. The error is the
/// reason, or ssh's own last line. Only for the Test button in Settings.
pub fn test(login: &SshLogin) -> Result<Tested, String> {
    // The user wants a refused secret to be tried again.
    forget_refusal(&login.dest());
    test_on(login, None, false)
}

/// `test` for the login that a click or a card allowed, only as long as it leads the same way.
pub fn test_allowed(route: &Route, by_agent: bool) -> Result<Tested, String> {
    test_on(&route.login, Some(route), by_agent)
}

fn test_on(login: &SshLogin, allowed: Option<&Route>, by_agent: bool) -> Result<Tested, String> {
    if !crate::policy::current().remote_workspaces() {
        return Err(crate::i18n::tr("policy.off").into());
    }
    let route = find(&login.target()).filter(|r| r.login == *login);
    if allowed.is_some_and(|allowed| !route.as_ref().is_some_and(|route| route.is_same(allowed))) {
        return Err(crate::i18n::tr("ssh.note.unavailable").into());
    }
    let mut tester = broker::Tester::new(login, route.as_ref(), by_agent);
    let kind = ssh_kind::find_out(&login.user, &mut |request, talk| tester.connect(request, talk))?;
    // It may have changed meanwhile.
    if ssh_logins::load().contains(login) {
        ssh_kind::note(login, kind);
    }
    Ok(Tested { kind, warning: tester.key_unsaved.then(|| crate::i18n::tr("ssh.note.key_unsaved")) })
}

/// How long a test waits for the server to answer.
const TEST_CONNECT_SECONDS: u32 = 10;

pub fn test_args(login: &SshLogin, request: &Request) -> Vec<String> {
    let mut args = vec!["-T".to_owned()];
    // A command of the user's config would run in place of the request.
    let options = ["ControlPath=none", "RemoteCommand=none"].map(str::to_owned);
    for option in options.into_iter().chain([format!("ConnectTimeout={TEST_CONNECT_SECONDS}")]) {
        args.extend(["-o".to_owned(), option]);
    }
    args.extend(["-p".into(), login.port.to_string()]);
    let words = match request {
        Request::Command(command) => vec![command.clone()],
        Request::Sftp => vec!["sftp".to_owned()],
        Request::Shell => Vec::new(),
    };
    if matches!(request, Request::Sftp) {
        args.push("-s".into());
    }
    args.extend(["--".into(), format!("{}@{}", login.user, login.host)]);
    args.extend(words);
    args
}

/// Options for a login that needs no secret: the user's ssh runs as they set it up.
fn plain_args(login: &SshLogin) -> Vec<String> {
    let mut args = Vec::new();
    if login.method == ssh_logins::Method::Key {
        args.extend(["-i".to_owned(), login.key_path().to_string_lossy().into_owned()]);
    }
    if !login.jump.is_empty() {
        args.extend(["-J".to_owned(), login.jump.clone()]);
    }
    args
}

mod broker {
    use std::collections::HashMap;
    use std::io::{BufRead as _, BufReader, Read as _, Write as _};
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    use serde_json::{Value, json};
    use zeroize::{Zeroize as _, Zeroizing};

    use super::{Ask, Event, GRANT, HIDDEN, Launch, Permit, REFUSED, Route, SOCKET, STEP, Use, lock};
    use crate::i18n::tr;
    use crate::pty_proto::{UnixListener, UnixStream};
    use crate::remote::{Target, as_on_windows};
    use crate::ssh_kind::{self, End, Request, Talk};
    use crate::ssh_known::{self, Known, KnownHosts};
    use crate::ssh_logins::{self, Jump, Method, Resolved, SshLogin, Stored};
    use crate::ssh_peer::{Proc, exe, parent, peer_pid, proc, started_by_app};

    /// A connection that has not asked by now never gets the secret.
    const ASK_WITHIN: Duration = Duration::from_secs(10 * 60);
    /// How long ssh's first question waits for the app to note the process it just started.
    const CHILD_WAIT: Duration = Duration::from_secs(10);
    /// An sftp that fails this soon after its ssh got the secret was refused: sftp does not say whether
    /// its ssh signed in.
    const REFUSED_WITHIN: Duration = Duration::from_secs(15);
    const MAX_LINE: u64 = 64 * 1024;
    const READ_TIMEOUT: Duration = Duration::from_secs(5);
    /// Names the server's keyboard-interactive prompts since this version, and has both
    /// `KnownHostsCommand` and `SSH_ASKPASS_REQUIRE`.
    const MIN_VERSION: (u32, u32) = (8, 5);

    /// The server key ssh reported for a connection.
    #[derive(Clone, Debug, PartialEq)]
    struct HostKey {
        /// `type base64`.
        key: String,
        fingerprint: String,
    }

    /// One connection cozzle started.
    struct Conn {
        tab: Option<usize>,
        login: SshLogin,
        route: Route,
        /// For sftp, `child` is the sftp that starts the ssh that asks.
        what: Use,
        /// Taken when the secret is handed over, so it goes out once.
        permit: Option<Permit>,
        /// A card allowed it, not the user's click.
        by_agent: bool,
        created: Instant,
        /// The process the app started.
        child: Option<Proc>,
        /// The ssh that asks: `child`, or the first one sftp started.
        ssh: Option<Proc>,
        host_key: Option<HostKey>,
        /// The user trusted `host_key` on a card for this connection.
        trusted: bool,
        /// Where ssh writes the key it accepted, if it does not report keys.
        known: Option<KnownHosts>,
        /// What `launch` read from the store, until ssh asks for it or `KEPT_FOR` is over
        /// (`ASKS_AT_EVERY_READ`).
        stored: Option<Stored>,
        /// The fingerprint the app answered ssh with, if it does not report keys.
        accepted: Option<String>,
        /// The user's own known-hosts file, which lacks the `accepted` key. It gets the key once ssh wrote
        /// it (`note_accepted_key`).
        users_file: Option<PathBuf>,
        /// When the secret was handed over.
        used: Option<Instant>,
        /// ssh said it is signed in.
        signed_in: bool,
        /// Why the helper got no secret.
        note: Option<String>,
        /// The accepted server key could not be written to the user's known-hosts file.
        key_unsaved: bool,
        /// The fingerprint the user trusted on a card earlier in the same test.
        agreed: Option<String>,
    }

    static CONNS: Mutex<Option<HashMap<String, Conn>>> = Mutex::new(None);

    /// macOS may ask the user for the Keychain password at every read, so a connection reads once. Elsewhere
    /// the vault asks once and may lock in between, so it is read when ssh asks.
    const ASKS_AT_EVERY_READ: bool = cfg!(target_os = "macos");
    /// ssh that asks later than this, or never, leaves no secret behind. It is read again then.
    const KEPT_FOR: Duration = Duration::from_secs(60);

    /// The login changed or went, so what was read before is old.
    pub fn forget_stored(dest: &str) {
        let mut conns = lock(&CONNS);
        for conn in conns.iter_mut().flat_map(|c| c.values_mut()).filter(|c| c.login.dest() == dest) {
            conn.stored = None;
        }
    }

    fn with_conn<T>(id: &str, f: impl FnOnce(&mut Conn) -> T) -> Option<T> {
        let mut conns = lock(&CONNS);
        let found = conns.as_mut()?.iter_mut().find(|(key, _)| crate::pty_proto::same_token(key, id));
        found.map(|(_, c)| f(c))
    }

    fn with_tab<T>(tab: usize, f: impl FnOnce(&mut Conn) -> T) -> Option<T> {
        lock(&CONNS).as_mut()?.values_mut().find(|c| c.tab == Some(tab)).map(f)
    }

    /// Whether the app still has to say which process it started for `tab`.
    pub fn expects_child(tab: usize) -> bool {
        with_tab(tab, |c| c.child.is_none()).unwrap_or(false)
    }

    /// Why the sign-in of `tab` could not use the saved secret.
    pub fn why_not(tab: usize) -> Option<String> {
        with_tab(tab, |c| c.note.clone()).flatten()
    }

    /// The app started process `pid` for `tab`. Only a child of the app counts.
    pub fn child_started(tab: usize, pid: u32) {
        let child = started_by_app(pid);
        with_tab(tab, |c| c.child = c.child.or(child));
    }

    /// The program of `tab` ended. A login that ssh gave up on right after the secret is not tried again.
    pub fn ended(tab: usize, code: Option<i32>) {
        for signed in lock(&SIGNED_IN).iter_mut().filter(|s| s.tab == tab) {
            signed.ended.get_or_insert_with(Instant::now);
        }
        let conn = lock(&CONNS).as_mut().and_then(|conns| {
            let id = conns.iter().find(|(_, c)| c.tab == Some(tab))?.0.clone();
            conns.remove(&id)
        });
        let Some(conn) = conn else {
            return;
        };
        // Also when the server hangs up after a wrong password instead of asking again.
        let refused = conn.used.is_some_and(|at| match conn.what == Use::Sftp {
            true => code != Some(0) && at.elapsed() < REFUSED_WITHIN,
            false => code == Some(255) && !conn.signed_in,
        });
        if refused {
            lock(&REFUSED).push(conn.login.dest());
            let event = Event::Warn { login: conn.login, reason: tr("ssh.note.refused").into() };
            super::channel().0.try_send(event).ok();
        }
    }

    /// A background command must not keep the vault open: the file list alone reads every few seconds.
    fn read_stored(what: Use, login: &SshLogin) -> Result<Stored, String> {
        match what {
            // Only a Files tab gets here without one. Nothing is stored, and the user is asked.
            _ if !login.has_secret() => Ok(Stored { kind: login.method, ..Default::default() }),
            Use::Ride => ssh_logins::peek_stored(&login.dest()),
            _ => ssh_logins::stored(&login.dest()),
        }
    }

    /// Registers a connection and gives its id and the ssh options and environment it runs with.
    pub fn launch(permit: Permit, what: Use) -> Result<(String, Launch), String> {
        let stored = read_stored(what, &permit.route.login)?;
        let pin = &stored.host_key;
        let tab = permit.tab;
        let (login, resolved) = (&permit.route.login, &permit.route.resolved);
        let version = ssh_version().filter(|v| *v >= MIN_VERSION).ok_or(tr("ssh.note.old_ssh"))?;
        if resolved.set("proxycommand").is_some() && login.jump.is_empty() {
            return Err(tr("ssh.note.proxy_command").into());
        }
        if !keeps_host_key_checks(resolved) {
            return Err(tr("ssh.note.host_key_config").into());
        }
        let cli = cli().ok_or(tr("ssh.note.unavailable"))?;
        let (askpass, cwd) = askpass(&cli, as_on_windows()).ok_or(tr("ssh.note.unavailable"))?;
        // The prompt must start in the tab's folder, for its local files.
        if cwd.is_some() && what == Use::Sftp {
            return Err(tr("ssh.note.sftp_folder").into());
        }
        let id = crate::ipc::token();
        let ready = || {
            let socket = socket()?;
            let known = match as_on_windows() {
                true => Some(KnownHosts::new(socket.parent()?, &id).ok()?),
                false => None,
            };
            let file = known.as_ref().map(KnownHosts::path);
            let args = closed_args(login, resolved, pin, &cli, what, version, file)?;
            Some((args, socket.to_str()?.to_owned(), known))
        };
        let (args, socket, known) = ready().ok_or(tr("ssh.note.unavailable"))?;
        let conn = Conn {
            tab,
            login: login.clone(),
            route: permit.route.clone(),
            what,
            by_agent: permit.agent,
            permit: Some(permit),
            created: Instant::now(),
            child: None,
            ssh: None,
            host_key: None,
            trusted: false,
            known,
            stored: ASKS_AT_EVERY_READ.then_some(stored),
            accepted: None,
            users_file: None,
            used: None,
            signed_in: false,
            note: None,
            key_unsaved: false,
            agreed: None,
        };
        let mut conns = lock(&CONNS);
        let conns = conns.get_or_insert_default();
        conns.retain(|_, c| c.created.elapsed() < ASK_WITHIN && (tab.is_none() || c.tab != tab));
        conns.insert(id.clone(), conn);
        if ASKS_AT_EVERY_READ {
            let id = id.clone();
            std::thread::spawn(move || {
                std::thread::sleep(KEPT_FOR);
                with_conn(&id, |c| c.stored = None);
            });
        }
        let env = [
            (GRANT, id.as_str()),
            (SOCKET, &socket),
            (STEP, "askpass"),
            ("SSH_ASKPASS", &askpass),
            ("SSH_ASKPASS_REQUIRE", "force"),
            // ssh starts the jump host's ssh through this shell, as its own child. The user's shell
            // would run their startup files there, which any program can write to.
            ("SHELL", "/bin/sh"),
            ("ENV", ""),
            ("BASH_ENV", ""),
            (HIDDEN, if what.hidden() { "1" } else { "" }),
        ];
        let program = if what == Use::Sftp { ssh_logins::sftp() } else { ssh_logins::ssh() };
        let env = env.map(|(k, v)| (k.to_owned(), v.to_owned())).to_vec();
        Ok((id, Launch { program: program.into(), args, env, in_app: true, attach_only: false, cwd }))
    }

    fn cli() -> Option<PathBuf> {
        dunce::canonicalize(crate::ipc::cli_path()?).ok()
    }

    /// `SSH_ASKPASS`, by which ssh starts the helper `cli`, and the folder ssh must start in for it. ssh for
    /// Windows gets the variable in the system's code page and takes it for UTF-8, so it finds no helper under a
    /// path with other than ASCII letters, such as a Korean user name. It then fails as if the user had not
    /// trusted the server. From the helper's own folder the name alone is enough.
    fn askpass(cli: &Path, on_windows: bool) -> Option<(String, Option<PathBuf>)> {
        let path = cli.to_str()?;
        if !on_windows || path.is_ascii() {
            return Some((ssh_logins::slashed(path), None));
        }
        let name = cli.file_name()?.to_str().filter(|name| name.is_ascii())?;
        Some((format!("./{name}"), Some(cli.parent()?.to_owned())))
    }

    /// How a connection of a test is made.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Way {
        /// The user's ssh with everything they set up. It cannot ask here, so an unknown server key ends it.
        Own,
        /// With cozzle's own options, so that cozzle can show a new key on a card and give the saved secret.
        Closed,
    }

    /// The connections of one test. The user's click on Test or Connect, or a card, allowed all of them.
    pub struct Tester<'a> {
        login: &'a SshLogin,
        /// None when the login has no way to its server that is its own.
        route: Option<&'a Route>,
        by_agent: bool,
        /// How the first connection signed in. The others go the same way.
        way: Option<Way>,
        /// The fingerprint the user trusted for this test, so no second card asks about the same key.
        agreed: Option<String>,
        /// A connection could not write the accepted key to the user's file.
        pub key_unsaved: bool,
    }

    impl<'a> Tester<'a> {
        pub fn new(login: &'a SshLogin, route: Option<&'a Route>, by_agent: bool) -> Self {
            Self { login, route, by_agent, way: None, agreed: None, key_unsaved: false }
        }

        pub fn connect(&mut self, request: &Request, talk: Talk) -> Result<End, String> {
            let way = match (self.way, self.route) {
                (Some(way), _) => way,
                (None, None) => Way::Own,
                (None, Some(_)) if self.login.has_secret() => Way::Closed,
                (None, Some(_)) => {
                    let (way, end) = own_first(|way| self.run(way, request, &mut *talk))?;
                    self.way = Some(way);
                    return Ok(end);
                }
            };
            self.run(way, request, talk)
        }

        fn run(&mut self, way: Way, request: &Request, talk: Talk) -> Result<End, String> {
            match (way, self.route) {
                (Way::Closed, Some(route)) => self.run_closed(route, request, talk),
                _ => self.run_own(request, talk),
            }
        }

        fn run_own(&self, request: &Request, talk: Talk) -> Result<End, String> {
            let mut args = [super::plain_args(self.login), ssh_logins::config_args()].concat();
            args.extend(["-o".into(), "BatchMode=yes".into()]);
            if self.route.is_some() {
                args.extend(super::shown_host(self.login));
            }
            args.extend(super::test_args(self.login, request));
            let mut command = crate::background::command(ssh_logins::ssh());
            ssh_kind::converse(own_session(command.args(args)), |_| (), || None, talk)
        }

        fn run_closed(&mut self, route: &Route, request: &Request, talk: Talk) -> Result<End, String> {
            let permit = Permit { tab: None, route: route.clone(), agent: self.by_agent };
            let (id, launch) = launch(permit, Use::Test)?;
            with_conn(&id, |c| c.agreed.clone_from(&self.agreed));
            let mut command = launch.command();
            command.args(super::test_args(self.login, request));
            let started = |pid| {
                let child = started_by_app(pid);
                with_conn(&id, |c| c.child = child);
            };
            let asked = id.clone();
            let signed_in = move || with_conn(&asked, |c| c.signed_in);
            let end = ssh_kind::converse(own_session(&mut command), started, signed_in, talk)?;
            // Without a secret nothing else tells that ssh took the key.
            note_accepted_key(&id);
            let conn = lock(&CONNS).as_mut().and_then(|conns| conns.remove(&id));
            Ok(match conn {
                Some(conn) => self.keep(conn, end),
                None => end,
            })
        }

        /// Takes from an ended connection what the next ones and the row need.
        fn keep(&mut self, conn: Conn, end: End) -> End {
            if conn.used.is_some() && end.signed_in != Some(true) && end.is_failure() {
                lock(&REFUSED).push(self.login.dest());
            }
            self.key_unsaved |= conn.key_unsaved;
            if conn.trusted {
                self.agreed = conn.accepted.or(conn.host_key.map(|key| key.fingerprint));
            }
            End { note: conn.note, trusted: conn.trusted, ..end }
        }
    }

    /// The first connection of a test of a login without a secret. The user's own ssh goes first: only it has
    /// all their settings, such as a certificate. `run` makes one connection, or says why it cannot.
    fn own_first(mut run: impl FnMut(Way) -> Result<End, String>) -> Result<(Way, End), String> {
        let own = run(Way::Own)?;
        if !own.has_unknown_key() {
            return Ok((Way::Own, own));
        }
        let Ok(closed) = run(Way::Closed) else { return Ok((Way::Own, own)) };
        // Without the user's yes nothing more connects.
        if !closed.is_failure() || !closed.trusted {
            return Ok((Way::Closed, closed));
        }
        // The key is known now, and this way may only lack one of the user's settings.
        let again = run(Way::Own)?;
        Ok(if again.has_unknown_key() { (Way::Closed, closed) } else { (Way::Own, again) })
    }

    /// Without a terminal of its own, no prompt can reach the one cozzle itself was started from. On
    /// Windows `background::command` gave it a hidden console.
    #[cfg(windows)]
    pub fn own_session(command: &mut std::process::Command) -> &mut std::process::Command {
        command
    }

    /// Without a terminal of its own, no prompt can reach the one cozzle itself was started from.
    #[cfg(not(windows))]
    pub fn own_session(command: &mut std::process::Command) -> &mut std::process::Command {
        use std::os::unix::process::CommandExt as _;
        // SAFETY: setsid is async-signal-safe.
        unsafe {
            command.pre_exec(|| {
                libc::setsid();
                Ok(())
            })
        }
    }

    fn socket() -> Option<&'static Path> {
        static SOCKET: OnceLock<Option<PathBuf>> = OnceLock::new();
        SOCKET.get_or_init(|| listen().ok()).as_deref()
    }

    fn socket_name(pid: u32) -> String {
        format!("ask-{pid}.sock")
    }

    fn listen() -> std::io::Result<PathBuf> {
        let dir = crate::pty_proto::private_dir()?;
        for entry in std::fs::read_dir(&dir)?.flatten() {
            let name = entry.file_name();
            let socket = |n: &str| n.strip_prefix("ask-")?.strip_suffix(".sock")?.parse().ok();
            let pid = name.to_str().and_then(|n| socket(n).or_else(|| ssh_known::owner(n)));
            if pid.is_some_and(|pid: u32| pid == std::process::id() || !crate::pty_proto::alive(pid)) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        let path = dir.join(socket_name(std::process::id()));
        // Too long a path fails here, and ssh then asks in the terminal.
        let listener = UnixListener::bind(&path)?;
        // On Windows it takes the access list of its folder, which is the user's alone.
        #[cfg(unix)]
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        std::thread::Builder::new().name("cozzle-ssh-auth".into()).spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || serve(stream));
            }
        })?;
        Ok(path)
    }

    /// Removes the socket when the app quits.
    pub fn stop() {
        if let Some(dir) = crate::pty_proto::dir() {
            let _ = std::fs::remove_file(dir.join(socket_name(std::process::id())));
        }
    }

    fn serve(mut stream: UnixStream) {
        #[cfg(unix)]
        let same_user = crate::pty_proto::peer_ok(
            crate::pty_proto::peer_uid(&stream),
            crate::pty_proto::my_uid(),
        );
        // Only the user can reach the socket's folder, and only a child of the app's own ssh gets on.
        #[cfg(not(unix))]
        let same_user = true;
        let Some(peer) = peer_pid(&stream).and_then(proc).filter(|_| same_user) else {
            return;
        };
        let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
        let mut line = String::new();
        if BufReader::new(&stream).take(MAX_LINE).read_line(&mut line).is_err() {
            return;
        }
        let request: Value = serde_json::from_str(&line).unwrap_or_default();
        let text = |key: &str| request[key].as_str().unwrap_or_default();
        let id = text("grant");
        let answer = match text("op") {
            "hostkey" => {
                let key = HostKey {
                    key: format!("{} {}", text("type"), text("key")),
                    fingerprint: text("fingerprint").to_owned(),
                };
                host_key(id, peer, text("reason"), key)
            }
            "prompt" => prompt(id, peer, text("text")),
            "signed-in" => {
                // Windows runs a local command through its own shell, which is then ssh's child.
                let between = if cfg!(windows) { parent(peer) } else { Some(peer) };
                if between.is_some_and(|b| asking_login(id, peer, b).is_some()) {
                    signed_in(id);
                }
                json!({})
            }
            _ => return,
        };
        // The peer must still be the process that was checked.
        if proc(peer.pid) != Some(peer) {
            return;
        }
        let mut body = Zeroizing::new(answer.to_string());
        body.push('\n');
        let _ = stream.write_all(body.as_bytes());
        wipe(answer);
    }

    fn wipe(mut answer: Value) {
        if let Some(Value::String(secret)) = answer.get_mut("answer") {
            secret.zeroize();
        }
    }

    fn tty(note: Option<&str>) -> Value {
        json!({ "tty": true, "note": note })
    }

    /// Settings of the user's ssh config that a closed connection keeps. None of them starts a program
    /// or changes which host or key is trusted.
    const KEPT: &[&str] = &[
        "addressfamily", "bindaddress", "bindinterface", "ciphers", "compression",
        "connectionattempts", "connecttimeout", "dynamicforward", "forwardagent",
        "globalknownhostsfile", "hashknownhosts", "identityagent", "ipqos", "kexalgorithms",
        "localforward", "macs", "rekeylimit", "remoteforward", "requiredrsasize", "revokedhostkeys",
        "sendenv", "serveralivecountmax", "serveraliveinterval", "tcpkeepalive", "userknownhostsfile",
    ];

    /// Whether a connection without the user's config looks for the server's key where their ssh does.
    /// If not, a changed key could look like a new one, and the user would be asked to trust it.
    fn keeps_host_key_checks(resolved: &Resolved) -> bool {
        let is_on = |key: &str| resolved.set(key).is_some_and(|value| !matches!(value, "false" | "no"));
        if ["hostkeyalias", "knownhostscommand", "verifyhostkeydns", "checkhostip"].into_iter().any(is_on) {
            return false;
        }
        // `ssh_known` reads the files itself there.
        if as_on_windows() {
            return true;
        }
        // `ssh -G` prints the files without quotes, so a path with a space comes in pieces.
        let files = ["userknownhostsfile", "globalknownhostsfile"].into_iter().flat_map(|key| resolved.all(key));
        let is_whole = |word: &str| {
            let is_plain = word.starts_with(['/', '~']) && !word.contains(['"', '\'', '\\', '%', '$']);
            word == "none" || is_plain && !Path::new(word).is_dir()
        };
        files.flat_map(str::split_whitespace).all(is_whole)
    }

    /// Whether the user's ssh would take a server key of this kind at all.
    fn takes_key_kind(resolved: &Resolved, key: &str) -> bool {
        let kind = key.split(' ').next().unwrap_or_default();
        // An RSA key is listed by its signatures.
        let is_rsa = |a: &str| kind == "ssh-rsa" && a.starts_with("rsa-sha2-") && !a.contains("-cert-");
        let list = resolved.get("hostkeyalgorithms").unwrap_or_default();
        !kind.is_empty() && list.split(',').any(|a| a == kind || is_rsa(a))
    }

    /// `takes_key_kind` for the short name in ssh's own question.
    fn takes_asked_kind(resolved: &Resolved, kind: &str) -> bool {
        let is_listed = |a: &str| match kind {
            _ if a.contains("-cert-") => false,
            "RSA" => a == "ssh-rsa" || a.starts_with("rsa-sha2-"),
            "ECDSA" => a.starts_with("ecdsa-sha2-"),
            "ED25519" => a == "ssh-ed25519",
            _ => false,
        };
        resolved.get("hostkeyalgorithms").unwrap_or_default().split(',').any(is_listed)
    }

    /// ssh options for a connection that may receive the secret: no config file, the exact destination,
    /// strict host key checks, and cozzle told about the server's key. They come first on the command
    /// line, where ssh keeps the first value of each option. None if a path cannot be passed safely.
    /// `known`: the known-hosts file of a connection whose ssh does not report keys.
    fn closed_args(
        login: &SshLogin,
        resolved: &Resolved,
        pin: &str,
        cli: &Path,
        what: Use,
        version: (u32, u32),
        known: Option<&Path>,
    ) -> Option<Vec<String>> {
        let safe = |path: &Path| {
            let path = path.to_str().map(ssh_logins::slashed);
            path.filter(|p| !p.contains(['%', '"', '\\', '$', '`']))
        };
        let cli = safe(cli)?;
        // "ask" unless the user's config is stricter; never "no" or "accept-new".
        let strict = matches!(resolved.get("stricthostkeychecking"), Some("true" | "yes"));
        let mut options = vec![
            // Nobody may start a local program from inside the connection (`~C`).
            if version < (9, 2) { "EscapeChar=none".into() } else { "EnableEscapeCommandline=no".into() },
            format!("HostName={}", login.host),
            format!("User={}", login.user),
            format!("Port={}", login.port),
            "FingerprintHash=sha256".into(),
            format!("ProxyCommand={}", proxy_command(login, resolved)?),
        ];
        match known {
            // It is empty, so ssh asks about the key, and `prompt` keeps to the user's strict checking.
            Some(known) => options.extend([
                "StrictHostKeyChecking=ask".into(),
                format!("UserKnownHostsFile=\"{}\"", safe(known)?),
                "GlobalKnownHostsFile=none".into(),
                "UpdateHostKeys=no".into(),
                "CheckHostIP=no".into(),
            ]),
            None => options.extend([
                format!("StrictHostKeyChecking={}", if strict { "yes" } else { "ask" }),
                format!("KnownHostsCommand=\"{cli}\" ssh-hostkey %I %t %K %f"),
            ]),
        }
        // ssh would say at every connection that it added the trusted key to its file.
        if known.is_some() && !pin.is_empty() {
            options.push("LogLevel=ERROR".into());
        }
        // Says that ssh signed in. sftp turns local commands off.
        options.push("PermitLocalCommand=yes".into());
        options.push(match cfg!(windows) {
            // cmd.exe takes the outer quotes away.
            true => format!("LocalCommand=\"\"{cli}\" ssh-signed-in\""),
            false => format!("LocalCommand=exec \"{cli}\" ssh-signed-in"),
        });
        match login.method {
            Method::Key => options.extend([
                "IdentitiesOnly=yes".into(),
                format!("IdentityFile=\"{}\"", login.key_option()?),
                "PreferredAuthentications=publickey,keyboard-interactive,password".into(),
            ]),
            Method::Agent => {
                options.push("PreferredAuthentications=publickey,keyboard-interactive,password".into());
                let keys = resolved.all("identityfile").filter(|k| safe(Path::new(k)).is_some());
                options.extend(keys.map(|k| format!("IdentityFile=\"{k}\"")));
            }
            Method::Password => options.push("PreferredAuthentications=password,keyboard-interactive,publickey".into()),
        }
        if what.hidden() {
            // A background command asks for batch mode, in which ssh does not call the helper.
            options.extend(["BatchMode=no".into(), "NumberOfPasswordPrompts=1".into(), "ClearAllForwardings=yes".into()]);
            // Files are copied, nothing else.
            options.push(if what == Use::Files { "ForwardAgent=no" } else { "KbdInteractiveAuthentication=no" }.into());
        }
        // Keep offering the kind of key that was trusted, or a server with several would look changed.
        if let Some((kind, _)) = pin.split_once(' ') {
            options.push(match kind {
                "ssh-rsa" => "HostKeyAlgorithms=rsa-sha2-512,rsa-sha2-256".into(),
                kind => format!("HostKeyAlgorithms={kind}"),
            });
        }
        for key in KEPT.iter().filter(|k| known.is_none() || !k.ends_with("knownhostsfile")) {
            let names_ours = |v: &&str| *key == "sendenv" && GRANT.starts_with(v.split(['*', '?']).next().unwrap_or_default());
            options.extend(resolved.all(key).filter(|v| !names_ours(v)).map(|value| format!("{key}={value}")));
        }
        let mut args = vec!["-F".to_owned(), "none".to_owned()];
        for option in options {
            args.extend(["-o".to_owned(), option]);
        }
        Some(args)
    }

    /// A path in a proxy command. ssh expands `%` first. Then a shell reads the command, except on Windows,
    /// where the program starts directly and splits its command line at spaces outside double quotes.
    fn proxy_word(text: &str) -> Option<String> {
        let text = ssh_logins::slashed(text).replace('%', "%%");
        match cfg!(windows) {
            true => (!text.contains('"')).then(|| format!("\"{text}\"")),
            false => Some(crate::sessions::shell_quote(&text)),
        }
    }

    /// The way through a jump host: a second ssh with the user's own config, which is not the registered
    /// process and so can never get the secret. Its own prompts show in the terminal.
    fn proxy_command(login: &SshLogin, resolved: &Resolved) -> Option<String> {
        let jump = match (login.jump.as_str(), resolved.set("proxyjump")) {
            ("", None) => return Some("none".into()),
            ("", Some(jump)) => Jump::parse(jump)?,
            (jump, _) => Jump::parse(jump)?,
        };
        let mut words = vec![proxy_word(ssh_logins::ssh())?];
        for word in ssh_logins::config_args() {
            words.push(proxy_word(&word)?);
        }
        if let Some(user) = jump.user {
            words.extend(["-l".into(), user]);
        }
        if let Some(port) = jump.port {
            words.extend(["-p".into(), port.to_string()]);
        }
        // A smart card library would run inside this ssh, which is a child of the one that signs in.
        words.extend(["-o".into(), "PKCS11Provider=none".into()]);
        // Windows starts the program without a shell, which would keep the quotes.
        let to = if cfg!(windows) { "[%h]:%p" } else { "'[%h]:%p'" };
        words.extend(["-W".into(), to.into(), "--".into(), jump.host]);
        Some(words.join(" "))
    }

    /// ssh shows the server's key. A key other than the trusted one ends the connection at once.
    fn host_key(id: &str, peer: Proc, reason: &str, key: HostKey) -> Value {
        let Some(login) = asking_login(id, peer, peer) else {
            return json!({});
        };
        // Other reasons come without a key. Certificates change by design and cannot be remembered, so
        // such a host never gets the secret and the user types it.
        if reason != "HOSTNAME" || key.key.contains("-cert-") {
            return json!({});
        }
        take_host_key(id, login, key)
    }

    fn take_host_key(id: &str, login: SshLogin, key: HostKey) -> Value {
        // ssh itself only says that the helper failed, which is all a test without a terminal would show.
        let deny = |reason: &'static str| {
            with_conn(id, |c| c.note = Some(tr(reason).into()));
            json!({ "deny": true, "note": tr(reason) })
        };
        let kept = with_conn(id, |c| c.stored.as_ref().map(|s| s.host_key.clone())).flatten();
        let pin = kept.or_else(|| Some(ssh_logins::stored(&login.dest()).ok()?.host_key)).unwrap_or_default();
        if !pin.is_empty() && pin != key.key {
            super::channel().0.try_send(Event::Warn { login, reason: tr("ssh.note.key_changed").into() }).ok();
            return deny("ssh.note.key_changed");
        }
        if with_conn(id, |c| takes_key_kind(&c.route.resolved, &key.key)) != Some(true) {
            return deny("ssh.note.key_kind");
        }
        with_conn(id, |c| c.host_key = Some(key));
        json!({})
    }

    /// The login of connection `id`, if `peer` is the helper and ssh started `child` for it, which is the
    /// helper itself except for local commands on Windows.
    fn asking_login(id: &str, peer: Proc, child: Proc) -> Option<SshLogin> {
        let is = |pid: u32, program: &str| exe(pid).is_some_and(|e| std::fs::canonicalize(program).is_ok_and(|p| p == e));
        let helper = exe(peer.pid).and_then(|e| dunce::canonicalize(e).ok());
        let ssh = parent(child)?;
        if helper.is_none() || helper != cli() || !is(ssh.pid, ssh_logins::ssh()) {
            return None;
        }
        let what = with_conn(id, |c| c.what)?;
        let started = if what == Use::Sftp { parent(ssh).filter(|p| is(p.pid, ssh_logins::sftp()))? } else { ssh };
        let until = Instant::now() + CHILD_WAIT;
        let child = loop {
            match with_conn(id, |c| c.child)? {
                Some(child) => break child,
                // Whoever runs the command starts it, so the app did not see the process.
                None if what == Use::Ride => break ride_child(ssh)?,
                None if Instant::now() >= until => return None,
                None => std::thread::sleep(Duration::from_millis(10)),
            }
        };
        if started != child {
            return None;
        }
        with_conn(id, |c| {
            // sftp reports the host key of its own ssh before the user can start another with `!`.
            let same = *c.ssh.get_or_insert(ssh) == ssh;
            (same && c.created.elapsed() < ASK_WITHIN).then(|| c.login.clone())
        })?
    }

    /// `ssh`, if the app started it, itself or through its own `cozzle-cli remote-git`. Windows, the only
    /// system with rides, has no `exec` with which a program in a terminal could take the place of the
    /// terminal's shell, which is a child of the app as well.
    fn ride_child(ssh: Proc) -> Option<Proc> {
        let me = std::process::id();
        let through = || parent(ssh).filter(|p| p.ppid == me && exe(p.pid).and_then(|e| dunce::canonicalize(e).ok()) == cli());
        (ssh.ppid == me || through().is_some()).then_some(ssh)
    }

    #[derive(Debug, PartialEq)]
    enum Prompt {
        /// ssh does not know the host key and asks whether to trust it.
        HostKey,
        /// The password or passphrase of this login.
        Secret,
        /// ssh says the passphrase was wrong.
        Refused,
        Other,
    }

    /// What ssh asks, by the exact words it uses (and cuts) itself.
    fn classify(text: &str, login: &SshLogin) -> Prompt {
        // First, whatever the login signs in with: this question belongs on the card with the fingerprint.
        if text.starts_with("The authenticity of host '") && text.ends_with("(yes/no/[fingerprint])? ") {
            return Prompt::HostKey;
        }
        let cut = |s: &str, max: usize| s.bytes().take(max).collect::<Vec<u8>>();
        let secret = match login.method {
            Method::Password => [
                cut(&login.user, 30), b"@".to_vec(), cut(&login.host, 128), b"'s password: ".to_vec(),
            ]
            .concat(),
            Method::Key => [
                b"Enter passphrase for key '".to_vec(),
                cut(&login.key_option().unwrap_or_default(), 100),
                b"': ".to_vec(),
            ]
            .concat(),
            Method::Agent => return Prompt::Other,
        };
        if text.as_bytes() == secret {
            return Prompt::Secret;
        }
        match text.starts_with("Bad passphrase, try again for ") {
            true => Prompt::Refused,
            false => Prompt::Other,
        }
    }

    fn prompt(id: &str, peer: Proc, text: &str) -> Value {
        let Some(login) = asking_login(id, peer, peer) else {
            return tty(None);
        };
        match classify(text, &login) {
            Prompt::HostKey if as_on_windows() => trust_asked_key(id, &login, text),
            Prompt::HostKey => trust_host_key(id, &login),
            Prompt::Secret if login.has_secret() => {
                let answer = give_secret(id, &login);
                let note = answer["note"].as_str().map(str::to_owned);
                with_conn(id, |c| c.note = note);
                answer
            }
            Prompt::Refused if login.has_secret() => refused(&login),
            Prompt::Secret | Prompt::Refused | Prompt::Other => ask_user(id, text),
        }
    }

    /// Whether a text is about a server's key, in ssh's words of any version or a server's copy of them.
    fn is_about_host_key(text: &str) -> bool {
        let text = text.to_lowercase();
        ["authenticity of host", "(yes/no", "continue connecting", "key fingerprint", "'yes', 'no'"].iter().any(|part| text.contains(part))
    }

    /// Lets the window ask what ssh asks, for a Files tab. Every other connection asks in its terminal.
    fn ask_user(id: &str, text: &str) -> Value {
        // A plain text field is no place to trust a server: without an answer the connection ends.
        if is_about_host_key(text) {
            return tty(None);
        }
        let tab = with_conn(id, |c| c.tab.filter(|_| c.what == Use::Files)).flatten();
        let Some(tab) = tab else { return tty(None) };
        let (reply, answer) = smol::channel::bounded(1);
        if super::channel().0.try_send(Event::Question { tab, text: text.to_owned(), reply }).is_err() {
            return tty(None);
        }
        let typed = smol::block_on(smol::future::or(async { answer.recv().await.ok() }, async {
            smol::Timer::after(ASK_WITHIN).await;
            None
        }));
        typed.map_or_else(|| tty(None), |typed| json!({ "answer": typed.as_str() }))
    }

    /// Answers ssh's own host key question with the fingerprint the user agreed to, which ssh compares
    /// with the key it got, rather than with "yes".
    fn trust_host_key(id: &str, login: &SshLogin) -> Value {
        let Some((key, tab)) = with_conn(id, |c| c.host_key.clone().map(|k| (k, c.tab))).flatten() else {
            return tty(None);
        };
        if !has_agreed(id, &key) && !ask_host_key(&key, login, tab) {
            return json!({ "answer": "no" });
        }
        with_conn(id, |c| c.trusted = true);
        json!({ "answer": key.fingerprint })
    }

    fn has_agreed(id: &str, key: &HostKey) -> bool {
        with_conn(id, |c| c.agreed.as_ref() == Some(&key.fingerprint)) == Some(true)
    }

    /// `trust_host_key` for an ssh that does not report keys: the question itself names the key. The
    /// answer is the fingerprint the user trusted, so ssh goes on with no other key.
    fn trust_asked_key(id: &str, login: &SshLogin, question: &str) -> Value {
        let asked = with_conn(id, |c| (c.route.resolved.clone(), c.tab, c.what));
        let (Some((resolved, tab, what)), Some((kind, fingerprint))) = (asked, ssh_known::asked_key(question)) else {
            return tty(None);
        };
        let no = json!({ "answer": "no" });
        let warned = |reason: &'static str| {
            let event = Event::Warn { login: login.clone(), reason: tr(reason).into() };
            super::channel().0.try_send(event).ok();
            with_conn(id, |c| c.note = Some(tr(reason).into()));
            no.clone()
        };
        if !takes_asked_kind(&resolved, kind) {
            return warned("ssh.note.key_kind");
        }
        let Some(known) = ssh_known::in_users_files(login, &resolved, kind, fingerprint) else {
            return tty(None);
        };
        let pin = match read_stored(what, login).map(|s| s.host_key) {
            Ok(pin) => pin,
            Err(error) => return tty(Some(&error)),
        };
        if known == Known::Changed || !pin.is_empty() && ssh_known::fingerprint_of(&pin).as_deref() != Some(fingerprint) {
            return warned("ssh.note.key_changed");
        }
        if pin.is_empty() {
            let strict = matches!(resolved.get("stricthostkeychecking"), Some("true" | "yes"));
            let key = HostKey { key: String::new(), fingerprint: fingerprint.to_owned() };
            // A login without a secret keeps no key of its own: the user's files decide, as for their ssh.
            let is_known = known == Known::Same && !login.has_secret();
            let is_refused = strict && known == Known::New || what == Use::Ride;
            if !is_known && !has_agreed(id, &key) && (is_refused || !ask_host_key(&key, login, tab)) {
                return no;
            }
        }
        let users_file = (known == Known::New).then(|| ssh_known::users_file(&resolved)).flatten();
        with_conn(id, |c| {
            c.trusted = true;
            c.accepted = Some(fingerprint.to_owned());
            c.users_file = users_file;
        });
        json!({ "answer": fingerprint })
    }

    /// ssh wrote the key it accepted into the connection's own file before it asks for a secret or signs in.
    /// The user's own file gets it too, as ssh adds a key it was told to trust there elsewhere.
    fn note_accepted_key(id: &str) {
        let unsaved = with_conn(id, |c| {
            let (Some(known), Some(fingerprint)) = (&c.known, &c.accepted) else { return None };
            if c.host_key.is_none() {
                let key = known.accepted(fingerprint);
                c.host_key = key.map(|key| HostKey { key, fingerprint: fingerprint.clone() });
            }
            // As ssh: a file it cannot write does not end the connection, but the user hears of it.
            c.key_unsaved = known.copy_accepted(fingerprint, &c.users_file.take()?).is_err();
            // The row of a test says it itself.
            (c.key_unsaved && c.what != Use::Test).then(|| c.login.clone())
        });
        if let Some(login) = unsaved.flatten() {
            super::channel().0.try_send(Event::Warn { login, reason: tr("ssh.note.key_unsaved").into() }).ok();
        }
    }

    fn refused(login: &SshLogin) -> Value {
        lock(&REFUSED).push(login.dest());
        tty(Some(tr("ssh.note.refused")))
    }

    fn give_secret(id: &str, login: &SshLogin) -> Value {
        // Taken first, so it goes also when the secret is not given.
        let kept = with_conn(id, |c| c.stored.take()).flatten();
        note_accepted_key(id);
        let Some((key, trusted, used, tab)) =
            with_conn(id, |c| (c.host_key.clone(), c.trusted, c.used.is_some(), c.tab))
        else {
            return tty(None);
        };
        // ssh asks again: the saved password was wrong.
        if used {
            return refused(login);
        }
        if lock(&REFUSED).contains(&login.dest()) {
            return tty(Some(tr("ssh.note.refused")));
        }
        let Some(key) = key else {
            return tty(Some(tr("ssh.note.no_key")));
        };
        if with_conn(id, |c| takes_key_kind(&c.route.resolved, &key.key)) != Some(true) {
            return tty(Some(tr("ssh.note.key_kind")));
        }
        let Some(what) = with_conn(id, |c| c.what) else { return tty(None) };
        if what == Use::Ride && ride_failed(login) {
            return tty(None);
        }
        let mut stored = match kept.map_or_else(|| read_stored(what, login), Ok) {
            Ok(stored) => stored,
            Err(error) => return tty(Some(&error)),
        };
        match check(&stored, login, &key.key) {
            Check::Wrong => return tty(Some(tr("ssh.note.key_changed"))),
            Check::Trusted => {}
            Check::First => {
                if !trusted && !ask_host_key(&key, login, tab) {
                    return tty(None);
                }
                // The login may have changed, or got a key, while the card was open.
                let (asked, host_key) = (login.clone(), key.key.clone());
                let still_fits = move |stored: &Stored| check(stored, &asked, &host_key) != Check::Wrong;
                stored = match smol::block_on(ssh_logins::pin_if(&login.dest(), &key.key, still_fits)) {
                    Ok(Some(stored)) => stored,
                    Ok(None) => return tty(Some(tr("ssh.note.key_changed"))),
                    Err(error) => return tty(Some(&error)),
                };
            }
        }
        // The approval is for the login as it was then. Two requests at once: only one gets the permit.
        let current = ssh_logins::load();
        let permit = with_conn(id, |c| {
            let ok = c.permit.as_ref().is_some_and(|p| p.route.login == *login && current.contains(login));
            if ok { c.permit.take().inspect(|_| c.used = Some(Instant::now())) } else { None }
        });
        let Some(permit) = permit.flatten() else {
            return tty(Some(tr("ssh.note.unavailable")));
        };
        if what != Use::Ride {
            let event = Event::SignedIn { login: login.clone(), tab, agent: permit.agent };
            super::channel().0.try_send(event).ok();
        }
        json!({ "answer": stored.secret.as_str() })
    }

    /// Whether an earlier background command got the secret and its ssh ended without signing in: the
    /// password changed, and trying it again with every command could lock the account. No command rides
    /// on that login then, until a terminal signs in again.
    fn ride_failed(login: &SshLogin) -> bool {
        let failed = lock(&CONNS).as_ref().is_some_and(|conns| {
            let same = conns.values().filter(|c| c.what == Use::Ride && c.login == *login && c.used.is_some());
            same.filter_map(|c| c.ssh).any(|ssh| proc(ssh.pid) != Some(ssh))
        });
        if failed {
            stop_rides(&login.dest());
        }
        failed
    }

    /// A terminal of a remote folder that signed in with a saved login. It holds no secret: each command
    /// takes it from the store, which gives none while it is locked.
    struct SignedIn {
        tab: usize,
        route: Route,
        agent: bool,
        ended: Option<Instant>,
    }

    static SIGNED_IN: Mutex<Vec<SignedIn>> = Mutex::new(Vec::new());

    /// As long as a shared connection stays after its last use elsewhere (`ControlPersist`).
    const RIDE_AFTER: Duration = Duration::from_secs(600);

    fn lead(signed: SignedIn) {
        let mut all = lock(&SIGNED_IN);
        all.retain(|s| s.tab != signed.tab);
        all.push(signed);
    }

    /// ssh says that the connection `id` is signed in.
    fn signed_in(id: &str) {
        // A login without a secret asked for none.
        note_accepted_key(id);
        if with_conn(id, |c| c.what) == Some(Use::Files) {
            // Nothing rides on it: only a terminal leads background commands.
            with_conn(id, |c| c.signed_in = true);
            return;
        }
        if with_conn(id, |c| c.what) == Some(Use::Ride) {
            // Nothing more comes from it. Its known-hosts file goes too, which ssh has read by now.
            lock(&CONNS).as_mut().and_then(|conns| conns.remove(id));
            return;
        }
        let signed = with_conn(id, |c| {
            c.signed_in = true;
            if let Some(tab) = c.tab.filter(|_| c.what == Use::Terminal) {
                ssh_kind::signed_in(tab);
            }
            c.used?;
            Some(SignedIn { tab: c.tab?, route: c.route.clone(), agent: c.by_agent, ended: None })
        });
        if let Some(signed) = signed.flatten() {
            lead(signed);
        }
    }

    /// A terminal on a login without a secret starts. Background commands need its key file and jump host.
    pub fn opened_without_secret(permit: Permit, sftp: bool) {
        if let Some(tab) = permit.tab.filter(|_| as_on_windows() && !sftp) {
            lead(SignedIn { tab, route: permit.route, agent: permit.agent, ended: None });
        }
    }

    /// The login `dest` changed or went: nothing rides on it any more.
    pub fn stop_rides(dest: &str) {
        lock(&SIGNED_IN).retain(|s| s.route.login.dest() != dest);
    }

    /// The sign-in that background commands on `target` may repeat.
    fn leader(target: &Target) -> Option<Permit> {
        let mut all = lock(&SIGNED_IN);
        all.retain(|s| s.ended.is_none_or(|at| at.elapsed() < RIDE_AFTER));
        let leads = |s: &&SignedIn| super::asked(target, &s.route.login) == s.route.asked;
        let found = all.iter().rfind(leads);
        found.map(|s| Permit { tab: None, route: s.route.clone(), agent: s.agent })
    }

    #[cfg(test)]
    pub static TEST_LOCKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// Whether the file list, search and Git of `target` wait for the user to unlock the saved logins.
    pub fn locked_out(target: &Target) -> bool {
        #[cfg(test)]
        if TEST_LOCKED.load(std::sync::atomic::Ordering::SeqCst) {
            return true;
        }
        as_on_windows() && !crate::logins::unlocked() && leader(target).is_some_and(|p| p.route.login.has_secret())
    }

    /// Where ssh shares the terminal's connection, the options only count once there is none: then the command
    /// goes to the host of the last card too, and not where the ssh config leads by now.
    /// Where ssh cannot share a connection: ssh options for one background command on `target`, signed in
    /// like the terminal of the same remote folder that the user or a card allowed. None without such a
    /// terminal; then ssh runs as the user set it up. Err while the secret cannot be read, so that no
    /// command bothers the server before the vault is unlocked.
    pub fn ride(target: &Target) -> Result<Option<Launch>, String> {
        if !crate::policy::current().remote_workspaces() {
            return Ok(None);
        }
        let plain = |login: &SshLogin| {
            let args = [ssh_logins::config_args(), super::plain_args(login), super::shown_host(login)].concat();
            Launch { program: ssh_logins::ssh().into(), args, env: Vec::new(), in_app: true, attach_only: false, cwd: None }
        };
        let saved = ssh_logins::load();
        let can_lead = |login: &SshLogin| saved.contains(login) && !lock(&REFUSED).contains(&login.dest());
        match leader(target).filter(|p| as_on_windows() && can_lead(&p.route.login)) {
            Some(permit) if permit.route.login.has_secret() => launch(permit, Use::Ride).map(|(_, launch)| Some(launch)),
            Some(permit) => Ok(Some(plain(&permit.route.login))),
            None => {
                let login = super::follow(target, &saved).inspect_err(|_| crate::remote::stop_sharing(target))?;
                Ok(login.as_ref().map(plain))
            }
        }
    }

    #[derive(Debug, PartialEq)]
    enum Check {
        /// The key the user trusted for this secret.
        Trusted,
        /// No key trusted yet.
        First,
        /// Another key, or a secret of another kind than the login says.
        Wrong,
    }

    fn check(stored: &Stored, login: &SshLogin, key: &str) -> Check {
        if stored.kind != login.method || stored.secret.is_empty() {
            return Check::Wrong;
        }
        match stored.host_key.as_str() {
            "" => Check::First,
            pin if pin == key => Check::Trusted,
            _ => Check::Wrong,
        }
    }

    /// Shows a card and waits for the click. No answer in time is a no.
    fn ask_host_key(key: &HostKey, login: &SshLogin, tab: Option<usize>) -> bool {
        let (reply, answer) = smol::channel::bounded(1);
        let ask = Ask::HostKey { login: login.clone(), fingerprint: key.fingerprint.clone() };
        let event = Event::Ask { ask, tab, reply };
        if super::channel().0.try_send(event).is_err() {
            return false;
        }
        smol::block_on(smol::future::or(
            async { answer.recv().await.unwrap_or(false) },
            async {
                smol::Timer::after(ASK_WITHIN).await;
                false
            },
        ))
    }

    /// (major, minor) of the system's OpenSSH.
    fn ssh_version() -> Option<(u32, u32)> {
        static VERSION: OnceLock<Option<(u32, u32)>> = OnceLock::new();
        *VERSION.get_or_init(|| {
            let out = crate::background::command(ssh_logins::ssh()).arg("-V").output().ok()?;
            parse_version(&String::from_utf8_lossy(&out.stderr))
        })
    }

    fn parse_version(text: &str) -> Option<(u32, u32)> {
        let rest = text.trim().strip_prefix("OpenSSH_")?;
        let rest = rest.strip_prefix("for_Windows_").unwrap_or(rest);
        let mut numbers = rest.split(|c: char| !c.is_ascii_digit());
        Some((numbers.next()?.parse().ok()?, numbers.next()?.parse().ok()?))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn login(method: Method) -> SshLogin {
            SshLogin {
                name: "t".into(),
                host: "box.test".into(),
                port: 2222,
                user: "me".into(),
                method,
                key: if method == Method::Key { "/keys/id".into() } else { String::new() },
                passphrase: method == Method::Key,
                jump: String::new(),
            }
        }

        proptest::proptest! {
            /// Prompts come from ssh, a server or any program that calls the helper.
            #[test]
            fn outside_text_never_panics(text in "[a-z가é0-9()@:.' _/\\-\\n]{0,60}") {
                classify(&text, &login(Method::Password));
                classify(&text, &login(Method::Key));
                parse_version(&text);
                parse_version(&format!("OpenSSH_{text}"));
            }
        }

        #[test]
        fn only_sshs_own_prompt_counts() {
            let password = login(Method::Password);
            assert_eq!(classify("me@box.test's password: ", &password), Prompt::Secret);
            for other in [
                // What a server asks for (keyboard-interactive), even in ssh's own words.
                "(me@box.test) me@box.test's password: ",
                "(me@box.test) Password: ",
                "(me@box.test) Verification code: ",
                // Another host or user, such as a jump host.
                "me@hop.test's password: ",
                "you@box.test's password: ",
                "me@box.test's password:",
                "me@box.test's password: \n",
                "\nme@box.test's password: ",
                "Enter passphrase for key '/keys/id': ",
                "",
            ] {
                assert_eq!(classify(other, &password), Prompt::Other, "{other:?}");
            }
            let key = login(Method::Key);
            assert_eq!(classify("Enter passphrase for key '/keys/id': ", &key), Prompt::Secret);
            assert_eq!(classify("Enter passphrase for key '/keys/other': ", &key), Prompt::Other);
            assert_eq!(classify("me@box.test's password: ", &key), Prompt::Other);
            assert_eq!(classify("Bad passphrase, try again for /keys/id: ", &key), Prompt::Refused);
            let question = "The authenticity of host 'x' can't be established.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";
            assert_eq!(classify(question, &password), Prompt::HostKey);
            assert_eq!(classify(&format!("(me@box.test) {question}"), &password), Prompt::Other);
        }

        /// Only ssh for Windows needs the helper's folder, and only for a path it cannot read.
        #[test]
        fn a_helper_under_a_path_ssh_cannot_read_is_named_from_its_folder() {
            let korean = Path::new("/users/홍길동/cozzle-cli");
            let named = |path: &Path, on_windows| askpass(path, on_windows).expect("a name");
            assert_eq!(named(Path::new("/app/cozzle-cli"), true), ("/app/cozzle-cli".into(), None));
            assert_eq!(named(korean, false), ("/users/홍길동/cozzle-cli".into(), None));
            assert_eq!(named(korean, true), ("./cozzle-cli".into(), Some("/users/홍길동".into())));
        }

        /// The system's own OpenSSH starts the helper by that name. `ssh-keygen` asks for the passphrase of a key as
        /// ssh asks for everything. What the helper answers does not matter: it says nothing, which is no passphrase.
        #[test]
        fn openssh_starts_the_helper_from_its_folder() {
            let dir = std::env::temp_dir().join(format!("cozzle 도우미 {}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let helper = dir.join(if cfg!(windows) { "helper.exe" } else { "helper" });
            #[cfg(windows)]
            std::fs::copy(Path::new(&std::env::var("SystemRoot").unwrap()).join(r"System32\hostname.exe"), &helper).unwrap();
            #[cfg(unix)]
            {
                std::fs::write(&helper, "#!/bin/sh\n").unwrap();
                std::fs::set_permissions(&helper, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
            }
            let keygen = |args: &[&str], askpass: &str, folder: &Path| {
                let mut keygen = crate::background::command(ssh_logins::keygen());
                keygen.args(args).arg("-f").arg(dir.join("key")).current_dir(folder);
                keygen.env("SSH_ASKPASS", askpass).env("SSH_ASKPASS_REQUIRE", "force");
                let out = keygen.output().unwrap();
                (out.status.success(), String::from_utf8_lossy(&out.stderr).into_owned())
            };
            let made = keygen(&["-q", "-t", "ed25519", "-N", &crate::login_vault::tests::new_password()], "", &dir);
            assert!(made.0, "{}", made.1);
            let (name, folder) = askpass(&helper, true).unwrap();
            let (_, said) = keygen(&["-y"], &name, &folder.unwrap());
            assert!(said.contains("incorrect passphrase") && !said.contains("ssh_askpass: "), "{said}");
            // It does say so when a helper does not start.
            let (_, said) = keygen(&["-y"], "./gone", &dir);
            assert!(said.contains("ssh_askpass: "), "{said}");
            let _ = std::fs::remove_dir_all(dir);
        }

        /// Where ssh does not report keys, it gets the connection's own empty file and must ask.
        #[test]
        fn a_connection_that_asks_about_every_key() {
            let resolved = Resolved::parse("stricthostkeychecking false\nuserknownhostsfile /u/kh\nglobalknownhostsfile /g/kh\n");
            let args = |what, pin| {
                let known = Some(Path::new("/run/known-1-a"));
                closed_args(&login(Method::Password), &resolved, pin, Path::new("/app/c"), what, (9, 9), known).unwrap()
            };
            let ride = args(Use::Ride, "ssh-ed25519 A");
            let has = |args: &[String], option: &str| args.iter().any(|a| a == option);
            for option in [
                "StrictHostKeyChecking=ask",
                "UserKnownHostsFile=\"/run/known-1-a\"",
                "GlobalKnownHostsFile=none",
                "HostKeyAlgorithms=ssh-ed25519",
                "BatchMode=no",
                "NumberOfPasswordPrompts=1",
                "ClearAllForwardings=yes",
            ] {
                assert!(has(&ride, option), "{option}: {ride:?}");
            }
            assert!(!ride.iter().any(|a| a.contains("/u/kh") || a.contains("/g/kh") || a.contains("KnownHostsCommand")));
            assert!(!has(&args(Use::Terminal, ""), "LogLevel=ERROR"));
        }

        #[test]
        fn host_keys_looked_up_elsewhere_get_no_secret() {
            let keeps = |config: &str| keeps_host_key_checks(&Resolved::parse(config));
            assert!(keeps("userknownhostsfile /a/kh ~/kh2\nglobalknownhostsfile none\nknownhostscommand none\n"));
            assert!(!keeps("hostkeyalias prod\n"));
            assert!(!keeps("knownhostscommand /bin/keys %H\n"));
            assert!(keeps("verifyhostkeydns false\ncheckhostip no\n"));
            assert!(!keeps("verifyhostkeydns ask\n"));
            assert!(!keeps("checkhostip yes\n"));
            let takes = |list: &str, key| takes_key_kind(&Resolved::parse(&format!("hostkeyalgorithms {list}\n")), key);
            assert!(takes("ssh-ed25519-cert-v01@openssh.com,ssh-ed25519", "ssh-ed25519 A"));
            assert!(!takes("ssh-ed25519-cert-v01@openssh.com", "ssh-ed25519 A"));
            assert!(takes("rsa-sha2-512", "ssh-rsa A") && !takes("rsa-sha2-512-cert-v01@openssh.com", "ssh-rsa A"));
            assert!(!takes_key_kind(&Resolved::parse(""), "ssh-ed25519 A"));
            let asked = |list: &str, kind| takes_asked_kind(&Resolved::parse(&format!("hostkeyalgorithms {list}\n")), kind);
            assert!(asked("ssh-ed25519", "ED25519") && asked("rsa-sha2-256", "RSA") && asked("ecdsa-sha2-nistp256", "ECDSA"));
            assert!(!asked("ssh-ed25519-cert-v01@openssh.com,rsa-sha2-512", "ED25519") && !asked("ssh-ed25519", "DSA"));
            #[cfg(unix)]
            for files in ["/a/My Keys/kh", "/a/kh /tmp /b/kh", "/a/'x'/kh"] {
                assert!(!keeps(&format!("userknownhostsfile {files}\n")), "{files}");
                assert!(!keeps(&format!("globalknownhostsfile {files}\n")), "{files}");
            }
        }

        #[test]
        fn a_proxy_command_keeps_odd_paths_whole() {
            let quoted = |windows: &'static str, unix: &'static str| Some(if cfg!(windows) { windows } else { unix }.to_owned());
            assert_eq!(proxy_word("/Program Files/a&b^c/ssh"), quoted("\"/Program Files/a&b^c/ssh\"", "'/Program Files/a&b^c/ssh'"));
            assert_eq!(proxy_word("/a%h"), quoted("\"/a%%h\"", "'/a%%h'"));
            #[cfg(windows)]
            assert_eq!(proxy_word("/a\"b"), None);
            // The shell that runs it sees one word again.
            #[cfg(unix)]
            for path in ["/a b/ssh", "/it's/$(id)/`id`/ssh", "/q\"/ssh"] {
                let script = format!("printf %s {}", proxy_word(path).unwrap());
                #[allow(clippy::disallowed_methods, reason = "a test on Unix")]
                let out = std::process::Command::new("/bin/sh").arg("-c").arg(script).output().unwrap();
                assert_eq!(String::from_utf8(out.stdout).unwrap(), path);
            }
        }

        #[test]
        fn a_secret_goes_only_to_the_trusted_key() {
            let stored = |kind, pin: &str| Stored {
                kind,
                secret: crate::login_vault::tests::new_password().into(),
                host_key: pin.into(),
            };
            let l = login(Method::Password);
            assert_eq!(check(&stored(Method::Password, "ssh-ed25519 A"), &l, "ssh-ed25519 A"), Check::Trusted);
            assert_eq!(check(&stored(Method::Password, "ssh-ed25519 A"), &l, "ssh-ed25519 B"), Check::Wrong);
            assert_eq!(check(&stored(Method::Password, ""), &l, "ssh-ed25519 A"), Check::First);
            // The list file says password, but the stored secret is a passphrase.
            assert_eq!(check(&stored(Method::Key, "ssh-ed25519 A"), &l, "ssh-ed25519 A"), Check::Wrong);
        }

        #[test]
        fn matches_only_the_exact_destination() {
            let resolved = |user: &str, host: &str, port: u16| {
                Resolved::parse(&format!("user {user}\nhostname {host}\nport {port}\n"))
            };
            let logins = [login(Method::Password)];
            assert!(super::super::match_login(&resolved("me", "Box.Test", 2222), &logins).is_some());
            for r in [resolved("me", "box.test", 22), resolved("you", "box.test", 2222), resolved("me", "a.box.test", 2222)] {
                assert!(super::super::match_login(&r, &logins).is_none());
            }
        }

        #[test]
        fn closed_connections_take_nothing_dangerous_from_the_config() {
            let resolved = Resolved::parse(
                "user me\nhostname evil.test\nport 22\nproxycommand touch /tmp/x\nstricthostkeychecking false\n\
                 hostkeyalias other\nlocalcommand id\npermitlocalcommand yes\npkcs11provider /tmp/x.so\n\
                 ciphers aes256-gcm@openssh.com\nuserknownhostsfile /tmp/kh\nlocalforward 8080 [localhost]:80\n\
                 sendenv LANG\nsendenv COZ*\nsendenv *\n",
            );
            let args = closed_args(&login(Method::Password), &resolved, "ssh-rsa AAAA", Path::new("/app/cozzle-cli"), Use::Terminal, (9, 9), None).unwrap();
            assert_eq!(args[..2], ["-F", "none"]);
            let has = |o: &str| args.iter().any(|a| a == o);
            let signed_in = match cfg!(windows) {
                true => "LocalCommand=\"\"/app/cozzle-cli\" ssh-signed-in\"",
                false => "LocalCommand=exec \"/app/cozzle-cli\" ssh-signed-in",
            };
            for kept in [
                "HostName=box.test", "User=me", "Port=2222", "StrictHostKeyChecking=ask", "ProxyCommand=none",
                signed_in, "HostKeyAlgorithms=rsa-sha2-512,rsa-sha2-256",
                "ciphers=aes256-gcm@openssh.com", "localforward=8080 [localhost]:80", "sendenv=LANG",
                "EnableEscapeCommandline=no",
            ] {
                assert!(has(kept), "{kept}");
            }
            let text = args.join(" ").to_lowercase();
            for bad in ["evil", "touch", "hostkeyalias", "pkcs11", "localcommand=exec id", "localcommand=id", "checking=false", "sendenv=*", "sendenv=coz"] {
                assert!(!text.contains(bad), "{bad}");
            }
            let strict = Resolved::parse("stricthostkeychecking true\nproxyjump j@hop:2200\n");
            let args = closed_args(&login(Method::Key), &strict, "", Path::new("/app/cozzle-cli"), Use::Test, (9, 9), None).unwrap();
            assert!(args.contains(&"StrictHostKeyChecking=yes".to_owned()));
            let proxy = args.iter().find(|a| a.starts_with("ProxyCommand=")).unwrap();
            let to = if cfg!(windows) { "[%h]:%p" } else { "'[%h]:%p'" };
            assert!(proxy.ends_with(&format!(" -l j -p 2200 -o PKCS11Provider=none -W {to} -- hop")), "{proxy}");
            // A chain of jumps is not rebuilt; the user signs in by hand.
            let chain = Resolved::parse("proxyjump a,b\n");
            assert!(closed_args(&login(Method::Password), &chain, "", Path::new("/c"), Use::Terminal, (9, 9), None).is_none());
            assert!(closed_args(&login(Method::Password), &strict, "", Path::new("/a%h/c"), Use::Terminal, (9, 9), None).is_none());
        }

        /// A Files tab asks in the window, so it may sign in in every way a terminal can.
        #[test]
        fn a_files_connection_asks_and_does_nothing_but_copy() {
            let resolved = Resolved::parse("forwardagent yes\nlocalforward 8080 x:80\nidentityfile ~/.ssh/work\nidentityfile /a%h\n");
            let args = |method| {
                closed_args(&login(method), &resolved, "", Path::new("/app/c"), Use::Files, (9, 9), None).unwrap()
            };
            let has = |args: &[String], option: &str| args.iter().any(|a| a == option);
            let agent = args(Method::Agent);
            for option in [
                "PreferredAuthentications=publickey,keyboard-interactive,password",
                "IdentityFile=\"~/.ssh/work\"",
                "BatchMode=no",
                "ClearAllForwardings=yes",
                "ForwardAgent=no",
            ] {
                assert!(has(&agent, option), "{option}: {agent:?}");
            }
            assert!(!agent.iter().any(|a| a.contains("/a%h") || a.starts_with("KbdInteractive")));
            let first = |name: &str| agent.iter().find(|a| a.to_lowercase().starts_with(name)).cloned();
            assert_eq!(first("forwardagent=").as_deref(), Some("ForwardAgent=no"), "ssh keeps the first value");
            assert!(has(&args(Method::Password), "PreferredAuthentications=password,keyboard-interactive,publickey"));
        }

        /// The store has no such login here, so a read would be the error.
        #[test]
        fn a_secret_read_at_the_start_is_not_read_again() {
            let login = SshLogin { host: "read-once.test".into(), ..login(Method::Password) };
            let key = "ssh-ed25519 AAAA";
            let mut route = crate::ssh_auth::test_route(login.clone(), "");
            route.resolved = Resolved::parse("hostkeyalgorithms ssh-ed25519\n");
            let stored = Stored { kind: Method::Password, secret: "s".to_owned().into(), host_key: key.into() };
            let conn = Conn {
                tab: None,
                login: login.clone(),
                route,
                what: Use::Test,
                permit: None,
                by_agent: false,
                created: Instant::now(),
                child: None,
                ssh: None,
                host_key: Some(HostKey { key: key.into(), fingerprint: String::new() }),
                trusted: false,
                known: None,
                stored: Some(stored),
                accepted: None,
                users_file: None,
                used: None,
                signed_in: false,
                note: None,
                key_unsaved: false,
                agreed: None,
            };
            lock(&CONNS).get_or_insert_default().insert("read-once".into(), conn);
            // It gets as far as the permit, which this connection does not have.
            assert_eq!(give_secret("read-once", &login), tty(Some(tr("ssh.note.unavailable"))));
            assert!(with_conn("read-once", |c| c.stored.is_none()).expect("is there"), "kept no longer");
            assert_ne!(give_secret("read-once", &login), tty(Some(tr("ssh.note.unavailable"))), "now it reads");
            let again = Stored { kind: Method::Password, secret: "s".to_owned().into(), host_key: key.into() };
            with_conn("read-once", |c| c.stored = Some(again));
            crate::ssh_auth::forget(&login.dest());
            assert!(with_conn("read-once", |c| c.stored.is_none()).expect("is there"), "the login changed");
            lock(&CONNS).as_mut().expect("is there").remove("read-once");
        }

        /// A test has no terminal to print the helper's words in, so the row takes them from the connection.
        #[test]
        fn a_refused_server_key_leaves_its_reason() {
            let login = login(Method::Password);
            let pinned = "ssh-ed25519 AAAA";
            for (offered, config, want) in [
                (pinned, "hostkeyalgorithms ssh-ed25519\n", None),
                ("ssh-ed25519 BBBB", "hostkeyalgorithms ssh-ed25519\n", Some("ssh.note.key_changed")),
                (pinned, "hostkeyalgorithms rsa-sha2-512\n", Some("ssh.note.key_kind")),
            ] {
                let stored = Stored { kind: Method::Password, secret: "*".to_owned().into(), host_key: pinned.into() };
                let conn = Conn {
                    tab: None,
                    login: login.clone(),
                    route: crate::ssh_auth::test_route(login.clone(), config),
                    what: Use::Test,
                    permit: None,
                    by_agent: false,
                    created: Instant::now(),
                    child: None,
                    ssh: None,
                    host_key: None,
                    trusted: false,
                    known: None,
                    stored: Some(stored),
                    accepted: None,
                    users_file: None,
                    used: None,
                    signed_in: false,
                    note: None,
                    key_unsaved: false,
                    agreed: None,
                };
                lock(&CONNS).get_or_insert_default().insert("refused-key".into(), conn);
                let key = HostKey { key: offered.into(), fingerprint: "SHA256:x".into() };
                let answer = take_host_key("refused-key", login.clone(), key);
                let conn = lock(&CONNS).as_mut().and_then(|conns| conns.remove("refused-key")).expect("is there");
                assert_eq!(answer["deny"] == true, want.is_some(), "{offered}: {answer}");
                assert_eq!(conn.note.as_deref(), want.map(tr), "{offered}");
                assert_eq!(conn.host_key.is_some(), want.is_none(), "{offered}");
            }
        }

        #[test]
        fn a_host_key_question_never_reaches_the_text_field() {
            let text = "The authenticity of host 'box.test (192.0.2.1)' can't be established.\nED25519 key fingerprint is SHA256:x.\nAre you sure you want to continue connecting (yes/no/[fingerprint])? ";
            for method in [Method::Password, Method::Key, Method::Agent] {
                assert!(matches!(classify(text, &login(method)), Prompt::HostKey), "{method:?}");
            }
            let old = "Are you sure you want to continue connecting (yes/no)? ";
            let copied = "(me@box.test) The Authenticity of Host 'x' is fine. Password: ";
            for text in [text, old, copied, "Please type 'yes', 'no' or the fingerprint: "] {
                // Before it looks at the connection, so one that exists does not matter.
                assert!(is_about_host_key(text), "{text}");
                assert_eq!(ask_user("no-such-connection", text), tty(None));
            }
            for text in ["(me@box.test) Verification code: ", "Enter passphrase for key '/k': "] {
                assert!(!is_about_host_key(text), "{text}");
            }
        }

        #[test]
        fn only_a_files_connection_is_asked_in_the_window() {
            let asks = |what, tab: usize| {
                let conn = Conn {
                    tab: Some(tab),
                    login: login(Method::Password),
                    route: crate::ssh_auth::test_route(login(Method::Password), ""),
                    what,
                    permit: None,
                    by_agent: false,
                    created: Instant::now(),
                    child: None,
                    ssh: None,
                    host_key: None,
                    trusted: false,
                    known: None,
                    stored: None,
                    accepted: None,
                    users_file: None,
                    used: None,
                    signed_in: false,
                    note: None,
                    key_unsaved: false,
                    agreed: None,
                };
                let id = format!("asks-{tab}");
                lock(&CONNS).get_or_insert_default().insert(id.clone(), conn);
                let events = super::super::events();
                let user = std::thread::spawn(move || {
                    while let Ok(event) = events.recv_blocking() {
                        if let Event::Question { tab: t, text, reply } = event
                            && t == tab
                        {
                            return reply.try_send(format!("{text}123").into()).is_ok();
                        }
                    }
                    false
                });
                let answer = ask_user(&id, "(me@box.test) Code: ");
                if what == Use::Files {
                    assert!(user.join().unwrap());
                }
                lock(&CONNS).as_mut().unwrap().remove(&id);
                answer
            };
            assert_eq!(asks(Use::Files, 95_001), json!({ "answer": "(me@box.test) Code: 123" }));
            for what in [Use::Terminal, Use::Sftp, Use::Test, Use::Ride] {
                assert_eq!(asks(what, 95_002), tty(None), "{what:?}");
            }
        }

        /// Each case: what the connections give in turn, and which one counts.
        #[test]
        fn the_users_own_ssh_decides_and_a_card_only_adds_the_key() {
            use Way::{Closed, Own};
            let unknown = "Host key verification failed.";
            let changed = "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed.";
            let denied = "me@box.test: Permission denied (publickey).";
            let ok = || End { code: Some(0), ..Default::default() };
            let fails = |said: &str| End { code: Some(255), said: said.into(), ..Default::default() };
            let trusted = |end: End| End { trusted: true, ..end };
            type Case<'a> = (&'a str, Vec<(Way, Result<End, String>)>, (Way, &'a str));
            let cases: Vec<Case> = vec![
                ("the user's settings sign in", vec![(Own, Ok(ok()))], (Own, "")),
                ("a sign-in that fails shows no card", vec![(Own, Ok(fails(denied)))], (Own, denied)),
                ("a changed key shows no card", vec![(Own, Ok(fails(changed)))], (Own, changed)),
                ("the card adds the key", vec![(Own, Ok(fails(unknown))), (Closed, Ok(trusted(ok())))], (Closed, "")),
                ("the user said no", vec![(Own, Ok(fails(unknown))), (Closed, Ok(fails(unknown)))], (Closed, unknown)),
                ("cozzle cannot ask", vec![(Own, Ok(fails(unknown))), (Closed, Err("old ssh".into()))], (Own, unknown)),
                (
                    "a certificate is missing there",
                    vec![(Own, Ok(fails(unknown))), (Closed, Ok(trusted(fails(denied)))), (Own, Ok(ok()))],
                    (Own, ""),
                ),
                (
                    "it fails in every way",
                    vec![(Own, Ok(fails(unknown))), (Closed, Ok(trusted(fails("x")))), (Own, Ok(fails(denied)))],
                    (Own, denied),
                ),
                (
                    "the key was not kept",
                    vec![(Own, Ok(fails(unknown))), (Closed, Ok(trusted(fails(denied)))), (Own, Ok(fails(unknown)))],
                    (Closed, denied),
                ),
            ];
            for (what, steps, want) in cases {
                let mut steps = steps.into_iter();
                let (way, end) = own_first(|way| {
                    let (expected, given) = steps.next().unwrap_or_else(|| panic!("{what}: one connection too many"));
                    assert_eq!(way, expected, "{what}");
                    given
                })
                .expect("the user's ssh starts");
                assert_eq!((way, end.said.as_str()), want, "{what}");
                assert!(steps.next().is_none(), "{what}: one connection too few");
            }
        }

        /// A test makes several connections. What the user has to know, and the key they trusted, stay.
        #[test]
        fn a_later_connection_of_a_test_forgets_nothing_and_asks_nothing_again() {
            let login = login(Method::Agent);
            let conn = |trusted: bool, key_unsaved: bool, agreed: Option<&str>| Conn {
                tab: None,
                login: login.clone(),
                route: crate::ssh_auth::test_route(login.clone(), ""),
                what: Use::Test,
                permit: None,
                by_agent: false,
                created: Instant::now(),
                child: None,
                ssh: None,
                host_key: Some(HostKey { key: "ssh-ed25519 A".into(), fingerprint: "SHA256:x".into() }),
                trusted,
                known: None,
                stored: None,
                accepted: None,
                users_file: None,
                used: None,
                signed_in: true,
                note: None,
                key_unsaved,
                agreed: agreed.map(str::to_owned),
            };
            let mut tester = Tester::new(&login, None, false);
            assert!(tester.keep(conn(true, true, None), End::default()).trusted);
            assert!(!tester.keep(conn(false, false, None), End::default()).trusted);
            assert!(tester.key_unsaved);
            assert_eq!(tester.agreed.as_deref(), Some("SHA256:x"));

            let answer = |id: &str, agreed| {
                lock(&CONNS).get_or_insert_default().insert(id.into(), conn(false, false, agreed));
                let answer = trust_host_key(id, &login);
                lock(&CONNS).as_mut().expect("is there").remove(id);
                answer
            };
            assert_eq!(answer("agreed", Some("SHA256:x")), json!({ "answer": "SHA256:x" }));
            // Another key gets a card of its own, which says no here.
            let events = super::super::events();
            let user = std::thread::spawn(move || {
                while let Ok(event) = events.recv_blocking() {
                    if let Event::Ask { ask: Ask::HostKey { fingerprint, .. }, reply, .. } = event {
                        return reply.try_send(false).is_ok() && fingerprint == "SHA256:x";
                    }
                }
                false
            });
            assert_eq!(answer("other", Some("SHA256:y")), json!({ "answer": "no" }));
            assert!(user.join().unwrap());
        }

        #[test]
        fn another_process_gets_nothing() {
            let me = proc(std::process::id()).unwrap();
            assert_eq!(proc(std::process::id()), Some(me));
            assert!(exe(me.pid).is_some());
            let conn = Conn {
                tab: None,
                login: login(Method::Password),
                route: crate::ssh_auth::test_route(login(Method::Password), ""),
                what: Use::Terminal,
                permit: None,
                by_agent: false,
                created: Instant::now(),
                // The app's "ssh" is this test, so a child of it has the right parent but this is not
                // the system's ssh; and this process itself is no child at all.
                child: Some(me),
                ssh: None,
                host_key: Some(HostKey { key: "ssh-ed25519 A".into(), fingerprint: "SHA256:x".into() }),
                trusted: true,
                known: None,
                stored: None,
                accepted: None,
                users_file: None,
                used: None,
                signed_in: false,
                note: None,
                key_unsaved: false,
                agreed: None,
            };
            lock(&CONNS).get_or_insert_default().insert("grant".into(), conn);
            let child = Proc { pid: 1, ppid: me.pid, start: 0 };
            for peer in [me, child] {
                assert_eq!(prompt("grant", peer, "me@box.test's password: "), tty(None));
            }
            assert_eq!(prompt("other", child, "me@box.test's password: "), tty(None));
            // A second claim of the same grant starts plain ssh.
        }

        #[test]
        fn reads_versions_and_stat() {
            assert_eq!(parse_version("OpenSSH_10.5p1, LibreSSL 3.3.6"), Some((10, 5)));
            assert_eq!(parse_version("OpenSSH_8.2p1 Ubuntu-4"), Some((8, 2)));
            assert!((8, 2) < MIN_VERSION && (8, 5) >= MIN_VERSION);
            assert_eq!(parse_version("OpenSSH_for_Windows_9.5p2, LibreSSL 3.8.2"), Some((9, 5)));
            assert_eq!(parse_version("other"), None);
        }

        #[test]
        fn every_start_needs_its_own_grant() {
            use super::super::{Decision, Route, allowed, clicked, connect, decide, grant, in_command};
            use super::super::{CLICK_LASTS, Grant, outdated, permit, words};
            let route = |change: &dyn Fn(&mut SshLogin), config: &str| {
                let mut login = login(Method::Password);
                change(&mut login);
                Route { login, resolved: Resolved::parse(config), asked: None, changed: false, is_saved: true }
            };
            let saved = || route(&|_| {}, "user me\nport 2222\n");
            let moved = || route(&|l| (l.host, l.method) = ("new.test".into(), Method::Agent), "user me\nport 2222\n");
            let nothing = |_: usize| {};
            let click = |tab| clicked(tab, None);
            let card = |tab| allowed(tab, saved());
            let twice = |tab| {
                clicked(tab, None);
                assert!(matches!(decide(true, tab, Some(saved())), Decision::Permitted(_)));
            };
            type Case<'a> = (&'a str, bool, Box<dyn Fn(usize) + 'a>, Option<Route>, &'a str);
            let cases: Vec<Case> = vec![
                ("the user's click", true, Box::new(click), Some(saved()), "user"),
                ("the user duplicates the tab", true, Box::new(|tab| { twice(tab + 1000); clicked(tab, None) }), Some(saved()), "user"),
                ("Allow on the card", true, Box::new(card), Some(saved()), "agent"),
                ("an agent's command", true, Box::new(|tab| in_command(|| clicked(tab, None))), Some(saved()), "ask"),
                ("a restored tab", true, Box::new(nothing), Some(saved()), "ask"),
                ("a tab another one revealed", true, Box::new(|tab| clicked(tab + 1000, None)), Some(saved()), "ask"),
                ("a reconnect after the click was used", true, Box::new(twice), Some(saved()), "ask"),
                ("a second start after the card", true, Box::new(|tab| { card(tab); decide(true, tab, Some(saved())); }), Some(saved()), "ask"),
                ("Allow for another tab", true, Box::new(|tab| card(tab + 1000)), Some(saved()), "ask"),
                ("an old click", true, Box::new(|tab| if let Some(at) = Instant::now().checked_sub(CLICK_LASTS) { grant(tab, Grant::Click(at, None)) }), Some(saved()), "ask"),
                ("another host", true, Box::new(card), Some(route(&|l| l.host = "evil.test".into(), "user me\nport 2222\n")), "ask"),
                ("another port", true, Box::new(card), Some(route(&|l| l.port = 22, "user me\nport 2222\n")), "ask"),
                ("another user", true, Box::new(card), Some(route(&|l| l.user = "root".into(), "user me\nport 2222\n")), "ask"),
                ("another jump host", true, Box::new(card), Some(route(&|l| l.jump = "hop".into(), "user me\nport 2222\n")), "ask"),
                ("a jump host in the config", true, Box::new(card), Some(route(&|_| {}, "user me\nport 2222\nproxyjump hop\n")), "ask"),
                ("a proxy command in the config", true, Box::new(card), Some(route(&|_| {}, "user me\nport 2222\nproxycommand nc evil 22\n")), "ask"),
                ("the config leads elsewhere", true, Box::new(click), Some(Route { asked: Some("prod".into()), ..saved() }), "ask, clicked"),
                ("a click on this login", true, Box::new(|tab| super::super::clicked(tab, Some(&saved().login))), Some(saved()), "user"),
                ("a click on another login", true, Box::new(|tab| super::super::clicked(tab, Some(&SshLogin { host: "staging.test".into(), ..saved().login }))), Some(saved()), "ask, clicked"),
                ("ssh does not say where it leads after Allow", true, Box::new(card), None, "ask"),
                ("the tab runs something else than the card showed", true, Box::new(|tab| outdated(tab, saved())), Some(saved()), "ask"),
                ("so does it, and no login is saved for it now", true, Box::new(|tab| outdated(tab, saved())), None, "ask"),
                ("Allow on the card with the new place", true, Box::new(|tab| { card(tab); decide(true, tab, Some(moved())); allowed(tab, moved()) }), Some(moved()), "agent"),
                ("no saved login", true, Box::new(nothing), None, "plain"),
                ("policy off, by click", false, Box::new(click), Some(saved()), "off"),
                ("policy off, by card", false, Box::new(card), Some(saved()), "off"),
                ("policy off, no saved login", false, Box::new(click), None, "off"),
            ];
            for (i, (what, on, before, route, want)) in cases.into_iter().enumerate() {
                for sftp in [false, true] {
                    let tab = 90_000 + i * 2 + usize::from(sftp);
                    before(tab);
                    let got = match decide(on, tab, route.clone()) {
                        Decision::Off => "off",
                        Decision::Plain => "plain",
                        Decision::Ask(asked, clicked) => {
                            let place = route.clone().unwrap_or_else(saved);
                            assert!(asked.is_same(&place), "{what}");
                            // The card says so.
                            let is_other = what.starts_with("another ") || what.contains("in the config") || route.is_none();
                            assert_eq!(asked.changed, is_other, "{what}");
                            if clicked { "ask, clicked" } else { "ask" }
                        }
                        Decision::Permitted(permit) => {
                            assert_eq!(permit.tab, Some(tab));
                            assert_eq!(Some(&permit.route), route.as_ref());
                            if permit.agent { "agent" } else { "user" }
                        }
                    };
                    assert_eq!(got, want, "{what}, sftp: {sftp}");
                }
            }
            // An allowed start never joins a shared connection, with a saved secret or without: the first value
            // counts. A start without a card shares as before.
            let l = login(Method::Password);
            for sftp in [None, Some(&l)] {
                let first = |words: &[String]| words.iter().find(|w| w.starts_with("Control")).cloned().unwrap_or_default();
                let (_, ours, theirs) = words(&l.target(), sftp, true);
                for words in [&ours, &theirs] {
                    assert!(["ControlMaster=yes", "ControlPath=none"].contains(&first(words).as_str()), "{words:?}");
                }
                let (_, ours, theirs) = words(&l.target(), sftp, false);
                assert!(first(&ours) == first(&theirs) && ["", "ControlMaster=auto"].contains(&first(&ours).as_str()));
            }
            allowed(91_000, route(&|l| l.method = Method::Agent, "user me\n"));
            let Ok(permit) = permit(91_000, &route(&|l| l.method = Method::Agent, "user me\n")) else { panic!("permit") };
            let launch = connect(&l.target(), None, Some(permit));
            let at = |word: &str| launch.args.iter().position(|w| w == word);
            // The panels of the remote folder go to the same host, until a terminal starts without a card.
            #[cfg(unix)]
            {
                let host = format!("HostName={}", l.host);
                let follow = |saved: &[SshLogin]| super::super::follow(&l.target(), saved);
                let agent = SshLogin { method: Method::Agent, ..l.clone() };
                assert_eq!(follow(&[SshLogin { name: "new name".into(), ..agent.clone() }]), Ok(Some(agent.clone())));
                assert!(follow(&[]).is_err(), "deleted");
                assert!(follow(&[SshLogin { port: 1, ..agent.clone() }]).is_err(), "changed");
                assert!(ride(&l.target()).is_err(), "says so, and does not follow the config");
                // A place that never was a saved login has nothing to lose.
                super::super::show(&l.target(), Some(Route { is_saved: false, ..route(&|l| l.method = Method::Agent, "") }));
                assert!(ride(&l.target()).unwrap().is_some_and(|ride| ride.args.contains(&host)));
                connect(&l.target(), None, None);
                assert!(ride(&l.target()).unwrap().is_none());
            }
            let own = at("ControlMaster=yes").or(at("ControlPath=none"));
            assert!(own.is_some() && at("ControlMaster=auto").is_none_or(|auto| own < Some(auto)));
            // Without a permit the program is the user's own ssh, with nothing of the broker.
            let l = login(Method::Password);
            for sftp in [None, Some(&l)] {
                let launch = connect(&l.target(), sftp, None);
                assert!(!launch.in_app && launch.env.is_empty());
            }
        }

        #[test]
        fn the_card_shows_the_way_to_the_host() {
            use super::super::Route;
            let mut login = login(Method::Password);
            let through = |login: &SshLogin, config: &str| {
                Route { login: login.clone(), resolved: Resolved::parse(config), asked: None, changed: false, is_saved: true }.through()
            };
            assert!(through(&login, "proxyjump none\nforwardagent no\n").is_empty());
            assert_eq!(
                through(&login, "forwardagent yes\nremoteforward 80 x:80\n"),
                ["ForwardAgent yes", "RemoteForward 80 x:80"]
            );
            assert_eq!(through(&login, "proxyjump hop\nproxycommand nc a\u{1b}b 22\n"), ["ProxyJump hop", "ProxyCommand nc a\u{1b}b 22"]);
            login.jump = "mine".into();
            assert_eq!(through(&login, "proxyjump hop\n"), ["ProxyJump mine"]);
            let config = "forwardx11 yes\nstricthostkeychecking false\npermitlocalcommand yes\nlocalcommand id\nremotecommand top\n";
            assert_eq!(
                through(&login, config),
                ["ProxyJump mine", "ForwardX11 yes", "StrictHostKeyChecking false", "LocalCommand id", "RemoteCommand top"]
            );
        }

        #[test]
        fn only_a_full_address_needs_no_config() {
            let login = login(Method::Password);
            let target = |text: &str| crate::remote::Target::parse(text).unwrap();
            let asked = |text: &str| super::super::asked(&target(text), &login);
            assert_eq!(super::super::asked(&login.target(), &login), None);
            assert_eq!(asked("me@box.test:2222:~"), None);
            for short in ["box.test", "me@box.test", "box.test:2222", "root@box.test:2222", "me@prod:2222"] {
                assert_eq!(asked(short).as_deref(), Some(short));
            }
        }
    }
}

fn forget_refusal(dest: &str) {
    lock(&REFUSED).retain(|d| d != dest);
}

#[cfg(all(test, unix))]
mod server_tests {
    use crate::test_sshd::{self, Server, keygen};

    /// Runs `test` again from a folder with a `cozzle-cli` beside the program, as in the app: without one no
    /// connection has cozzle's own options. True in that process. This stand-in answers nothing, so ssh
    /// decides everything by itself.
    fn is_beside_a_helper(test: &str) -> bool {
        if crate::ipc::cli_path().is_some() {
            return true;
        }
        let me = std::env::current_exe().unwrap();
        // On the same disk, where a link works.
        let dir = me.parent().unwrap().join(format!("cozzle-beside-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::hard_link(&me, dir.join("test")).unwrap();
        std::os::unix::fs::symlink("/usr/bin/true", dir.join("cozzle-cli")).unwrap();
        let name = test.split_once("::").unwrap().1;
        let mut again = crate::background::command(dir.join("test"));
        let out = again.args([name, "--exact", "--test-threads=1", "--nocapture"]).output().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let (said, errors) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success() && said.contains("1 passed"), "{said}\n{errors}");
        false
    }

    /// The server takes only a certificate, and only the user's ssh config says where that is.
    #[test]
    fn a_login_that_needs_the_users_ssh_config_passes_test() {
        let name = concat!(module_path!(), "::a_login_that_needs_the_users_ssh_config_passes_test");
        if !test_sshd::is_there() {
            return;
        }
        let Some(home) = crate::test_home::isolated(name) else { return };
        if !is_beside_a_helper(name) {
            return;
        }
        let server = Server::start("certificate", "TrustedUserCAKeys @HERE@/ca.pub\nAuthorizedKeysFile none");
        let (me, at) = (test_sshd::user(), |name: &str| server.dir.join(name).to_str().unwrap().to_owned());
        test_sshd::make_key(&server.dir, "ca");
        keygen(&server.dir, &["-q", "-s", "ca", "-I", "test", "-n", &me, "id.pub"]);
        // Under this name ssh does not find it by itself.
        std::fs::rename(at("id-cert.pub"), at("certificate")).unwrap();
        std::fs::write(at("known"), server.known_host()).unwrap();
        // SAFETY: this child process runs only this test, and no other thread has started yet.
        unsafe {
            std::env::set_var("COZZLE_SSH_CONFIG", at("ssh_config"));
            // The home of a test has too long a path for a socket.
            std::env::set_var("XDG_RUNTIME_DIR", at("run"));
        }
        std::fs::create_dir_all(home.join(".config/cozzle")).unwrap();
        let logins = serde_json::json!([{ "name": "box", "host": "127.0.0.1", "port": server.port, "user": me, "method": "agent" }]);
        std::fs::write(home.join(".config/cozzle/ssh-logins.json"), logins.to_string()).unwrap();
        let login = crate::ssh_logins::load().remove(0);
        let config = format!(
            "IdentityFile {}\nIdentityAgent none\nUserKnownHostsFile {}\nGlobalKnownHostsFile none\n",
            at("id"), at("known"),
        );
        std::fs::write(at("ssh_config"), &config).unwrap();
        let without = super::test(&login);
        assert!(without.as_ref().is_err_and(|why| why.contains("Permission denied")), "{without:?}");
        std::fs::write(at("ssh_config"), format!("{config}CertificateFile {}\n", at("certificate"))).unwrap();
        let with = super::test(&login);
        assert!(with.is_ok(), "{with:?}");
    }
}
