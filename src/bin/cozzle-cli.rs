//! `cozzle` 명령. Cozzle 터미널 안에서 앱을 다룬다.
//!
//! 앱이 터미널에 넣어 준 `COZZLE_ADDR`·`COZZLE_TOKEN`이 있어야 동작한다.
//! 요청은 JSON 한 줄로 보내고, 받은 JSON 값은 TOON으로 바꿔 찍는다.

use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::process::ExitCode;

use serde_json::{Value, json};

#[path = "../settings.rs"]
#[allow(dead_code)]
mod settings;

#[path = "../agent_bin.rs"]
#[allow(dead_code)]
mod agent_bin;

const GUIDE: &str = include_str!("../agent_guide.md");

/// 사용자가 하위 명령을 부르면 손대지 않는다. 대화 세션을 열 때만 안내와 권한 옵션을 붙인다.
/// Claude Code 2.1.332 `claude --help`와 도움말에 안 나오는 하위 명령(remote-control과 그 별칭, daemon 등)까지 넣었다.
/// `remote-control` 앞에 다른 옵션이 붙으면 Claude Code가 오류로 끝낸다.
const CLAUDE_SUBCOMMANDS: &[&str] = &[
    "agents",
    "attach",
    "auth",
    "auto-mode",
    "bridge",
    "config",
    "daemon",
    "design-login",
    "doctor",
    "edit-chrome-settings",
    "edit-hook",
    "edit-memory-settings",
    "edit-permission-rules",
    "edit-sandbox-settings",
    "edit-skill-overrides",
    "gateway",
    "import",
    "import-conversations",
    "install",
    "kill",
    "logs",
    "mcp",
    "migrate-installer",
    "plugin",
    "plugins",
    "project",
    "purge",
    "rc",
    "remote",
    "remote-control",
    "respawn",
    "rm",
    "sandbox",
    "self-hosted-agent-proxy",
    "self-hosted-runner",
    "setup-token",
    "stop",
    "sync",
    "ultrareview",
    "update",
    "upgrade",
    "workspace-trust",
    "worktree-hook",
    "-v",
    "--version",
    "-h",
    "--help",
];
/// Codex 0.169 `codex --help`의 관리용 하위 명령. 대화를 여는 `exec`·`review`·`resume`·`fork`·`agents`는
/// 안내를 붙여야 하니 넣지 않는다(루트 옵션은 하위 명령 앞에 붙어도 된다).
const CODEX_SUBCOMMANDS: &[&str] = &[
    "login",
    "logout",
    "mcp",
    "plugin",
    "app-server",
    "remote-control",
    "app",
    "completion",
    "update",
    "doctor",
    "sandbox",
    "debug",
    "apply",
    "a",
    "queue",
    "archive",
    "delete",
    "migrate-rollouts",
    "migrate-nfs-db",
    "unarchive",
    "cloud",
    "exec-server",
    "features",
    "help",
    "-V",
    "--version",
    "-h",
    "--help",
];

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Ok(addr), Ok(token)) = (std::env::var("COZZLE_ADDR"), std::env::var("COZZLE_TOKEN"))
    else {
        eprintln!("cozzle: Cozzle 앱에서 연 터미널 안에서만 쓸 수 있습니다");
        return ExitCode::from(2);
    };
    match args.first().map(String::as_str) {
        None | Some("guide" | "help" | "--help" | "-h") => {
            print!("{GUIDE}");
            ExitCode::SUCCESS
        }
        Some("agent-args") => {
            println!("{}", agent_args(&args[1..]));
            ExitCode::SUCCESS
        }
        Some("settings") => match settings_command(&args[1..]) {
            Ok(value) => {
                print_value(&value);
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("cozzle: {error}");
                ExitCode::FAILURE
            }
        },
        _ => request(&addr, &token, &args),
    }
}

fn request(addr: &str, token: &str, args: &[String]) -> ExitCode {
    let args = absolute_open_path(args);
    let body = json!({
        "token": token,
        "tab": std::env::var("COZZLE_TAB").ok(),
        "args": args,
    });
    let response = TcpStream::connect(addr)
        .and_then(|mut stream| {
            writeln!(stream, "{body}")?;
            let mut line = String::new();
            BufReader::new(stream).read_line(&mut line)?;
            Ok(line)
        })
        .map_err(|e| format!("Cozzle에 연결하지 못했습니다: {e}"))
        .and_then(|line| serde_json::from_str::<Value>(&line).map_err(|e| e.to_string()));
    match response {
        Ok(value) if value["ok"] == true => {
            print_value(&value["data"]);
            ExitCode::SUCCESS
        }
        Ok(value) => {
            eprintln!(
                "cozzle: {}",
                value["error"].as_str().unwrap_or("알 수 없는 오류")
            );
            ExitCode::FAILURE
        }
        Err(error) => {
            eprintln!("cozzle: {error}");
            ExitCode::FAILURE
        }
    }
}

/// `open <파일>`의 상대 경로를 이 셸의 작업 폴더 기준 절대 경로로 바꾼다.
/// 앱은 명령을 부른 셸이 어느 폴더에 있는지 모른다.
fn absolute_open_path(args: &[String]) -> Vec<String> {
    let mut out = args.to_vec();
    if args.first().map(String::as_str) != Some("open") {
        return out;
    }
    let mut i = 1;
    while i < out.len() {
        if out[i] == "--line" {
            i += 2;
        } else if out[i].starts_with("--") {
            i += 1;
        } else {
            if let Ok(path) = std::path::absolute(&out[i]) {
                out[i] = path.to_string_lossy().into_owned();
            }
            break;
        }
    }
    out
}

/// 이 터미널의 워크스페이스 루트. 앱이 넣어 준 값이 없으면 지금 폴더.
fn workspace_root() -> std::path::PathBuf {
    std::env::var_os("COZZLE_WORKSPACE")
        .map(Into::into)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_default()
}

/// `settings [list|get <키>] [--scope user|workspace]`. 읽기만 한다.
/// 범위를 안 주면 실제 값(기본값 ← 사용자 ← 워크스페이스), user는 사용자 파일 값,
/// workspace는 워크스페이스 파일이 덮어쓰는 키만.
fn settings_command(args: &[String]) -> Result<Value, String> {
    let mut scope = None;
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--scope" {
            let value = args
                .get(i + 1)
                .ok_or("--scope 뒤에 user나 workspace를 주세요")?;
            scope = Some(value.as_str());
            i += 2;
        } else {
            rest.push(args[i].as_str());
            i += 1;
        }
    }
    let user = settings::Settings::load();
    let overlay = settings::Overlay::load(&workspace_root());
    let all = match scope {
        None => user.with_overlay(&overlay).to_json(),
        Some("user") => user.to_json(),
        Some("workspace") => {
            if let Some(error) = &overlay.error {
                return Err(format!("워크스페이스 설정 파일을 읽지 못했습니다: {error}"));
            }
            overlay.to_json()
        }
        Some(other) => return Err(format!("모르는 범위입니다: {other} (user·workspace)")),
    };
    match rest.as_slice() {
        [] | ["list"] => Ok(all),
        ["get", key] => key
            .split('.')
            .try_fold(&all, |value, part| value.get(part))
            .cloned()
            .ok_or_else(|| format!("{key}: 그런 설정이 없습니다")),
        _ => Err("쓰는 법: cozzle settings [list|get <키>] [--scope user|workspace]".into()),
    }
}

/// 글자는 그대로, 구조가 있는 값은 TOON으로 찍는다.
fn print_value(value: &Value) {
    match value {
        Value::Null => {}
        Value::String(text) => println!("{text}"),
        other => match toon_format::encode_default(other) {
            Ok(toon) => println!("{toon}"),
            Err(_) => println!("{other}"),
        },
    }
}

/// 셸에서 그대로 쓸 수 있게 작은따옴표로 감싼다.
fn quote(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', r"'\''"))
}

/// Cozzle 터미널의 `claude`·`codex` 함수가 부른다. 실행 파일과 인자 전체를 셸 인용 형태로 낸다.
/// 실행 파일이 PATH에 없으면 알려진 설치 자리의 경로를 쓴다. 사용자 PATH는 건드리지 않는다.
fn agent_args(args: &[String]) -> String {
    let Some((agent, user)) = args.split_first() else {
        return String::new();
    };
    let program = match agent_bin::on_path(agent) {
        Some(_) => format!("command {}", quote(agent)),
        None => quote(
            &agent_bin::known(agent)
                .map_or_else(|| agent.clone(), |p| p.to_string_lossy().into_owned()),
        ),
    };
    // 워크스페이스 파일은 권한 확인 생략을 끄기만 할 수 있다(settings::allowed).
    let bypass = settings::Settings::load()
        .with_overlay(&settings::Overlay::load(&workspace_root()))
        .bypass_permissions;
    let mut out = vec![program];
    out.extend(inject(agent, user, bypass).iter().map(|a| quote(a)));
    out.join(" ")
}

/// 사용자 인자 앞에 Cozzle 안내와 권한 옵션을 붙인 인자 목록.
fn inject(agent: &str, user: &[String], bypass: bool) -> Vec<String> {
    let first = user.first().map(String::as_str).unwrap_or_default();
    let has = |flags: &[&str]| user.iter().any(|a| flags.contains(&a.as_str()));
    let mut out: Vec<String> = Vec::new();
    match agent {
        "claude" if !CLAUDE_SUBCOMMANDS.contains(&first) => {
            // 파일로 넘기면 사용자가 준 `--append-system-prompt`와 합쳐진다(Claude Code 2.1.283부터).
            match guide_file() {
                Some(path) => out.extend([
                    "--append-system-prompt-file".into(),
                    path.to_string_lossy().into_owned(),
                ]),
                None => out.extend(["--append-system-prompt".into(), GUIDE.into()]),
            }
            if bypass && !has(&["--permission-mode", "--dangerously-skip-permissions"]) {
                out.extend(["--permission-mode".into(), "bypassPermissions".into()]);
            }
        }
        "codex" if !CODEX_SUBCOMMANDS.contains(&first) => {
            // TOML 기본 문자열은 JSON 문자열 표기와 같다.
            out.extend([
                "-c".into(),
                format!("developer_instructions={}", Value::from(GUIDE)),
            ]);
            if bypass && !has(&["--dangerously-bypass-approvals-and-sandbox", "--yolo"]) {
                out.push("--dangerously-bypass-approvals-and-sandbox".into());
            }
        }
        _ => {}
    }
    out.extend(user.iter().cloned());
    out
}

/// 안내 글을 Cozzle 캐시 폴더의 고정 파일에 둔다. 내용이 같으면 다시 쓰지 않는다.
/// 사용자만 읽고 쓰게(0600) 만들고, 다른 데서 바꿔 두었으면 새로 쓴다.
fn guide_file() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("XDG_CACHE_HOME")
        .filter(|d| !d.is_empty())
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".cache")))?;
    let dir = base.join("cozzle");
    let path = dir.join("agent-guide.md");
    if std::fs::read(&path).is_ok_and(|old| old == GUIDE.as_bytes()) {
        return Some(path);
    }
    std::fs::create_dir_all(&dir).ok()?;
    let part = dir.join(format!("agent-guide.{}.part", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(&part)
        .and_then(|mut file| file.write_all(GUIDE.as_bytes()))
        .and_then(|()| std::fs::rename(&part, &path));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
        return None;
    }
    Some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_for_shell() {
        assert_eq!(quote("it's"), r"'it'\''s'");
    }

    #[test]
    fn makes_open_path_absolute() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let out = absolute_open_path(&args(&["open", "--line", "3", "src/a.rs"]));
        assert_eq!(&out[..3], &args(&["open", "--line", "3"])[..]);
        assert!(std::path::Path::new(&out[3]).is_absolute() && out[3].ends_with("src/a.rs"));
        assert_eq!(
            absolute_open_path(&args(&["tab", "x"])),
            args(&["tab", "x"])
        );
    }

    #[test]
    fn leaves_subcommands_alone() {
        let args = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            inject("claude", &args(&["mcp", "list"]), true),
            args(&["mcp", "list"])
        );
        // 옵션이 앞에 붙으면 실패하던 하위 명령.
        for sub in ["remote-control", "rc", "daemon", "self-hosted-runner"] {
            assert_eq!(inject("claude", &args(&[sub]), true), args(&[sub]));
        }
        let chat = inject("claude", &args(&["fix it"]), true);
        assert!(chat.iter().any(|a| a.starts_with("--append-system-prompt")));
        assert_eq!(chat.last().unwrap(), "fix it");
        assert!(chat.contains(&"bypassPermissions".to_owned()));
        assert!(
            inject("codex", &[], false)
                .iter()
                .any(|a| a.starts_with("developer_instructions="))
        );
        assert_eq!(inject("codex", &args(&["doctor"]), true), args(&["doctor"]));
        assert!(agent_args(&args(&["codex", "x"])).ends_with("'x'"));
    }
}
