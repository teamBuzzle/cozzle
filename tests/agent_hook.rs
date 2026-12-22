//! `agent-hook` ties its record to the agent that ran it, on every platform.
#![allow(clippy::disallowed_methods)] // see clippy.toml

use std::io::Write as _;
use std::process::{Command, Stdio};

use serde_json::{Value, json};

/// The pids in the record left by a hook that this process runs, naming `pid` as the agent.
fn recorded(name: &str, pid: u32) -> Vec<u32> {
    let root = std::env::temp_dir().join(format!("cozzle-agent-hook-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&root).expect("the temp folder is writable");
    // nextest sets the variable at run time to where it unpacked an archive built on another machine.
    let cli = std::env::var_os("CARGO_BIN_EXE_cozzle-cli").unwrap_or_else(|| env!("CARGO_BIN_EXE_cozzle-cli").into());
    let mut hook = Command::new(cli)
        .args(["agent-hook", "--agent", "opencode", &pid.to_string()])
        .env("HOME", &root)
        .env("USERPROFILE", &root)
        .env("XDG_STATE_HOME", &root)
        .env("XDG_RUNTIME_DIR", &root)
        .env_remove("COZZLE_ADDR")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("the CLI starts");
    let event = json!({"type": "session.status", "session_id": "ses_test", "status": "busy"});
    hook.stdin.take().expect("stdin is piped").write_all(event.to_string().as_bytes()).expect("the hook reads it");
    assert!(hook.wait().expect("the hook ends").success());
    let record = std::fs::read(root.join("cozzle/agents/ses_test.state")).expect("the hook left a record");
    let _ = std::fs::remove_dir_all(&root);
    let record: Value = serde_json::from_slice(&record).expect("the record is JSON");
    serde_json::from_value(record["pids"].clone()).expect("the record lists pids")
}

#[test]
fn a_record_belongs_to_the_agent_that_ran_the_hook() {
    let me = std::process::id();
    assert!(recorded("own", me).contains(&me));
    // A pid that is not an ancestor is another agent's, or made up.
    let forged = recorded("forged", 999_999_999);
    assert!(forged.contains(&me) && !forged.contains(&999_999_999), "{forged:?}");
}
