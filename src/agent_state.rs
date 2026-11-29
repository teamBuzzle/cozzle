//! 탭에서 도는 Claude Code의 작업 상태(작업 중·입력 대기).
//!
//! Claude Code는 `<설정 폴더>/sessions/<pid>.json`의 `status`(`busy`·`waiting`·`idle`·`shell`)와
//! `waitingFor`(예: `input needed`)를 갱신한다. 이 파일이 없는 판(예: `--resume`으로 연 세션)도 있어,
//! cozzle이 붙인 훅(`cozzle agent-hook`)이 남기는 `<상태 폴더>/<세션 id>.state`를 함께 읽는다.
//! 둘 다 없는 탭(훅을 붙이기 전에 띄운 Claude Code, Codex)은 터미널 출력이 이어지는지로 작업 중을 가늠한다.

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

/// 그 pid의 Claude Code가 알린 상태. 바깥 None은 알린 것이 없음, 안쪽 None은 쉬는 중.
/// 세션 정보 파일에 상태가 적혀 있으면 그것을, 없으면 훅이 남긴 상태를 따른다.
pub fn read(pid: u32) -> Option<Option<State>> {
    match sessions::claude_pid_info(pid) {
        Some(info) if info["status"].is_string() => Some(parse(&info)),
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
        let _ = std::fs::remove_file(dir.join(format!("{id}.{EDITS_EXT}")));
        return;
    }
    let at = now_ms();
    let record = serde_json::json!({
        "state": state,
        "message": message,
        "pids": pids,
        "transcript": input["transcript_path"].as_str(),
        "at": at,
    });
    write_private(dir, &name, record.to_string().as_bytes());
    record_edit(dir, &format!("{id}.{EDITS_EXT}"), input, at);
}

#[allow(dead_code)]
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// 훅이 남기는 편집 기록의 확장자. 한 줄에 JSON 하나씩 덧붙인다.
pub const EDITS_EXT: &str = "edits";
/// 편집 기록이 이보다 커지면 끝의 `EDITS_KEEP`줄만 남긴다. 줄이 짧아 수백 줄을 넘지 않는다.
#[allow(dead_code)]
const EDITS_MAX: u64 = 16 * 1024;
#[allow(dead_code)]
const EDITS_KEEP: usize = 100;
const EDIT_TOOLS: [&str; 4] = ["Edit", "MultiEdit", "Write", "NotebookEdit"];

/// 편집 도구가 고친 파일과 셸 명령이 돈 시간을 편집 기록에 덧붙인다. 경로와 시각만 남긴다.
/// - `PreToolUse` `Bash`: `{"at", "start": 호출 id}`
/// - `PostToolUse` 편집 도구: `{"at", "paths": [절대 경로]}`
/// - `PostToolUse` `Bash`: `{"at", "shell": [시작, 끝], "cwd"}`. 시작은 같은 호출 id의 `start` 줄, 없으면 `duration_ms`.
#[allow(dead_code)]
fn record_edit(dir: &Path, name: &str, input: &Value, at: u64) {
    let tool = input["tool_name"].as_str().unwrap_or_default();
    let id = input["tool_use_id"].as_str();
    let path = dir.join(name);
    let record = match (input["hook_event_name"].as_str(), tool) {
        (Some("PreToolUse"), "Bash") => {
            let Some(id) = id else { return };
            serde_json::json!({ "at": at, "start": id })
        }
        (Some("PostToolUse"), "Bash") => {
            let start = id
                .and_then(|id| shell_start(&path, id))
                .or_else(|| Some(at.saturating_sub(input["duration_ms"].as_u64()?)));
            let Some(start) = start else { return };
            serde_json::json!({ "at": at, "shell": [start, at], "cwd": input["cwd"].as_str() })
        }
        (Some("PostToolUse"), tool) if EDIT_TOOLS.contains(&tool) => {
            let tool_input = &input["tool_input"];
            let Some(file) = tool_input["file_path"]
                .as_str()
                .or_else(|| tool_input["notebook_path"].as_str())
            else {
                return;
            };
            // 도구 경로는 절대 경로지만, 상대 경로가 오면 훅의 `cwd` 기준으로 둔다.
            let file = input["cwd"].as_str().map_or_else(
                || Path::new(file).to_path_buf(),
                |cwd| Path::new(cwd).join(file),
            );
            if !file.is_absolute() {
                return;
            }
            serde_json::json!({ "at": at, "paths": [file] })
        }
        _ => return,
    };
    append_private(&path, &format!("{record}\n"));
}

/// 그 호출 id의 셸 명령이 시작한 때. 기록이 작아서 통째로 읽는다.
#[allow(dead_code)]
fn shell_start(path: &Path, id: &str) -> Option<u64> {
    let text = std::fs::read_to_string(path).ok()?;
    text.lines()
        .rev()
        .filter(|line| line.contains(id))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|v| v["start"] == id)?["at"]
        .as_u64()
}

/// 0600 파일에 줄을 덧붙인다. 커지면 끝의 줄만 남겨 새로 쓴다.
#[allow(dead_code)]
fn append_private(path: &Path, line: &str) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        return;
    };
    if std::fs::metadata(path).is_ok_and(|m| m.len() > EDITS_MAX) {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        let lines: Vec<&str> = text.lines().collect();
        let mut kept = lines[lines.len().saturating_sub(EDITS_KEEP)..].join("\n");
        kept.push('\n');
        kept.push_str(line);
        write_private(dir, &name.to_string_lossy(), kept.as_bytes());
        return;
    }
    let mut options = std::fs::OpenOptions::new();
    options.append(true).create(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // 줄 하나를 한 번에 써서 동시에 도는 훅(서브에이전트)의 줄이 섞이지 않게 한다.
    let _ = options
        .open(path)
        .and_then(|mut file| file.write_all(line.as_bytes()));
}

/// 편집 기록 한 줄이 뜻하는 것.
#[derive(Debug, PartialEq)]
pub enum HookEdit {
    /// (기록한 때, 고친 파일).
    Files(u64, Vec<std::path::PathBuf>),
    /// 셸 명령이 돈 (시작, 끝)(밀리초)과 그 작업 폴더.
    Shell(u64, u64, Option<std::path::PathBuf>),
}

/// 편집 기록 한 줄을 읽는다. 시작 줄과 모르는 줄은 `None`.
pub fn parse_edit(line: &str) -> Option<HookEdit> {
    let value = serde_json::from_str::<Value>(line).ok()?;
    let at = value["at"].as_u64()?;
    if let Some(paths) = value["paths"].as_array() {
        let paths = paths
            .iter()
            .filter_map(Value::as_str)
            .map(std::path::PathBuf::from)
            .filter(|p| p.is_absolute())
            .collect();
        return Some(HookEdit::Files(at, paths));
    }
    let shell = value["shell"].as_array()?;
    let cwd = value["cwd"]
        .as_str()
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_absolute());
    Some(HookEdit::Shell(
        shell.first()?.as_u64()?,
        shell.get(1)?.as_u64()?,
        cwd,
    ))
}

/// 그 pid의 Claude Code가 남긴 편집 기록 파일들. 훅 상태 파일의 `pids`로 세션을 찾는다.
pub fn edit_files(dir: &Path, pid: u32) -> Vec<std::path::PathBuf> {
    hook_records(dir)
        .filter(|(_, r)| has_pid(r, pid))
        .map(|(path, _)| path.with_extension(EDITS_EXT))
        .filter(|path| path.is_file())
        .collect()
}

/// 그 pid의 Claude Code 훅이 알려 준 세션 기록 경로. 같은 pid가 여러 세션을 거쳤으면 가장 최근 것.
pub fn hook_transcript(pid: u32) -> Option<std::path::PathBuf> {
    hook_records(&sessions::statusline_dir()?)
        .filter(|(_, r)| has_pid(r, pid))
        .max_by_key(|(_, r)| r["at"].as_u64().unwrap_or(0))
        .and_then(|(_, r)| r["transcript"].as_str().map(std::path::PathBuf::from))
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
}

/// 훅 상태 파일과 그 내용.
fn hook_records(dir: &Path) -> impl Iterator<Item = (std::path::PathBuf, Value)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == STATE_EXT))
        .filter_map(|p| {
            let record = serde_json::from_slice::<Value>(&std::fs::read(&p).ok()?).ok()?;
            Some((p, record))
        })
}

fn has_pid(record: &Value, pid: u32) -> bool {
    record["pids"]
        .as_array()
        .is_some_and(|p| p.iter().any(|p| p.as_u64() == Some(pid.into())))
}

/// 훅 이벤트가 뜻하는 (상태, 기다리는 것). 상태는 `busy`·`waiting`·`idle`·`end`.
#[allow(dead_code)]
fn hook_event(input: &Value) -> Option<(&'static str, Option<String>)> {
    match input["hook_event_name"].as_str()? {
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" => Some(("busy", None)),
        // 대화 압축 뒤의 SessionStart는 차례 한가운데서 온다. 쉬는 것으로 바꾸지 않는다.
        "SessionStart" if input["source"] == "compact" => None,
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

/// 그 pid가 남긴 훅 상태 중 가장 새것. 훅이 남긴 것이 없으면 None.
fn hook_state(dir: &Path, pid: u32) -> Option<Option<State>> {
    let (_, record) = hook_records(dir)
        .filter(|(_, r)| has_pid(r, pid))
        .max_by_key(|(_, r)| r["at"].as_u64().unwrap_or(0))?;
    Some(match record["state"].as_str().unwrap_or_default() {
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
    })
}

/// 출력이 이만큼 안에 왔으면 이번 확인에서 출력이 있었다고 본다.
const OUTPUT_FRESH: Duration = Duration::from_millis(1800);
/// 출력이 이만큼 끊기면 쉬는 것으로 돌아간다.
const OUTPUT_SILENT: Duration = Duration::from_secs(3);
/// 입력·크기 바꿈 뒤 이만큼 안의 출력은 메아리·다시 그림이라 일로 치지 않는다.
const ECHO: Duration = Duration::from_millis(300);
/// 작업 중으로 보려면 출력이 이어진 확인 횟수. 한 번 튄 출력에 깜박이지 않게 한다.
const STREAM_POLLS: u32 = 2;
/// 훅이 쉰다고 했어도 출력이 이만큼 이어지면 작업 중으로 본다(놓친 훅).
const HOOK_OVERRIDE: Duration = Duration::from_secs(5);

/// 확인할 때마다 이어 세는 탭 출력.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Streaming {
    polls: u32,
    since: Option<Instant>,
}

/// 마지막 출력(`output`)과 입력(`input`) 시각으로 출력 흐름을 갱신한다.
pub fn stream_step(
    prev: Streaming,
    output: Option<Instant>,
    input: Option<Instant>,
    now: Instant,
) -> Streaming {
    let Some(output) = output.filter(|o| now.duration_since(*o) < OUTPUT_SILENT) else {
        return Streaming::default();
    };
    let echo = input.is_some_and(|i| output.checked_duration_since(i).is_some_and(|d| d <= ECHO));
    if now.duration_since(output) > OUTPUT_FRESH || echo {
        return prev;
    }
    Streaming {
        polls: prev.polls + 1,
        since: prev.since.or(Some(now)),
    }
}

/// 보일 상태. 알린 상태가 앞서고, 입력 대기는 알린 것만 따른다.
/// 알린 것이 없으면 출력 흐름으로, 쉰다고 했는데 출력이 오래 이어지면 작업 중으로 본다.
pub fn decide(reported: Option<Option<State>>, stream: &Streaming, now: Instant) -> Option<State> {
    let streaming = stream.polls >= STREAM_POLLS;
    match reported {
        Some(Some(state)) => Some(state),
        Some(None) => (streaming
            && stream
                .since
                .is_some_and(|t| now.duration_since(t) >= HOOK_OVERRIDE))
        .then_some(State::Busy),
        None => streaming.then_some(State::Busy),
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
        assert_eq!(hook_state(&dir, 42), Some(Some(State::Busy)));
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
            Some(Some(State::Waiting(Some(
                "Claude needs your permission to use Bash".into()
            ))))
        );
        // 모르는 알림은 상태를 바꾸지 않는다.
        hook(
            "Notification",
            serde_json::json!({"notification_type": "auth_success"}),
        );
        assert!(matches!(
            hook_state(&dir, 41),
            Some(Some(State::Waiting(_)))
        ));
        hook("PostToolUse", none.clone());
        assert_eq!(hook_state(&dir, 41), Some(Some(State::Busy)));
        // 대화 압축 뒤 SessionStart는 일하는 중을 지우지 않는다.
        hook("SessionStart", serde_json::json!({"source": "compact"}));
        assert_eq!(hook_state(&dir, 41), Some(Some(State::Busy)));
        hook("Stop", none.clone());
        assert_eq!(hook_state(&dir, 41), Some(None));
        hook("UserPromptSubmit", none.clone());
        hook("SessionStart", serde_json::json!({"source": "clear"}));
        assert_eq!(hook_state(&dir, 41), Some(None));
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
    fn hook_records_edits_and_shell_windows() {
        let dir = std::env::temp_dir().join(format!("cozzle-hook-edits-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let hook = |event: &str, tool: &str, extra: Value| {
            let mut input = serde_json::json!({
                "session_id": "s-2",
                "hook_event_name": event,
                "cwd": "/w",
                "tool_name": tool,
            });
            if let (Some(input), Some(extra)) = (input.as_object_mut(), extra.as_object()) {
                input.extend(extra.clone());
            }
            apply_hook(&dir, &input, &[51]);
        };
        let lines = || {
            std::fs::read_to_string(dir.join("s-2.edits"))
                .unwrap()
                .lines()
                .filter_map(parse_edit)
                .collect::<Vec<_>>()
        };
        hook(
            "PostToolUse",
            "Edit",
            serde_json::json!({"tool_input": {"file_path": "/w/a.rs", "old_string": "secret"}}),
        );
        hook(
            "PostToolUse",
            "NotebookEdit",
            serde_json::json!({"tool_input": {"notebook_path": "n.ipynb"}}),
        );
        // 읽기 도구와 PreToolUse 편집은 남기지 않는다.
        hook(
            "PostToolUse",
            "Read",
            serde_json::json!({"tool_input": {"file_path": "/w/b.rs"}}),
        );
        hook(
            "PreToolUse",
            "Write",
            serde_json::json!({"tool_input": {"file_path": "/w/c.rs"}}),
        );
        let found = lines();
        assert!(
            matches!(&found[..], [HookEdit::Files(_, a), HookEdit::Files(_, b)]
            if a == &[std::path::PathBuf::from("/w/a.rs")] && b == &[std::path::PathBuf::from("/w/n.ipynb")])
        );
        // 파일 내용·명령 글은 남기지 않는다.
        let text = std::fs::read_to_string(dir.join("s-2.edits")).unwrap();
        assert!(!text.contains("secret") && !text.contains("rm -rf"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("s-2.edits"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }

        // 셸 명령: 시작 줄의 시각부터 끝까지.
        let bash = |id: &str| serde_json::json!({"tool_use_id": id, "tool_input": {"command": "rm -rf x"}});
        hook("PreToolUse", "Bash", bash("b1"));
        let start = std::fs::read_to_string(dir.join("s-2.edits"))
            .unwrap()
            .lines()
            .last()
            .and_then(|l| serde_json::from_str::<Value>(l).ok())
            .and_then(|v| v["at"].as_u64())
            .unwrap();
        hook("PostToolUse", "Bash", bash("b1"));
        let Some(HookEdit::Shell(from, to, cwd)) = lines().pop() else {
            panic!("셸 줄이 없다");
        };
        assert_eq!(from, start);
        assert!(to >= from);
        assert_eq!(cwd.as_deref(), Some(Path::new("/w")));
        // 시작 줄이 없으면 걸린 시간으로 시작을 셈한다.
        hook(
            "PostToolUse",
            "Bash",
            serde_json::json!({"tool_use_id": "b2", "duration_ms": 3000}),
        );
        let Some(HookEdit::Shell(from, to, _)) = lines().pop() else {
            panic!("셸 줄이 없다");
        };
        assert_eq!(to - from, 3000);

        // 커지면 끝의 줄만 남긴다.
        for i in 0..2000 {
            hook(
                "PostToolUse",
                "Write",
                serde_json::json!({"tool_input": {"file_path": format!("/w/f{i}.rs")}}),
            );
        }
        let size = std::fs::metadata(dir.join("s-2.edits")).unwrap().len();
        assert!(size <= EDITS_MAX + 1024, "{size}");
        let found = lines();
        assert!((EDITS_KEEP..=400).contains(&found.len()), "{}", found.len());
        assert!(
            matches!(found.last(), Some(HookEdit::Files(_, p)) if p == &[std::path::PathBuf::from("/w/f1999.rs")])
        );

        // 탭 pid로 그 세션의 편집 기록을 찾는다.
        assert_eq!(edit_files(&dir, 51), vec![dir.join("s-2.edits")]);
        assert!(edit_files(&dir, 52).is_empty());
        hook("SessionEnd", "", serde_json::json!({}));
        assert!(!dir.join("s-2.edits").exists());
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

    #[test]
    fn output_stream_debounces_and_ignores_echo() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let poll = |s: Streaming, out: u64, input: Option<u64>, now: u64| {
            stream_step(s, Some(ms(out)), input.map(ms), ms(now))
        };
        let busy = |s: &Streaming, now: u64| decide(None, s, ms(now)) == Some(State::Busy);
        // 한 번 튄 출력은 작업 중이 아니고, 두 번 이어지면 작업 중이다.
        let s = poll(Streaming::default(), 9_900, None, 10_000);
        assert!(!busy(&s, 10_000));
        let s = poll(s, 11_950, None, 12_000);
        assert!(busy(&s, 12_000));
        // 확인 사이 잠깐 조용해도 3초 전에는 그대로 둔다.
        let s2 = poll(s, 12_000, None, 14_500);
        assert!(busy(&s2, 14_500));
        // 3초 넘게 조용하면 쉰다.
        let s2 = poll(s2, 12_000, None, 15_100);
        assert!(!busy(&s2, 15_100));
        assert_eq!(stream_step(s, None, None, ms(16_000)), Streaming::default());

        // 키를 누른 직후의 출력(메아리)은 세지 않는다.
        let mut s = Streaming::default();
        for t in [20_000, 22_000, 24_000] {
            s = poll(s, t + 20, Some(t), t + 100);
        }
        assert!(!busy(&s, 24_100));
        // 키를 누른 뒤에도 출력이 이어지면 센다.
        let s = poll(Streaming::default(), 30_900, Some(30_000), 31_000);
        let s = poll(s, 32_900, Some(30_000), 33_000);
        assert!(busy(&s, 33_000));
    }

    #[test]
    fn reported_state_comes_first() {
        let t0 = Instant::now();
        let ms = |n: u64| t0 + Duration::from_millis(n);
        let wait = State::Waiting(Some("x".into()));
        let mut s = Streaming::default();
        // 출력이 없어도 알린 상태를 따른다.
        assert_eq!(decide(Some(Some(State::Busy)), &s, t0), Some(State::Busy));
        assert_eq!(decide(Some(Some(wait.clone())), &s, t0), Some(wait.clone()));
        assert_eq!(decide(Some(None), &s, t0), None);
        for t in (0..=8_000).step_by(2_000) {
            s = stream_step(s, Some(ms(t)), None, ms(t));
        }
        // 출력이 흘러도 입력 대기는 그대로다.
        assert_eq!(decide(Some(Some(wait.clone())), &s, ms(8_000)), Some(wait));
        // 쉰다는 훅은 출력이 5초 넘게 이어지기 전까지 따른다.
        assert_eq!(decide(Some(None), &s, ms(2_000)), None);
        assert_eq!(decide(Some(None), &s, ms(8_000)), Some(State::Busy));
        assert_eq!(decide(None, &s, ms(8_000)), Some(State::Busy));
    }
}
