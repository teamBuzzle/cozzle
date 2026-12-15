//! 앱을 다시 켠 뒤 살아남은 셸의 `cozzle` 명령: 환경 변수의 옛 주소가 죽었으면 앱 파일에서 지금 앱을 찾아
//! 그 토큰으로 다시 보내는지, 앱 파일이 안전하지 않으면 믿지 않는지. HOME·XDG_RUNTIME_DIR은 격리한다.
#![cfg(unix)]
#![allow(clippy::disallowed_methods)] // see clippy.toml

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::Value;

#[path = "../src/pty_proto.rs"]
#[allow(dead_code)]
mod pty_proto;

/// 요청 하나를 받아 그 줄을 돌려주는 가짜 앱.
fn fake_app() -> (String, std::thread::JoinHandle<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap().to_string();
    let handle = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut line = String::new();
        BufReader::new(stream.try_clone().unwrap())
            .read_line(&mut line)
            .unwrap();
        let mut stream = stream;
        writeln!(stream, r#"{{"ok":true,"data":"found-new-app"}}"#).unwrap();
        serde_json::from_str(&line).unwrap()
    });
    (addr, handle)
}

/// 닫힌 포트(옛 앱의 주소).
fn dead_addr() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.local_addr().unwrap().to_string()
}

fn cli(root: &Path, addr: &str, pid: &str) -> Output {
    Command::new(cli_path())
        .arg("status")
        .env_clear()
        .env("HOME", root)
        .env("XDG_RUNTIME_DIR", root)
        .env("PATH", "/usr/bin:/bin")
        .env("COZZLE_ADDR", addr)
        .env("COZZLE_TOKEN", "0ld")
        .env("COZZLE_TAB", "3")
        .env("COZZLE_TERM", "41")
        .env("COZZLE_PID", pid)
        .output()
        .unwrap()
}

#[test]
fn stale_env_falls_back_to_the_app_file() {
    let root = std::env::temp_dir().join(format!("cozzle-disc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let dir = root.join("cozzle");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();
    let write = |addr: &str| {
        pty_proto::write_endpoint_in(
            &dir,
            &pty_proto::Endpoint {
                addr: addr.into(),
                token: "beef".into(),
                // 살아 있는 프로세스(이 테스트)를 앱으로 적는다.
                pid: std::process::id(),
                started: 1,
            },
        )
        .unwrap();
    };

    // 옛 앱 포트가 닫혀 있으면 앱 파일의 주소·토큰으로 다시 보낸다. 터미널 번호도 함께 간다.
    let (addr, app) = fake_app();
    write(&addr);
    let out = cli(&root, &dead_addr(), &std::process::id().to_string());
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).contains("found-new-app"));
    let request = app.join().unwrap();
    assert_eq!(request["token"], "beef");
    assert_eq!(request["term"], "41");
    assert_eq!(request["tab"], "3");
    assert_eq!(request["args"][0], "status");

    // 셸을 띄운 앱이 끝났으면(COZZLE_PID가 없는 번호) 옛 주소를 건드리지 않고 바로 앱 파일을 본다.
    let (addr, app) = fake_app();
    write(&addr);
    let (old, old_app) = fake_app();
    let out = cli(&root, &old, &i32::MAX.to_string());
    assert!(out.status.success(), "{out:?}");
    assert_eq!(app.join().unwrap()["token"], "beef");
    drop(old_app);

    // A second app started later and was killed, leaving its file: the CLI still reaches the live app
    // instead of failing on the dead one (the bug where every command in a kept terminal failed).
    let (addr, app) = fake_app();
    write(&addr);
    let killed = i32::MAX as u32;
    let (killed_addr, killed_app) = fake_app();
    pty_proto::write_endpoint_in(
        &dir,
        &pty_proto::Endpoint {
            addr: killed_addr,
            token: "dead".into(),
            pid: killed,
            started: 2,
        },
    )
    .unwrap();
    let out = cli(&root, &dead_addr(), &killed.to_string());
    assert!(out.status.success(), "{out:?}");
    assert_eq!(app.join().unwrap()["token"], "beef");
    drop(killed_app);
    let _ = std::fs::remove_file(dir.join(format!("app-{killed}.json")));

    // 남이 읽을 수 있는 앱 파일은 믿지 않는다: 다시 보내지 않고 연결 실패로 끝난다.
    let (addr, _app) = fake_app();
    write(&addr);
    let file = dir.join(format!("app-{}.json", std::process::id()));
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    let out = cli(&root, &dead_addr(), &std::process::id().to_string());
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("beef") && !err.contains("0ld"), "{err}");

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
