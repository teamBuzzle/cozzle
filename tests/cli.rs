//! The `cozzle` command end to end: what it prints, what it sends to the app and how it fails.
//! Every run gets an empty HOME, runtime, state and cache folder, so it never finds the user's
//! running app or settings; the app is a fake on a loopback port that answers scripted replies.
#![cfg(unix)]
#![allow(clippy::disallowed_methods)] // see clippy.toml

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

/// A fresh folder for one test, removed on drop.
struct Root(PathBuf);

impl Root {
    fn new(name: &str) -> Self {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "cozzle-cli-{name}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A fake app that takes one request per reply, answers it and hands back the requests.
fn fake_app(replies: Vec<Value>) -> (String, std::thread::JoinHandle<Vec<Value>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let handle = std::thread::spawn(move || {
        replies
            .into_iter()
            .map(|reply| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut line = String::new();
                BufReader::new(stream.try_clone().unwrap())
                    .read_line(&mut line)
                    .unwrap();
                writeln!(stream, "{reply}").unwrap();
                serde_json::from_str(&line).unwrap()
            })
            .collect()
    });
    (addr, handle)
}

/// A loopback port nobody listens on.
fn dead_addr() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().to_string()
}

/// Runs `program` (the CLI or a link to it) isolated in `root`. `app` is the app address to set.
fn run_as(
    program: &Path,
    root: &Path,
    args: &[&str],
    app: Option<&str>,
    env: &[(&str, &str)],
    stdin: &str,
) -> Output {
    let mut command = Command::new(program);
    command
        .args(args)
        .env_clear()
        .current_dir(root)
        .env("HOME", root)
        .env("XDG_RUNTIME_DIR", root)
        .env("XDG_STATE_HOME", root.join("state"))
        .env("XDG_CACHE_HOME", root.join("cache"))
        .env("CLAUDE_CONFIG_DIR", root.join("claude"))
        .env("PATH", "/usr/bin:/bin");
    // Keep the coverage run's profile output, which env_clear would drop.
    for (key, value) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("LLVM_PROFILE") {
            command.env(key, value);
        }
    }
    if let Some(addr) = app {
        command
            .env("COZZLE_ADDR", addr)
            .env("COZZLE_TOKEN", "t0ken")
            .env("COZZLE_TAB", "3")
            .env("COZZLE_TERM", "41");
    }
    command.envs(env.iter().copied());
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    child.wait_with_output().unwrap()
}

/// The CLI under test. nextest sets the variable at run time to where it unpacked an archive built
/// on another machine; plain `cargo test` sets it only at build time.
fn cli() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_cozzle-cli").map_or_else(
        || PathBuf::from(env!("CARGO_BIN_EXE_cozzle-cli")),
        PathBuf::from,
    )
}

fn run(root: &Path, args: &[&str], app: Option<&str>) -> Output {
    run_as(&cli(), root, args, app, &[], "")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

#[test]
fn guide_prints_outside_the_app() {
    let root = Root::new("guide");
    let out = run(&root.0, &["guide"], None);
    assert!(out.status.success());
    assert!(stdout(&out).starts_with("# cozzle CLI for agents"), "{}", stdout(&out));
}

/// Every command agents may send, from the app's own table.
fn commands() -> Vec<Vec<&'static str>> {
    let table = include_str!("../src/cli_access.rs").split("pub(super) const COMMANDS").nth(1).unwrap();
    let rows = table.split("\n};").next().unwrap().lines().filter_map(|l| l.trim().strip_prefix("(\""));
    rows.filter(|row| !row.contains("Internal")).map(|row| row.split('"').next().unwrap().split(' ').collect()).collect()
}

/// Asking for help or mistyping an option must not act on the user's tabs, files or worktrees.
#[test]
fn help_and_unknown_options_never_reach_the_app() {
    let root = Root::new("help");
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let reached = Arc::new(AtomicUsize::new(0));
    let count = reached.clone();
    // Hangs up on every request, so a command that gets through fails instead of waiting.
    std::thread::spawn(move || {
        for _ in listener.incoming() {
            count.fetch_add(1, Ordering::SeqCst);
        }
    });
    let commands = commands();
    assert!(commands.len() > 80, "{}", commands.len());
    let check = |command: &Vec<&'static str>| {
        for help in ["--help", "-h", "help"] {
            let line = [&command[..], &[help]].concat();
            // The next word of these is the user's text.
            let text = ["search", "notify", "debug eval", "debug watch", "debug unwatch", "browser type", "browser eval", "browser ask", "browser find", "computer type", "computer ask"];
            if help == "help" && text.contains(&command.join(" ").as_str()) {
                continue;
            }
            let out = run(&root.0, &line, Some(&addr));
            assert!(out.status.success(), "{line:?}: {}", stderr(&out));
            assert!(stdout(&out).contains(&format!("cozzle {}", command[0])), "{line:?}: {}", stdout(&out));
        }
        let line = [&command[..], &["--no-such-option"]].concat();
        let out = run(&root.0, &line, Some(&addr));
        assert!(!out.status.success(), "{line:?}");
        assert!(stderr(&out).contains("unknown option --no-such-option"), "{line:?}: {}", stderr(&out));
        assert!(stdout(&out).is_empty(), "{line:?}");
        assert_eq!(reached.load(Ordering::SeqCst), 0, "{command:?} reached the app");
    };
    std::thread::scope(|scope| {
        for part in commands.chunks(commands.len().div_ceil(8)) {
            scope.spawn(|| part.iter().for_each(&check));
        }
    });
    // The counter works: a command that may run does reach it.
    assert!(!run(&root.0, &["status"], Some(&addr)).status.success());
    assert_eq!(reached.load(Ordering::SeqCst), 1);
}

#[test]
fn options_in_the_text_of_a_command_are_sent_on() {
    let root = Root::new("free-text");
    let lines: [&[&str]; 4] = [
        &["tab", "run", "self", "ls", "--help"],
        &["tab", "send", "self", "--", "--help"],
        &["notify", "title", "body", "--no-such-option"],
        &["search", "--", "-h"],
    ];
    let (addr, app) = fake_app(vec![json!({"ok": true}); lines.len()]);
    for line in lines {
        assert!(run(&root.0, line, Some(&addr)).status.success(), "{line:?}");
    }
    let sent: Vec<Value> = app.join().unwrap().into_iter().map(|r| r["args"].clone()).collect();
    assert_eq!(sent, lines.map(|l| json!(l)));
}

#[test]
fn no_arguments_inside_the_app_prints_the_guide() {
    let root = Root::new("noargs");
    let out = run(&root.0, &[], Some(&dead_addr()));
    assert!(out.status.success());
    assert!(stdout(&out).starts_with("# cozzle CLI for agents"));
}

#[test]
fn app_command_outside_the_app_exits_with_2() {
    let root = Root::new("outside");
    let out = run(&root.0, &["status"], None);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).starts_with("cozzle: "), "{}", stderr(&out));
    assert!(stdout(&out).is_empty());
}

#[test]
fn sends_the_tab_and_prints_structured_answers_as_toon() {
    let root = Root::new("toon");
    let (addr, app) = fake_app(vec![json!({"ok": true, "data": {"tabs": [{"id": 1, "title": "zsh"}]}})]);
    let out = run(&root.0, &["status"], Some(&addr));
    assert!(out.status.success(), "{out:?}");
    let request = &app.join().unwrap()[0];
    assert_eq!(request["token"], "t0ken");
    assert_eq!((request["tab"].as_str(), request["term"].as_str()), (Some("3"), Some("41")));
    assert_eq!(request["args"], json!(["status"]));
    assert_eq!(stdout(&out), "tabs[1]{id,title}:\n  1,zsh\n");
}

#[test]
fn text_answer_prints_as_is_and_null_prints_nothing() {
    let root = Root::new("text");
    let (addr, app) = fake_app(vec![json!({"ok": true, "data": "done"}), json!({"ok": true})]);
    assert_eq!(stdout(&run(&root.0, &["notify", "x"], Some(&addr))), "done\n");
    assert_eq!(stdout(&run(&root.0, &["notify", "y"], Some(&addr))), "");
    app.join().unwrap();
}

#[test]
fn open_sends_an_absolute_path() {
    let root = Root::new("open");
    let (addr, app) = fake_app(vec![json!({"ok": true})]);
    let out = run(&root.0, &["open", "--line", "3", "notes.txt"], Some(&addr));
    assert!(out.status.success(), "{out:?}");
    let args = app.join().unwrap()[0]["args"].clone();
    let path = PathBuf::from(args[3].as_str().unwrap());
    assert!(path.is_absolute() && path.ends_with("notes.txt"), "{args}");
    assert_eq!(args[1], "--line");
}

#[test]
fn app_error_is_printed_and_fails() {
    let root = Root::new("error");
    let (addr, app) = fake_app(vec![json!({"ok": false, "error": "no such tab"})]);
    let out = run(&root.0, &["tab", "9"], Some(&addr));
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stderr(&out), "cozzle: no such tab\n");
    app.join().unwrap();
}

#[test]
fn error_without_text_still_fails_with_a_message() {
    let root = Root::new("noerror");
    let (addr, app) = fake_app(vec![json!({"ok": false})]);
    let out = run(&root.0, &["tab", "9"], Some(&addr));
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).len() > "cozzle: \n".len(), "{}", stderr(&out));
    app.join().unwrap();
}

#[test]
fn unreachable_app_fails_without_leaking_the_token() {
    let root = Root::new("dead");
    let out = run(&root.0, &["status"], Some(&dead_addr()));
    assert_eq!(out.status.code(), Some(1));
    assert!(!stderr(&out).contains("t0ken"), "{}", stderr(&out));
}

#[test]
fn worktree_prompt_dash_reads_the_task_from_stdin() {
    let root = Root::new("worktree");
    let (addr, app) = fake_app(vec![json!({"ok": true})]);
    let out = run_as(
        &cli(),
        &root.0,
        &["worktree", "new", "--prompt", "-"],
        Some(&addr),
        &[],
        "first line\nsecond 'quoted' line\n",
    );
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        app.join().unwrap()[0]["args"],
        json!(["worktree", "new", "--prompt", "first line\nsecond 'quoted' line"])
    );
}

#[test]
fn login_save_sends_the_password_from_stdin_as_a_secret() {
    let root = Root::new("login");
    let (addr, app) = fake_app(vec![json!({"ok": true})]);
    let args = ["browser", "login", "save", "https://example.invalid", "--password-stdin"];
    let out = run_as(&cli(), &root.0, &args, Some(&addr), &[], "hunter2\n");
    assert!(out.status.success(), "{out:?}");
    let request = &app.join().unwrap()[0];
    assert_eq!(request["secret"], json!({"password": "hunter2", "totp": ""}));
    assert!(!request["args"].to_string().contains("hunter2"));
}

#[test]
fn login_save_refuses_a_password_in_the_arguments() {
    let root = Root::new("loginargv");
    let args = ["browser", "login", "save", "https://example.invalid", "--password=hunter2"];
    let out = run(&root.0, &args, Some(&dead_addr()));
    assert_eq!(out.status.code(), Some(1));
    assert!(!stderr(&out).contains("hunter2"));
}

#[test]
fn settings_reads_defaults_without_a_user_file() {
    let root = Root::new("settings");
    let out = run(&root.0, &["settings", "get", "language"], Some(&dead_addr()));
    assert!(out.status.success(), "{out:?}");
    assert!(!stdout(&out).trim().is_empty());
    let list = run(&root.0, &["settings", "list", "--scope", "user"], Some(&dead_addr()));
    assert!(stdout(&list).contains("language"), "{}", stdout(&list));
}

#[test]
fn settings_rejects_an_unknown_scope_or_key() {
    let root = Root::new("settingsbad");
    let out = run(&root.0, &["settings", "--scope", "galaxy"], Some(&dead_addr()));
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("galaxy"));
    let out = run(&root.0, &["settings", "get", "no.such.key"], Some(&dead_addr()));
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("no.such.key"));
}

#[test]
fn agent_args_quotes_the_agent_and_its_arguments() {
    let root = Root::new("agentargs");
    let out = run(&root.0, &["agent-args", "codex", "it's"], Some(&dead_addr()));
    assert!(out.status.success(), "{out:?}");
    let line = stdout(&out);
    assert!(line.contains("codex") && line.contains(r"'it'\''s'"), "{line}");
}

#[test]
fn browser_link_name_sends_the_url_to_the_link_menu() {
    let root = Root::new("browserlink");
    let link = root.0.join("cozzle-browser");
    std::os::unix::fs::symlink(cli(), &link).unwrap();
    let (addr, app) = fake_app(vec![json!({"ok": true})]);
    let out = run_as(&link, &root.0, &["https://example.invalid/"], Some(&addr), &[], "");
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        app.join().unwrap()[0]["args"],
        json!(["open-url", "https://example.invalid/"])
    );
}

#[test]
fn tmux_link_without_a_real_tmux_reports_not_found() {
    let root = Root::new("tmux");
    let link = root.0.join("tmux");
    std::os::unix::fs::symlink(cli(), &link).unwrap();
    let out = run_as(&link, &root.0, &["ls"], None, &[("PATH", "/nonexistent")], "");
    assert_eq!(out.status.code(), Some(127));
    assert!(stderr(&out).contains("tmux: command not found"));
}

#[test]
fn statusline_saves_the_session_state_and_always_succeeds() {
    let root = Root::new("statusline");
    let input = json!({"session_id": "abc-1", "model": {"id": "m"}, "cwd": root.0}).to_string();
    let out = run_as(&cli(), &root.0, &["statusline"], None, &[], &input);
    assert!(out.status.success());
    let saved = root.0.join("state/cozzle/agents/abc-1.json");
    assert_eq!(std::fs::read_to_string(saved).unwrap(), input);
    // Garbage in still succeeds and prints nothing.
    let out = run_as(&cli(), &root.0, &["statusline"], None, &[], "not json");
    assert!(out.status.success() && out.stdout.is_empty());
}

#[test]
fn statusline_runs_the_user_status_command() {
    let root = Root::new("statususer");
    std::fs::create_dir_all(root.0.join("claude")).unwrap();
    std::fs::write(
        root.0.join("claude/settings.json"),
        json!({"statusLine": {"type": "command", "command": "printf 'line:'; cat"}}).to_string(),
    )
    .unwrap();
    let out = run_as(&cli(), &root.0, &["statusline"], None, &[], "{}");
    assert_eq!(stdout(&out), "line:{}");
    // Called again from inside that command: no loop.
    let out = run_as(&cli(), &root.0, &["statusline"], None, &[("COZZLE_STATUSLINE", "1")], "{}");
    assert!(out.stdout.is_empty());
}

#[test]
fn prompt_hook_asks_for_a_checkpoint_and_settles_open_asks() {
    let root = Root::new("prompthook");
    let (addr, app) = fake_app(vec![json!({"ok": true}), json!({"ok": true})]);
    let input = json!({
        "hook_event_name": "UserPromptSubmit",
        "session_id": "s1",
        "prompt": "\n  fix the build\nmore detail",
    })
    .to_string();
    let env = [("CLAUDE_CODE_ENTRYPOINT", "cli")];
    let out = run_as(&cli(), &root.0, &["agent-hook", "1"], Some(&addr), &env, &input);
    assert!(out.status.success() && out.stdout.is_empty(), "{out:?}");
    let requests = app.join().unwrap();
    assert_eq!(
        requests[0]["args"],
        json!(["checkpoint", "take", "--prompt", "  fix the build"])
    );
    assert_eq!(requests[1]["args"][0], "ask-done");
    assert!(root.0.join("state/cozzle/agents").is_dir());
}

#[test]
fn hook_with_bad_input_does_nothing_and_succeeds() {
    let root = Root::new("badhook");
    let out = run_as(&cli(), &root.0, &["agent-hook"], Some(&dead_addr()), &[], "][");
    assert!(out.status.success() && out.stdout.is_empty());
    let out = run_as(&cli(), &root.0, &["agent-hook", "--agent", "qwen"], None, &[], "nope");
    assert!(out.status.success() && out.stdout.is_empty());
}

fn qwen_permission() -> String {
    json!({
        "hook_event_name": "PermissionRequest",
        "session_id": "q1",
        "tool_name": "run_shell_command",
        "tool_input": {"command": "ls"},
    })
    .to_string()
}

/// The entry a Qwen Code with a terminal UI keeps for itself; here this test is the hook's parent.
fn qwen_terminal_ui(qwen_dir: &Path) {
    let dir = qwen_dir.join("sessions");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{}.json", std::process::id())), r#"{"kind":"tui"}"#).unwrap();
}

#[test]
fn one_shot_qwen_permission_does_not_wait_for_the_app() {
    let root = Root::new("qwenoneshot");
    let (addr, app) = fake_app(vec![json!({"ok": true, "data": {"answer": "allow"}})]);
    let args = ["agent-hook", "--agent", "qwen"];
    let own = root.0.join("own-qwen");
    let env = [("QWEN_HOME", own.to_str().unwrap())];
    let out = run_as(&cli(), &root.0, &args, Some(&addr), &env, &qwen_permission());
    assert!(out.status.success() && out.stdout.is_empty(), "{out:?}");
    assert!(!root.0.join("state").exists(), "the tab must not show a wait");
    // The same request of a session with a terminal UI is the first one the app sees.
    qwen_terminal_ui(&own);
    let out = run_as(&cli(), &root.0, &args, Some(&addr), &env, &qwen_permission());
    assert!(stdout(&out).contains("allow"), "{out:?}");
    assert_eq!(app.join().unwrap().len(), 1);
}

#[test]
fn other_agent_permission_waits_for_the_app_and_prints_the_answer() {
    let root = Root::new("qwenallow");
    qwen_terminal_ui(&root.0.join(".qwen"));
    let (addr, app) = fake_app(vec![
        json!({"ok": true, "data": {"answer": "wait"}}),
        json!({"ok": true, "data": {"answer": "allow"}}),
    ]);
    let args = ["agent-hook", "--agent", "qwen", "1"];
    let out = run_as(&cli(), &root.0, &args, Some(&addr), &[], &qwen_permission());
    assert!(out.status.success(), "{out:?}");
    let answer: Value = serde_json::from_str(stdout(&out).trim()).unwrap();
    assert_eq!(answer["hookSpecificOutput"]["decision"]["behavior"], "allow");
    let requests = app.join().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0]["args"][0], "ask");
    assert_eq!(requests[0]["args"], requests[1]["args"]);
}

#[test]
fn other_agent_permission_denied_in_the_app_prints_a_deny() {
    let root = Root::new("qwendeny");
    qwen_terminal_ui(&root.0.join(".qwen"));
    let (addr, app) = fake_app(vec![json!({"ok": true, "data": {"answer": "deny"}})]);
    let args = ["agent-hook", "--agent", "qwen"];
    let out = run_as(&cli(), &root.0, &args, Some(&addr), &[], &qwen_permission());
    let answer: Value = serde_json::from_str(stdout(&out).trim()).unwrap();
    assert_eq!(answer["hookSpecificOutput"]["decision"]["behavior"], "deny");
    app.join().unwrap();
}

#[test]
fn other_agent_permission_prints_nothing_when_the_app_is_gone_or_refuses() {
    let root = Root::new("qwengone");
    qwen_terminal_ui(&root.0.join(".qwen"));
    let args = ["agent-hook", "--agent", "qwen"];
    // No app at all, then a stale token with no running app to find, then an error reply.
    let out = run_as(&cli(), &root.0, &args, None, &[], &qwen_permission());
    assert!(out.status.success() && out.stdout.is_empty());
    let (addr, app) = fake_app(vec![json!({"ok": false, "code": "token"})]);
    let out = run_as(&cli(), &root.0, &args, Some(&addr), &[], &qwen_permission());
    assert!(out.status.success() && out.stdout.is_empty(), "{out:?}");
    app.join().unwrap();
    let (addr, app) = fake_app(vec![json!({"ok": false, "error": "old app"})]);
    let out = run_as(&cli(), &root.0, &args, Some(&addr), &[], &qwen_permission());
    assert!(out.stdout.is_empty());
    app.join().unwrap();
}

#[test]
fn background_subagent_permission_is_answered_by_hook_output() {
    let root = Root::new("bgask");
    let transcript = root.0.join("t/session.jsonl");
    let meta = root.0.join("t/session/subagents");
    std::fs::create_dir_all(&meta).unwrap();
    std::fs::write(meta.join("agent-a1.meta.json"), r#"{"requestNonInteractive": true}"#).unwrap();
    let input = json!({
        "hook_event_name": "PermissionRequest",
        "session_id": "s1",
        "agent_id": "a1",
        "transcript_path": transcript,
        "tool_name": "Bash",
        "tool_input": {"command": "rm -rf build"},
    })
    .to_string();
    let (addr, app) = fake_app(vec![json!({"ok": true, "data": {"answer": "deny"}})]);
    let env = [("CLAUDE_CODE_ENTRYPOINT", "cli")];
    let out = run_as(&cli(), &root.0, &["agent-hook"], Some(&addr), &env, &input);
    let answer: Value = serde_json::from_str(stdout(&out).trim()).unwrap();
    assert_eq!(answer["hookSpecificOutput"]["decision"]["behavior"], "deny");
    assert_eq!(app.join().unwrap()[0]["args"][0], "ask");
}

#[test]
fn foreground_permission_is_left_to_the_terminal_prompt() {
    let root = Root::new("fgask");
    let input = json!({
        "hook_event_name": "PermissionRequest",
        "session_id": "s1",
        "tool_name": "Bash",
        "tool_input": {"command": "make"},
    })
    .to_string();
    let (addr, app) = fake_app(vec![json!({"ok": true, "data": {"answer": "allow"}})]);
    let env = [("CLAUDE_CODE_ENTRYPOINT", "cli")];
    let out = run_as(&cli(), &root.0, &["agent-hook"], Some(&addr), &env, &input);
    assert!(out.status.success() && out.stdout.is_empty(), "{out:?}");
    app.join().unwrap();
    // A non-interactive run (`claude -p`) never shows a card.
    let out = run_as(&cli(), &root.0, &["agent-hook"], Some(&dead_addr()), &[], &input);
    assert!(out.stdout.is_empty());
}

#[test]
fn rebase_editors_check_their_arguments() {
    let root = Root::new("rebase");
    let out = run(&root.0, &["rebase-todo"], None);
    assert_eq!(out.status.code(), Some(1));
    // Without a prepared message git's own text stays.
    let file = root.0.join("MSG");
    std::fs::write(&file, "kept").unwrap();
    let out = run(&root.0, &["rebase-message", file.to_str().unwrap()], None);
    assert!(out.status.success());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "kept");
}

#[test]
fn remote_git_needs_a_valid_destination() {
    let root = Root::new("remotegit");
    let out = run(&root.0, &["remote-git"], None);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("usage"));
    let out = run(&root.0, &["remote-git", "-oProxyCommand=x", "status"], None);
    assert_eq!(out.status.code(), Some(2));
}

/// The CLI linked as `tmux`, run from a cozzle terminal (`TMUX=cozzle,…` and its pane).
fn tmux_in_cozzle(root: &Path, args: &[&str], app: Option<&str>, path: &str) -> Output {
    let link = root.join("tmux");
    if !link.exists() {
        std::os::unix::fs::symlink(cli(), &link).unwrap();
    }
    let env = [
        ("TMUX", "cozzle,1,0"),
        ("TMUX_PANE", "%3"),
        ("CLAUDE_CODE_FORCE_TERMINAL_IMAGES", "1"),
        ("CLAUDE_CODE_IMAGE_THUMBNAILS", "1"),
        ("PATH", path),
    ];
    run_as(&link, root, args, app, &env, "")
}

#[test]
fn tmux_in_a_cozzle_terminal_answers_team_commands_itself() {
    let root = Root::new("tmux-shim");
    let addr = dead_addr();
    // The version and layout commands never reach the app.
    let out = tmux_in_cozzle(&root.0, &["-V"], Some(&addr), "/nonexistent");
    assert_eq!((out.status.success(), stdout(&out)), (true, "tmux 3.4\n".to_owned()));
    let out = tmux_in_cozzle(&root.0, &["select-layout", "tiled"], Some(&addr), "/nonexistent");
    assert!(out.status.success() && out.stdout.is_empty(), "{out:?}");
    let out = tmux_in_cozzle(&root.0, &["display-message", "-p", "#{pane_id}"], Some(&addr), "/nonexistent");
    assert_eq!(stdout(&out), "%3\n");
    // A format it cannot answer fails, so the agent falls back to its default.
    let out = tmux_in_cozzle(&root.0, &["display-message", "-p", "#{client_tty}"], Some(&addr), "/nonexistent");
    assert_eq!(out.status.code(), Some(1));
    assert!(stderr(&out).contains("unsupported tmux format"), "{}", stderr(&out));
}

#[test]
fn tmux_split_in_a_cozzle_terminal_asks_the_app_and_prints_the_new_pane() {
    let root = Root::new("tmux-split");
    let (addr, app) = fake_app(vec![
        json!({"ok": true, "data": ["%7"]}),
        json!({"ok": true, "data": "ignored"}),
        json!({"ok": false, "error": "no such pane"}),
    ]);
    let out = tmux_in_cozzle(
        &root.0,
        &["split-window", "-t", "%3", "-P", "-F", "#{pane_id}", "-c", "/w", "claude"],
        Some(&addr),
        "/nonexistent",
    );
    assert_eq!((out.status.success(), stdout(&out)), (true, "%7\n".to_owned()), "{out:?}");
    // Without -P the answer is not printed.
    let out = tmux_in_cozzle(&root.0, &["send-keys", "-t", "%3", "ls", "Enter"], Some(&addr), "/nonexistent");
    assert!(out.status.success() && out.stdout.is_empty(), "{out:?}");
    let out = tmux_in_cozzle(&root.0, &["kill-pane", "-t", "%9"], Some(&addr), "/nonexistent");
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(stderr(&out), "cozzle: no such pane\n");
    let requests = app.join().unwrap();
    assert_eq!((&requests[0]["args"][0], &requests[0]["args"][1]), (&json!("team"), &json!("split")));
    assert!(requests[0]["args"].as_array().unwrap().contains(&json!("/w")), "{}", requests[0]);
    assert_eq!(requests[1]["args"][1], "keys");
    assert_eq!(requests[2]["args"][1], "kill");
}

#[test]
fn tmux_outside_a_cozzle_pane_runs_the_real_tmux_without_the_mark() {
    let root = Root::new("tmux-real");
    // A stand-in for the real tmux further on PATH that shows what it was given.
    let bin = root.0.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let real = bin.join("tmux");
    std::fs::write(&real, "#!/bin/sh\necho \"real $* TMUX=${TMUX:-unset} images=${CLAUDE_CODE_FORCE_TERMINAL_IMAGES:-unset}${CLAUDE_CODE_IMAGE_THUMBNAILS:-}\"\n").unwrap();
    std::fs::set_permissions(&real, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let path = format!("{}:/usr/bin:/bin", bin.display());
    // Not a team command: passed on, with cozzle's mark removed.
    let out = tmux_in_cozzle(&root.0, &["attach", "-t", "work"], Some(&dead_addr()), &path);
    assert_eq!(stdout(&out), "real attach -t work TMUX=unset images=unset\n", "{out:?}");
    // Without the app, even a team command goes to the real tmux.
    let out = tmux_in_cozzle(&root.0, &["kill-pane", "-t", "%3"], None, &path);
    assert_eq!(stdout(&out), "real kill-pane -t %3 TMUX=unset images=unset\n", "{out:?}");
}
