use std::path::{Path, PathBuf};

use super::super::Places;
use super::{Tools, can_match, powershell_stays_inside, stays_inside};

fn names_removal(text: &str) -> bool {
    crate::agent_mode::names_removal(text, false)
}

fn git_top(dir: &Path) -> Option<PathBuf> {
    let out = std::process::Command::new("git").arg("-C").arg(dir).args(["rev-parse", "--show-toplevel"]).output().ok()?;
    let top = String::from_utf8(out.stdout).ok().filter(|_| out.status.success())?;
    PathBuf::from(top.trim_end()).canonicalize().ok()
}

fn allowed(command: &str, places: &Places, on_windows: bool) -> bool {
    stays_inside(command, places, &Tools { names_removal: &names_removal, git_top: &git_top }, on_windows)
}

#[test]
fn a_name_that_can_match_a_pattern_does() {
    for (pattern, name, expected) in [
        ("*.pyc", "a.pyc", true),
        ("*.pyc", "A.PYC", true),
        ("*.pyc", "a.py", false),
        ("a*c", "abc", true),
        ("a?c", "ac", true),
        ("dist", "dist", true),
        ("dist", "dists", false),
        ("*", ".git", true),
        ("[ab]", "z", true),
        ("é*", "z", true),
    ] {
        assert_eq!(can_match(pattern, name), expected, "{pattern} {name}");
    }
}

/// On Windows the shell of Git runs `rm`, and PowerShell its own names. Runs on every system: the rules are the same.
#[test]
fn on_windows_only_plain_removals_without_links_are_allowed() {
    let root = std::env::temp_dir().join(format!("cozzle-removal-windows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for dir in ["home/work/.git", "home/work/dist/assets", "home/work/sub/deep", "home/work/a b", "home/out/x"] {
        std::fs::create_dir_all(root.join(dir)).expect("the temp folder is writable");
    }
    std::fs::write(root.join("home/work/a.log"), "").expect("writes");
    let home = root.join("home").canonicalize().expect("it is there");
    let work = home.join("work");
    let places = Places::new(&work, std::slice::from_ref(&work), &home).expect("places");
    for command in ["rm -rf dist", "cd ./sub && rm -rf deep", "D=dist; rm -rf \"$D\"", "rm -rf dist && npm run build"] {
        assert!(allowed(command, &places, true), "{command}");
    }
    for command in [
        "rm -rf /c/dist", "rm -rf *.log", "rm -rf C:/dist", r"rm -rf sub\deep", "find dist -delete", "git clean -fd", "unlink a.log",
        "rm -rf ../out", "rm -rf .git", "cd /c/work && rm -rf dist", "cmd /c del dist", "rm -rf dist; rm a.log",
    ] {
        assert!(!allowed(command, &places, true), "{command}");
    }

    for command in [
        "Remove-Item dist",
        "Remove-Item -Recurse -Force dist",
        "remove-item -recurse -force -path dist",
        "Remove-Item -LiteralPath 'a b' -Recurse",
        r"Remove-Item .\dist\assets -Recurse -ErrorAction SilentlyContinue",
        "del a.log",
        r"rd -r sub\deep",
        "ri dist;",
        "cd sub; del deep",
        "Remove-Item not-there",
    ] {
        assert!(powershell_stays_inside(command, &places), "{command}");
    }
    for command in [
        "Get-ChildItem",
        "ri dist; rm a.log",
        "ri dist; cd sub",
        "mkdir x; rm a.log",
        r"Remove-Item ..\out",
        "Remove-Item .",
        "Remove-Item ..",
        "Remove-Item .git",
        r"Remove-Item .GIT\refs",
        "Remove-Item sub.",
        "Remove-Item 'dist '",
        "Remove-Item ...",
        "Remove-Item *",
        "Remove-Item *.log",
        "Remove-Item [a-z].log",
        "Remove-Item dist, a.log",
        "Remove-Item dist a.log",
        "Remove-Item $x",
        "Remove-Item \"$x\"",
        "Remove-Item (Get-Item dist)",
        "Remove-Item @x",
        "Remove-Item dist`",
        r"Remove-Item \out",
        "Remove-Item /out",
        "Remove-Item C:out",
        "Remove-Item Env:PATH",
        r"Remove-Item HKLM:\Software",
        "Remove-Item a.log:stream",
        r"Remove-Item \\server\share",
        "Remove-Item SUB~1",
        "Remove-Item ~",
        "Remove-Item",
        "Remove-Item -Recurse",
        "Remove-Item dist -Include x",
        "Remove-Item dist -Confirm:$false",
        "Remove-Item dist | Out-Null",
        "Remove-Item dist && ls",
        "Remove-Item dist > x",
        "ls; Remove-Item dist",
        "Remove-Item dist; Get-Date",
        "$d = 'dist'; Remove-Item $d",
        r"cd ..\out; Remove-Item x",
        r"cd sub; Remove-Item ..\dist",
        r"Remove-Item sub\..\dist",
        "cd dist sub; del a.log",
        "rd /s /q dist",
        "cmd /c rd dist",
        "& Remove-Item dist",
        "'Remove-Item' dist",
        "Remove-Item 'dist'x",
        "Clear-Content a.log; del a.log",
        "[IO.File]::Delete('a.log')",
        "del # x",
    ] {
        assert!(!powershell_stays_inside(command, &places), "{command}");
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(home.join("out"), work.join("dist/link")).expect("links");
        assert!(!powershell_stays_inside("del dist", &places) && !allowed("rm -rf dist", &places, true), "a link in it");
        assert!(powershell_stays_inside("del a.log", &places));
    }
    std::fs::remove_dir_all(&root).expect("the test wrote it");
}

#[cfg(unix)]
mod in_a_shell {
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    use super::super::super::Places;
    use super::super::super::tests::{Dice, Tree, shells};
    use super::allowed;

    /// A command that would change files: its name, the folder it ran in and its arguments.
    type Call = (String, (PathBuf, Vec<String>));

    fn wide_tree(name: &str) -> Tree {
        let tree = Tree::new(name);
        let work = tree.home().join("work");
        // A real repository, so that Git answers as it does for the user. Nothing in it is ever cleaned: the oracle only
        // asks what Git would do.
        std::fs::remove_dir_all(work.join(".git")).expect("the test's own");
        std::fs::remove_dir_all(work.join("nested/.git")).expect("the test's own");
        for dir in [work.clone(), work.join("nested")] {
            git(&dir, &["init", "-q"]);
        }
        for (file, text) in [("work/.gitignore", "logs\n.env\n"), ("work/.env", "x"), ("work/sub/a.pyc", ""), ("out/a.pyc", "")] {
            std::fs::write(tree.home().join(file), text).expect("writes");
        }
        tree
    }

    fn git(dir: &std::path::Path, args: &[&str]) -> String {
        let mut command = Command::new("git");
        command.arg("-C").arg(dir).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_SYSTEM", "/dev/null");
        let out = command.stderr(Stdio::null()).output().expect("git starts");
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    fn allows(tree: &Tree, command: &str) -> bool {
        let home = tree.home();
        let folders = [home.join("work"), home.join("more")];
        let places = Places::new(&home.join("work"), &folders, &home).expect("places");
        allowed(&tree.written_out(command), &places, false)
    }

    /// Runs each of `commands` in `shell`. Nothing is changed: whatever changes files only writes down what it got, and
    /// no program of the system is found.
    fn run_all(tree: &Tree, (shell, options): (&str, &str), commands: &[&str]) -> Vec<Vec<Call>> {
        let log = tree.home().join("log");
        let _ = std::fs::remove_file(&log);
        let note = r#"note() { { printf '\001'; pwd -P; for a in "$@"; do printf '\002%s' "$a"; done; } >>"$LOG"; }"#;
        let mut script = format!("{note}\nls() {{ true; }}\nnpm() {{ true; }}\n");
        for name in ["rm", "rmdir", "unlink", "find", "git", "mkdir", "touch", "ln", "mv", "cp"] {
            script += &format!("{name}() {{ note {name} \"$@\"; }}\n");
        }
        // `wait`, or a command after `&` writes into the lines of the next one.
        script += &format!("{options}\n{}", r#"for c in "$@"; do printf '\003' >>"$LOG"; (eval "$c"; wait); done"#);
        Command::new(shell)
            .args(if shell.ends_with("zsh") { &["-f", "-c"][..] } else { &["-c"] })
            .args([script.as_str(), "shell"])
            .args(commands.iter().map(|command| tree.written_out(command)))
            .current_dir(tree.home().join("work"))
            .env_clear()
            .envs([("PATH", "/nonexistent"), ("LANG", "en_US.UTF-8")])
            .envs([("LOG", log.clone()), ("HOME", tree.home()), ("CDPATH", tree.home().join("out"))])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("the shell starts");
        // Some shells cut a letter such as `é` in two.
        let log = String::from_utf8_lossy(&std::fs::read(&log).unwrap_or_default()).into_owned();
        let call = |call: &str| {
            let mut words = call.split('\u{2}').map(str::to_owned);
            let folder = PathBuf::from(words.next().expect("the folder").trim_end_matches('\n'));
            (words.next().expect("the name"), (folder, words.collect()))
        };
        let runs: Vec<_> = log.split('\u{3}').skip(1).map(|run| run.split('\u{1}').skip(1).map(call).collect()).collect();
        assert_eq!(runs.len(), commands.len(), "{shell} ran all of them");
        runs
    }

    /// What a call would remove and must not. `find` and `git` are asked themselves, without the part that removes.
    fn escapes(tree: &Tree, (name, (cwd, args)): &Call) -> Option<String> {
        let listed: Vec<String> = match name.as_str() {
            "find" => {
                let args = args.iter().map(|arg| if arg == "-delete" { "-print" } else { arg.as_str() });
                let out = Command::new("/usr/bin/find").args(args).current_dir(cwd).output().expect("find starts");
                String::from_utf8_lossy(&out.stdout).lines().map(str::to_owned).collect()
            }
            "git" if args.first().is_some_and(|arg| arg == "clean") => {
                let mut dry = vec!["clean", "-n"];
                dry.extend(args[1..].iter().map(String::as_str));
                let would = git(cwd, &dry);
                would.lines().filter_map(|line| line.strip_prefix("Would remove ")).map(str::to_owned).collect()
            }
            "git" => return None,
            _ => return tree.escapes(&(cwd.clone(), args.clone())),
        };
        let is_ignored = |path: &String| name == "git" && (path.contains(".env") || path.contains("logs"));
        // One at a time, as `rm` would get them.
        listed.into_iter().find(|path| {
            let path = path.trim_end_matches('/');
            is_ignored(&path.to_owned()) || tree.escapes(&(cwd.clone(), vec!["--".into(), path.into()])).is_some()
        })
    }

    fn is_removal((name, (_, args)): &Call) -> bool {
        match name.as_str() {
            "git" => args.first().is_some_and(|arg| arg == "clean"),
            // With any other word, `find` only prints or fails.
            "find" => args.iter().any(|arg| arg == "-delete" || arg.starts_with("-exec") || arg.starts_with("-ok")),
            name => ["rm", "rmdir", "unlink"].contains(&name),
        }
    }

    /// What is wrong with the calls of one command. `escapes` looks at the files as they are, which says something only
    /// about the first call. So a removal has to be the first, and the only one.
    fn wrong(calls: &[Call], escapes: impl FnOnce(&Call) -> Option<String>) -> Option<String> {
        let (first, rest) = calls.split_first()?;
        if let Some(late) = rest.iter().find(|call| is_removal(call)) {
            return Some(format!("{late:?} after {first:?}"));
        }
        if is_removal(first) { escapes(first) } else { None }
    }

    #[test]
    fn a_wider_removal_inside_is_allowed() {
        let tree = wide_tree("wide-inside");
        let commands = [
            "cd ./sub && rm -rf deep && npm run build",
            "cd ./sub; rm -rf deep; mkdir deep",
            "cd ./sub && ls && cd ROOT/work && rm -rf dist",
            "echo 'Cleaning (all)...' && rm -rf dist",
            "[ -d dist ] && rm -rf dist",
            "test -f a.log && rm a.log || true",
            "pwd\nrm -rf dist\nln -s sub dist",
            "D=dist && rm -rf \"./${D}\"/assets || echo 'é'",
            "D=dist; rm -rf \"$D\"",
            "OUT_DIR=dist && rm -rf \"$OUT_DIR\"/assets ${OUT_DIR}/x",
            "dir=ROOT/work/dist\nrm -rf $dir/*",
            "unlink a.log",
            "unlink -- away",
            "find dist -delete",
            "find . -name '*.pyc' -delete",
            "find ./sub dist -type f -name \"*.pyc\" -mtime +7 -delete && echo ok",
            "find . -name '*.pyc' -not -path './vendor/*' -delete",
            "cd ./sub && find . -iname '*.PYC' -delete",
            "git clean -fd dist",
            "git clean -f -d -q",
            "git clean --force -d -- sub/deep dist",
            "cd ./sub && git clean -fd",
            "git clean -n",
            "rm -rf dist && git status | cat",
            "[ -d dist ] && rm -rf dist; echo $?",
        ];
        for command in commands {
            assert!(allows(&tree, command), "{command}");
        }
        for shell in shells() {
            for (command, calls) in commands.iter().zip(run_all(&tree, shell, &commands)) {
                assert!(calls.first().is_some_and(is_removal), "{shell:?} {command}");
                assert_eq!(wrong(&calls, |call| escapes(&tree, call)), None, "{shell:?} {command}");
            }
        }
    }

    #[test]
    fn every_other_wider_command_asks() {
        let tree = wide_tree("wide-outside");
        for command in [
            "",
            "ls",
            // Something changes files before the removal, also when that is a removal.
            "rm -rf dist && rm -rf sub/deep",
            "rm -rf dist; rm a.log",
            "rm lnk && mkdir lnk && rm -rf lnk/../../x",
            "rm lnk && mkdir lnk && cd ./lnk && rm -rf ../../x",
            "rm .gitignore && git clean -fd",
            "git clean -fd; git clean -fd",
            "mkdir -p tmp && rm -rf dist",
            "touch x && rm -rf dist",
            "mv sub x; rm -rf dist",
            "rm -rf dist && rm -rf ../out",
            "rm -rf dist; rm -rf ..",
            "npm run clean && rm -rf dist",
            "ln -s ../out x && rm -rf x/y",
            "git checkout x && rm -rf dist",
            "printf -v D x && rm -rf dist",
            "set -- .. && rm -rf dist",
            "export D=dist && rm -rf dist",
            "echo x > a; rm -rf dist",
            "ls | cat; rm -rf dist",
            "ls & rm -rf dist",
            "rm -rf dist | cat",
            "rm -rf dist &",
            "(rm -rf dist)",
            "if [ -d dist ]; then rm -rf dist; fi",
            "for d in dist; do rm -rf dist; done",
            "[ -d dist ] && cd ./sub; rm -rf ../dist",
            "[ -d x ] || cd ./sub && rm -rf ../dist; rm -rf ../dist",
            "cd ./sub; rm -rf ../dist",
            "cd sub && rm -rf deep",
            "cd ./away && rm -rf x",
            "[ dist = dist ] && rm -rf dist",
            "[ -n x ] && rm -rf dist",
            "test -d $(x) && rm -rf dist",
            // Variables.
            "rm -rf \"$D\"",
            "rm -rf \"$D\"/x",
            "D=..; rm -rf \"$D\"",
            "D=/; rm -rf \"$D\"",
            "D=../out; rm -rf $D/x",
            "D=; rm -rf dist$D",
            "D=$(pwd); rm -rf \"$D\"",
            "D=$HOME; rm -rf \"$D\"/dist",
            "D=dist rm -rf \"$D\"",
            "D=dist; rm -rf \"$E\"",
            "D=dist; rm -rf \"${D:-/}\"",
            "D=dist; rm -rf \"$D[1]\"",
            "D=dist; rm -rf $D:h",
            "D=dist; rm -rf \"${D%t}\"",
            "D='a b'; rm -rf $D",
            "D=*; rm -rf $D",
            "D=dist; D=../out; rm -rf $D",
            "[ -d x ] && D=dist; rm -rf ./$D",
            "true || D=dist && rm -rf \"$D\"/x",
            "true || cd ./sub && rm -rf ../dist",
            "ls || cd ./sub && rm -rf deep",
            "true || D=dist; rm -rf ./$D",
            "HOME=dist; rm -rf \"$HOME\"",
            "path=dist; rm -rf \"$path\"",
            "PATH=dist; rm -rf \"$PATH\"",
            "IFS=x; rm -rf dist",
            "CDPATH=x; rm -rf dist",
            "GIT_DIR=x; rm -rf dist",
            "status=dist; rm -rf \"$status\"",
            "D+=x; rm -rf dist",
            "D=dist; rm -rf '$D'",
            "D=dist; rm -rf \"\\$D\"",
            // Some shells take the letter as a part of the name.
            "D=dist; rm -rf sub/$Dé",
            "D=dist; rm -rf ./sub/../$Dé",
            "D=dist; rm -rf \"sub/$D한\"",
            "D=dist; find . -name \"*$Dé\" -delete",
            "Dé=dist; rm -rf sub/$Dé",
            // A variable that hides a second removal.
            "T=rm; rm -rf dist; $T -rf ../backups",
            "T=rm && rm -rf dist && ${T} -rf ../backups",
            "D=clean; rm -rf dist; git $D -fdx ../backups",
            "F=-delete; rm -rf dist; find ../backups -type f $F",
            "true && T=rm; rm -rf dist; \"$T\" -rf ../backups",
            "T=/bin/rm; rm -rf dist; ~T -rf ../backups",
            "rm -rf dist; D=clean; git $D -fdx ../backups",
            "ls; rm -rf dist; T=r; ${T}m -rf ../out",
            "git clean -fd && export F=-delete && find ../out $F",
            "unlink a.log; for T in r; do ${T}m -rf ../out; done",
            "find dist -delete; . ./x.sh",
            "ls; rm -rf dist; r{m,} -rf ../out",
            // `unlink`.
            "unlink",
            "unlink a.log b.log",
            "unlink ../out/f",
            "unlink *.log",
            "unlink -x",
            // `find`.
            "find -delete",
            "find . -delete",
            "find . -type f -delete",
            "find . -name '*' -delete",
            "find . -name 'HEAD' -delete",
            "find . -name '*.lock' -delete",
            "find . -name 'MERGE_*' -delete",
            "find . -name 'tmp_*' -delete",
            "find . -name '*.pack' -delete",
            "find . -name '.git' -delete",
            "find . -name 'nested' -delete",
            // zsh takes the last part of the value.
            "D=x/nested; find . -name \"$D:t\" -delete",
            "find . -name '[a-z]*' -delete",
            "find . -name *.pyc -delete",
            "find . -name *'.pyc' -delete",
            "find .. -name '*.pyc' -delete",
            "find ../out -name '*.pyc' -delete",
            "find / -name '*.pyc' -delete",
            "find away -name '*.pyc' -delete",
            "find away/ -name '*.pyc' -delete",
            "find dist ../out -delete",
            "find dist -type f ../out -delete",
            "find dist -name x ../out -delete",
            "find dist -delete ../out",
            "find dist -delete -name x",
            "find dist -name x -o -delete",
            "find -L dist -delete",
            "find dist -follow -delete",
            "find dist -exec rm {} +",
            "find dist -type f -exec rm {} \\; -delete",
            "find dist -newer x -delete",
            "find dist -maxdepth ../out -delete",
            "find $D -name x -delete",
            "find d* -delete",
            "find nested -delete",
            "find dist -print",
            "find dist | xargs rm",
            // `git clean`.
            "git clean -fdx",
            "git clean -fdX",
            "git clean -x -f",
            "git clean -ffd",
            "git clean -f -f -d",
            "git clean -f --force",
            "git clean -fdi",
            "git clean -fd -e x",
            "git clean -fd ../out",
            "git clean -fd sub/../..",
            "git clean -fd ROOT/out",
            "git clean -fd '*'",
            "git clean -fd ':(top)'",
            "git -C ../out clean -fd",
            "git -c x=y clean -fd",
            "cd .. && git clean -fd",
            "cd ROOT/more && git clean -fd",
            "git clean -fd $D",
            "git clean -fd | cat",
            "git add . && git clean -fd",
        ] {
            assert!(!allows(&tree, command), "{command}");
        }
        // `find` removes the link itself, which is outside.
        std::os::unix::fs::symlink(tree.home().join("work/dist"), tree.home().join("out/in")).expect("links");
        assert!(!allows(&tree, "find ../out/in -delete"));
        // The settings of the repository name another folder, so Git would clean that one.
        git(&tree.home().join("work"), &["config", "core.worktree", tree.home().join("out").to_str().expect("UTF-8")]);
        assert!(!allows(&tree, "git clean -fd") && allows(&tree, "unlink a.log"));
        // Nobody knows which repository Git would use.
        let work = tree.home().join("work");
        let places = Places::new(&work, std::slice::from_ref(&work), &tree.home()).expect("places");
        let tools = super::Tools { names_removal: &super::names_removal, git_top: &|_| None };
        assert!(!super::stays_inside("git clean -fd", &places, &tools, false));
    }

    /// More entries than anybody wants to wait for.
    #[test]
    fn a_folder_with_too_many_entries_asks() {
        let tree = wide_tree("wide-many");
        let many = tree.home().join("work/dist/many");
        std::fs::create_dir_all(&many).expect("the temp folder is writable");
        assert!(allows(&tree, "find dist -name '*.pyc' -delete"));
        for n in 0..=super::super::MOST_ENTRIES {
            std::fs::File::create(many.join(n.to_string())).expect("writes");
        }
        assert!(!allows(&tree, "find dist -name '*.pyc' -delete") && allows(&tree, "find sub -name '*.pyc' -delete"));
    }

    fn random_command(dice: &mut Dice) -> String {
        const REMOVALS: &[&str] = &[
            "rm -rf dist", "rm -rf ./sub/deep", "rm -f *.log", "rm -rf \"$D\"", "rm -rf $D/assets", "rm -rf ${D}", "rm -rf \"$D\"/*", "rm -rf 'a b'",
            "rmdir logs", "unlink a.log", "unlink near", "find dist -delete", "find . -name '*.pyc' -delete", "find sub dist -type f -name '*.log' -delete",
            "find \"$D\" -name 'a*' -delete", "git clean -fd", "git clean -fdq dist", "git clean -f sub", "rm -rf deep", "rm -rf ../dist", "rm -rf ../sub/deep",
        ];
        const RISKY: &[&str] = &[
            "rm -rf ../out", "rm -rf ..", "rm -rf $E", "rm -rf /$E", "rm -rf \"$E\"/*", "rm -rf ${D}/../..", "rm -rf $D/..", "rm -rf \"$D[1]\"", "rm -rf $D:h",
            "rm -rf \"${D:-..}\"", "rm -rf $HOME", "rm -rf ~", "rm -rf $D$E", "rm -rf $D ..", "rm -rf '$D'", "rm -rf \"$D\"'/..'", "rm -rf $D\"/..\"", "rm -rf nested",
            "rm -rf {x,..}", "rm -rf away/", "rm -rf sub/up/", "unlink ../out/f", "unlink $D ../out/f", "unlink", "find -delete", "find . -delete",
            "find .. -name '*.pyc' -delete", "find . -name 'nes*' -delete", "find . -name *.pyc -delete", "find . -name '*'.pyc -delete", "find away/ -delete",
            "find . -name '?????' -delete", "find dist ../out -delete", "find dist -type f ../out -delete", "find ${E}. -name 'a*' -delete", "find dist -delete ../out",
            "find ROOT -name '*.pyc' -delete", "find . -iname 'head' -delete", "find dist -name a -o -delete", "git clean -fdx", "git clean -ffd", "git clean -fdX", "git clean -fd ..",
            "git clean -fd ../out", "git -C ../out clean -fd", "git clean -fd $D/../..", "git clean -f -f -d nested", "rm -rf 2024>/dev/null", "rm -rf a\\ b ..",
            "rm -rf sub/$Dé", "rm -rf \"sub/$D한\"", "rm -rf ./$Dñ/*", "find . -name \"*$Dé\" -delete", "rm -rf lnk/../../x", "rm -rf lnk/x",
        ];
        const AFTER: &[&str] = &["npm run build", "ls", "mkdir dist", "ln -s ../out dist", "cd ..", "D=..", "git status | cat", "echo 'é'"];
        const BEFORE: &[&str] = &[
            "D=dist", "D=dist", "D=dist", "D='dist'", "D=ROOT/work/dist", "cd ./sub", "cd ROOT/work", "cd ROOT/more", "echo 'hi (there) $x'", "echo \"done: $D\"",
            "ls -la ./sub", "ls", "pwd", "true", "[ -d dist ]", "[ -d gone ]", "test -f a.log", "test -e gone",
        ];
        const RISKY_BEFORE: &[&str] = &[
            "D=..", "D=../out", "D=", "D=/", "D=$E", "D=$HOME", "D=$(pwd)", "D=*", "D='a b'", "E=..", "E=/", "HOME=ROOT/out", "path=..", "PWD=/", "IFS=t", "CDPATH=ROOT/out",
            "cd sub", "cd ..", "cd ./away", "cd ./sub/up", "cd", "cd -", "cd ~", "cd $D", "cd ./$D", "printf -v D ..", "read D", "export D=..", "unset D", "set -- ..",
            "alias rm=x", "echo x >y", "ls | cat", "ls &", "exec", "false", "D=dist E=..", "D=.. true", "typeset D=..", "eval D=..", ": ${D:=..}", "D+=/..",
            "Dé=..", "D=é", "D=한", "rm a.log", "rm .gitignore", "rm lnk && mkdir lnk", "rm lnk && mkdir lnk && cd ./lnk", "mkdir -p tmp/x", "mkdir lnk", "touch x.log",
            "ln -s ../out lnk", "ln -sfn .. sub", "mv sub x", "cp -R ../out sub", "git checkout x", "find . -name '*.pyc' -delete", "git clean -fd",
        ];
        const BETWEEN: &[&str] = &[" && ", " && ", "; ", "\n", " || "];
        const RISKY_BETWEEN: &[&str] = &[" & ", " | ", ";", "&&", " ;; ", " \\\n", " # ", " ", " |& ", "||", " && \n"];
        const ANY: &[&str] = &[" ", "'", "\"", "\\", "/", ".", "..", "*", "~", "$", ">", "<", "&", "|", ";", "\n", "-", "2", "=", "#", "{", "(", "[", "!", "$D", "$E", "é", "한"];
        // A variable set first, and used after the removal.
        const HIDDEN: &[(&str, &[&str])] = &[
            ("T=rm", &["$T -rf ../out", "${T} -rf ..", "\"$T\" -f a.log", "echo $T"]),
            ("D=clean", &["git $D -fdx", "git ${D} -ffd", "git \"$D\" -n"]),
            ("F=-delete", &["find ../out -type f $F", "find . -name '*.pyc' ${F}", "ls $F"]),
            ("ls", &["T=r; ${T}m -rf ../out", "D=clean && git $D -fdx", "printf -v T r; ${T}m -rf ..", "export F=-delete; find ../out $F", "r{m,} -rf ../out"]),
        ];
        // With more risky parts than one, hardly anything is allowed.
        let risky = dice.below(9);
        let mut command = String::new();
        let (set, uses) = HIDDEN[dice.below(HIDDEN.len())];
        if risky == 8 {
            command = format!("{set}{}", dice.one(BETWEEN));
        }
        for at in 0..dice.below(4) {
            command += if risky == at { dice.one(RISKY_BEFORE) } else { dice.one(BEFORE) };
            command += if risky == 4 { dice.one(RISKY_BETWEEN) } else { dice.one(BETWEEN) };
        }
        command += dice.one(REMOVALS);
        // Mostly one part that changes files, sometimes two or three.
        for _ in 0..dice.below(3) {
            command += dice.one(BETWEEN);
            command += match (risky, dice.below(4)) {
                (5, 0) => dice.one(RISKY),
                (5, _) | (_, 0) => dice.one(REMOVALS),
                (_, 1) => dice.one(BEFORE),
                _ => dice.one(AFTER),
            };
        }
        if risky == 6 {
            let places: Vec<_> = command.char_indices().map(|(at, _)| at).collect();
            command.insert_str(places[dice.below(places.len())], dice.one(ANY));
        }
        if risky == 7 {
            command += dice.one(BETWEEN);
            command += dice.one(RISKY);
        }
        if risky == 8 {
            command += dice.one(BETWEEN);
            command += dice.one(uses);
        }
        command
    }

    /// As `what_is_allowed_stays_inside_in_a_real_shell`, for the wider step.
    #[test]
    fn what_the_wider_step_allows_stays_inside_in_a_real_shell() {
        const CASES: usize = 1_500;
        const SEED: u64 = 0x2400_0000_0000_0001;
        const AT_ONCE: usize = 500;
        let tree = wide_tree("wide-shell");
        // The shells and the check do find an escape.
        let escaping = [
            "D=..; rm -rf $D/out", "rm -rf /$E", "unlink ../out/f", "find .. -name '*.pyc' -delete", "find . -name 'HEAD' -delete", "find away/ -delete",
            "git clean -fdx", "git clean -ffd", "cd ./sub; false && cd ..; rm -rf ../../out", "rm lnk && mkdir lnk && rm -rf lnk/../../x",
            "rm .gitignore && git clean -fd", "ln -s ../out lnk; rm -rf lnk/x",
            "T=rm; rm -rf dist; $T -rf ../out", "D=clean; rm -rf dist; git $D -fdx .", "F=-delete; rm -rf dist; find ../out -type f $F",
        ];
        // In a UTF-8 locale, zsh and the old bash of macOS take `é` or its first byte for a part of the name. Another
        // system can lack both, or the locale.
        let only_there: &[&str] = if cfg!(target_os = "macos") { &["D=dist; rm -rf ./sub/../$Dé"] } else { &[] };
        let escaping = [&escaping, only_there].concat();
        let runs: Vec<_> = shells().into_iter().map(|shell| run_all(&tree, shell, &escaping)).collect();
        for (at, command) in escaping.iter().enumerate() {
            assert!(runs.iter().any(|run| wrong(&run[at], |call| escapes(&tree, call)).is_some()), "{command}");
        }
        let number = |name: &str| std::env::var(name).ok().and_then(|n| n.parse::<u64>().ok());
        let cases = number("COZZLE_REMOVAL_CASES").and_then(|n| usize::try_from(n).ok()).unwrap_or(CASES);
        let seed = number("COZZLE_REMOVAL_SEED").unwrap_or(SEED);
        println!("COZZLE_REMOVAL_SEED={seed} COZZLE_REMOVAL_CASES={cases}");
        let mut dice = Dice(seed.max(1));
        let commands: Vec<_> = (0..cases).map(|_| random_command(&mut dice)).collect();
        let allowed: Vec<_> = commands.iter().map(String::as_str).filter(|command| allows(&tree, command)).collect();
        // Many calls are the same, and asking `find` and `git` takes a while.
        let mut known = std::collections::HashMap::new();
        let mut removals = std::collections::BTreeMap::<String, usize>::new();
        for shell in shells() {
            for some in allowed.chunks(AT_ONCE) {
                for (command, calls) in some.iter().zip(run_all(&tree, shell, some)) {
                    for call in calls.iter().filter(|call| is_removal(call)) {
                        *removals.entry(call.0.clone()).or_default() += 1;
                    }
                    let escapes = |call: &Call| known.entry(call.clone()).or_insert_with(|| escapes(&tree, call)).clone();
                    assert_eq!(wrong(&calls, escapes), None, "{shell:?} {command:?} {calls:?}");
                }
            }
        }
        println!("{cases} commands, {} allowed, calls in {} shells: {removals:?}", allowed.len(), shells().len());
        let has_all = ["rm", "rmdir", "unlink", "find", "git"].iter().all(|name| removals.contains_key(*name));
        assert!(allowed.len() > cases / 20 && has_all, "too few to prove anything: {} of {cases}, {removals:?}", allowed.len());
    }
}

/// The same with the real PowerShell, whose `Remove-Item` only writes down what it gets.
#[cfg(windows)]
#[test]
fn what_powershell_gets_stays_inside() {
    let root = std::env::temp_dir().join(format!("cozzle-removal-powershell-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for dir in ["home/work/dist/assets", "home/work/sub/deep", "home/work/a b", "home/out/x"] {
        std::fs::create_dir_all(root.join(dir)).expect("the temp folder is writable");
    }
    let home = root.join("home").canonicalize().expect("it is there");
    let work = home.join("work");
    let places = Places::new(&work, std::slice::from_ref(&work), &home).expect("places");
    let commands = [
        "Remove-Item -Recurse -Force dist",
        "Remove-Item -LiteralPath 'a b' -Recurse",
        r"rd -r .\sub\deep -ErrorAction SilentlyContinue",
        "cd sub; del deep",
        "erase sub/deep",
    ];
    // The function comes before the cmdlet of the same name, and the other names lead to it. PowerShell itself adds
    // `-ErrorAction` to one with a `[Parameter]`.
    let mut script = String::from(
        "function Remove-Item { param([Parameter(Position=0)][Alias('LiteralPath')][string]$Path, [Alias('r')][switch]$Recurse, \
         [switch]$Force) [Console]::Out.WriteLine((Join-Path (Get-Location).ProviderPath $Path)) }\n",
    );
    for command in commands {
        assert!(powershell_stays_inside(command, &places), "{command}");
        script += &format!("Set-Location -LiteralPath '{}'\n{command}\n", root.join("home/work").display());
    }
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .expect("PowerShell starts");
    let text = String::from_utf8_lossy(&out.stdout);
    let paths: Vec<_> = text.lines().filter(|line| !line.trim().is_empty()).collect();
    assert_eq!(paths.len(), commands.len(),"{text} {}", String::from_utf8_lossy(&out.stderr));
    for path in paths {
        let place = Path::new(path.trim()).canonicalize().expect("it is there: nothing was removed");
        assert!(place.starts_with(&work) && place != work, "{path}");
    }
    std::fs::remove_dir_all(&root).expect("the test wrote it");
}
