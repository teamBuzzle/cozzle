//! Host keys of sign-ins where ssh does not tell the app about the server's key: on Windows its
//! `KnownHostsCommand` starts programs in a way that may need an administrator.
//!
//! Such a connection gets an empty known-hosts file of its own, so ssh asks about every host key, with
//! the fingerprint in its question (`asked_key`). The app answers with the fingerprint it trusts, which
//! ssh compares with the key it got. ssh then writes that key into the file (`accepted`), and the app copies
//! it into the user's own file (`copy_accepted`), as ssh does elsewhere: otherwise the user's ssh would ask
//! about the host as a new one whenever the saved secret can't be used, such as while the vault is locked.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use sha2::{Digest as _, Sha256};

use crate::ssh_logins::{Resolved, SshLogin};

/// The known-hosts file of one connection. Deleted with it.
pub struct KnownHosts(PathBuf);

impl KnownHosts {
    pub fn new(dir: &Path, id: &str) -> std::io::Result<Self> {
        let path = dir.join(format!("known-{}-{}", std::process::id(), id.get(..16).unwrap_or(id)));
        std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
        Ok(Self(path))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// The key (`type base64`) ssh wrote after the app answered with `fingerprint`.
    pub fn accepted(&self, fingerprint: &str) -> Option<String> {
        let text = std::fs::read_to_string(&self.0).ok()?;
        entries(&text)
            .filter(|e| !e.marked)
            .map(|e| e.key)
            .find(|key| fingerprint_of(key).as_deref() == Some(fingerprint))
    }

    /// Adds the lines ssh wrote for the key it accepted with `fingerprint` to `to`, the user's own file.
    pub fn copy_accepted(&self, fingerprint: &str, to: &Path) -> std::io::Result<()> {
        let text = std::fs::read_to_string(&self.0)?;
        let lines: String = entries(&text)
            .filter(|e| !e.marked && fingerprint_of(&e.key).as_deref() == Some(fingerprint))
            .map(|e| format!("{}\n", e.line))
            .collect();
        if lines.is_empty() {
            return Ok(());
        }
        // On a new computer the user's `.ssh` folder is not there yet. ssh makes that one only, too.
        if let Some(dir) = to.parent().filter(|dir| dir.ends_with(".ssh") && !dir.exists()) {
            #[cfg_attr(windows, allow(unused_mut))]
            let mut make = std::fs::DirBuilder::new();
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
            make.create(dir)?;
        }
        // A last line without its end would run into the new one.
        let ends = std::fs::read(to).ok().is_none_or(|had| had.is_empty() || had.ends_with(b"\n"));
        let mut file = std::fs::OpenOptions::new().append(true).create(true).open(to)?;
        file.write_all(format!("{}{lines}", if ends { "" } else { "\n" }).as_bytes())
    }
}

impl Drop for KnownHosts {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The app that made the file called `name`, to clean up after one that crashed.
pub fn owner(name: &str) -> Option<u32> {
    name.strip_prefix("known-")?.split_once('-')?.0.parse().ok()
}

/// The host as ssh names it in known-hosts files.
fn host_name(login: &SshLogin) -> String {
    match login.port {
        22 => login.host.clone(),
        port => format!("[{}]:{port}", login.host),
    }
}

/// `SHA256:...` of a `type base64` key, as ssh writes it.
pub fn fingerprint_of(key: &str) -> Option<String> {
    let blob = crate::browser::base64_decode(key.split_once(' ')?.1)?;
    let hash = crate::app::base64(&Sha256::digest(blob));
    Some(format!("SHA256:{}", hash.trim_end_matches('=')))
}

/// The kind of key (such as `ED25519`) and the fingerprint in ssh's question about an unknown host.
/// None unless the question names exactly one.
pub fn asked_key(question: &str) -> Option<(&str, &str)> {
    let mut found = question.lines().filter_map(|l| l.split_once(" key fingerprint is"));
    let (kind, rest) = found.next()?;
    // "is SHA256:x." in older versions, "is: SHA256:x" in newer ones.
    let print = rest.trim_start_matches(':').trim().trim_end_matches('.');
    let hash = print.strip_prefix("SHA256:")?;
    let plain = hash.len() == 43 && hash.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/'));
    (plain && found.next().is_none()).then_some((kind, print))
}

/// One line of a known-hosts file.
struct Entry<'a> {
    /// `@revoked` or `@cert-authority`.
    marked: bool,
    revoked: bool,
    /// `type base64`.
    key: String,
    line: &'a str,
}

fn entries(text: &str) -> impl Iterator<Item = Entry<'_>> + '_ {
    text.lines().filter(|l| !l.starts_with('#')).filter_map(|line| {
        let mut words = line.split_whitespace().peekable();
        let marker = words.next_if(|w| w.starts_with('@'));
        // After the host names.
        let (kind, blob) = (words.nth(1)?, words.next()?);
        Some(Entry { marked: marker.is_some(), revoked: marker == Some("@revoked"), key: format!("{kind} {blob}"), line })
    })
}

/// What ssh calls a key of this type in its messages.
fn kind_of(key: &str) -> &'static str {
    let name = key.split(' ').next().unwrap_or_default();
    match (name.contains("ed25519"), name.contains("ecdsa"), name.starts_with("sk-")) {
        (true, _, false) => "ED25519",
        (true, _, true) => "ED25519-SK",
        (_, true, false) => "ECDSA",
        (_, true, true) => "ECDSA-SK",
        _ if name.contains("rsa") => "RSA",
        _ => "",
    }
}

#[derive(Debug, PartialEq)]
pub enum Known {
    /// The user's known-hosts files have this key for the host.
    Same,
    New,
    /// They have another key of this kind for it, or say that this key is revoked.
    Changed,
}

/// Compares the key ssh asks about with `lines` of known-hosts files for the same host.
fn compare(lines: &str, kind: &str, fingerprint: &str) -> Known {
    let (mut same, mut other) = (false, false);
    for entry in entries(lines) {
        let equal = fingerprint_of(&entry.key).as_deref() == Some(fingerprint);
        if entry.revoked && equal {
            return Known::Changed;
        }
        if !entry.marked {
            same |= equal;
            other |= !equal && kind_of(&entry.key) == kind;
        }
    }
    match (same, other) {
        (true, _) => Known::Same,
        (false, true) => Known::Changed,
        _ => Known::New,
    }
}

/// Splits the files `ssh -G` prints on one line. A path may hold spaces; each starts with a root.
fn split_files(line: &str) -> Vec<String> {
    let mut files: Vec<String> = Vec::new();
    for word in line.split(' ').filter(|w| !w.is_empty()) {
        let drive = word.as_bytes().get(1) == Some(&b':') && word.as_bytes()[0].is_ascii_alphabetic();
        let starts = drive || word.starts_with(['/', '~', '\\']) || word.starts_with(PROGRAM_DATA);
        match files.last_mut().filter(|_| !starts) {
            Some(last) => {
                last.push(' ');
                last.push_str(word);
            }
            None => files.push(word.to_owned()),
        }
    }
    files
}

/// How OpenSSH for Windows writes the folder of its system-wide files.
const PROGRAM_DATA: &str = "__PROGRAMDATA__";

/// The file ssh reads. `ssh -G` names the files as ssh resolved them. What is still open here (a home, a
/// token, a variable, a path from some folder) only ssh can resolve, so it is None.
fn resolve(file: &str) -> Option<PathBuf> {
    let path = match file.strip_prefix(PROGRAM_DATA) {
        // ssh takes this variable too.
        Some(rest) => format!("{}{rest}", std::env::var("ProgramData").ok()?).into(),
        None => PathBuf::from(file),
    };
    (!file.contains(['%', '$', '"']) && path.is_absolute()).then_some(path)
}

/// Whether `path` up to one of its spaces is a file: then it may be two names that ssh printed in a row.
fn starts_with_a_file(path: &Path) -> bool {
    let text = path.to_string_lossy();
    text.match_indices(' ').any(|(at, _)| Path::new(&text[..at]).is_file())
}

/// What the user's own known-hosts files say about the key ssh asks about. ssh itself sees only the
/// connection's empty file, so this is where a changed or revoked key is noticed. None when a file that
/// is listed could not be found out or searched: then nothing is known about the key, and it gets no secret.
/// A file that is not there has no keys; ssh makes it when it first trusts a host.
pub fn in_users_files(login: &SshLogin, resolved: &Resolved, kind: &str, fingerprint: &str) -> Option<Known> {
    let mut lines = String::new();
    let listed = ["userknownhostsfile", "globalknownhostsfile"].into_iter().flat_map(|k| resolved.all(k));
    for file in listed.flat_map(split_files).filter(|f| f != "none") {
        let file = resolve(&file)?;
        match std::fs::metadata(&file) {
            Ok(_) if file == Path::new("/dev/null") => continue,
            Ok(found) if found.is_file() => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound && !starts_with_a_file(&file) => continue,
            _ => return None,
        }
        // It finds hashed names too.
        let mut command = crate::background::command(crate::ssh_logins::keygen());
        let out = command.arg("-F").arg(host_name(login)).arg("-f").arg(&file).output().ok()?;
        // It ends with 1 both when it found nothing and when it failed, but speaks up only then.
        if !out.status.success() && !out.stderr.is_empty() {
            return None;
        }
        lines.push_str(&String::from_utf8_lossy(&out.stdout));
        lines.push('\n');
    }
    Some(compare(&lines, kind, fingerprint))
}

/// The file the user's ssh adds a host it trusts to: the first of its known-hosts files. None for `none` and
/// for a file only ssh could find out.
pub fn users_file(resolved: &Resolved) -> Option<PathBuf> {
    let first = resolved.all("userknownhostsfile").flat_map(split_files).next()?;
    resolve(&first)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made up; no host has them.
    const A: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8g";
    const B: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAICAfHh0cGxoZGBcWFRQTEhEQDw4NDAsKCQgHBgUEAwIB";

    fn print(key: &str) -> String {
        fingerprint_of(key).unwrap()
    }

    #[test]
    fn the_question_names_one_key() {
        let hash = print(A);
        for (is, end) in [(" is ", "."), (" is: ", "")] {
            let asked = |more: &str| {
                format!(
                    "The authenticity of host 'h (1.2.3.4)' can't be established.\nED25519 key fingerprint{is}{hash}{end}\n\
                     {more}Are you sure you want to continue connecting (yes/no/[fingerprint])? "
                )
            };
            assert_eq!(asked_key(&asked("")), Some(("ED25519", hash.as_str())));
            assert_eq!(asked_key(&asked(&format!("RSA key fingerprint{is}{hash}{end}\n"))), None);
        }
        for bad in ["", "X key fingerprint is MD5:aa.", "X key fingerprint is SHA256:short.", "X key fingerprint is"] {
            assert_eq!(asked_key(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_changed_or_revoked_key_is_noticed() {
        let says = |lines: &str, kind: &str| compare(lines, kind, &print(A));
        assert_eq!(says("", "ED25519"), Known::New);
        assert_eq!(says(&format!("# Host h found: line 1\nh {A} comment\n"), "ED25519"), Known::Same);
        assert_eq!(says(&format!("|1|x=|y= {B}\n"), "ED25519"), Known::Changed);
        // ssh takes any of several keys.
        assert_eq!(says(&format!("h {B}\nh {A}\n"), "ED25519"), Known::Same);
        assert_eq!(says(&format!("h {A}\n@revoked h {A}\n"), "ED25519"), Known::Changed);
        // A key of another kind, or an authority for certificates, says nothing about this one.
        assert_eq!(says("h ssh-rsa AAAA\n", "ED25519"), Known::New);
        assert_eq!(says(&format!("@cert-authority h {B}\n"), "ED25519"), Known::New);
    }

    /// The system's own `ssh-keygen` finds the host by name and port, also where names are hashed.
    #[test]
    fn searches_the_users_files() {
        let dir = std::env::temp_dir().join(format!("cozzle known {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("known hosts");
        let login = SshLogin { host: "box.test".into(), port: 2222, user: "me".into(), ..Default::default() };
        let config = format!("userknownhostsfile {} {}\n", file.display(), dir.join("gone").display());
        let resolved = Resolved::parse(&config);
        let look = || in_users_files(&login, &resolved, "ED25519", &print(A));
        assert_eq!(look(), Some(Known::New));
        for (line, want) in [
            (format!("[box.test]:2222 {A}\n"), Known::Same),
            (format!("[box.test]:2222 {B}\n"), Known::Changed),
            (format!("box.test {B}\n"), Known::New),
        ] {
            std::fs::write(&file, line).unwrap();
            assert_eq!(look(), Some(want));
        }
        // Files only ssh could resolve, and one that is no file.
        for open in ["~/kh", "/a/%h", "/a/${HOME}/kh", "kh", &dir.display().to_string()] {
            let resolved = Resolved::parse(&format!("userknownhostsfile {} {open}\n", file.display()));
            assert_eq!(in_users_files(&login, &resolved, "ED25519", &print(A)), None, "{open}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_connections_file_gives_the_accepted_key_only() {
        let known = KnownHosts::new(&std::env::temp_dir(), "0123456789abcdef-more").unwrap();
        assert!(known.accepted(&print(A)).is_none());
        std::fs::write(known.path(), format!("[h]:2222 {A}\n")).unwrap();
        assert_eq!(known.accepted(&print(A)).as_deref(), Some(A));
        assert_eq!(known.accepted(&print(B)), None);
        let path = known.path().to_owned();
        assert_eq!(owner(path.file_name().unwrap().to_str().unwrap()), Some(std::process::id()));
        drop(known);
        assert!(!path.exists());
        assert_eq!(owner("known-x-1"), None);
        assert_eq!(owner("ask-12.sock"), None);
    }

    /// What ssh wrote for the key the app trusted reaches the user's own file, so that their ssh knows the
    /// host when the saved secret can't be used, and tells a changed key from a new one.
    #[test]
    fn the_accepted_key_goes_into_the_users_file() {
        let dir = std::env::temp_dir().join(format!("cozzle known copy {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mine = dir.join("known hosts");
        let config = format!("userknownhostsfile {} {}\n", mine.display(), dir.join("second").display());
        assert_eq!(users_file(&Resolved::parse(&config)).as_deref(), Some(mine.as_path()));
        for none in ["userknownhostsfile none\n", "userknownhostsfile ~/kh\n", ""] {
            assert_eq!(users_file(&Resolved::parse(none)), None, "{none}");
        }

        let known = KnownHosts::new(&dir, "fedcba9876543210").unwrap();
        std::fs::write(known.path(), format!("@revoked [h]:2222 {A}\n[h]:2222 {B}\n|1|x=|y= {A}\n")).unwrap();
        known.copy_accepted(&print(A), &mine).unwrap();
        assert_eq!(std::fs::read_to_string(&mine).unwrap(), format!("|1|x=|y= {A}\n"), "made, with that key only");
        std::fs::write(&mine, format!("other {B}")).unwrap();
        known.copy_accepted(&print(A), &mine).unwrap();
        assert_eq!(std::fs::read_to_string(&mine).unwrap(), format!("other {B}\n|1|x=|y= {A}\n"));
        // The first server on a new computer: ssh's folder is made, any other is not.
        let first = dir.join(".ssh").join("known_hosts");
        known.copy_accepted(&print(A), &first).unwrap();
        assert_eq!(std::fs::read_to_string(&first).unwrap(), format!("|1|x=|y= {A}\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(first.parent().unwrap()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700, "only the user's");
        }
        assert!(known.copy_accepted(&print(A), &dir.join("gone").join("known_hosts")).is_err());
        known.copy_accepted("SHA256:none", &mine).unwrap();
        assert_eq!(std::fs::read_to_string(&mine).unwrap(), format!("other {B}\n|1|x=|y= {A}\n"), "nothing accepted");
        drop(known);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn splits_the_files_of_a_config_line() {
        assert_eq!(split_files("/a/b /c d/e ~/x"), ["/a/b", "/c d/e", "~/x"]);
        assert_eq!(
            split_files(r"C:\Users\A B/.ssh/known_hosts C:\Users\A B/.ssh/known_hosts2"),
            [r"C:\Users\A B/.ssh/known_hosts", r"C:\Users\A B/.ssh/known_hosts2"]
        );
        assert_eq!(split_files("__PROGRAMDATA__\\ssh/ssh_known_hosts"), ["__PROGRAMDATA__\\ssh/ssh_known_hosts"]);
        assert!(split_files("").is_empty());
    }

    proptest::proptest! {
        /// Known-hosts files and ssh's question may hold anything.
        #[test]
        fn outside_text_never_panics(text in "[a-zA-Z0-9가é:@#|=+/.~\\\\ \\n\\-]{0,80}") {
            asked_key(&text);
            asked_key(&format!("A key fingerprint is {text}"));
            compare(&text, "RSA", "SHA256:x");
            split_files(&text);
            owner(&text);
        }
    }
}
