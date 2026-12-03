//! SSH remote workspaces: `user@host:/path` targets whose terminals run on the remote host through the
//! system `ssh`. Host aliases come from the user's ssh config (`ssh -G`); keys are never read here.
//!
//! A remote workspace gets a placeholder local root inside the private (0700) cozzle runtime folder that
//! is never created, so local file, Git and search code finds nothing there instead of reading a local
//! folder that happens to share the remote path.

use std::path::{Path, PathBuf};

use crate::sessions::shell_quote;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub user: Option<String>,
    pub host: String,
    /// Absolute path, `~` or `~/...`.
    pub path: String,
}

/// User and host names: plain words only, never starting with `-` (ssh would read an option).
fn word_ok(word: &str) -> bool {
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
    /// Parses `[user@]host[:path]`. A missing path is the remote home. Errors are locale keys.
    pub fn parse(text: &str) -> Result<Target, &'static str> {
        let text = text.trim();
        let (dest, path) = text.split_once(':').unwrap_or((text, "~"));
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
            path: path.to_owned(),
        })
    }

    /// What ssh connects to: `user@host` or a config alias.
    pub fn destination(&self) -> String {
        match &self.user {
            Some(user) => format!("{user}@{}", self.host),
            None => self.host.clone(),
        }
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

    /// What the remote shell runs: go to the folder, then become the user's login shell.
    /// The path is single-quoted; only a leading `~/` stays outside the quotes so it expands.
    pub fn remote_command(&self) -> String {
        let cd = if self.path == "~" {
            None
        } else if let Some(rest) = self.path.strip_prefix("~/") {
            Some(format!("~/{}", shell_quote(rest)))
        } else {
            Some(shell_quote(&self.path))
        };
        match cd {
            Some(dir) => format!("cd -- {dir} && exec \"$SHELL\" -l"),
            None => "exec \"$SHELL\" -l".to_owned(),
        }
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
        args.extend(["--".to_owned(), self.destination(), self.remote_command()]);
        args
    }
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
fn base_dir() -> Option<PathBuf> {
    crate::pty_proto::dir()
}

#[cfg(not(unix))]
fn base_dir() -> Option<PathBuf> {
    Some(crate::sessions::home_dir()?.join(".cache/cozzle/remote"))
}

/// The ssh program and arguments for a terminal on `target`.
pub fn terminal_command(target: &Target) -> (PathBuf, Vec<String>) {
    #[cfg(unix)]
    let control = crate::pty_proto::private_dir()
        .ok()
        .and_then(|dir| control_path_in(&dir, &target.destination()));
    #[cfg(not(unix))]
    let control: Option<PathBuf> = None;
    (PathBuf::from("ssh"), target.ssh_args(control.as_deref()))
}

/// Asks the local ssh whether it accepts the destination (config aliases included). No network.
pub fn check(target: &Target) -> Result<(), &'static str> {
    let status = std::process::Command::new("ssh")
        .args(["-G", "--", &target.destination()])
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
        assert_eq!(t.remote_command(), r#"cd -- '/srv/it'\''s here' && exec "$SHELL" -l"#);
        let t = Target::parse("h:~/a $(b)").unwrap();
        assert_eq!(t.remote_command(), r#"cd -- ~/'a $(b)' && exec "$SHELL" -l"#);
        assert_eq!(Target::parse("h").unwrap().remote_command(), r#"exec "$SHELL" -l"#);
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
    fn exit_codes() {
        assert_eq!(exit_key(Some(255)), "remote.error.connect");
        assert_eq!(exit_key(Some(1)), "remote.error.closed");
    }
}
