//! Stand-ins for the host CLIs (`gh`, `glab`, `tea`) and for `ssh` in the app's tests
//! (`app::test_ui::FakeCli`). Not shipped; nothing here reaches the network.
//!
//! A test copies this program into a folder under the CLI's name and runs it from there. The name it
//! was started as (argv[0]) says which program it plays, and `fake-cli.json` next to it scripts the
//! answers. Every call is appended to `calls.log` there as one JSON line
//! (`{"cli", "args", "stdin"}`), so a test can check what the app asked.
//!
//! `fake-cli.json`:
//! - `rules`: `[{"cli", "has": [..], "out", "err", "code"}]`. The first rule for this CLI whose `has`
//!   strings all appear in the arguments answers: `out` on stdout, `err` on stderr, exit `code`
//!   (default 0). No rule: exit 1 with "fake: no rule".
//! - `ssh_down`: as `ssh`, refuse every connection (exit 255) instead of running the command.
//!
//! As `ssh`, it drops the options up to `--` and the destination, and runs the remote command here
//! with `sh -c`, the way a server's login shell would (like `scripts/fake-ssh`).
//!
//! Run as a test (any other name) it exits at once.
#![allow(clippy::disallowed_methods)] // see clippy.toml

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, exit};

use serde_json::{Value, json};

fn main() {
    let mut args = std::env::args();
    let me = PathBuf::from(args.next().unwrap_or_default());
    let args: Vec<String> = args.collect();
    let cli = me
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    if !matches!(cli.as_str(), "gh" | "glab" | "tea" | "ssh") {
        return;
    }
    let dir = me.parent().map(Path::to_path_buf).unwrap_or_default();
    let config: Value = std::fs::read_to_string(dir.join("fake-cli.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null);
    let mut stdin = String::new();
    if cli != "ssh" {
        let _ = std::io::stdin().read_to_string(&mut stdin);
    }
    if let Ok(mut log) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("calls.log"))
    {
        let _ = writeln!(log, "{}", json!({"cli": cli, "args": args, "stdin": stdin}));
    }
    if cli == "ssh" {
        ssh(&args, config["ssh_down"] == true);
    }
    let rule = config["rules"].as_array().into_iter().flatten().find(|r| {
        r["cli"] == cli.as_str()
            && r["has"]
                .as_array()
                .into_iter()
                .flatten()
                .all(|h| args.iter().any(|a| Some(a.as_str()) == h.as_str()))
    });
    let Some(rule) = rule else {
        eprintln!("fake: no rule");
        exit(1);
    };
    print!("{}", rule["out"].as_str().unwrap_or_default());
    eprint!("{}", rule["err"].as_str().unwrap_or_default());
    let _ = std::io::stdout().flush();
    exit(rule["code"].as_i64().unwrap_or(0) as i32);
}

fn ssh(args: &[String], down: bool) -> ! {
    let Some(at) = args.iter().position(|a| a == "--") else {
        eprintln!("fake-ssh: no --");
        exit(255);
    };
    if down {
        eprintln!("fake-ssh: connection refused");
        exit(255);
    }
    // After `--`: the destination, then the remote command line.
    let line = args[at + 2..].join(" ");
    let status = Command::new("sh").args(["-c", &line]).status();
    exit(status.ok().and_then(|s| s.code()).unwrap_or(255));
}
