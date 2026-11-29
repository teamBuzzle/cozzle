//! 탭에서 도는 Claude Code의 작업 상태(작업 중·입력 대기).
//!
//! Claude Code는 `<설정 폴더>/sessions/<pid>.json`의 `status`(`busy`·`waiting`·`idle`·`shell`)와
//! `waitingFor`(예: `input needed`)를 갱신한다. 이 파일이 없는 판(예: `--resume`으로 연 세션)도 있어,
//! cozzle이 붙인 훅(`cozzle agent-hook`)이 남기는 `<상태 폴더>/<세션 id>.state`를 함께 읽는다.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::i18n::tr;
use crate::sessions;

/// 입력 대기로 바뀐 뒤 알림을 띄우기까지 기다리는 시간.
/// 그사이 Claude Code가 터미널 알림을 직접 보내면 겹치지 않게 그쪽만 둔다.
const SETTLE: Duration = Duration::from_millis(1500);

#[derive(Clone, PartialEq, Debug)]
pub enum State {
    Busy,
    /// 사용자의 답을 기다린다. 무엇을 기다리는지 적혀 있으면 함께 둔다.
    Waiting(Option<String>),
}

impl State {
    pub fn label(&self) -> &'static str {
        match self {
            State::Busy => tr("agent.state.busy"),
            State::Waiting(_) => tr("agent.state.waiting"),
        }
    }
}

/// 그 pid의 Claude Code 상태. 작업 중·입력 대기가 아니면 None.
/// 세션 정보 파일에 상태가 적혀 있으면 그것을, 없으면 훅이 남긴 상태를 따른다.
pub fn read(pid: u32) -> Option<State> {
    match sessions::claude_pid_info(pid) {
        Some(info) if info["status"].is_string() => parse(&info),
        _ => hook_state(&sessions::statusline_dir()?, pid),
    }
}

fn parse(info: &Value) -> Option<State> {
    match info["status"].as_str()? {
        "busy" => Some(State::Busy),
        "waiting" => Some(State::Waiting(
            info["waitingFor"]
                .as_str()
                .map(str::trim)
                .filter(|w| !w.is_empty())
                .map(str::to_owned),
        )),
        _ => None,
    }
}

/// 훅이 남기는 상태 파일의 확장자. 상태 줄 파일(`.json`)과 섞이지 않게 따로 둔다.
const STATE_EXT: &str = "state";
/// 기다림 알림 글을 이보다 길게 남기지 않는다.
#[allow(dead_code)] // 훅은 cozzle-cli만 받는다.
const MESSAGE_MAX: usize = 200;
/// 중단 표시를 찾으려고 기록 끝에서 읽는 양.
const TAIL_BYTES: u64 = 256 * 1024;

/// 훅 입력(JSON) 하나를 상태 파일에 반영한다. 모르는 이벤트·알림은 건드리지 않는다.
/// `pids`는 훅을 부른 Claude Code 프로세스 후보(셸의 부모, 우리의 부모)다.
#[allow(dead_code)]
pub fn apply_hook(dir: &Path, input: &Value, pids: &[u32]) {
    let Some(id) = input["session_id"]
        .as_str()
        .filter(|id| sessions::safe_id(id))
    else {
        return;
    };
    let name = format!("{id}.{STATE_EXT}");
    let Some((state, message)) = hook_event(input) else {
        return;
    };
    if state == "end" {
        let _ = std::fs::remove_file(dir.join(name));
        return;
    }
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    let record = serde_json::json!({
        "state": state,
        "message": message,
        "pids": pids,
        "transcript": input["transcript_path"].as_str(),
        "at": at,
    });
    write_private(dir, &name, record.to_string().as_bytes());
}

/// 훅 이벤트가 뜻하는 (상태, 기다리는 것). 상태는 `busy`·`waiting`·`idle`·`end`.
#[allow(dead_code)]
fn hook_event(input: &Value) -> Option<(&'static str, Option<String>)> {
    match input["hook_event_name"].as_str()? {
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" => Some(("busy", None)),
        "Stop" | "SessionStart" => Some(("idle", None)),
        "SessionEnd" => Some(("end", None)),
        "Notification" => {
            let message = input["message"]
                .as_str()
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .map(|m| m.chars().take(MESSAGE_MAX).collect());
            match input["notification_type"].as_str() {
                // 오래 쉬면 오는 알림은 이미 끝난 차례다.
                Some("idle_prompt") => Some(("idle", None)),
                // 종류를 안 주는 판은 알림이 곧 기다림이었다.
                Some(
                    "permission_prompt"
                    | "elicitation_dialog"
                    | "elicitation_url_dialog"
                    | "agent_needs_input",
                )
                | None => Some(("waiting", message)),
                Some(_) => None,
            }
        }
        _ => None,
    }
}

/// 그 pid가 남긴 훅 상태 중 가장 새것.
fn hook_state(dir: &Path, pid: u32) -> Option<State> {
    let record = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == STATE_EXT))
        .filter_map(|e| serde_json::from_slice::<Value>(&std::fs::read(e.path()).ok()?).ok())
        .filter(|r| {
            r["pids"]
                .as_array()
                .is_some_and(|p| p.iter().any(|p| p.as_u64() == Some(pid.into())))
        })
        .max_by_key(|r| r["at"].as_u64().unwrap_or(0))?;
    match record["state"].as_str()? {
        // Esc로 멈추면 훅이 오지 않는다. 기록 끝의 중단 표시로 안다.
        "busy"
            if record["transcript"]
                .as_str()
                .is_some_and(|t| interrupted(Path::new(t))) =>
        {
            None
        }
        "busy" => Some(State::Busy),
        "waiting" => Some(State::Waiting(
            record["message"].as_str().map(str::to_owned),
        )),
        _ => None,
    }
}

/// 기록의 마지막 대화 줄이 사용자의 중단 표시인지. Claude Code 설정 폴더 안의 `.jsonl`만 읽는다.
fn interrupted(transcript: &Path) -> bool {
    let inside = sessions::home_dir()
        .map(|home| sessions::claude_dir(&home).join("projects"))
        .is_some_and(|projects| transcript.starts_with(projects));
    let plain = transcript.components().all(|c| {
        matches!(
            c,
            std::path::Component::Normal(_) | std::path::Component::RootDir
        )
    });
    if !inside || !plain || transcript.extension().is_none_or(|e| e != "jsonl") {
        return false;
    }
    tail(transcript).is_some_and(|text| last_turn_interrupted(&text))
}

fn tail(path: &Path) -> Option<String> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL_BYTES)))
        .ok()?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// 대화 줄(`user`·`assistant`) 중 마지막이 `[Request interrupted by user…]`인지.
/// 뒤에 붙는 파일 기록·제목 같은 줄은 건너뛴다.
fn last_turn_interrupted(text: &str) -> bool {
    text.lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|v| matches!(v["type"].as_str(), Some("user" | "assistant")))
        .is_some_and(|v| {
            v["type"] == "user"
                && v["message"]["content"]
                    .to_string()
                    .contains("[Request interrupted by user")
        })
}

/// `<폴더>/<이름>`에 사용자만 읽게(0600) 원자적으로 쓴다. 폴더는 0700으로 만든다.
#[allow(dead_code)]
pub fn write_private(dir: &Path, name: &str, bytes: &[u8]) {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    if builder.create(dir).is_err() {
        return;
    }
    let part = dir.join(format!("{name}.{}.part", std::process::id()));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let written = options
        .open(&part)
        .and_then(|mut file| file.write_all(bytes))
        .and_then(|()| std::fs::rename(&part, dir.join(name)));
    if written.is_err() {
        let _ = std::fs::remove_file(&part);
    }
}

/// 탭마다 기억하는 상태와 그 상태가 된 때, 알림을 띄웠는지.
#[derive(Clone, Debug)]
pub struct Tracked {
    pub state: State,
    since: Instant,
    alerted: bool,
}

/// 새로 읽은 상태로 갱신한다. 입력 대기 알림을 띄울 때면 참을 함께 돌려준다.
/// 같은 입력 대기에는 한 번만 띄우고, 대기로 바뀐 뒤 터미널 알림(`notice`)이 왔으면 띄우지 않는다.
pub fn step(
    prev: Option<&Tracked>,
    state: Option<State>,
    notice: Option<Instant>,
    now: Instant,
) -> (Option<Tracked>, bool) {
    let Some(state) = state else {
        return (None, false);
    };
    let waiting = matches!(state, State::Waiting(_));
    let Some(prev) = prev.filter(|p| matches!(p.state, State::Waiting(_)) == waiting) else {
        let tracked = Tracked {
            state,
            since: now,
            alerted: false,
        };
        return (Some(tracked), false);
    };
    let alert = waiting
        && !prev.alerted
        && now.duration_since(prev.since) >= SETTLE
        && notice.is_none_or(|at| at < prev.since);
    let tracked = Tracked {
        state,
        since: prev.since,
        alerted: prev.alerted || (waiting && now.duration_since(prev.since) >= SETTLE),
    };
    (Some(tracked), alert)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_status() {
        let info = |v: Value| parse(&v);
        assert_eq!(
            info(serde_json::json!({"status": "busy"})),
            Some(State::Busy)
        );
        assert_eq!(
            info(serde_json::json!({"status": "waiting", "waitingFor": "input needed"})),
            Some(State::Waiting(Some("input needed".into())))
        );
        assert_eq!(info(serde_json::json!({"status": "idle"})), None);
        assert_eq!(info(serde_json::json!({"status": "shell"})), None);
        assert_eq!(info(serde_json::json!({})), None);
    }

    #[test]
    fn hook_events_make_states() {
        let dir = std::env::temp_dir().join(format!("cozzle-hook-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // Claude Code 훅 입력과 같은 모양.
        let hook = |event: &str, extra: Value| {
            let mut input = serde_json::json!({
                "session_id": "s-1",
                "hook_event_name": event,
                "cwd": "/tmp",
                "transcript_path": "/nowhere/s-1.jsonl",
            });
            if let (Some(input), Some(extra)) = (input.as_object_mut(), extra.as_object()) {
                input.extend(extra.clone());
            }
            apply_hook(&dir, &input, &[41, 42]);
        };
        let none = serde_json::json!({});
        hook("UserPromptSubmit", none.clone());
        assert_eq!(hook_state(&dir, 42), Some(State::Busy));
        // 다른 프로세스의 상태는 따르지 않는다.
        assert_eq!(hook_state(&dir, 7), None);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("s-1.state"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        hook(
            "Notification",
            serde_json::json!({
                "notification_type": "permission_prompt",
                "message": "Claude needs your permission to use Bash",
            }),
        );
        assert_eq!(
            hook_state(&dir, 41),
            Some(State::Waiting(Some(
                "Claude needs your permission to use Bash".into()
            )))
        );
        // 모르는 알림은 상태를 바꾸지 않는다.
        hook(
            "Notification",
            serde_json::json!({"notification_type": "auth_success"}),
        );
        assert!(matches!(hook_state(&dir, 41), Some(State::Waiting(_))));
        hook("PostToolUse", none.clone());
        assert_eq!(hook_state(&dir, 41), Some(State::Busy));
        hook("Stop", none.clone());
        assert_eq!(hook_state(&dir, 41), None);
        hook(
            "SessionEnd",
            serde_json::json!({"reason": "prompt_input_exit"}),
        );
        assert!(!dir.join("s-1.state").exists());
        // 파일 이름으로 못 쓰는 세션 id는 남기지 않는다.
        apply_hook(
            &dir,
            &serde_json::json!({"session_id": "../x", "hook_event_name": "Stop"}),
            &[1],
        );
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn finds_interrupt_at_transcript_end() {
        let user = |text: &str| {
            serde_json::json!({
                "type": "user",
                "message": {"role": "user", "content": [{"type": "text", "text": text}]},
            })
            .to_string()
        };
        let snapshot = r#"{"type":"file-history-snapshot"}"#;
        let stopped = format!(
            "{}\n{}\n{snapshot}\n",
            user("go"),
            user("[Request interrupted by user]")
        );
        assert!(last_turn_interrupted(&stopped));
        assert!(!last_turn_interrupted(&format!(
            "{stopped}{}\n",
            user("next")
        )));
        let answered = format!(
            "{stopped}{}\n",
            r#"{"type":"assistant","message":{"content":[]}}"#
        );
        assert!(!last_turn_interrupted(&answered));
        // 설정 폴더 밖의 파일은 읽지 않는다.
        assert!(!interrupted(Path::new("/etc/passwd")));
    }

    #[test]
    fn alerts_once_per_wait() {
        let t0 = Instant::now();
        let wait = || Some(State::Waiting(None));
        let (a, alert) = step(None, wait(), None, t0);
        assert!(!alert);
        // 아직 기다리는 중이 아니다.
        let (a, alert) = step(a.as_ref(), wait(), None, t0 + Duration::from_millis(500));
        assert!(!alert);
        let (a, alert) = step(a.as_ref(), wait(), None, t0 + Duration::from_secs(2));
        assert!(alert);
        let (a, alert) = step(a.as_ref(), wait(), None, t0 + Duration::from_secs(4));
        assert!(!alert, "같은 대기에 두 번 띄웠다");
        // 다시 일하다 또 기다리면 새로 띄운다.
        let (a, _) = step(
            a.as_ref(),
            Some(State::Busy),
            None,
            t0 + Duration::from_secs(5),
        );
        let t1 = t0 + Duration::from_secs(6);
        let (a, _) = step(a.as_ref(), wait(), None, t1);
        let (_, alert) = step(a.as_ref(), wait(), None, t1 + Duration::from_secs(2));
        assert!(alert);
    }

    #[test]
    fn yields_to_terminal_notification() {
        let t0 = Instant::now();
        let wait = || Some(State::Waiting(None));
        let (a, _) = step(None, wait(), None, t0);
        let notice = Some(t0 + Duration::from_millis(300));
        let (a, alert) = step(a.as_ref(), wait(), notice, t0 + Duration::from_secs(2));
        assert!(!alert);
        let (_, alert) = step(a.as_ref(), wait(), notice, t0 + Duration::from_secs(4));
        assert!(!alert);
        assert!(step(None, None, None, t0).0.is_none());
    }
}
