//! Files of a remote workspace, listed, read and written with the server's own tools (`find`, `cat`,
//! `stat`, `mv`) over the terminals' shared ssh connection. Paths are the workspace's local placeholders
//! (`crate::remote::locate`). Every call waits on the network, so callers run it off the UI thread.

use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, SystemTime};

use crate::i18n::{tr, tr_args};
use crate::remote::{self, Target, sh_path};
use crate::workspace as ws;

/// A shell function that prints a file's modification time in seconds with GNU or BSD `stat`.
const MTIME: &str = r#"m() { stat -c %Y -- "$1" 2>/dev/null || stat -f %m -- "$1" 2>/dev/null; }; "#;

/// Folders one listing reads at most: the root and the open folders.
const MAX_DIRS: usize = 64;

fn target(path: &Path) -> Result<Target, String> {
    remote::locate(path).ok_or_else(|| tr("app.files.outside").to_owned())
}

/// Runs `script` with `sh` on `target`. Err is a message for the user: no ssh, or no connection.
// ponytail: no deadline of its own; a connection that dies mid-call waits for ssh to notice.
pub fn run(target: &Target, script: &str, input: Option<&[u8]>) -> Result<Output, String> {
    if !crate::policy::current().remote_workspaces() {
        return Err(tr("policy.off").into());
    }
    // Tests run the fake ssh they set (`app::test_ui::FakeCli`), never the real one.
    #[cfg(test)]
    let ssh = crate::app::test_ui::fake_program("ssh").unwrap_or_else(|| PathBuf::from("ssh"));
    #[cfg(not(test))]
    let ssh = PathBuf::from("ssh");
    let mut command = crate::background::command(ssh);
    if let Some(ride) = crate::ssh_auth::ride(target)? {
        command = crate::background::command(ride.program);
        command.args(ride.args).envs(ride.env);
    }
    command.args(remote::exec_command(target, script));
    finish(command, input)
}

fn finish(mut command: Command, input: Option<&[u8]>) -> Result<Output, String> {
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => tr("remote.error.no_ssh").to_owned(),
        _ => e.to_string(),
    })?;
    // Fed from another thread so a large file cannot stall against a full output pipe.
    let writer = input.map(|bytes| {
        let mut stdin = child.stdin.take();
        let bytes = bytes.to_vec();
        std::thread::spawn(move || {
            if let Some(pipe) = stdin.as_mut() {
                let _ = pipe.write_all(&bytes);
            }
        })
    });
    let output = child.wait_with_output().map_err(|e| e.to_string());
    if let Some(writer) = writer {
        let _ = writer.join();
    }
    let output = output?;
    // ssh exits with 255 when it cannot connect; the scripts here never do.
    if output.status.code() == Some(255) {
        return Err(tr("remote.error.connect").into());
    }
    Ok(output)
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).trim().to_owned()
}

/// A plain reason for a failed file command, from what the server's tools printed.
fn reason(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    let key = if lower.contains("permission denied") {
        "ws.io.permission"
    } else if lower.contains("no space") || lower.contains("quota") {
        "ws.io.disk_full"
    } else if lower.contains("read-only") {
        "ws.io.read_only"
    } else if lower.contains("no such file") {
        "ws.io.not_found"
    } else {
        return tr_args("ws.io.other", &[("error", &raw)]);
    };
    tr(key).to_owned()
}

fn seconds(text: &str) -> Option<SystemTime> {
    let secs: u64 = text.trim().parse().ok().filter(|s| *s > 0)?;
    Some(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
}

/// What a folder holds: (name, is folder). Links count as files, as in the local list.
pub type Entries = Vec<(String, bool)>;

/// One `find` pair per folder: folders, `/`, the rest, then `//`. Neither marker can be a name.
fn list_script(dirs: &[String]) -> String {
    dirs.iter()
        .map(|dir| {
            format!(
                "(cd -- {} && find . -mindepth 1 -maxdepth 1 -type d -print0 && printf '/\\0' \
                 && find . -mindepth 1 -maxdepth 1 ! -type d -print0); printf '//\\0'",
                sh_path(dir)
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// Splits `list_script` output into one list per folder. Names that are not one plain path
/// segment (`/`, `..`, control characters) are dropped: the server never steers a path out.
fn parse_listing(out: &[u8]) -> Vec<Entries> {
    let mut all = Vec::new();
    let mut current = Vec::new();
    let mut dirs = true;
    for field in out.split(|b| *b == 0) {
        match field {
            b"" => {}
            b"//" => {
                all.push(std::mem::take(&mut current));
                dirs = true;
            }
            b"/" => dirs = false,
            _ => {
                let text = String::from_utf8_lossy(field);
                let Some(name) = text.strip_prefix("./") else {
                    continue;
                };
                if name.is_empty()
                    || name == "."
                    || name == ".."
                    || name.contains('/')
                    || name.chars().any(char::is_control)
                    || name == ".git"
                    || name == ".DS_Store"
                {
                    continue;
                }
                current.push((name.to_owned(), dirs));
            }
        }
    }
    all
}

/// Lists `dirs` (all in one remote workspace) in one round trip. A folder that is gone lists empty.
pub fn list_dirs(dirs: &[PathBuf]) -> Result<HashMap<PathBuf, Entries>, String> {
    let Some(first) = dirs.first() else {
        return Ok(HashMap::new());
    };
    let host = target(first)?;
    let found: Vec<(PathBuf, String)> = dirs
        .iter()
        .take(MAX_DIRS)
        .filter_map(|dir| {
            let t = remote::locate(dir)?;
            (t.destination() == host.destination()).then(|| (dir.clone(), t.path))
        })
        .collect();
    let paths: Vec<String> = found.iter().map(|(_, p)| p.clone()).collect();
    let output = run(&host, &list_script(&paths), None)?;
    Ok(found
        .into_iter()
        .map(|(dir, _)| dir)
        .zip(parse_listing(&output.stdout))
        .collect())
}

/// Prints the modification time on one line, then the file. Exit codes: 3 missing, 4 too large
/// (size printed), 5 unreadable, 6 a folder.
fn read_script(path: &str) -> String {
    format!(
        "{MTIME}f={}; [ -e \"$f\" ] || exit 3; [ -d \"$f\" ] && exit 6; [ -r \"$f\" ] || exit 5; \
         s=$(wc -c < \"$f\" | tr -d ' ') || exit 5; [ \"$s\" -le {} ] || {{ echo \"$s\"; exit 4; }}; \
         m \"$f\" || echo 0; exec cat -- \"$f\"",
        sh_path(path),
        ws::MAX_VIEW_BYTES
    )
}

fn parse_read(output: &Output) -> Result<(String, Option<SystemTime>), String> {
    let failed = |key: &'static str| tr_args("ws.file.read_failed", &[("error", &tr(key))]);
    match output.status.code() {
        Some(0) => {
            let out = &output.stdout;
            let end = out.iter().position(|b| *b == b'\n').unwrap_or(out.len());
            let mtime = seconds(&String::from_utf8_lossy(&out[..end]));
            let body = out.get(end + 1..).unwrap_or_default().to_vec();
            Ok((ws::decode_text(body)?, mtime))
        }
        Some(3) => Err(failed("ws.io.not_found")),
        Some(5) => Err(failed("ws.io.permission")),
        Some(6) => Err(failed("ws.io.is_dir")),
        Some(4) => {
            let size = String::from_utf8_lossy(&output.stdout).trim().parse().unwrap_or(u64::MAX);
            ws::check_size(size).map(|_| (String::new(), None))
        }
        _ => Err(tr_args(
            "ws.file.read_failed",
            &[("error", &reason(&stderr(output)))],
        )),
    }
}

/// The text of a remote file and its modification time, with the same limits as a local one.
pub fn read_text(path: &Path) -> Result<(String, Option<SystemTime>), String> {
    let t = target(path)?;
    parse_read(&run(&t, &read_script(&t.path), None)?)
}

/// Resolves `$1` on the server into `x` with `realpath` or `readlink -f`. The `/` marker keeps a
/// trailing newline in a name from being cut off by `$(...)`.
const RESOLVE: &str = r#"rp() { { realpath "$1" 2>/dev/null || readlink -f "$1" 2>/dev/null; } && echo /; }; res() { x=$(rp "$1") && x=${x%?/} && [ -n "$x" ]; }; "#;

/// Writes standard input to `path` in one round-trip. The root and the file are resolved on the
/// server first: a link in the workspace may point anywhere, so a file that resolves outside the root
/// (exit 7) or is not a regular file (exit 8) is refused. A link inside the root is written through.
/// The new text goes to a fresh `mktemp` file (or a noclobber create) with the old mode, then `mv`.
/// Prints the new modification time.
fn write_script(root: &str, path: &str) -> String {
    format!(
        r#"{MTIME}{RESOLVE}res {root} || exit 7; r=$x; f={path}; [ -d "$f" ] && exit 6
if [ -e "$f" ] || [ -L "$f" ]; then
  res "$f" || exit 7; d=$x; [ -f "$d" ] || exit 8
else
  p=${{f%/*}}; n=${{f##*/}}; res "${{p:-/}}" || exit 7; d=${{x%/}}/$n
fi
[ "$r" = / ] || case "$d" in "$r"/*) ;; *) exit 7;; esac
t=$(mktemp "$d.cozzle-save.XXXXXX" 2>/dev/null) || {{ t=$d.cozzle-save.$$; (set -C; : > "$t") 2>/dev/null || exit 1; }}
trap 'rm -f -- "$t"' EXIT
if [ -e "$d" ]; then
  mode=$(stat -c %a -- "$d" 2>/dev/null || stat -f %Lp -- "$d" 2>/dev/null) && chmod "$mode" "$t" || exit 1
else
  chmod "$(printf %o $((0666 & ~$(umask))))" "$t" 2>/dev/null
fi
cat > "$t" && mv -f -- "$t" "$d" || exit 1
m "$d""#,
        root = sh_path(root),
        path = sh_path(path),
    )
}

fn parse_write(output: &Output) -> Result<Option<SystemTime>, (String, String)> {
    match output.status.code() {
        Some(0) => Ok(seconds(&String::from_utf8_lossy(&output.stdout))),
        Some(6) => Err((tr("ws.io.is_dir").into(), String::new())),
        Some(7) => Err((tr("app.files.outside").into(), String::new())),
        Some(8) => {
            let raw = "not a regular file".to_owned();
            Err((tr_args("ws.io.other", &[("error", &raw)]), raw))
        }
        _ => {
            let raw = stderr(output);
            Err((reason(&raw), raw))
        }
    }
}

/// Saves `bytes` to a remote file of the workspace at `root`. Err is (plain reason, what the server said).
pub fn write(root: &Path, path: &Path, bytes: &[u8]) -> Result<Option<SystemTime>, (String, String)> {
    let t = target(path).map_err(|e| (e, String::new()))?;
    let base = remote::locate(root)
        .filter(|r| r.destination() == t.destination())
        .ok_or_else(|| (tr("app.files.outside").to_owned(), String::new()))?;
    let output = run(&t, &write_script(&base.path, &t.path), Some(bytes)).map_err(|e| (e.clone(), e))?;
    parse_write(&output)
}

fn mtimes_script(paths: &[String]) -> String {
    let mut script = MTIME.to_owned();
    for path in paths {
        script.push_str(&format!("m {} || echo -; ", sh_path(path)));
    }
    script
}

/// Modification times of files on one host, in order; None for a file that is gone.
pub fn mtimes(paths: &[PathBuf]) -> Result<Vec<Option<SystemTime>>, String> {
    let Some(first) = paths.first() else {
        return Ok(Vec::new());
    };
    let host = target(first)?;
    let remote: Vec<String> = paths
        .iter()
        .map(|p| {
            remote::locate(p)
                .filter(|t| t.destination() == host.destination())
                .map(|t| t.path)
                .ok_or_else(|| tr("app.files.outside").to_owned())
        })
        .collect::<Result<_, _>>()?;
    let output = run(&host, &mtimes_script(&remote), None)?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    Ok(remote.iter().map(|_| lines.next().and_then(seconds)).collect())
}

#[cfg(test)]
pub(crate) fn run_local(script: &str, input: Option<&[u8]>) -> Output {
    run_in("sh", script, input)
}

/// Runs a script in a given shell, for checking the scripts under the shells servers use as `sh`.
#[cfg(test)]
fn run_in(shell: &str, script: &str, input: Option<&[u8]>) -> Output {
    let mut command = Command::new(shell);
    command.args(["-c", script]);
    finish(command, input).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A temp folder holding files with hostile names.
    fn hostile_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("cozzle-rfs-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub dir")).unwrap();
        for file in ["a b.txt", "it's", "$(touch pwned)", "-rf", "new\nline", ".git", "`id`"] {
            std::fs::write(dir.join(file), file).unwrap();
        }
        dir
    }

    // The remote side is a POSIX host; these names cannot exist on a Windows disk.
    #[cfg(unix)]
    #[test]
    fn lists_hostile_names_without_running_them() {
        let dir = hostile_dir("list");
        let root = dir.to_str().unwrap().to_owned();
        let out = run_local(&list_script(&[root.clone(), format!("{root}/sub dir"), format!("{root}/gone")]), None);
        let lists = parse_listing(&out.stdout);
        assert_eq!(lists.len(), 3);
        let mut names = lists[0].clone();
        names.sort();
        assert_eq!(
            names,
            [
                ("$(touch pwned)".to_owned(), false),
                ("-rf".to_owned(), false),
                ("`id`".to_owned(), false),
                ("a b.txt".to_owned(), false),
                ("it's".to_owned(), false),
                ("sub dir".to_owned(), true),
            ]
        );
        assert!(lists[1].is_empty() && lists[2].is_empty());
        assert!(!dir.join("pwned").exists());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn listing_drops_names_that_leave_the_folder() {
        let out = b"./ok\0./../etc\0./a/b\0..\0/etc\0./x\ny\0/\0./f\0//\0";
        assert_eq!(
            parse_listing(out),
            [vec![("ok".to_owned(), true), ("f".to_owned(), false)]]
        );
    }

    // The remote side is a POSIX host; these names cannot exist on a Windows disk.
    #[cfg(unix)]
    #[test]
    fn reads_and_writes_atomically() {
        let dir = hostile_dir("rw");
        let file = dir.join("it's").to_str().unwrap().to_owned();
        let (text, mtime) = parse_read(&run_local(&read_script(&file), None)).unwrap();
        assert_eq!(text, "it's");
        assert!(mtime.is_some());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o751)).unwrap();
        }
        let root = dir.to_str().unwrap();
        let saved = parse_write(&run_local(&write_script(root, &file), Some(b"new $(x)\n"))).unwrap();
        assert!(saved.is_some());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new $(x)\n");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&file).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o751);
        }
        // No temp file is left behind, and a new file can be created.
        let leftovers = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains("cozzle-save"))
            .count();
        assert_eq!(leftovers, 0);
        let fresh = dir.join("-new file").to_str().unwrap().to_owned();
        parse_write(&run_local(&write_script(root, &fresh), Some(b"x"))).unwrap();
        assert_eq!(std::fs::read_to_string(&fresh).unwrap(), "x");
        // Without `mktemp` the temp file is made with a noclobber create.
        let no_mktemp = format!("mktemp() {{ return 1; }}; {}", write_script(root, &file));
        parse_write(&run_local(&no_mktemp, Some(b"y"))).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "y");
        // A write that fails after the temp file exists removes it and keeps the file.
        let failing = format!("cat() {{ return 1; }}; {}", write_script(root, &file));
        assert!(parse_write(&run_local(&failing, Some(b"z"))).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "y");
        let leftovers = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains("cozzle-save"))
            .count();
        assert_eq!(leftovers, 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn writes_only_inside_the_resolved_root() {
        use std::os::unix::fs::symlink;
        let dir = hostile_dir("link");
        let outside = std::env::temp_dir().join(format!("cozzle-rfs-out-{}", std::process::id()));
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret"), "keep").unwrap();
        symlink(outside.join("secret"), dir.join("to secret")).unwrap();
        symlink(&outside, dir.join("out dir")).unwrap();
        symlink(dir.join("a b.txt"), dir.join("inner $(x)")).unwrap();
        symlink(dir.join("nowhere"), dir.join("dangling")).unwrap();
        let root = dir.to_str().unwrap();
        // Servers' `sh` is often dash; check it too where it is installed.
        let shells = ["sh", "/bin/dash"];
        for shell in shells.iter().filter(|s| *s == &"sh" || Path::new(s).exists()) {
            let write = |name: &str| {
                let path = dir.join(name);
                let script = write_script(root, path.to_str().unwrap());
                parse_write(&run_in(shell, &script, Some(shell.as_bytes())))
            };
            let outside_err = Err((tr("app.files.outside").to_owned(), String::new()));
            // A link out of the root, a new file in a linked folder outside, and a link to nowhere.
            assert_eq!(write("to secret"), outside_err, "{shell}");
            assert_eq!(write("out dir/new.txt"), outside_err, "{shell}");
            assert!(write("dangling").is_err(), "{shell}");
            assert!(!dir.join("nowhere").exists());
            assert_eq!(std::fs::read_to_string(outside.join("secret")).unwrap(), "keep");
            assert!(!outside.join("new.txt").exists());
            // A link inside the root is written through and stays a link.
            write("inner $(x)").unwrap();
            assert_eq!(std::fs::read_to_string(dir.join("a b.txt")).unwrap(), *shell);
            assert!(std::fs::symlink_metadata(dir.join("inner $(x)")).unwrap().file_type().is_symlink());
        }
        // No temp file is left anywhere, refused or not.
        for folder in [&dir, &outside] {
            let leftovers = std::fs::read_dir(folder)
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().contains("cozzle-save"))
                .count();
            assert_eq!(leftovers, 0);
        }
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(outside);
    }

    // The remote side is a POSIX host; these names cannot exist on a Windows disk.
    #[cfg(unix)]
    #[test]
    fn read_errors_are_plain() {
        let dir = hostile_dir("err");
        let read = |p: &Path| parse_read(&run_local(&read_script(p.to_str().unwrap()), None));
        assert!(read(&dir.join("missing")).unwrap_err().contains(tr("ws.io.not_found")));
        assert!(read(&dir.join("sub dir")).unwrap_err().contains(tr("ws.io.is_dir")));
        std::fs::write(dir.join("bin"), [1u8, 0, 2]).unwrap();
        assert_eq!(read(&dir.join("bin")).unwrap_err(), tr("ws.file.not_text"));
        let big = dir.join("big");
        std::fs::write(&big, vec![b'a'; ws::MAX_VIEW_BYTES as usize + 1]).unwrap();
        assert!(read(&big).unwrap_err().contains("50.0"));
        let into_dir = parse_write(&run_local(&write_script(dir.to_str().unwrap(), dir.join("sub dir").to_str().unwrap()), Some(b"x")));
        assert!(into_dir.is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    // The remote side is a POSIX host; these names cannot exist on a Windows disk.
    #[cfg(unix)]
    #[test]
    fn reads_modification_times_in_order() {
        let dir = hostile_dir("mt");
        let paths = [
            dir.join("a b.txt").to_str().unwrap().to_owned(),
            dir.join("gone").to_str().unwrap().to_owned(),
            dir.join("new\nline").to_str().unwrap().to_owned(),
        ];
        let out = run_local(&mtimes_script(&paths), None);
        let text = String::from_utf8_lossy(&out.stdout);
        let lines: Vec<Option<SystemTime>> = text.lines().map(seconds).collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].is_some() && lines[1].is_none() && lines[2].is_some());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn reasons_from_server_errors() {
        assert_eq!(reason("cat: x: Permission denied"), tr("ws.io.permission"));
        assert_eq!(reason("No space left on device"), tr("ws.io.disk_full"));
        assert!(reason("weird").contains("weird"));
    }
}
