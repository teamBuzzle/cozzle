//! 터미널 호스트(`cozzle-cli pty-host`)를 실제로 띄워 본다: 띄우기, 떨어졌다 다시 붙기(쌓인 출력 다시 받기),
//! 입력, 토큰 없는 연결 거절, 마지막 터미널이 닫히면 호스트가 끝나는지.
#![allow(clippy::disallowed_methods)] // see clippy.toml

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

#[path = "../src/pty_proto.rs"]
#[allow(dead_code)]
mod pty_proto;

use pty_proto::{Frame, UnixStream, VERSION, read_frame, write_frame};

/// How long to wait for the host or a shell. Only a hang gets this far, also on a busy machine.
const LIMIT: Duration = Duration::from_secs(60);

/// ConPTY asks for the cursor position when it starts and waits for the answer, as a terminal gives it.
const CURSOR_QUERY: &str = "\x1b[6n";

fn answer_cursor_query(s: &mut UnixStream, bytes: &[u8]) {
    if String::from_utf8_lossy(bytes).contains(CURSOR_QUERY) {
        write_frame(s, &Frame::Data(b"\x1b[1;1R".to_vec())).unwrap();
    }
}

/// Whether the socket file is there. Windows cannot open an AF_UNIX socket file, so do not follow it.
fn socket_exists(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir.join(format!("pty-v{VERSION}.sock"))).is_ok()
}

/// A shell that prints its terminal number and 42, then echoes one line it reads.
fn echo_shell() -> Value {
    if cfg!(windows) {
        let cmd = r"C:\Windows\System32\cmd.exe";
        let script = "echo term-!COZZLE_TERM!.& set /a x=40+2 >nul& echo first-!x!& set /p line=& echo got-!line!";
        json!({
            "program": cmd, "argv": [cmd, "/d", "/v:on", "/c", script],
            "env": [["SystemRoot", std::env::var("SystemRoot").unwrap_or_default()]],
            "cwd": std::env::temp_dir(), "rows": 24, "cols": 80,
        })
    } else {
        let script =
            "echo term-$COZZLE_TERM.; echo first-$((40+2)); while read line; do echo got-$line; done";
        json!({
            "program": "/bin/sh", "argv": ["/bin/sh", "-c", script],
            "env": [["PATH", "/usr/bin:/bin"]], "cwd": "/", "rows": 24, "cols": 80,
        })
    }
}

fn connect(dir: &Path, token: &str) -> UnixStream {
    let path = dir.join(format!("pty-v{VERSION}.sock"));
    let start = std::time::Instant::now();
    // The file is there a moment before the host listens.
    let mut s = loop {
        match UnixStream::connect(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionRefused && start.elapsed() < LIMIT => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            connected => break connected.unwrap(),
        }
    };
    s.set_read_timeout(Some(LIMIT)).unwrap();
    write_frame(
        &mut s,
        &Frame::Json(json!({"t": "hello", "v": VERSION, "token": token})),
    )
    .unwrap();
    s
}

fn json_reply(s: &mut UnixStream, want: &str) -> Value {
    loop {
        match read_frame(s).unwrap() {
            Some(Frame::Json(v)) if v["t"] == want => return v,
            Some(Frame::Data(bytes)) => answer_cursor_query(s, &bytes),
            Some(_) => {}
            None => panic!("연결이 끊겼습니다 ({want})"),
        }
    }
}

/// `needle`이 보일 때까지 출력을 모은다.
fn output_until(s: &mut UnixStream, needle: &str) -> String {
    let mut text = String::new();
    while !text.contains(needle) {
        match read_frame(s).unwrap() {
            Some(Frame::Data(bytes)) => {
                answer_cursor_query(s, &bytes);
                text.push_str(&String::from_utf8_lossy(&bytes));
            }
            Some(_) => {}
            None => panic!("연결이 끊겼습니다: {text:?}"),
        }
    }
    text
}

#[test]
fn host_keeps_terminals_across_reconnects() {
    let root = std::env::temp_dir().join(format!("cozzle-pty-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let dir: PathBuf = root.join("cozzle");
    let mut host = Command::new(cli_path())
        .arg("pty-host")
        .env("XDG_RUNTIME_DIR", &root)
        .spawn()
        .unwrap();
    let deadline = Instant::now() + LIMIT;
    let token = loop {
        if let Ok(t) = std::fs::read_to_string(dir.join(format!("pty-v{VERSION}.token")))
            && t.len() == 64
            && socket_exists(&dir)
        {
            break t;
        }
        assert!(Instant::now() < deadline, "호스트가 뜨지 않았습니다");
        std::thread::sleep(Duration::from_millis(20));
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&dir.join(format!("pty-v{VERSION}.token"))), 0o600);
    }

    // 토큰이 틀리면 받지 않는다.
    let mut bad = connect(&dir, &"0".repeat(64));
    assert_eq!(json_reply(&mut bad, "error")["error"], "token");

    let mut a = connect(&dir, &token);
    json_reply(&mut a, "welcome");
    let mut spawn = echo_shell();
    spawn["t"] = "spawn".into();
    spawn["env"].as_array_mut().unwrap().push(json!(["COZZLE_TAB_KEY", "key-of-tab"]));
    write_frame(&mut a, &Frame::Json(spawn)).unwrap();
    let id = json_reply(&mut a, "spawned")["id"].as_u64().unwrap();
    // 셸은 제 터미널 번호를 안다(앱을 다시 켜도 `cozzle` 명령이 지금 탭을 찾는다).
    let first = output_until(&mut a, "first-42");
    assert!(first.contains(&format!("term-{id}.")), "{first:?}");
    // 앱이 끝난 것처럼 연결을 끊는다. 터미널은 살아 있어야 한다.
    drop(a);
    std::thread::sleep(Duration::from_millis(200));

    let mut b = connect(&dir, &token);
    json_reply(&mut b, "welcome");
    write_frame(
        &mut b,
        &Frame::Json(json!({"t": "attach", "id": id, "rows": 30, "cols": 100})),
    )
    .unwrap();
    // The shell still holds the key it started with; the reattaching app takes it back.
    assert_eq!(json_reply(&mut b, "attached")["key"], "key-of-tab");
    // 떨어져 있던 동안의 출력까지 다시 받는다.
    output_until(&mut b, "first-42");
    // Enter is a carriage return to a console.
    let enter: &[u8] = if cfg!(windows) { b"again\r" } else { b"again\n" };
    write_frame(&mut b, &Frame::Data(enter.to_vec())).unwrap();
    output_until(&mut b, "got-again");

    // 없는 번호는 끝난 것으로 알린다.
    let mut c = connect(&dir, &token);
    json_reply(&mut c, "welcome");
    write_frame(&mut c, &Frame::Json(json!({"t": "attach", "id": 999}))).unwrap();
    json_reply(&mut c, "gone");

    // 닫으면 끝을 알리고, 마지막 터미널이었으니 호스트도 끝난다.
    write_frame(&mut b, &Frame::Json(json!({"t": "kill"}))).unwrap();
    json_reply(&mut b, "exit");
    let deadline = Instant::now() + LIMIT;
    loop {
        if let Some(status) = host.try_wait().unwrap() {
            assert!(status.success());
            break;
        }
        assert!(Instant::now() < deadline, "호스트가 끝나지 않았습니다");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!socket_exists(&dir));
    let _ = std::fs::remove_dir_all(&root);
}

/// Kills the host on drop so a failing test does not leave it running.
struct Host(std::process::Child);

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(unix)]
fn start_host(root: &Path) -> (Host, PathBuf, String) {
    let _ = std::fs::remove_dir_all(root);
    std::fs::create_dir_all(root).unwrap();
    let dir = root.join("cozzle");
    let host = Command::new(cli_path())
        .arg("pty-host")
        .env("XDG_RUNTIME_DIR", root)
        .spawn()
        .unwrap();
    let host = Host(host);
    let deadline = Instant::now() + LIMIT;
    loop {
        if let Ok(t) = std::fs::read_to_string(dir.join(format!("pty-v{VERSION}.token")))
            && t.len() == 64
            && UnixStream::connect(dir.join(format!("pty-v{VERSION}.sock"))).is_ok()
        {
            return (host, dir, t);
        }
        assert!(Instant::now() < deadline, "host did not start");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A background job that keeps the terminal open must not keep a dead shell's tab alive.
#[cfg(unix)]
#[test]
fn shell_exit_closes_terminal_despite_background_job() {
    let root = std::env::temp_dir().join(format!("cozzle-pty-bg-{}", std::process::id()));
    let (mut host, dir, token) = start_host(&root);
    let mut a = connect(&dir, &token);
    json_reply(&mut a, "welcome");
    // The job leaves the session, so the terminal stays open after the shell exits on Linux.
    let script = "perl -MPOSIX -e 'setsid; sleep 60' & echo job-$!.; exit 3";
    write_frame(
        &mut a,
        &Frame::Json(json!({
            "t": "spawn", "program": "/bin/sh", "argv": ["/bin/sh", "-c", script],
            "env": [["PATH", "/usr/bin:/bin"]], "cwd": "/", "rows": 24, "cols": 80,
        })),
    )
    .unwrap();
    json_reply(&mut a, "spawned");
    let text = output_until(&mut a, ".");
    let job: i32 = text
        .split("job-")
        .nth(1)
        .and_then(|t| t.split('.').next())
        .and_then(|p| p.trim().parse().ok())
        .unwrap();
    let exit = json_reply(&mut a, "exit");
    // SAFETY: a plain signal to the job this test started.
    unsafe { libc::kill(job, libc::SIGKILL) };
    assert_eq!(exit["code"], 3);
    let deadline = Instant::now() + LIMIT;
    while host.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "host did not exit");
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// A cache cleaner deletes the folder under a running host: its terminals can be reached again.
#[cfg(unix)]
#[test]
fn a_host_makes_its_deleted_files_again() {
    let root = std::env::temp_dir().join(format!("cozzle-pty-cleaned-{}", std::process::id()));
    let (_host, dir, token) = start_host(&root);
    let mut a = connect(&dir, &token);
    json_reply(&mut a, "welcome");
    let mut spawn = echo_shell();
    spawn["t"] = "spawn".into();
    write_frame(&mut a, &Frame::Json(spawn)).unwrap();
    let id = json_reply(&mut a, "spawned")["id"].clone();
    output_until(&mut a, "first-42");
    drop(a);
    // Moved first, so the host does not make files in it while they are deleted.
    let gone = root.join("gone");
    std::fs::rename(&dir, &gone).unwrap();
    std::fs::remove_dir_all(&gone).unwrap();
    let deadline = Instant::now() + LIMIT;
    while UnixStream::connect(dir.join(format!("pty-v{VERSION}.sock"))).is_err() {
        assert!(Instant::now() < deadline, "the socket did not come back");
        std::thread::sleep(Duration::from_millis(20));
    }
    let token = std::fs::read_to_string(dir.join(format!("pty-v{VERSION}.token"))).unwrap();
    let mut b = connect(&dir, &token);
    json_reply(&mut b, "welcome");
    write_frame(&mut b, &Frame::Json(json!({"t": "attach", "id": id, "rows": 24, "cols": 80}))).unwrap();
    json_reply(&mut b, "attached");
    write_frame(&mut b, &Frame::Data(b"hi\n".to_vec())).unwrap();
    output_until(&mut b, "got-hi");
    let _ = std::fs::remove_dir_all(&root);
}

/// A host that ends leaves the socket of the one that took its place.
#[cfg(unix)]
#[test]
fn a_replaced_host_leaves_the_files_of_the_new_one() {
    let root = std::env::temp_dir().join(format!("cozzle-pty-replaced-{}", std::process::id()));
    let (mut host, dir, token) = start_host(&root);
    // The lock file of another host. The held one stays open, so its number is not used again.
    let lock = dir.join(format!("pty-v{VERSION}.lock"));
    std::fs::remove_file(&lock).unwrap();
    std::fs::write(&lock, "").unwrap();
    let mut a = connect(&dir, &token);
    json_reply(&mut a, "welcome");
    write_frame(
        &mut a,
        &Frame::Json(json!({
            "t": "spawn", "program": "/bin/sh", "argv": ["/bin/sh", "-c", "read line"],
            "env": [["PATH", "/usr/bin:/bin"]], "cwd": "/", "rows": 24, "cols": 80,
        })),
    )
    .unwrap();
    json_reply(&mut a, "spawned");
    write_frame(&mut a, &Frame::Data(b"\n".to_vec())).unwrap();
    json_reply(&mut a, "exit");
    let deadline = Instant::now() + LIMIT;
    while host.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "host did not exit");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(socket_exists(&dir));
    let _ = std::fs::remove_dir_all(&root);
}

/// A host that lost its socket keeps the lock. Without a new host no terminal would start again.
#[cfg(unix)]
#[test]
fn a_host_takes_over_from_one_without_a_socket() {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    let root = std::env::temp_dir().join(format!("cozzle-pty-lost-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("cozzle");
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).unwrap();
    let held = std::fs::File::create(dir.join(format!("pty-v{VERSION}.lock"))).unwrap();
    held.set_permissions(std::fs::Permissions::from_mode(0o600)).unwrap();
    held.try_lock().unwrap();
    let host = Command::new(cli_path()).arg("pty-host").env("XDG_RUNTIME_DIR", &root).spawn().unwrap();
    let mut host = Host(host);
    let deadline = Instant::now() + LIMIT;
    while UnixStream::connect(dir.join(format!("pty-v{VERSION}.sock"))).is_err() {
        assert!(host.0.try_wait().unwrap().is_none(), "the host gave up");
        assert!(Instant::now() < deadline, "no socket");
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// The number after `name-` that a program printed, waiting for it.
#[cfg(target_os = "macos")]
fn printed_pid(s: &mut UnixStream, text: &mut String, name: &str) -> i32 {
    loop {
        let found = text.split(&format!("{name}-")).skip(1).find_map(|t| t.split_once('.')?.0.parse().ok());
        if let Some(pid) = found {
            return pid;
        }
        *text += &output_until(s, ".");
    }
}

/// Closing a terminal whose shell `login` started, as the app starts it on macOS, ends the shell, its
/// jobs and a foreground program that does not react to the hang-up. Detached programs live on.
#[cfg(target_os = "macos")]
#[test]
fn closing_a_login_shell_ends_its_programs_but_not_detached_ones() {
    // `!` stays a plain character, as in `$!`.
    close_login_shell("zsh", "/bin/zsh -f", "% ", "setopt nobanghist\n");
}

#[cfg(target_os = "macos")]
#[test]
fn closing_a_login_bash_ends_its_programs_but_not_detached_ones() {
    close_login_shell("bash", "/bin/bash --noprofile --norc", "$ ", "set +H\n");
}

/// The program `pid` runs; None when it has ended, also when nobody has collected it yet (a zombie).
#[cfg(target_os = "macos")]
fn running(pid: i32) -> Option<String> {
    let out = Command::new("/bin/ps").args(["-o", "stat=,comm=", "-p", &pid.to_string()]).output().unwrap();
    let line = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    let (stat, program) = line.split_once(char::is_whitespace)?;
    (!stat.starts_with('Z')).then(|| program.trim().to_owned())
}

#[cfg(target_os = "macos")]
fn close_login_shell(name: &str, shell: &str, prompt: &str, setup: &str) {
    let root = std::env::temp_dir().join(format!("cozzle-pty-login-{name}-{}", std::process::id()));
    let (mut host, dir, token) = start_host(&root);
    let mut a = connect(&dir, &token);
    json_reply(&mut a, "welcome");
    let user = String::from_utf8(Command::new("id").arg("-un").output().unwrap().stdout).unwrap();
    write_frame(
        &mut a,
        &Frame::Json(json!({
            "t": "spawn", "program": "/usr/bin/login",
            "argv": ["/usr/bin/login", "-q", "-flp", user.trim(), "/bin/bash", "--noprofile", "--norc",
                "-c", format!("exec -l {shell}")],
            "env": [["PATH", "/usr/bin:/bin"], ["TERM", "xterm-256color"]],
            "cwd": "/", "rows": 24, "cols": 200,
        })),
    )
    .unwrap();
    json_reply(&mut a, "spawned");
    // The prompt: what is typed before it can be dropped while the shell sets up the terminal.
    output_until(&mut a, prompt);
    let script = setup.to_owned() + concat!(
        "echo shell-$$.; sleep 600 & echo job-$!.; nohup sleep 600 >/dev/null 2>&1 & echo nohup-$!.\n",
        "sleep 600 & echo disown-$!.; disown\n",
        "perl -MPOSIX -e '$|=1; exit if fork; setsid; print \"setsid-$$.\"; sleep 600'\n",
        "perl -e '$|=1; $SIG{HUP}=sub{}; print \"front-$$.\"; sleep 1 while 1'\n",
    );
    write_frame(&mut a, &Frame::Data(script.as_bytes().to_vec())).unwrap();
    let mut text = String::new();
    let mut pid = |name| printed_pid(&mut a, &mut text, name);
    let ended = [pid("shell"), pid("job"), pid("front")];
    let kept = [pid("nohup"), pid("disown"), pid("setsid")];
    let alive = |pid: i32| running(pid).is_some();
    // A job is a copy of the shell until it starts its program, and zsh loses a hang-up in that moment.
    let started = Instant::now() + LIMIT;
    for job in [ended[1], kept[0], kept[1]] {
        while !running(job).is_some_and(|program| program.ends_with("sleep")) {
            assert!(Instant::now() < started, "job {job} did not start: {:?}", running(job));
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert!(ended.iter().chain(&kept).all(|p| alive(*p)), "{text:?}");

    write_frame(&mut a, &Frame::Json(json!({"t": "kill"}))).unwrap();
    json_reply(&mut a, "exit");
    // The host stays until the foreground program is gone, then ends as its last terminal closed.
    let deadline = Instant::now() + Duration::from_secs(20);
    while host.0.try_wait().unwrap().is_none() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    let left = ended.map(alive);
    let detached = kept.map(alive);
    for pid in ended.into_iter().chain(kept).filter(|p| alive(*p)) {
        // SAFETY: a plain signal to a program this test started.
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
    assert!(host.0.try_wait().unwrap().is_some(), "host did not exit");
    assert_eq!(left, [false; 3], "shell, job, front still running");
    assert_eq!(detached, [true; 3], "nohup, disown, setsid must survive");
    let _ = std::fs::remove_dir_all(&root);
}

/// Runs a shell (started as `program`) that prints Claude Code's status query and reads a line,
/// and returns what it read.
#[cfg(unix)]
fn answer_to_status_query(dir: &Path, token: &str, program: &Path) -> String {
    let mut a = connect(dir, token);
    json_reply(&mut a, "welcome");
    let script = r"printf '\033]7501;?\007asked.\n'; read x; echo got-$x.";
    write_frame(
        &mut a,
        &Frame::Json(json!({
            "t": "spawn", "program": program, "argv": [program, "-c", script],
            "env": [["PATH", "/usr/bin:/bin"]], "cwd": "/", "rows": 24, "cols": 80,
        })),
    )
    .unwrap();
    json_reply(&mut a, "spawned");
    output_until(&mut a, "asked.");
    std::thread::sleep(Duration::from_millis(200));
    write_frame(&mut a, &Frame::Data(b"ok\n".to_vec())).unwrap();
    let mut text = output_until(&mut a, "got-");
    while !text.rsplit("got-").next().unwrap().contains('.') {
        text += &output_until(&mut a, ".");
    }
    text.rsplit("got-").next().unwrap().to_owned()
}

/// The host answers Claude Code's status query, but output of other programs that only looks like it
/// must not make the host type into the terminal.
#[cfg(unix)]
#[test]
fn status_query_is_answered_only_for_claude_code() {
    let root = std::env::temp_dir().join(format!("cozzle-pty-osc-{}", std::process::id()));
    // A host ends with its last terminal, so each shell gets its own.
    let (host, dir, token) = start_host(&root);
    assert!(answer_to_status_query(&dir, &token, Path::new("/bin/sh")).starts_with("ok."));
    drop(host);
    let (_host, dir, token) = start_host(&root);
    let claude = root.join("claude");
    std::os::unix::fs::symlink("/bin/sh", &claude).unwrap();
    let read = answer_to_status_query(&dir, &token, &claude);
    assert!(read.starts_with("\x1b]7501;?\x07ok."), "{read:?}");
    let _ = std::fs::remove_dir_all(&root);
}

/// Hosts started at the same time leave one host, and the token file is that host's.
#[test]
fn hosts_started_together_agree_on_one() {
    let root = std::env::temp_dir().join(format!("cozzle-pty-race-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let dir = root.join("cozzle");
    let mut hosts: Vec<Host> = (0..4)
        .map(|_| {
            Host(
                Command::new(cli_path())
                    .arg("pty-host")
                    .env("XDG_RUNTIME_DIR", &root)
                    .spawn()
                    .unwrap(),
            )
        })
        .collect();
    let deadline = Instant::now() + LIMIT;
    loop {
        let running = hosts
            .iter_mut()
            .map(|h| h.0.try_wait().unwrap().is_none())
            .filter(|running| *running)
            .count();
        if running == 1 {
            break;
        }
        assert!(Instant::now() < deadline, "{running} hosts still running");
        std::thread::sleep(Duration::from_millis(50));
    }
    let token = std::fs::read_to_string(dir.join(format!("pty-v{VERSION}.token"))).unwrap();
    let mut a = connect(&dir, &token);
    json_reply(&mut a, "welcome");
    drop(hosts);
    let _ = std::fs::remove_dir_all(&root);
}

/// The CLI under test. nextest sets the variable at run time to where it unpacked an archive built
/// on another machine; plain `cargo test` sets it only at build time.
fn cli_path() -> PathBuf {
    std::env::var_os("CARGO_BIN_EXE_cozzle-cli").map_or_else(
        || PathBuf::from(env!("CARGO_BIN_EXE_cozzle-cli")),
        PathBuf::from,
    )
}

/// Claude Code sends a picture once. An app that reattaches gets it, also when more output came since
/// than the host keeps, and when the pictures are larger than one frame.
#[cfg(unix)]
#[test]
fn a_picture_outlives_the_output_it_came_with() {
    let root = std::env::temp_dir().join(format!("cozzle-pty-picture-{}", std::process::id()));
    let (_host, dir, token) = start_host(&root);
    let mut a = connect(&dir, &token);
    json_reply(&mut a, "welcome");
    // The end of the output is seen by a file: an app that reads slower than the shell writes is let go.
    let done = root.join("done");
    let script = r#"printf '\033_Ga=T,U=1,q=2,i=7,c=2,r=1,f=24,s=1,v=1;AAAA\033\\'; part=$(head -c 4096 /dev/zero | tr '\0' A); printf '\033_Ga=T,U=1,i=8,m=1;\033\\'; i=0; while [ $i -lt 1200 ]; do printf '\033_Gm=1;%s\033\\' $part; i=$((i+1)); done; printf '\033_Gm=0;\033\\'; head -c 2200000 /dev/zero | tr '\0' x; : > "$DONE"; read line"#;
    let mut spawn = echo_shell();
    spawn["t"] = "spawn".into();
    spawn["program"] = "/bin/sh".into();
    spawn["argv"] = json!(["/bin/sh", "-c", script]);
    spawn["env"].as_array_mut().unwrap().push(json!(["DONE", done]));
    write_frame(&mut a, &Frame::Json(spawn)).unwrap();
    let id = json_reply(&mut a, "spawned")["id"].clone();
    drop(a);
    let deadline = Instant::now() + LIMIT;
    while !done.exists() {
        assert!(Instant::now() < deadline, "the shell did not finish");
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut b = connect(&dir, &token);
    json_reply(&mut b, "welcome");
    write_frame(&mut b, &Frame::Json(json!({"t": "attach", "id": id, "rows": 24, "cols": 80}))).unwrap();
    let pictures = json_reply(&mut b, "attached")["pictures"].as_u64().unwrap();
    assert!(pictures > 1, "they do not fit one frame");
    let replay = output_until(&mut b, "a=T,U=1");
    assert!(replay.starts_with("\x1b_Ga=T,U=1,i=7,"), "{:?}", replay.get(..80));
    for _ in 1..pictures {
        assert!(output_until(&mut b, "\x1b_G").starts_with("\x1b_G"));
    }
    assert!(!output_until(&mut b, "xxxx").contains("\x1b_Ga="), "the output comes right after them");
    write_frame(&mut b, &Frame::Json(json!({"t": "kill"}))).unwrap();
    json_reply(&mut b, "exit");
    let _ = std::fs::remove_dir_all(&root);
}
