//! Whether a tab's own shell is in front, as opposed to a program that only looks like one. A process can
//! choose its name and arguments but not its place below the shell the tab started with.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

use gpui_cn::terminal::ForegroundProcess;

/// Tab id to the process its terminal started: the shell, or the `login` around it on macOS.
static ROOTS: Mutex<Option<HashMap<usize, u32>>> = Mutex::new(None);

pub fn set_root(tab: usize, pid: Option<u32>) {
    let mut roots = ROOTS.lock().unwrap_or_else(PoisonError::into_inner);
    let roots = roots.get_or_insert_with(HashMap::new);
    match pid {
        Some(pid) => roots.insert(tab, pid),
        None => roots.remove(&tab),
    };
}

/// Every tab with the process its terminal started. Tabs whose terminal runs inside the app are not among them.
#[cfg(windows)]
pub fn roots() -> Vec<(usize, u32)> {
    let roots = ROOTS.lock().unwrap_or_else(PoisonError::into_inner);
    roots.iter().flatten().map(|(tab, pid)| (*tab, *pid)).collect()
}

/// Whether the shell tab `tab` started with is in front, or a `cozzle` command run right from it. `front` can
/// be old, and a program can share the shell's process group, so the terminal is asked again. What is
/// unknown counts as no, so this is never true on Windows, which does not tell a program's arguments.
pub fn at_shell(tab: usize, front: &ForegroundProcess) -> bool {
    let root = ROOTS.lock().unwrap_or_else(PoisonError::into_inner).as_ref().and_then(|r| r.get(&tab).copied());
    root.is_some_and(|root| alone(front.pid()) && front_is_shell(front, root, process))
}

struct Process {
    parent: u32,
    name: String,
    argv: Vec<String>,
}

fn front_is_shell(front: &ForegroundProcess, root: u32, process: impl Fn(u32) -> Option<Process>) -> bool {
    let first_shell = |pid: u32| {
        process(root).is_some_and(|r| {
            if r.name == "login" { process(pid).is_some_and(|p| p.parent == root) } else { pid == root }
        })
    };
    if front.is_shell() {
        // `exec -a zsh agent` keeps the shell's process and shows its argument, but not its program.
        return first_shell(front.pid())
            && interactive(front.argv())
            && process(front.pid()).is_some_and(|p| crate::workspace::is_shell_name(&p.name));
    }
    matches!(front.name(), "cozzle" | "cozzle-cli")
        && process(front.pid()).is_some_and(|p| {
            first_shell(p.parent)
                && process(p.parent).is_some_and(|s| crate::workspace::is_shell_name(&s.name) && interactive(&s.argv))
        })
}

/// Whether a shell with these arguments reads commands from the user. Only known arguments count: the ones
/// cozzle starts shells with, and the plain interactive and login options.
pub fn interactive(argv: &[String]) -> bool {
    let Some((_, mut rest)) = argv.split_first() else {
        return false;
    };
    if let [before @ .., execute, module] = rest
        && execute == "--execute"
        && module == "use ghostty *"
    {
        rest = before;
    }
    rest.iter().all(|a| matches!(a.as_str(), "-i" | "-l" | "-il" | "-li" | "--interactive" | "--login" | "--posix"))
}

fn alone(pid: u32) -> bool {
    (cfg!(test) && pid == std::process::id()) || crate::process_info::alone_in_front(pid)
}

fn process(pid: u32) -> Option<Process> {
    // The test process stands in for a tab's shell (`AppWindow::at_prompt`).
    #[cfg(test)]
    if pid == std::process::id() {
        return Some(Process { parent: 1, name: "zsh".into(), argv: vec!["-zsh".into()] });
    }
    let id = i32::try_from(pid).ok()?;
    let (name, argv, _) = crate::process_info::describe(id)?;
    Some(Process { parent: crate::process_info::parent(id)?, name, argv })
}

#[cfg(test)]
mod tests {
    use super::{ForegroundProcess, Process, at_shell, front_is_shell, interactive, set_root};

    fn words(argv: &[&str]) -> Vec<String> {
        argv.iter().map(|a| (*a).to_owned()).collect()
    }

    fn shell(pid: u32) -> ForegroundProcess {
        ForegroundProcess::new(pid, "zsh").with_shell(true).with_argv(["-zsh"])
    }

    #[test]
    fn only_a_shell_that_reads_from_the_user_is_interactive() {
        for argv in
            [&["-zsh"][..], &["zsh", "-i", "-l"], &["bash", "--posix"], &["nu", "--login", "--execute", "use ghostty *"]]
        {
            assert!(interactive(&words(argv)), "{argv:?}");
        }
        for argv in [
            &[][..],
            &["zsh", "./agent"],
            &["zsh", "-c", "claude"],
            &["bash", "--rcfile=agent"],
            &["bash", "--rcfile", "agent"],
            &["bash", "--init-file=agent"],
            &["bash", "-s"],
            &["bash", "-is"],
            &["nu", "--execute", "claude"],
            &["nu", "--execute"],
        ] {
            assert!(!interactive(&words(argv)), "{argv:?}");
        }
    }

    #[test]
    fn only_the_tabs_own_shell_and_cozzle_run_from_it_count() {
        let table = |login: bool| {
            move |pid: u32| {
                let (parent, name, argv): (u32, &str, &[&str]) = match pid {
                    10 if login => (1, "login", &["login"]),
                    10 => (1, "zsh", &["zsh"]),
                    11 => (10, "zsh", &["-zsh"]),
                    12 => (11, "zsh", &["zsh"]),
                    20 => (10, "cozzle", &["cozzle"]),
                    21 => (11, "cozzle", &["cozzle"]),
                    22 => (12, "cozzle", &["cozzle"]),
                    _ => return None,
                };
                Some(Process { parent, name: name.to_owned(), argv: words(argv) })
            }
        };
        let cozzle = |pid| ForegroundProcess::new(pid, "cozzle").with_shell(false).with_argv(["cozzle"]);
        for (front, login, expected) in [
            (shell(10), false, true),
            (shell(11), false, false),
            (shell(11), true, true),
            (shell(12), true, false),
            (cozzle(20), false, true),
            (cozzle(21), false, false),
            (cozzle(21), true, true),
            (cozzle(22), true, false),
            (cozzle(99), true, false),
            (ForegroundProcess::new(10, "zsh").with_shell(true), false, false),
            (ForegroundProcess::new(10, "claude").with_shell(false).with_argv(["claude"]), false, false),
        ] {
            assert_eq!(front_is_shell(&front, 10, table(login)), expected, "{front:?} login {login}");
        }
        assert!(!front_is_shell(&shell(10), 10, |_| None), "an unknown process is not the shell");
        let renamed = |_| Some(Process { parent: 1, name: "claude".into(), argv: words(&["zsh"]) });
        assert!(!front_is_shell(&shell(10), 10, renamed), "`exec -a zsh claude`");
        // `exec agent` takes the shell's place; a `cozzle` below it is no command of the user.
        let taken = |pid| {
            Some(Process { parent: if pid == 20 { 10 } else { 1 }, name: "claude".into(), argv: words(&["claude"]) })
        };
        assert!(!front_is_shell(&cozzle(20), 10, taken));
    }

    #[test]
    fn a_tab_without_a_known_shell_is_not_at_it() {
        let (tab, me) = (91_001, std::process::id());
        assert!(!at_shell(tab, &shell(me)));
        set_root(tab, Some(me));
        assert!(at_shell(tab, &shell(me)) && !at_shell(tab, &shell(me + 1)));
        set_root(tab, None);
        assert!(!at_shell(tab, &shell(me)));
    }
}
