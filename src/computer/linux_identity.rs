//! Who a running program is on Linux, by what the user cannot change: Linux has no signatures, so only a program file
//! that the administrator alone can write says which app it is.

use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::linux_grant::is_only_of_the_system;
use super::linux_rules::{self as names, MenuEntry, Stat, file_name};
use super::rules::{App, Process, Traits, plain_line};

/// Where the system keeps its menu. Never the user's own folder: anybody could write a name there.
const MENUS: [&str; 3] = ["/usr/share/applications", "/usr/local/share/applications", "/var/lib/snapd/desktop/applications"];

fn stat(pid: i32) -> Option<Stat> {
    Stat::parse(&String::from_utf8_lossy(&std::fs::read(format!("/proc/{pid}/stat")).ok()?))
}

/// When the process started, in clock ticks.
pub fn started(pid: i32) -> Option<u64> {
    stat(pid).map(|stat| stat.started)
}

/// The program file of a process. None: Linux does not tell, or another file lies there now or in this view of the
/// disk, as in a container.
fn program(pid: i32) -> Option<PathBuf> {
    let link = format!("/proc/{pid}/exe");
    let path = std::fs::read_link(&link).ok()?;
    let (runs, lies) = (std::fs::metadata(&link).ok()?, std::fs::symlink_metadata(&path).ok()?);
    (runs.is_file() && (runs.dev(), runs.ino()) == (lies.dev(), lies.ino())).then_some(path)
}

/// The id of an app: the file name of its program, which lies where only the administrator writes.
fn id_of(program: &Path) -> String {
    file_name(&program.to_string_lossy()).to_owned()
}

/// Whether the process is still the one `identify` saw. It can become another program without a new number or start.
pub fn is_same(app: &App) -> bool {
    let is_its_program = |path: PathBuf| id_of(&path) == app.id && is_only_of_the_system(&path);
    started(app.pid) == Some(app.started) && program(app.pid).is_some_and(is_its_program)
}

/// The entries of the system's menu that start `program`, plain ones first.
fn entries_of(program: &Path) -> Vec<MenuEntry> {
    let own = id_of(program);
    let is_own = |entry: &MenuEntry| {
        let started = Path::new(&entry.program);
        file_name(&entry.program) == own || (started.is_absolute() && started.canonicalize().is_ok_and(|path| path == program))
    };
    let files = MENUS.iter().filter_map(|folder| std::fs::read_dir(folder).ok()).flatten().flatten().map(|file| file.path());
    let texts = files.filter(|file| file.extension().is_some_and(|e| e == "desktop")).filter_map(|file| std::fs::read_to_string(file).ok());
    let mut found: Vec<MenuEntry> = texts.filter_map(|text| MenuEntry::parse(&text)).filter(is_own).collect();
    found.sort_by_key(|entry| entry.is_hidden);
    found
}

/// The installed package that the file belongs to, from the first package manager that is there.
fn package_of(program: &Path) -> Option<String> {
    const MANAGERS: [(&str, &[&str]); 3] = [
        ("/usr/bin/dpkg-query", &["--search", "--"]),
        ("/usr/bin/rpm", &["--query", "--queryformat", "%{NAME}\\n", "--file", "--"]),
        ("/usr/bin/pacman", &["--query", "--quiet", "--owns", "--"]),
    ];
    let path = program.to_str()?;
    // `dpkg-query` takes a pattern.
    if path.contains(['*', '?', '[', '\\']) {
        return None;
    }
    MANAGERS.iter().filter(|(tool, _)| is_only_of_the_system(Path::new(tool))).find_map(|(tool, args)| {
        let said = crate::background::command(tool)
            .args(*args)
            .arg(path)
            .env_clear()
            .env("LC_ALL", "C")
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&said.stdout).into_owned();
        // "name:amd64: /usr/bin/name", or the name alone.
        let name = text.lines().next()?.split([':', ',']).next()?.trim().to_owned();
        (said.status.success() && !name.is_empty() && !name.contains(char::is_whitespace)).then_some(name)
    })
}

/// The names a running app goes by, to find it. Reads nothing of the app itself.
pub fn names_of(pid: i32) -> Vec<String> {
    let Some(program) = program(pid) else { return Vec::new() };
    let mut out: Vec<String> = entries_of(&program).into_iter().flat_map(|entry| entry.names).collect();
    out.push(id_of(&program));
    out
}

/// A running app as `rules` judges it.
pub fn identify(pid: i32) -> Option<App> {
    let started = started(pid)?;
    let Some(program) = program(pid) else {
        // Another user's, or a file that is gone: nothing says what it is.
        let name = plain_line(&stat(pid)?.name, 60);
        return Some(App { pid, started, id: name.clone(), name, traits: Traits::default() });
    };
    let id = id_of(&program);
    let entries = entries_of(&program);
    let package = package_of(&program);
    let is_fixed = is_only_of_the_system(&program);
    let all_names = [Some(&id), package.as_ref()].into_iter().flatten().chain(entries.iter().flat_map(|entry| &entry.names));
    let is_refused = all_names.map(String::as_str).any(names::is_refused) || entries.iter().any(|entry| entry.is_refused);
    let traits = Traits {
        is_identified: is_fixed && !names::is_stand_in(&id),
        is_browser: entries.iter().any(|entry| entry.is_browser),
        is_refused,
        is_vouched: is_fixed && package.is_some(),
        ..Traits::default()
    };
    let name = plain_line(entries.first().and_then(|entry| entry.names.first()).unwrap_or(&id), 60);
    // The same process as at the start of this look.
    let app = App { pid, started, id, name, traits };
    (self::started(pid) == Some(started)).then_some(app)
}

/// Every process, as `rules::runs_terminal` judges them for `app`.
pub fn processes(app: i32) -> Vec<Process> {
    let uptime = std::fs::read_to_string("/proc/uptime").ok();
    let uptime: Option<f64> = uptime.and_then(|text| text.split_whitespace().next()?.parse().ok());
    // SAFETY: asks for a number.
    let ticks = unsafe { libc::sysconf(libc::_SC_CLK_TCK) }.max(1) as f64;
    let group = |pid: i32| {
        let text = std::fs::read_to_string(format!("/proc/{pid}/cgroup")).ok()?;
        names::app_scope(&text).map(str::to_owned)
    };
    let own = group(app);
    let read = |pid: i32| -> Option<Process> {
        let stat = stat(pid)?;
        let age = uptime.map(|now| now - stat.started as f64 / ticks).and_then(|age| Duration::try_from_secs_f64(age).ok());
        // The name of the file: a process can give itself any other.
        let file = std::fs::read_link(format!("/proc/{pid}/exe")).ok().map(|path| id_of(&path));
        let name = file.map(|file| file.trim_end_matches(" (deleted)").to_owned()).unwrap_or(stat.name);
        let responsible = if own.is_some() && group(pid) == own { app } else { pid };
        Some(Process { pid, parent: stat.parent, responsible, terminal: stat.terminal, age, name: Some(name) })
    };
    let entries = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    entries.filter_map(|entry| entry.file_name().to_str()?.parse().ok()).filter_map(read).collect()
}

#[cfg(test)]
mod tests {
    use std::process::{Child, Command, Stdio};
    use std::time::Instant;

    use super::super::rules::{Level, Refusal, check, runs_terminal};
    use super::*;

    fn me() -> i32 {
        i32::try_from(std::process::id()).unwrap()
    }

    /// A program that waits for input that never comes. None: it is not installed.
    fn waits(program: &Path) -> Option<Child> {
        let mut child = Command::new(program).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().ok()?;
        let until = Instant::now() + Duration::from_secs(60);
        // Until then the process is still a copy of this one.
        while program_name(&child).is_none_or(|name| name == id_of(&std::env::current_exe().unwrap())) && Instant::now() < until {
            assert!(child.try_wait().unwrap().is_none(), "{} ended", program.display());
            std::thread::sleep(Duration::from_millis(5));
        }
        Some(child)
    }

    fn program_name(child: &Child) -> Option<String> {
        program(child.id().cast_signed()).map(|path| id_of(&path))
    }

    fn end(mut child: Child) {
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn a_program_the_user_can_change_is_refused() {
        // This test program lies in a folder of the user.
        let app = identify(me()).expect("runs");
        assert!(!app.traits.is_identified && !app.traits.is_vouched);
        assert!(!is_same(&app), "nothing says that it stays what it is");
        // A copy of a program of the system, under its name.
        let folder = std::env::temp_dir().join(format!("cozzle-identity-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let copy = folder.join("tee");
        std::fs::copy(Path::new("/usr/bin/tee").canonicalize().unwrap(), &copy).unwrap();
        let child = waits(&copy).unwrap();
        let app = identify(child.id().cast_signed()).unwrap();
        assert_eq!((app.id.as_str(), check(&app, Level::See)), ("tee", Err(Refusal::Unidentified)));
        // Another file in its place.
        std::fs::remove_file(&copy).unwrap();
        std::fs::write(&copy, "").unwrap();
        assert_eq!(program(app.pid), None);
        end(child);
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(identify(-1).is_none() && started(-1).is_none());
    }

    #[test]
    fn a_program_of_a_package_comes_from_the_system() {
        let child = waits(Path::new("/usr/bin/tee")).unwrap();
        let app = identify(child.id().cast_signed()).unwrap();
        assert!(app.traits.is_identified && is_same(&app));
        assert!(!is_same(&App { id: "cat".into(), ..app.clone() }), "it became another program");
        assert!(!is_same(&App { started: app.started + 1, ..app.clone() }));
        let has_manager = ["dpkg-query", "rpm", "pacman"].iter().any(|tool| Path::new("/usr/bin").join(tool).exists());
        assert_eq!(app.traits.is_vouched, has_manager);
        assert_eq!(package_of(Path::new("/usr/bin/cozzle-is-not-there")), None);
        assert_eq!(package_of(Path::new("/usr/bin/t*e")), None, "a pattern");
        end(child);
    }

    #[test]
    fn a_program_that_runs_others_says_nothing() {
        let Some(child) = waits(Path::new("/usr/bin/python3")) else { return };
        let app = identify(child.id().cast_signed()).unwrap();
        assert!(!app.traits.is_identified && check(&app, Level::See).is_err(), "{}", app.id);
        end(child);
    }

    /// The test as the app.
    #[test]
    fn a_shell_that_opens_later_is_seen() {
        assert!(processes(me()).iter().any(|p| p.pid == me()));
        let shell = waits(Path::new("/bin/sh")).unwrap();
        let pid = shell.id().cast_signed();
        let of_shell = |all: &[Process]| all.iter().find(|p| p.pid == pid).cloned().expect("runs");
        assert_eq!(of_shell(&processes(me())).parent, me());
        let until = Instant::now() + Duration::from_secs(60);
        while !runs_terminal(me(), &processes(me())) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(runs_terminal(me(), &processes(me())));
        assert!(of_shell(&processes(me())).age.is_some_and(|age| age >= Duration::from_secs(1)));
        end(shell);
        assert!(runs_terminal(-1, &processes(-1)), "an app that is not there");
    }
}
