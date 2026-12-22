//! What a server lets a saved SSH login do: open a shell, copy files over SFTP, or both.
//!
//! `find_out` signs in without a terminal, up to three times. What a server says in words does not decide, as
//! it can be anything in any language, with one exception (`says_only_sftp`). These answers do:
//!
//! - a shell repeats the random word it was told to;
//! - an account whose every session runs an SFTP program answers SFTP's greeting instead;
//! - ssh itself says, in its own fixed words, that the server refused a request;
//! - the account's line in the server's `/etc/passwd` names a program that only turns people away.
//!
//! An account that gives no answer can also have a startup file that ends its shell. Then cozzle says what it
//! saw and not that the server allows only SFTP.

use std::io::{self, Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use crate::i18n::tr;
use crate::sftp::{self, Sftp};
use crate::ssh_auth::{Route, lock};
use crate::ssh_logins::SshLogin;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    ShellAndSftp,
    SftpOnly,
    ShellOnly,
    /// SFTP works and no shell answered, for a reason cozzle cannot tell.
    SftpNoAnswer,
}

impl Kind {
    /// The name `cozzle ssh list` and `ssh test` give it.
    pub fn id(self) -> &'static str {
        match self {
            Kind::ShellAndSftp => "shell-and-sftp",
            Kind::SftpOnly => "sftp-only",
            Kind::ShellOnly => "shell-only",
            Kind::SftpNoAnswer => "sftp-shell-unclear",
        }
    }

    pub fn label(self) -> &'static str {
        tr(match self {
            Kind::ShellAndSftp => "ssh.kind.both",
            Kind::SftpOnly => "ssh.kind.sftp_only",
            Kind::ShellOnly => "ssh.kind.shell_only",
            Kind::SftpNoAnswer => "ssh.kind.no_answer",
        })
    }
}

/// What one connection asks the server for.
pub enum Request {
    Command(String),
    Sftp,
    /// What a terminal asks for, but without a terminal and with nothing typed.
    Shell,
}

/// How a connection ended.
#[derive(Debug, Default)]
pub struct End {
    /// None: cozzle ended it.
    pub code: Option<i32>,
    /// What ssh and the server wrote to the standard error.
    pub said: String,
    /// None: this ssh does not tell cozzle.
    pub signed_in: Option<bool>,
    /// Why cozzle did not go on, if it knows better than ssh.
    pub note: Option<String>,
    /// The user trusted the server's key for this connection.
    pub trusted: bool,
}

impl End {
    /// The server refused `what` after the sign-in. The words are the local ssh's own, not the server's.
    fn refused(&self, what: &str) -> bool {
        let line = format!("{what} request failed on channel 0");
        self.code == Some(255) && self.signed_in != Some(false) && self.said.lines().any(|l| l.trim_end() == line)
    }

    /// ssh itself fails with 255. Any other code came from the server after signing in.
    pub fn is_failure(&self) -> bool {
        match self.code {
            Some(code) => code == 255 && !["exec", "subsystem", "shell"].iter().any(|what| self.refused(what)),
            None => self.signed_in != Some(true),
        }
    }

    /// ssh ended because it does not know the server's key and cannot ask without a terminal. Under some words it
    /// had another reason: the key changed or was revoked, or the user's config refuses unknown keys.
    pub fn has_unknown_key(&self) -> bool {
        let has_reason = ["@ WARNING: ", "strict checking"].iter().any(|part| self.said.contains(part));
        self.last_line() == "Host key verification failed." && !has_reason
    }

    fn last_line(&self) -> String {
        let line = self.said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
        line.chars().filter(|c| !c.is_control()).take(200).collect()
    }

    /// The reason of a failure: ssh's last line, unless cozzle knows better.
    fn why(&self) -> String {
        match &self.note {
            Some(note) => note.clone(),
            None if self.has_unknown_key() => tr("ssh.note.unknown_key").into(),
            None => self.last_line(),
        }
    }
}

/// Talks to the server over a connection's pipes.
pub type Talk<'a> = &'a mut dyn FnMut(ChildStdout, ChildStdin);

/// Finds out what the account `user` may do. `connect` signs in once for each call. None: it signs in, and
/// more cannot be told. After a failed sign-in there is no second one, so a wrong password is tried once.
pub fn find_out(
    user: &str,
    connect: &mut dyn FnMut(&Request, Talk) -> Result<End, String>,
) -> Result<Option<Kind>, String> {
    let word = crate::ipc::token();
    let mut heard = Heard::Other(Vec::new());
    let first = connect(&Request::Command(format!("echo {word}")), &mut |from, to| heard = listen(from, to, &word))?;
    let (has_shell, says_only_sftp) = match &heard {
        Heard::Sftp => return Ok(Some(Kind::SftpOnly)),
        Heard::Shell => (true, false),
        Heard::Other(_) if first.is_failure() => return Err(first.why()),
        Heard::Other(text) => (false, says_only_sftp(text, first.code)),
    };
    let (mut has_sftp, mut has_no_shell) = (false, says_only_sftp);
    let second = connect(&Request::Sftp, &mut |from, to| {
        if let Ok(mut sftp) = Sftp::start(from, to) {
            has_sftp = true;
            has_no_shell = says_only_sftp || !has_shell && turns_away(&mut sftp, user);
        }
    });
    if has_shell {
        let has_none = second.is_ok_and(|end| end.refused("subsystem") || end.code.is_some_and(|code| code != 255));
        return Ok(match has_sftp {
            true => Some(Kind::ShellAndSftp),
            false => has_none.then_some(Kind::ShellOnly),
        });
    }
    if !has_sftp {
        return Ok(None);
    }
    // Some network devices refuse a command and still open a shell, so ask for one too.
    if !has_no_shell && first.refused("exec") {
        let third = connect(&Request::Shell, &mut |mut from, to| {
            drop(to);
            io::copy(&mut from, &mut io::sink()).ok();
        });
        has_no_shell = third.is_ok_and(|end| end.refused("shell"));
    }
    Ok(Some(if has_no_shell { Kind::SftpOnly } else { Kind::SftpNoAnswer }))
}

#[derive(Debug, PartialEq)]
enum Heard {
    Shell,
    Sftp,
    /// All that came, if it was neither.
    Other(Vec<u8>),
}

/// The most of an answer that is read. A login message can come before it.
const MAX_HEARD: usize = 64 * 1024;

/// Greets an SFTP server and reads until a shell or such a server answers. `to` stays open until then: an SFTP
/// server that reads the end first can go without its answer.
fn listen(mut from: impl Read, mut to: impl Write, word: &str) -> Heard {
    // It may be closed already. What the server wrote counts all the same.
    to.write_all(&sftp::HELLO).and_then(|()| to.flush()).ok();
    let (mut heard, mut piece) = (Vec::new(), [0; 4096]);
    while heard.len() < MAX_HEARD {
        let Some(n) = from.read(&mut piece).ok().filter(|n| *n > 0) else { break };
        heard.extend_from_slice(&piece[..n]);
        // Only a line of its own: an error can repeat the whole command.
        let mut lines = heard.split_inclusive(|b| *b == b'\n').filter(|line| line.ends_with(b"\n"));
        if lines.any(|line| line.trim_ascii_end() == word.as_bytes()) {
            return Heard::Shell;
        }
        if Sftp::start(heard.as_slice(), io::sink()).is_ok() {
            return Heard::Sftp;
        }
    }
    Heard::Other(heard)
}

/// Whether this is how OpenSSH's server ends a session that is not SFTP where it allows nothing else
/// (`ForceCommand internal-sftp`, the usual setup). It has no other sign for it. The words are fixed in its
/// source, and in no other language. They count only as the whole output, with sshd's own exit code, and when
/// SFTP works (`find_out`). If they ever change, the server only counts as one without an answer.
fn says_only_sftp(text: &[u8], code: Option<i32>) -> bool {
    const LINE: &[u8] = b"This service allows sftp connections only.";
    match code {
        Some(1) => text.strip_suffix(b"\n") == Some(LINE),
        // On Windows sshd has the shell print it.
        Some(0) => text.strip_suffix(b"\r\n").or(text.strip_suffix(b"\n")) == Some(LINE),
        _ => false,
    }
}

/// The most of a server's `/etc/passwd` that is read.
const MAX_PASSWD: u64 = 1024 * 1024;

/// Whether the server says that the account `user` has no shell. In a folder that is made to look like the
/// whole server the file is mostly missing, and accounts from a directory service are not in it.
fn turns_away<R: Read, W: Write>(sftp: &mut Sftp<R, W>, user: &str) -> bool {
    const PASSWD: &str = "/etc/passwd";
    let Ok(attrs) = sftp.stat(PASSWD) else { return false };
    let size = attrs.size.unwrap_or_default();
    if attrs.kind() != sftp::Kind::File || size > MAX_PASSWD {
        return false;
    }
    let mut text = Vec::new();
    let read = sftp.download(PASSWD, size, &mut text, &mut |_, done| done <= MAX_PASSWD);
    read.is_ok() && has_no_shell(&String::from_utf8_lossy(&text), user)
}

fn has_no_shell(passwd: &str, user: &str) -> bool {
    let mut accounts = passwd.lines().map(|line| line.split(':').collect::<Vec<_>>());
    let shell = accounts.find(|a| a.len() == 7 && a[0] == user).map(|a| a[6].trim_end());
    shell.and_then(|shell| shell.rsplit('/').next()).is_some_and(|name| matches!(name, "nologin" | "false"))
}

/// How long signing in may take when ssh tells cozzle that it is done. The card about a server's key waits for
/// the user for ten minutes.
const SIGN_IN_WITHIN: Duration = Duration::from_secs(11 * 60);
/// How long a connection may take in all when ssh does not tell. No card can wait then.
const ALL_WITHIN: Duration = Duration::from_secs(60);
/// How long a server that signed the user in may take to answer.
const ANSWER_WITHIN: Duration = Duration::from_secs(10);
/// How long ssh may take to end by itself.
const CLOSE_WITHIN: Duration = Duration::from_secs(5);
const LOOK_EVERY: Duration = Duration::from_millis(50);
/// The most that is kept of what ssh said, from the end.
const MAX_SAID: usize = 64 * 1024;

/// Runs one `ssh` for `talk`, and ends it if the server does not answer in time. `signed_in` says whether ssh is
/// signed in, or None if this one does not tell.
pub fn converse(
    ssh: &mut Command,
    started: impl FnOnce(u32),
    signed_in: impl Fn() -> Option<bool> + Send + 'static,
    talk: Talk,
) -> Result<End, String> {
    let no_ssh = || tr("remote.error.no_ssh").to_owned();
    let piped = ssh.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = piped.spawn().map_err(|_| no_ssh())?;
    started(child.id());
    let pipes = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    let (Some(to), Some(from), Some(errors)) = pipes else { return Err(no_ssh()) };
    let (tell, said) = mpsc::channel();
    std::thread::spawn(move || tell.send(tail(errors)));
    let (talks, talking) = mpsc::channel::<()>();
    let guard = std::thread::spawn(move || {
        let code = end_in_time(child, &talking, &signed_in, ANSWER_WITHIN);
        (code, signed_in())
    });
    talk(from, to);
    drop(talks);
    let (code, signed_in) = guard.join().unwrap_or_default();
    // Another program that ssh started, such as the one for a jump host, can hold the pipe a little longer.
    let said = said.recv_timeout(CLOSE_WITHIN).unwrap_or_default();
    Ok(End { code, said, signed_in, ..Default::default() })
}

/// Waits for `ssh` while the other end of `talking` is there and a moment after, and gives its exit code. None:
/// it took too long and was ended.
fn end_in_time(
    mut ssh: Child,
    talking: &mpsc::Receiver<()>,
    signed_in: &impl Fn() -> Option<bool>,
    answer_within: Duration,
) -> Option<i32> {
    let mut until = Instant::now() + if signed_in().is_some() { SIGN_IN_WITHIN } else { ALL_WITHIN };
    let (mut was_signed_in, mut is_late) = (false, false);
    while !is_late && talking.recv_timeout(LOOK_EVERY) == Err(mpsc::RecvTimeoutError::Timeout) {
        if !was_signed_in && signed_in() == Some(true) {
            was_signed_in = true;
            until = Instant::now() + answer_within;
        }
        is_late = Instant::now() >= until;
    }
    // Its pipes are closed now, at which it ends by itself.
    let until = Instant::now() + CLOSE_WITHIN;
    while !is_late {
        if let Ok(Some(status)) = ssh.try_wait() {
            return status.code();
        }
        std::thread::sleep(LOOK_EVERY);
        is_late = Instant::now() >= until;
    }
    let _ = ssh.kill();
    let _ = ssh.wait();
    None
}

fn tail(mut from: impl Read) -> String {
    let (mut text, mut piece) = (Vec::new(), [0; 4096]);
    while let Some(n) = from.read(&mut piece).ok().filter(|n| *n > 0) {
        text.extend_from_slice(&piece[..n]);
        text.drain(..text.len().saturating_sub(MAX_SAID));
    }
    String::from_utf8_lossy(&text).into_owned()
}

/// What was found out since cozzle started. Never written to a file, and never a reason not to connect.
static KNOWN: Mutex<Vec<(SshLogin, Kind)>> = Mutex::new(Vec::new());

/// Nothing for a login that changed since, in cozzle or in its file.
pub fn known(login: &SshLogin) -> Option<Kind> {
    lock(&KNOWN).iter().find(|(of, _)| of.is_same_but_name(login)).map(|(_, kind)| *kind)
}

/// Takes the place of what was known. None: the last look could not tell.
pub fn note(login: &SshLogin, kind: Option<Kind>) {
    let mut known = lock(&KNOWN);
    known.retain(|(of, _)| of.dest() != login.dest());
    known.extend(kind.map(|kind| (login.clone(), kind)));
}

/// The login `dest` changed or went.
pub fn forget(dest: &str) {
    lock(&KNOWN).retain(|(of, _)| of.dest() != dest);
}

/// A terminal on a saved login that a click or a card allowed.
struct Open {
    tab: usize,
    route: Route,
    /// A card allowed it, not the user's click.
    by_agent: bool,
    /// When ssh said that it signed in. Before that, and if it does not say so, when it started.
    since: Instant,
    is_signed_in: bool,
}

static OPEN: Mutex<Vec<Open>> = Mutex::new(Vec::new());

/// A terminal that ends this soon after the sign-in may have found no shell.
const SOON: Duration = Duration::from_secs(10);

/// A terminal starts in `tab`.
pub fn opened(tab: usize, route: &Route, by_agent: bool) {
    let open = Open { tab, route: route.clone(), by_agent, since: Instant::now(), is_signed_in: false };
    let mut all = lock(&OPEN);
    all.retain(|o| o.tab != tab);
    all.push(open);
    drop(all);
    // ssh says nothing about the sign-in of a login without a secret.
    if !route.login.has_secret() {
        watch(tab);
    }
}

/// ssh says that the terminal of `tab` is signed in.
pub fn signed_in(tab: usize) {
    if let Some(open) = lock(&OPEN).iter_mut().find(|o| o.tab == tab) {
        (open.since, open.is_signed_in) = (Instant::now(), true);
    }
    watch(tab);
}

/// A terminal that stays open has a shell, so an older answer without one is wrong. If the terminal only waits
/// for the user to sign in, an answer is lost that the next test finds again.
fn watch(tab: usize) {
    let open = lock(&OPEN).iter().find(|o| o.tab == tab).map(|o| (o.since, o.route.login.clone()));
    let Some((since, login)) = open.filter(|(_, login)| lacks_shell(login)) else { return };
    std::thread::spawn(move || {
        std::thread::sleep(SOON);
        if lock(&OPEN).iter().any(|o| o.tab == tab && o.since == since) {
            forget(&login.dest());
        }
    });
}

fn lacks_shell(login: &SshLogin) -> bool {
    matches!(known(login), Some(Kind::SftpOnly | Kind::SftpNoAnswer))
}

/// The terminal of `tab` ended. Gives its route if a missing shell may be why: the user opened it with a click,
/// it signed in, and it ended soon although the user typed nothing (`typed`: when they last did).
pub fn closed(tab: usize, code: Option<i32>, typed: Option<Instant>) -> Option<Route> {
    let open = {
        let mut all = lock(&OPEN);
        let at = all.iter().position(|o| o.tab == tab)?;
        all.swap_remove(at)
    };
    // ssh itself fails with 255.
    let has_signed_in = open.is_signed_in || code.is_some_and(|code| code != 255);
    let is_soon = open.since.elapsed() < SOON;
    let has_typed = typed.is_some_and(|at| at > open.since);
    let may_lack_shell = code.is_some() && has_signed_in && is_soon && !has_typed;
    (may_lack_shell && !open.by_agent).then_some(open.route)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh_auth::test_route;

    fn login(name: &str) -> SshLogin {
        SshLogin { name: name.into(), host: format!("{name}.test"), port: 22, user: "me".into(), ..Default::default() }
    }

    #[test]
    fn only_the_word_on_a_line_of_its_own_is_a_shell() {
        let hears = |text: &[u8]| listen(text, io::sink(), "f00d");
        for shell in ["f00d\n", "Welcome\r\nf00d\r\n", "a\n\nf00d \nbye\n"] {
            assert_eq!(hears(shell.as_bytes()), Heard::Shell, "{shell:?}");
        }
        let others = ["", "f00d", "echo f00d\n", "sh: echo f00d: not found\n", "f00d: not found\n", "'echo f00d'\n"];
        for other in others {
            assert_eq!(hears(other.as_bytes()), Heard::Other(other.into()), "{other:?}");
        }
        let greeting = [0, 0, 0, 5, 2, 0, 0, 0, 3];
        assert_eq!(hears(&greeting), Heard::Sftp);
        assert_eq!(hears(&greeting[..7]), Heard::Other(greeting[..7].to_vec()));
        assert_eq!(hears(&[b'x'; 2 * MAX_HEARD]), Heard::Other(vec![b'x'; MAX_HEARD]));
    }

    /// Lines as common systems write them, and one that is cut.
    #[test]
    fn an_account_without_a_shell_is_read_from_its_own_line() {
        let passwd = "root:x:0:0:root:/root:/bin/bash\n\
                      up:x:1001:1001:,,,:/srv/up:/usr/sbin/nologin\n\
                      ftp:x:1002:1002::/srv/ftp:/bin/false\n\
                      odd:x:1003:1003::/srv/odd:/usr/libexec/openssh/sftp-server\n\
                      none:x:1004:1004::/srv/none:\n\
                      cut:x:1005:/sbin/nologin\n";
        for user in ["up", "ftp"] {
            assert!(has_no_shell(passwd, user), "{user}");
        }
        for user in ["root", "odd", "none", "cut", "u", "x", "", "missing"] {
            assert!(!has_no_shell(passwd, user), "{user:?}");
        }
    }

    #[test]
    fn a_failed_sign_in_is_told_from_a_refused_request() {
        let end = |code, said: &str, signed_in| End { code, said: said.into(), signed_in, ..Default::default() };
        let refused = "exec request failed on channel 0\r\n";
        assert!(!end(Some(255), refused, Some(true)).is_failure());
        assert!(!end(Some(255), refused, None).is_failure());
        // A server can write this before the sign-in, in its banner.
        assert!(end(Some(255), refused, Some(false)).is_failure());
        assert!(end(Some(255), "me@box: Permission denied (publickey).", None).is_failure());
        assert!(!end(Some(1), "", Some(true)).is_failure() && !end(Some(0), "", None).is_failure());
        // cozzle ended it: the server did not answer, or did not even sign the user in.
        assert!(!end(None, "", Some(true)).is_failure() && end(None, "", Some(false)).is_failure());
    }

    /// Only ssh's bare "failed" is an unknown key; a reason ssh gave itself stays.
    #[test]
    fn a_failure_says_what_to_do_about_an_unknown_key() {
        let says = |said: &str| End { said: said.into(), ..Default::default() }.why();
        let unknown = tr("ssh.note.unknown_key");
        assert_eq!(says("Host key verification failed.\n"), unknown);
        assert_eq!(says("Welcome\r\nHost key verification failed.\r\n"), unknown);
        for reason in ["@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @", "you have requested strict checking."] {
            assert_eq!(says(&format!("{reason}\nHost key verification failed.")), "Host key verification failed.");
        }
        assert_eq!(says("me@box.test: Permission denied (publickey).\n\n"), "me@box.test: Permission denied (publickey).");
        assert_eq!(End { note: Some("better".into()), said: "x".into(), ..Default::default() }.why(), "better");
    }

    #[test]
    fn an_answer_is_kept_until_the_login_changes() {
        let (box_, other) = (login("kept"), login("other"));
        note(&box_, Some(Kind::SftpOnly));
        note(&other, Some(Kind::ShellAndSftp));
        assert_eq!(known(&SshLogin { name: "new name".into(), ..box_.clone() }), Some(Kind::SftpOnly));
        assert_eq!(known(&SshLogin { jump: "hop".into(), ..box_.clone() }), None);
        note(&box_, Some(Kind::ShellOnly));
        assert_eq!(known(&box_), Some(Kind::ShellOnly));
        note(&box_, None);
        assert_eq!(known(&box_), None);
        note(&box_, Some(Kind::SftpOnly));
        // What saving, deleting and forgetting the host key call.
        crate::ssh_auth::forget(&box_.dest());
        assert_eq!((known(&box_), known(&other)), (None, Some(Kind::ShellAndSftp)));
    }

    #[test]
    fn a_closed_terminal_is_looked_into_only_when_a_missing_shell_may_be_why() {
        let route = test_route(login("closed"), "");
        let ago = |secs| Instant::now().checked_sub(Duration::from_secs(secs));
        let age = |tab: usize, since: Option<Instant>| {
            let mut all = lock(&OPEN);
            let open = all.iter_mut().find(|o| o.tab == tab).expect("open");
            open.since = since.unwrap_or(open.since);
        };
        type Case<'a> = (&'a str, bool, bool, Option<i32>, Option<Instant>, bool);
        let old = ago(60);
        let cases: [Case; 8] = [
            ("the server ended it", false, true, Some(1), None, true),
            ("so it did, with ssh's own code", false, true, Some(255), None, true),
            ("typed only before", false, true, Some(1), old, true),
            ("another code than ssh's", false, false, Some(1), None, true),
            ("not signed in", false, false, Some(255), None, false),
            ("the user typed", false, true, Some(0), Some(Instant::now() + Duration::from_secs(60)), false),
            ("an agent's", true, true, Some(1), None, false),
            ("killed", false, true, None, None, false),
        ];
        for (i, (what, by_agent, says_so, code, typed, want)) in cases.into_iter().enumerate() {
            let tab = 97_000 + i;
            opened(tab, &route, by_agent);
            if says_so {
                signed_in(tab);
            }
            assert_eq!(closed(tab, code, typed).is_some(), want, "{what}");
            assert!(closed(tab, code, typed).is_none(), "{what}: once");
        }
        // The clock can be younger than a minute.
        if old.is_some() {
            opened(97_100, &route, false);
            age(97_100, old);
            assert!(closed(97_100, Some(0), None).is_none(), "it was open for a while");
        }
    }

    #[cfg(unix)]
    fn sh(script: &str) -> Command {
        let mut command = crate::background::command("/bin/sh");
        command.args(["-c", script]);
        command
    }

    /// The time runs from the sign-in: before it a card can wait for the user.
    #[cfg(unix)]
    #[test]
    fn a_server_that_never_answers_is_left_after_the_sign_in() {
        let looks = std::cell::Cell::new(0);
        let signed_in = || {
            looks.set(looks.get() + 1);
            Some(looks.get() > 5)
        };
        let (_talks, talking) = mpsc::channel();
        let child = sh("exec sleep 1000").spawn().unwrap();
        assert_eq!(end_in_time(child, &talking, &signed_in, Duration::ZERO), None);
        assert_eq!(looks.get(), 6);
    }

    /// What is found out, and with how many sign-ins, when these shell scripts answer the requests.
    #[cfg(unix)]
    fn look(command: &str, sftp: &str, shell: &str) -> (Result<Option<Kind>, String>, usize) {
        let mut asked = 0;
        let kind = find_out("nobody-has-this-name", &mut |request, talk| {
            asked += 1;
            let script = match request {
                Request::Command(_) => command,
                Request::Sftp => sftp,
                Request::Shell => shell,
            };
            converse(&mut sh(script), |_| (), || None, talk)
        });
        (kind, asked)
    }

    #[cfg(unix)]
    fn refuse(what: &str) -> String {
        format!("echo '{what} request failed on channel 0' >&2; exit 255")
    }

    /// The one text of a server that counts, and only together with everything else.
    #[cfg(unix)]
    #[test]
    fn sshds_own_line_counts_only_whole_with_its_code_and_working_sftp() {
        let Some(program) = sftp::test_server::program() else {
            return eprintln!("skipped: no sftp-server on this system");
        };
        let sftp = format!("exec {program}");
        const LINE: &str = "This service allows sftp connections only.";
        let only = (Ok(Some(Kind::SftpOnly)), 2);
        let unclear = (Ok(Some(Kind::SftpNoAnswer)), 2);
        assert_eq!(look(&format!("echo '{LINE}'; exit 1"), &sftp, "exit 9"), only);
        assert_eq!(look(&format!("printf '{LINE}\\r\\n'; exit 0"), &sftp, "exit 9"), only, "as on Windows");
        for (what, script) in [
            ("another exit code", format!("echo '{LINE}'; exit 2")),
            ("the exit code alone", "exit 1".to_owned()),
            ("other words", "echo 'This service allows SFTP connections only.'; exit 1".to_owned()),
            ("more words before", format!("echo hello; echo '{LINE}'; exit 1")),
            ("more words after", format!("echo '{LINE}'; echo hello; exit 1")),
            ("no end of the line", format!("printf '{LINE}'; exit 1")),
            ("on the standard error", format!("echo '{LINE}' >&2; exit 1")),
        ] {
            assert_eq!(look(&script, &sftp, "exit 9"), unclear, "{what}");
        }
        let line = format!("echo '{LINE}'; exit 1");
        assert_eq!(look(&line, &refuse("subsystem"), "exit 9"), (Ok(None), 2), "SFTP does not work");
        assert_eq!(look(&line, "exit 1", "exit 9"), (Ok(None), 2), "SFTP does not answer");
    }

    /// Requests as other servers than OpenSSH answer them. A local SFTP program stands for the server's.
    #[cfg(unix)]
    #[test]
    fn a_refused_command_alone_does_not_mean_that_there_is_no_shell() {
        let Some(sftp) = sftp::test_server::program() else {
            return eprintln!("skipped: no sftp-server on this system");
        };
        let sftp = &format!("exec {sftp}");
        let (no_command, no_shell) = (&refuse("exec"), &refuse("shell"));
        assert_eq!(look(no_command, sftp, no_shell), (Ok(Some(Kind::SftpOnly)), 3));
        assert_eq!(look(no_command, sftp, "echo 'switch> '"), (Ok(Some(Kind::SftpNoAnswer)), 3));
        assert_eq!(look(no_command, &refuse("subsystem"), "exit 9"), (Ok(None), 2));
        assert_eq!(look(sftp, "exit 9", "exit 9"), (Ok(Some(Kind::SftpOnly)), 1));
        assert_eq!(look("echo 'Only SFTP here'; exit 1", sftp, "exit 9"), (Ok(Some(Kind::SftpNoAnswer)), 2));
        // After a failed sign-in nothing is tried again.
        let denied = "echo 'me@box: Permission denied (password).' >&2; exit 255";
        assert_eq!(look(denied, "exit 9", "exit 9"), (Err("me@box: Permission denied (password).".into()), 1));
    }

    /// The real file of this computer, read over SFTP. `nobody` has no shell on any system.
    #[cfg(unix)]
    #[test]
    fn the_accounts_of_a_server_are_read_over_sftp() {
        let Some((_server, mut sftp, _)) = sftp::test_server::start("passwd") else {
            return eprintln!("skipped: no sftp-server on this system");
        };
        assert!(turns_away(&mut sftp, "nobody"));
        assert!(!turns_away(&mut sftp, "root"));
    }
}

/// With real OpenSSH servers (`test_sshd`).
#[cfg(all(test, unix))]
mod server_tests {
    use super::*;
    use crate::test_sshd::{self, Server};

    fn connect(server: &Server, key: &str, request: &Request, talk: Talk) -> Result<End, String> {
        let login = SshLogin { host: "127.0.0.1".into(), port: server.port, user: test_sshd::user(), ..Default::default() };
        let at = |name: &str| server.dir.join(name).to_str().unwrap().to_owned();
        std::fs::write(at("known"), server.known_host()).unwrap();
        // A user can have a command of their own in the config, which must not run instead.
        let config = format!(
            "BatchMode yes\nIdentitiesOnly yes\nIdentityAgent none\nIdentityFile {}\nUserKnownHostsFile {}\n\
             GlobalKnownHostsFile none\nRemoteCommand echo mine\n",
            at(key), at("known"),
        );
        std::fs::write(at("ssh_config"), config).unwrap();
        let mut ssh = crate::background::command(crate::ssh_logins::ssh());
        ssh.args(["-F", &at("ssh_config")]).args(crate::ssh_auth::test_args(&login, request));
        converse(&mut ssh, |_| (), || None, talk)
    }

    /// What is found out about a server with this `config`, and with how many sign-ins. `account`: whose line
    /// in the server's `/etc/passwd` counts.
    fn look(name: &str, config: &str, account: &str) -> (Result<Option<Kind>, String>, usize) {
        let server = Server::start(name, config);
        let mut asked = 0;
        let kind = find_out(account, &mut |request, talk| {
            asked += 1;
            let end = connect(&server, "id", request, talk);
            // Shown when the test fails.
            let what = match request {
                Request::Command(command) => command.as_str(),
                Request::Sftp => "SFTP",
                Request::Shell => "a shell",
            };
            eprintln!("{name}, {what}: {end:?}");
            end
        });
        eprintln!("{name}: {kind:?}\n{}", std::fs::read_to_string(server.dir.join("log")).unwrap_or_default());
        (kind, asked)
    }

    #[test]
    fn each_kind_of_server_is_told_apart() {
        if !test_sshd::is_there() {
            return;
        }
        const INTERNAL: &str = "Subsystem sftp internal-sftp";
        let me = "nobody-has-this-name";
        assert_eq!(look("both", INTERNAL, me), (Ok(Some(Kind::ShellAndSftp)), 2));
        assert_eq!(look("shell", "", me), (Ok(Some(Kind::ShellOnly)), 2));
        if let Some(program) = sftp::test_server::program() {
            // Every session is this program, so the first answer settles it.
            let forced = format!("Subsystem sftp {program}\nForceCommand {program}");
            assert_eq!(look("forced", &forced, me), (Ok(Some(Kind::SftpOnly)), 1));
        }
        // If this fails after an update of OpenSSH, its words or its exit code changed (`says_only_sftp`).
        let forced = format!("{INTERNAL}\nForceCommand internal-sftp");
        assert_eq!(look("internal", &forced, me), (Ok(Some(Kind::SftpOnly)), 2));

        let shell = std::env::var("SHELL").unwrap_or_default();
        if !shell.ends_with("zsh") && !shell.ends_with("bash") {
            return eprintln!("skipped: no startup file for {shell:?}");
        }
        // The shell's own startup file, read before a command, ends it. That is not the server's doing. Some
        // builds of bash read `.bashrc` for a command over ssh, and then not BASH_ENV.
        let ends = std::env::temp_dir().join(format!("cozzle-shell-ends-{}", std::process::id()));
        std::fs::create_dir_all(&ends).unwrap();
        let folder = ends.to_str().unwrap();
        for file in [".zshenv", ".bashrc", ".bash_env"] {
            std::fs::write(ends.join(file), format!("echo {file} >> {folder}/read\nexit 0\n")).unwrap();
        }
        let config = format!("{INTERNAL}\nSetEnv ZDOTDIR={folder} HOME={folder} BASH_ENV={folder}/.bash_env");
        let found = look("startup", &config, me);
        let read = std::fs::read_to_string(ends.join("read")).unwrap_or_default();
        assert_eq!(found, (Ok(Some(Kind::SftpNoAnswer)), 2), "{shell} read these startup files: {read:?}");
        assert!(!read.is_empty(), "{shell} read no startup file, so the test shows nothing");
        // The same silence from an account whose line names no shell. No test can make such an account, so
        // the line is that of another one.
        assert_eq!(look("nologin", &config, "nobody"), (Ok(Some(Kind::SftpOnly)), 2));
        std::fs::remove_dir_all(&ends).unwrap();
    }

    #[test]
    fn a_refused_key_is_tried_once_and_says_why() {
        if !test_sshd::is_there() {
            return;
        }
        let server = Server::start("refused", "Subsystem sftp internal-sftp");
        test_sshd::make_key(&server.dir, "other");
        let mut asked = 0;
        let kind = find_out("me", &mut |request, talk| {
            asked += 1;
            connect(&server, "other", request, talk)
        });
        assert!(kind.as_ref().is_err_and(|why| why.contains("Permission denied")), "{kind:?}");
        assert_eq!(asked, 1);
    }
}
