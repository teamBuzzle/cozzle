//! SSH remote workspaces: `user@host:/path` targets whose terminals run on the remote host through the
//! system `ssh`. Host aliases come from the user's ssh config (`ssh -G`); keys are never read here.
//!
//! A remote workspace gets a placeholder local root inside the private (0700) cozzle runtime folder that
//! is never created, so local file code finds nothing there instead of reading a local folder that
//! happens to share the remote path. The placeholder encodes the target, so `locate` maps any path under
//! it back to the host and remote path; the file, search and Git panels run the server's own tools there
//! over the terminals' multiplexed ssh connection (`exec_args`, `git_script`, `crate::remote_fs`).

use std::path::{Path, PathBuf};

use crate::sessions::shell_quote;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub user: Option<String>,
    pub host: String,
    /// From `host:port:/path`; None leaves it to the ssh config.
    pub port: Option<u16>,
    /// Absolute path, `~` or `~/...`.
    pub path: String,
}

/// User and host names: plain words only, never starting with `-` (ssh would read an option).
pub fn word_ok(word: &str) -> bool {
    !word.is_empty()
        && !word.starts_with('-')
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

fn path_ok(path: &str) -> bool {
    let rest = if path == "~" {
        ""
    } else if let Some(rest) = path.strip_prefix("~/") {
        rest
    } else if let Some(rest) = path.strip_prefix('/') {
        rest
    } else {
        return false;
    };
    !path.chars().any(char::is_control)
        && rest
            .split('/')
            .all(|part| part != "." && part != ".." && part != "~")
}

impl Target {
    /// Parses `[user@]host[:port][:path]`. A missing path is the remote home. Errors are locale keys.
    pub fn parse(text: &str) -> Result<Target, &'static str> {
        let text = text.trim();
        let (dest, path) = text.split_once(':').unwrap_or((text, "~"));
        // Digits after the host are a port: a path starts with `/` or `~`.
        let (port, path) = if path.starts_with(|c: char| c.is_ascii_digit()) {
            let (port, path) = path.split_once(':').unwrap_or((path, "~"));
            let port = port.parse().ok().filter(|p| *p > 0).ok_or("remote.error.invalid")?;
            (Some(port), path)
        } else {
            (None, path)
        };
        let path = path.trim_end_matches('/');
        let path = if path.is_empty() {
            if text.contains(":/") { "/" } else { "~" }
        } else {
            path
        };
        let (user, host) = match dest.split_once('@') {
            Some((user, host)) => (Some(user), host),
            None => (None, dest),
        };
        if !word_ok(host) || user.is_some_and(|u| !word_ok(u)) || !path_ok(path) {
            return Err("remote.error.invalid");
        }
        Ok(Target {
            user: user.map(str::to_owned),
            host: host.to_owned(),
            port,
            path: path.to_owned(),
        })
    }

    /// What ssh connects to: `user@host` or a config alias.
    fn ssh_host(&self) -> String {
        match &self.user {
            Some(user) => format!("{user}@{}", self.host),
            None => self.host.clone(),
        }
    }

    /// `ssh_host` with the port, if one was given. Names the connection in paths, messages and `parse`.
    pub fn destination(&self) -> String {
        match self.port {
            Some(port) => format!("{}:{port}", self.ssh_host()),
            None => self.ssh_host(),
        }
    }

    fn port_args(&self) -> Vec<String> {
        self.port.map_or_else(Vec::new, |p| vec!["-p".to_owned(), p.to_string()])
    }

    /// The saved form, read back by `parse`.
    pub fn spec(&self) -> String {
        format!("{}:{}", self.destination(), self.path)
    }

    /// Sidebar name: `host:folder`.
    pub fn name(&self) -> String {
        let folder = self.path.rsplit('/').find(|p| !p.is_empty()).unwrap_or("/");
        format!("{}:{folder}", self.host)
    }

    /// The placeholder local root under `base`. Unique per target, so workspaces stay keyed by root.
    pub fn root_in(&self, base: &Path) -> PathBuf {
        let mut root = base.join("ssh").join(self.destination());
        for part in self.path.split('/').filter(|p| !p.is_empty()) {
            root.push(part);
        }
        root
    }

    pub fn root(&self) -> Option<PathBuf> {
        Some(self.root_in(&base_dir()?))
    }

    /// What the remote shell runs: go to the folder, then become the user's login shell. None for the
    /// home folder, where ssh opens the server's own shell: that also works where no POSIX shell runs.
    /// The path is single-quoted; only a leading `~/` stays outside the quotes so it expands.
    pub fn remote_command(&self) -> Option<String> {
        if self.path == "~" {
            return None;
        }
        let dir = match self.path.strip_prefix("~/") {
            Some(rest) => format!("~/{}", shell_quote(rest)),
            None => shell_quote(&self.path),
        };
        Some(format!("cd -- {dir} && exec \"$SHELL\" -l"))
    }

    /// Arguments after `ssh`. `--` ends the options before the destination; host key checking is left
    /// to the user's ssh config.
    pub fn ssh_args(&self, control: Option<&Path>) -> Vec<String> {
        let mut args = vec!["-t".to_owned()];
        if let Some(path) = control {
            for option in [
                "ControlMaster=auto".to_owned(),
                "ControlPersist=600".to_owned(),
                format!("ControlPath={}", path.display()),
            ] {
                args.extend(["-o".to_owned(), option]);
            }
        }
        args.extend(self.port_args());
        args.extend(["--".to_owned(), self.ssh_host()]);
        args.extend(self.remote_command());
        args
    }

    /// Arguments after `ssh` that run the server's SFTP program. `control`: join the terminals' connection
    /// if there is one, and never become it.
    fn sftp_args(&self, control: Option<&Path>) -> Vec<String> {
        let mut args = Vec::new();
        let mut options = vec!["ConnectTimeout=10".to_owned(), "ServerAliveInterval=15".to_owned()];
        if let Some(path) = control {
            options.extend(["ControlMaster=no".to_owned(), format!("ControlPath={}", path.display())]);
        }
        for option in options {
            args.extend(["-o".to_owned(), option]);
        }
        args.extend(self.port_args());
        args.extend(["-s".to_owned(), "--".to_owned(), self.ssh_host(), "sftp".to_owned()]);
        args
    }

    /// Arguments after `ssh` for a background command: no terminal, never a password prompt (the
    /// terminal does that and opens the shared connection), a bounded connect wait, and the terminals'
    /// multiplexing socket. The login shell only starts `sh`, so `script` is POSIX sh whatever the
    /// user's shell is.
    // ponytail: a newline inside a quoted path breaks under a csh-family login shell; send an encoded
    // script if anyone runs one.
    pub fn exec_args(&self, control: Option<&Path>, script: &str) -> Vec<String> {
        let mut options = vec![
            "BatchMode=yes".to_owned(),
            "ConnectTimeout=10".to_owned(),
            "ServerAliveInterval=15".to_owned(),
        ];
        if let Some(path) = control {
            options.extend([
                "ControlMaster=auto".to_owned(),
                "ControlPersist=600".to_owned(),
                format!("ControlPath={}", path.display()),
            ]);
        }
        let mut args = vec!["-T".to_owned()];
        for option in options {
            args.extend(["-o".to_owned(), option]);
        }
        args.extend(self.port_args());
        args.extend([
            "--".to_owned(),
            self.ssh_host(),
            format!("sh -c {}", shell_quote(script)),
        ]);
        args
    }
}

/// Single-quotes `path` for a POSIX `sh` script, keeping a leading `~` outside the quotes as `"$HOME"`.
/// Paths are absolute or home-relative, so the result never starts with `-`.
pub fn sh_path(path: &str) -> String {
    if path == "~" {
        "\"$HOME\"".to_owned()
    } else if let Some(rest) = path.strip_prefix("~/") {
        format!("\"$HOME\"/{}", shell_quote(rest))
    } else {
        shell_quote(path)
    }
}

/// The target for `path` when it lies under a remote placeholder root in `base`; its `path` is the
/// remote path of `path` itself. `Target::parse` refuses `.`, `..` and control characters, so a path
/// never leaves the folder it names.
pub fn locate_in(base: &Path, path: &Path) -> Option<Target> {
    let rel = path.strip_prefix(base.join("ssh")).ok()?;
    let mut parts = rel.components().map(|c| match c {
        std::path::Component::Normal(part) => part.to_str(),
        _ => None,
    });
    let dest = parts.next()??;
    let rest: Vec<&str> = parts.collect::<Option<_>>()?;
    let remote = match rest.split_first() {
        None => "/".to_owned(),
        Some((&"~", [])) => "~".to_owned(),
        Some((&"~", tail)) => format!("~/{}", tail.join("/")),
        Some(_) => format!("/{}", rest.join("/")),
    };
    Target::parse(&format!("{dest}:{remote}")).ok()
}

/// `locate_in` under the runtime folder: the remote side of a path in a remote workspace.
pub fn locate(path: &Path) -> Option<Target> {
    locate_in(&base_dir()?, path)
}

/// Variables the app sets on its git commands that mean the same on the server. Path- and
/// program-valued ones stay local.
#[allow(dead_code)] // the app runs it through `cozzle-cli remote-git`
pub fn forwarded_env(key: &str) -> bool {
    matches!(
        key,
        "GIT_TERMINAL_PROMPT"
            | "GIT_OPTIONAL_LOCKS"
            | "GIT_ATTR_SOURCE"
            | "GIT_NO_LAZY_FETCH"
            | "GIT_ALLOW_PROTOCOL"
            | "GIT_LITERAL_PATHSPECS"
            | "GIT_CONFIG_COUNT"
    ) || key.starts_with("GIT_CONFIG_KEY_")
        || key.starts_with("GIT_CONFIG_VALUE_")
}

/// The `sh` script `cozzle-cli remote-git` runs on the server for `git args`. Arguments under the
/// placeholder of `dest` in `base` (such as `-C <root>`) become remote paths; the rest are quoted.
/// `GIT_EDITOR` is `true`: no editor can open there.
#[allow(dead_code)]
pub fn git_script(
    base: &Path,
    dest: &str,
    args: &[String],
    env: &[(String, String)],
) -> Result<String, String> {
    let own = base.join("ssh").join(dest);
    let mut script = String::from("GIT_EDITOR=true exec env");
    for (key, value) in env.iter().filter(|(k, _)| forwarded_env(k)) {
        script.push(' ');
        script.push_str(&shell_quote(&format!("{key}={value}")));
    }
    script.push_str(" git");
    for arg in args {
        script.push(' ');
        let path = Path::new(arg);
        if path.starts_with(&own) {
            let target = locate_in(base, path).ok_or_else(|| format!("bad path: {arg}"))?;
            script.push_str(&sh_path(&target.path));
        } else {
            script.push_str(&shell_quote(arg));
        }
    }
    Ok(script)
}

/// Unix socket paths are limited to about 104 bytes, and ssh adds a 17-byte temporary suffix.
const MAX_CONTROL_PATH: usize = 104 - 18;

/// The multiplexing socket for `dest` in `dir`, or None when the path would be too long or would need
/// quoting in an ssh option (space, `%` token).
pub fn control_path_in(dir: &Path, dest: &str) -> Option<PathBuf> {
    // FNV-1a: stable across builds, unlike the std hasher.
    let hash = dest
        .bytes()
        .fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let path = dir.join(format!("ssh-{hash:016x}"));
    let text = path.to_string_lossy();
    (text.len() <= MAX_CONTROL_PATH && !text.contains([' ', '%', '\t', '"'])).then_some(path)
}

#[cfg(unix)]
pub fn base_dir() -> Option<PathBuf> {
    crate::pty_proto::dir()
}

#[cfg(not(unix))]
pub fn base_dir() -> Option<PathBuf> {
    Some(crate::sessions::home_dir()?.join(".cache/cozzle/remote"))
}

fn control_path(target: &Target) -> Option<PathBuf> {
    if as_on_windows() {
        return None;
    }
    #[cfg(unix)]
    return crate::pty_proto::private_dir()
        .ok()
        .and_then(|dir| control_path_in(&dir, &target.destination()));
    #[cfg(not(unix))]
    {
        let _ = target;
        None
    }
}

/// ssh options, before any others, for a terminal on `target` that a card or click allowed. It never joins a
/// shared connection: that is found by the address asked for, and may have been made when the ssh config led
/// elsewhere. It takes its place instead, so that the panels read and write where this terminal is. The
/// terminals on the old one go on.
/// Can wait for ssh, so never call it on the UI thread.
pub fn own_connection(target: &Target) -> [String; 2] {
    own_connection_at(control_path(target).as_deref())
}

/// Nothing new joins the shared connection of `target`. What runs on it goes on.
/// Can wait for ssh, so never call it on the UI thread.
pub fn stop_sharing(target: &Target) {
    if let Some(path) = control_path(target).filter(|path| path.symlink_metadata().is_ok()) {
        stop_sharing_at(&path);
    }
}

fn stop_sharing_at(control: &Path) {
    ask_to_stop(control);
    // Also when that failed: nothing may stay on the old one.
    let _ = std::fs::remove_file(control);
}

/// Tells the ssh behind a shared connection to take no more sessions and to free the path.
fn ask_to_stop(control: &Path) {
    use std::process::Stdio;
    let mut ssh = crate::background::command("ssh");
    ssh.args(["-F", "none", "-O", "stop", "-S"]).arg(control).args(["--", "shared"]);
    let Ok(mut ssh) = ssh.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while matches!(ssh.try_wait(), Ok(None)) {
        if std::time::Instant::now() > until {
            // Something that does not answer.
            let _ = ssh.kill();
            let _ = ssh.wait();
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn own_connection_at(control: Option<&Path>) -> [String; 2] {
    let is_there = |path: &Path| std::fs::symlink_metadata(path).is_ok();
    let is_free = control.is_some_and(|path| {
        if is_there(path) {
            stop_sharing_at(path);
        }
        // ssh prints an error for a path that is in use.
        !is_there(path)
    });
    ["-o".to_owned(), if is_free { "ControlMaster=yes" } else { "ControlPath=none" }.to_owned()]
}

/// The ssh program and arguments for a terminal on `target`.
pub fn terminal_command(target: &Target) -> (PathBuf, Vec<String>) {
    (PathBuf::from("ssh"), target.ssh_args(control_path(target).as_deref()))
}

/// The ssh arguments that run `script` with `sh` on `target`, sharing the terminals' connection.
pub fn exec_command(target: &Target, script: &str) -> Vec<String> {
    target.exec_args(control_path(target).as_deref(), script)
}

/// The ssh arguments for SFTP with `target`, over the terminals' connection where there is one.
pub fn sftp_command(target: &Target) -> Vec<String> {
    target.sftp_args(control_path(target).as_deref())
}

/// Whether ssh works here as on Windows: it neither reports host keys nor shares a connection. Debug
/// builds can pretend, so that this way can be tried on any system.
pub fn as_on_windows() -> bool {
    cfg!(windows) || cfg!(debug_assertions) && std::env::var_os("COZZLE_SSH_AS_ON_WINDOWS").is_some()
}

/// How `cozzle-cli remote-git` signs in where ssh cannot share the terminal's connection
/// (`ssh_auth::ride`): program, options and environment as JSON. It holds no secret.
pub const RIDE: &str = "COZZLE_SSH_RIDE";

#[allow(dead_code)] // the app writes it and `cozzle-cli` reads it
pub fn ride_json(program: &Path, options: &[String], env: &[(String, String)]) -> String {
    serde_json::json!([program.to_string_lossy(), options, env]).to_string()
}

#[allow(dead_code)]
pub fn parse_ride(text: &str) -> Option<(String, Vec<String>, Vec<(String, String)>)> {
    serde_json::from_str(text).ok()
}

/// Asks the local ssh whether it accepts the destination (config aliases included). No network.
pub fn check(target: &Target) -> Result<(), &'static str> {
    let status = crate::background::command("ssh")
        .args(["-G", "--", &target.ssh_host()])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err("remote.error.host"),
        Err(_) => Err("remote.error.no_ssh"),
    }
}

/// The message for a remote terminal that ended abnormally: ssh exits with 255 when it cannot connect.
pub fn exit_key(code: Option<i32>) -> &'static str {
    if code == Some(255) {
        "remote.error.connect"
    } else {
        "remote.error.closed"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_targets() {
        let t = Target::parse("me@box.local:/srv/app/").unwrap();
        assert_eq!(t.user.as_deref(), Some("me"));
        assert_eq!(t.host, "box.local");
        assert_eq!(t.path, "/srv/app");
        assert_eq!(t.spec(), "me@box.local:/srv/app");
        assert_eq!(Target::parse(&t.spec()), Ok(t.clone()));
        assert_eq!(t.name(), "box.local:app");
        // A port comes between the host and the path.
        let port = Target::parse("me@box:2222:/srv/app").unwrap();
        assert_eq!((port.port, port.path.as_str()), (Some(2222), "/srv/app"));
        assert_eq!(port.destination(), "me@box:2222");
        assert_eq!(Target::parse(&port.spec()), Ok(port.clone()));
        let args = port.exec_args(None, "true");
        assert!(args.windows(2).any(|w| w == ["-p", "2222"]) && args.contains(&"me@box".to_owned()));
        assert_eq!(locate_in(Path::new("/b"), &port.root_in(Path::new("/b"))), Some(port));
        assert_eq!(Target::parse("box:2222").unwrap().path, "~");
        for bad in ["box:0", "box:70000", "box:22x:/a"] {
            assert!(Target::parse(bad).is_err(), "{bad}");
        }
        // An alias alone is the remote home.
        let home = Target::parse("dev").unwrap();
        assert_eq!((home.user, home.path.as_str()), (None, "~"));
        assert_eq!(Target::parse("dev:").unwrap().path, "~");
        assert_eq!(Target::parse("dev:/").unwrap().path, "/");
        assert_eq!(Target::parse("dev:~/code").unwrap().path, "~/code");
    }

    #[test]
    fn rejects_injection_and_odd_paths() {
        for bad in [
            "-oProxyCommand=x:/tmp",
            "me@-oProxyCommand=x:/tmp",
            "-me@host:/tmp",
            "host name:/tmp",
            "host;rm:/tmp",
            "@host:/tmp",
            "me@:/tmp",
            "host:relative/path",
            "host:/a/../b",
            "host:/a/./b",
            "host:/a\nb",
            "host:~user/x",
            "[::1]:/tmp",
            "",
        ] {
            assert_eq!(Target::parse(bad), Err("remote.error.invalid"), "{bad:?}");
        }
    }

    #[test]
    fn quotes_the_remote_command() {
        let t = Target::parse("h:/srv/it's here").unwrap();
        assert_eq!(t.remote_command().unwrap(), r#"cd -- '/srv/it'\''s here' && exec "$SHELL" -l"#);
        let t = Target::parse("h:~/a $(b)").unwrap();
        assert_eq!(t.remote_command().unwrap(), r#"cd -- ~/'a $(b)' && exec "$SHELL" -l"#);
        // The home folder: the server's own shell, whatever it is.
        let args = Target::parse("me@h:2222").unwrap().ssh_args(None);
        assert_eq!(args, ["-t", "-p", "2222", "--", "me@h"]);
    }

    #[test]
    fn builds_ssh_args() {
        let t = Target::parse("me@h:/srv").unwrap();
        let control = Path::new("/run/c/ssh-1");
        let args = t.ssh_args(Some(control));
        assert_eq!(args[0], "-t");
        assert!(args.contains(&"ControlPath=/run/c/ssh-1".to_owned()));
        assert!(args.contains(&"ControlMaster=auto".to_owned()));
        // The destination comes right after `--`, the command last.
        let end = args.iter().position(|a| a == "--").unwrap();
        assert_eq!(&args[end + 1..], ["me@h", "cd -- '/srv' && exec \"$SHELL\" -l"]);
        assert!(!args.iter().any(|a| a.contains("StrictHostKeyChecking")));
        assert_eq!(t.ssh_args(None)[..2], ["-t", "--"]);
    }

    #[cfg(unix)]
    #[test]
    fn an_allowed_terminal_joins_no_shared_connection() {
        let dir = std::env::temp_dir().join(format!("cz-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s");
        let option = |path: Option<&Path>| own_connection_at(path)[1].clone();
        assert_eq!(option(Some(&path)), "ControlMaster=yes");
        let live = std::os::unix::net::UnixListener::bind(&path).unwrap();
        assert_eq!(option(Some(&path)), "ControlMaster=yes");
        assert!(!path.exists(), "freed, although nothing answers there");
        drop(live);
        assert_eq!(option(None), "ControlPath=none");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn control_path_is_short_and_plain() {
        let p = control_path_in(Path::new("/run/u/cozzle"), "me@h").unwrap();
        assert_eq!(p, control_path_in(Path::new("/run/u/cozzle"), "me@h").unwrap());
        assert_ne!(p, control_path_in(Path::new("/run/u/cozzle"), "me@g").unwrap());
        assert!(control_path_in(Path::new("/a b"), "h").is_none());
        assert!(control_path_in(&Path::new("/").join("x".repeat(80)), "h").is_none());
    }

    #[test]
    fn placeholder_root_stays_inside_base() {
        let base = Path::new("/base");
        let t = Target::parse("me@h:/srv/app").unwrap();
        assert_eq!(t.root_in(base), Path::new("/base/ssh/me@h/srv/app"));
        let t = Target::parse("h:~/x").unwrap();
        assert_eq!(t.root_in(base), Path::new("/base/ssh/h/~/x"));
        assert_ne!(Target::parse("h").unwrap().root_in(base), t.root_in(base));
    }

    #[test]
    fn locates_paths_under_the_placeholder() {
        let base = Path::new("/base");
        let t = Target::parse("me@h:/srv/app").unwrap();
        let found = locate_in(base, &t.root_in(base).join("src/main.rs")).unwrap();
        assert_eq!(found.destination(), "me@h");
        assert_eq!(found.path, "/srv/app/src/main.rs");
        let home = Target::parse("h:~/x").unwrap();
        assert_eq!(locate_in(base, &home.root_in(base)).unwrap().path, "~/x");
        let bare = Target::parse("h").unwrap().root_in(base);
        assert_eq!(locate_in(base, &bare).unwrap().path, "~");
        let slash = Target::parse("h:/").unwrap().root_in(base);
        assert_eq!(locate_in(base, &slash).unwrap().path, "/");
        for bad in [
            "/base/ssh/h/srv/../etc/passwd",
            "/base/ssh/-oProxyCommand=x/srv",
            "/base/ssh/h/srv/a\nb",
            "/base/ssh/h/srv/~/x",
            "/other/ssh/h/srv",
            "/base/ssh",
        ] {
            assert_eq!(locate_in(base, Path::new(bad)), None, "{bad:?}");
        }
    }

    /// What `sh` makes of a quoted path.
    fn through_sh(quoted: &str) -> String {
        let out = std::process::Command::new("sh")
            .args(["-c", &format!("printf %s {quoted}")])
            .env("HOME", "/home/me")
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    }

    #[test]
    fn quotes_hostile_paths_for_sh() {
        for path in [
            "/srv/a b",
            "/srv/it's",
            "/srv/$(touch x)",
            "/srv/`id`",
            "/srv/a\nb",
            "/srv/-rf",
            "/srv/\"q\"",
            "/srv/*",
            "/srv/a\\b",
        ] {
            assert_eq!(through_sh(&sh_path(path)), path, "{path:?}");
        }
        assert_eq!(through_sh(&sh_path("~")), "/home/me");
        assert_eq!(through_sh(&sh_path("~/a $(b)/'c'")), "/home/me/a $(b)/'c'");
        assert!(sh_path("/-x").starts_with('\''));
    }

    #[test]
    fn builds_background_ssh_args() {
        let t = Target::parse("me@h:/srv").unwrap();
        let args = t.exec_args(Some(Path::new("/run/c/ssh-1")), "echo 'a b'");
        assert_eq!(args[0], "-T");
        for option in ["BatchMode=yes", "ControlMaster=auto", "ControlPath=/run/c/ssh-1"] {
            assert!(args.contains(&option.to_owned()), "{option}");
        }
        assert!(!args.iter().any(|a| a.contains("StrictHostKeyChecking")));
        let end = args.iter().position(|a| a == "--").unwrap();
        assert_eq!(args[end + 1], "me@h");
        // The login shell hands the whole script to `sh` as one word.
        let command = &args[end + 2];
        let inner = command.strip_prefix("sh -c ").unwrap();
        assert_eq!(through_sh(inner), "echo 'a b'");
    }

    #[test]
    fn sftp_joins_a_connection_and_never_shares_its_own() {
        let t = Target::parse("me@h:2222").unwrap();
        let args = t.sftp_args(Some(Path::new("/run/c/ssh-1")));
        for option in ["ControlMaster=no", "ControlPath=/run/c/ssh-1"] {
            assert!(args.contains(&option.to_owned()), "{option}");
        }
        assert!(!args.iter().any(|a| a.contains("StrictHostKeyChecking")));
        assert_eq!(args[args.len() - 6..], ["-p", "2222", "-s", "--", "me@h", "sftp"]);
    }

    #[test]
    fn git_script_maps_the_root_and_quotes_the_rest() {
        let base = Path::new("/base");
        let root = Target::parse("me@h:~/app").unwrap().root_in(base);
        let root = root.to_str().unwrap();
        let args: Vec<String> = ["-C", root, "commit", "--message", "x $(y) 'z'\nw", "--", "-a b"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let env = [
            ("GIT_TERMINAL_PROMPT".to_owned(), "0".to_owned()),
            ("GIT_CONFIG_KEY_0".to_owned(), "filter.a b.clean".to_owned()),
            ("GIT_SEQUENCE_EDITOR".to_owned(), "/local/cli".to_owned()),
            ("PATH".to_owned(), "/bin".to_owned()),
        ];
        let script = git_script(base, "me@h", &args, &env).unwrap();
        assert!(script.starts_with(
            "GIT_EDITOR=true exec env 'GIT_TERMINAL_PROMPT=0' 'GIT_CONFIG_KEY_0=filter.a b.clean' git '-C' \"$HOME\"/'app' "
        ));
        assert!(!script.contains("SEQUENCE") && !script.contains("PATH="));
        // Every argument reaches git as it was: print them with a stand-in `git`.
        let shown = script.replacen("exec env", "env", 1).replacen(
            " git ",
            " sh -c 'for a; do printf \"[%s]\" \"$a\"; done' git ",
            1,
        );
        let out = std::process::Command::new("sh")
            .args(["-c", &shown])
            .env("HOME", "/home/me")
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            "[-C][/home/me/app][commit][--message][x $(y) 'z'\nw][--][-a b]"
        );
        // Another host's placeholder is just text here, and escapes are refused.
        let other = Target::parse("h2:/srv").unwrap().root_in(base);
        let other = other.to_str().unwrap().to_owned();
        assert!(git_script(base, "me@h", std::slice::from_ref(&other), &[])
            .unwrap()
            .ends_with(&shell_quote(&other)));
        assert!(git_script(base, "me@h", &[format!("{root}/../../etc")], &[]).is_err());
    }

    #[test]
    fn ride_options_reach_the_cli_unchanged() {
        let options = vec!["-o".to_owned(), r#"LocalCommand=""C:/a b" x""#.to_owned()];
        let env = vec![("A".to_owned(), String::new())];
        let text = ride_json(Path::new("/usr/bin/ssh"), &options, &env);
        assert_eq!(parse_ride(&text), Some(("/usr/bin/ssh".to_owned(), options, env)));
        assert_eq!(parse_ride("[]"), None);
    }

    #[test]
    fn exit_codes() {
        assert_eq!(exit_key(Some(255)), "remote.error.connect");
        assert_eq!(exit_key(Some(1)), "remote.error.closed");
    }
}
