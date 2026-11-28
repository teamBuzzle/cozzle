//! 하단 상태 줄에 띄울 Claude Code·Codex의 모델, 남은 컨텍스트, 남은 한도.
//!
//! - 컨텍스트와 Codex 한도: 그 터미널 작업 폴더의 최신 세션 기록 끝부분만 읽는다.
//! - Claude 요금제 한도: Claude Code가 저장한 OAuth 토큰으로 사용량 API에 묻는다(5분 캐시).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::sessions::{self, Agent};

/// 기록 끝에서 거꾸로 읽어 볼 크기. 앞에서 못 찾으면 다음 크기로 다시 읽는다.
/// Claude 기록은 도구 결과 한 줄이 수 MB일 때가 있다.
const TAIL_STEPS: [u64; 3] = [256 << 10, 4 << 20, 32 << 20];
const PLAN_TTL: Duration = Duration::from_secs(5 * 60);
const CLAUDE_WINDOW: u64 = 200_000;
const CLAUDE_WINDOW_1M: u64 = 1_000_000;

#[derive(Clone, Default, PartialEq, Debug)]
pub struct AgentUsage {
    pub model: Option<String>,
    /// 컨텍스트 창에서 남은 비율(%).
    pub context_left: Option<f64>,
    /// 요금제 한도: (기간(분), 남은 비율(%)).
    pub limits: Vec<(u64, f64)>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Usage {
    pub claude: AgentUsage,
    pub codex: AgentUsage,
}

/// 에이전트가 도는 터미널의 작업 폴더를 받아 사용량을 읽는다. 안 도는 쪽은 비워 둔다.
pub fn load(claude_cwd: Option<&Path>, codex_cwd: Option<&Path>) -> Usage {
    Usage {
        claude: claude_cwd.map_or_else(AgentUsage::default, |cwd| {
            let mut usage = sessions::latest_file(Agent::Claude, cwd)
                .and_then(|path| from_tail(&path, claude_usage))
                .unwrap_or_default();
            usage.limits = claude_plan();
            usage
        }),
        codex: codex_cwd
            .and_then(|cwd| sessions::latest_file(Agent::Codex, cwd))
            .and_then(|path| from_tail(&path, codex_usage))
            .unwrap_or_default(),
    }
}

/// 파일 끝부분을 점점 넓혀 읽으며 `parse`가 값을 낼 때까지 해 본다.
fn from_tail(path: &Path, parse: fn(&str) -> Option<AgentUsage>) -> Option<AgentUsage> {
    let mut file = File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    for step in TAIL_STEPS {
        let start = len.saturating_sub(step);
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        // 중간에서 잘린 첫 줄은 버린다.
        let text = if start > 0 {
            text.split_once('\n').map_or("", |(_, rest)| rest)
        } else {
            &text
        };
        if let Some(usage) = parse(text) {
            return Some(usage);
        }
        if start == 0 {
            break;
        }
    }
    None
}

/// 마지막 assistant 응답의 입력 토큰으로 남은 컨텍스트를 낸다.
fn claude_usage(text: &str) -> Option<AgentUsage> {
    let message = text
        .lines()
        .rev()
        .filter(|line| line.contains("\"usage\""))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|value| value["type"] == "assistant")
        .find_map(|value| {
            let message = value.get("message")?;
            message.get("usage")?;
            Some(message.clone())
        })?;
    let used = number(&message, "/usage/input_tokens")
        + number(&message, "/usage/cache_read_input_tokens")
        + number(&message, "/usage/cache_creation_input_tokens");
    let model = message["model"].as_str().map(str::to_owned);
    // ponytail: 창 크기는 모델 이름의 [1m]과 관측값으로 어림한다. 기록에 창 크기가 남으면 그걸 쓸 것.
    let window = if model.as_deref().is_some_and(|m| m.contains("[1m]")) || used > CLAUDE_WINDOW {
        CLAUDE_WINDOW_1M
    } else {
        CLAUDE_WINDOW
    };
    Some(AgentUsage {
        model,
        context_left: Some(left(used, window)),
        limits: Vec::new(),
    })
}

/// 마지막 `token_count`의 컨텍스트와 한도, 마지막 `turn_context`의 모델.
fn codex_usage(text: &str) -> Option<AgentUsage> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let mut usage = AgentUsage::default();
    let mut found = false;
    for value in text
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
    {
        let payload = &value["payload"];
        if usage.model.is_none() && value["type"] == "turn_context" {
            usage.model = payload["model"].as_str().map(str::to_owned);
        }
        if payload["type"] != "token_count" {
            continue;
        }
        if usage.context_left.is_none() && payload["info"].is_object() {
            let info = &payload["info"];
            let used = info
                .pointer("/last_token_usage/total_tokens")
                .or_else(|| info.pointer("/last_token_usage/input_tokens"))
                .and_then(Value::as_u64);
            let window = number(info, "/model_context_window");
            if let Some(used) = used
                && window > 0
            {
                usage.context_left = Some(left(used, window));
                found = true;
            }
        }
        if usage.limits.is_empty() {
            for key in ["primary", "secondary"] {
                let limit = &payload["rate_limits"][key];
                let resets = number(limit, "/resets_at");
                if let Some(percent) = limit["used_percent"].as_f64()
                    && (resets == 0 || resets > now)
                {
                    usage
                        .limits
                        .push((number(limit, "/window_minutes"), 100.0 - percent));
                    found = true;
                }
            }
        }
        if usage.model.is_some() && usage.context_left.is_some() && !usage.limits.is_empty() {
            break;
        }
    }
    found.then_some(usage)
}

fn number(value: &Value, pointer: &str) -> u64 {
    value.pointer(pointer).and_then(Value::as_u64).unwrap_or(0)
}

fn left(used: u64, window: u64) -> f64 {
    (100.0 - used as f64 * 100.0 / window as f64).clamp(0.0, 100.0)
}

/// Claude 요금제의 5시간·주간 남은 한도. 실패하면 조용히 비운다.
/// 이 API는 호출 한도가 낮아서 실패도 함께 5분 동안 기억한다.
fn claude_plan() -> Vec<(u64, f64)> {
    type Cached = Option<(Instant, Vec<(u64, f64)>)>;
    static CACHE: Mutex<Cached> = Mutex::new(None);
    let mut cache = CACHE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((at, limits)) = cache.as_ref()
        && at.elapsed() < PLAN_TTL
    {
        return limits.clone();
    }
    let limits = fetch_plan()
        .and_then(|body| serde_json::from_str::<Value>(&body).ok())
        .map(|value| parse_plan(&value))
        .unwrap_or_default();
    *cache = Some((Instant::now(), limits.clone()));
    limits
}

fn parse_plan(value: &Value) -> Vec<(u64, f64)> {
    [("five_hour", 300), ("seven_day", 10_080)]
        .into_iter()
        .filter_map(|(key, minutes)| {
            let used = value[key]["utilization"].as_f64()?;
            Some((minutes, (100.0 - used).clamp(0.0, 100.0)))
        })
        .collect()
}

/// 사용량 API 응답 본문. 토큰은 curl의 표준 입력으로만 넘겨 프로세스 목록에 보이지 않게 한다.
fn fetch_plan() -> Option<String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let token = oauth_token()?;
    let version = Command::new("claude")
        .arg("--version")
        .output()
        .ok()
        .and_then(|out| {
            String::from_utf8(out.stdout)
                .ok()?
                .split_whitespace()
                .next()
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "2.1.0".into());
    let mut child = Command::new("curl")
        .args([
            "-sS",
            "--fail",
            "--max-time",
            "10",
            "-H",
            "@-",
            "https://api.anthropic.com/api/oauth/usage",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let headers = format!(
        "Authorization: Bearer {token}\nanthropic-beta: oauth-2025-04-20\nUser-Agent: claude-code/{version}\n"
    );
    child.stdin.take()?.write_all(headers.as_bytes()).ok()?;
    let out = child.wait_with_output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8(out.stdout).ok())
        .flatten()
}

/// Claude Code가 저장한 OAuth 접근 토큰. macOS는 키체인, 그 밖은 `~/.claude/.credentials.json`.
fn oauth_token() -> Option<String> {
    let json = if cfg!(target_os = "macos") {
        let out = std::process::Command::new("security")
            .args([
                "find-generic-password",
                "-s",
                "Claude Code-credentials",
                "-w",
            ])
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        String::from_utf8(out.stdout).ok()?
    } else {
        let home = std::env::var_os("HOME")?;
        std::fs::read_to_string(Path::new(&home).join(".claude/.credentials.json")).ok()?
    };
    let value: Value = serde_json::from_str(json.trim()).ok()?;
    value
        .pointer("/claudeAiOauth/accessToken")?
        .as_str()
        .map(str::to_owned)
}

/// 한도 기간을 사람이 읽는 말로.
pub fn window_label(minutes: u64) -> String {
    match minutes {
        10_080 => "주간".into(),
        43_200 => "월간".into(),
        m if m >= 60 && m % 60 == 0 => format!("{}시간", m / 60),
        m => format!("{m}분"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_context_from_last_assistant() {
        let log = concat!(
            r#"{"type":"assistant","message":{"model":"claude-opus-5-5","usage":{"input_tokens":1,"cache_read_input_tokens":10,"cache_creation_input_tokens":0}}}"#,
            "\n",
            r#"{"type":"assistant","message":{"model":"claude-opus-5-5","usage":{"input_tokens":10000,"cache_read_input_tokens":80000,"cache_creation_input_tokens":10000,"output_tokens":5}}}"#,
            "\n",
            r#"{"type":"user","message":{"content":"usage 얘기"}}"#,
            "\n",
        );
        let usage = claude_usage(log).unwrap();
        assert_eq!(usage.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(usage.context_left, Some(50.0));
    }

    #[test]
    fn claude_switches_to_1m_window() {
        let big = r#"{"type":"assistant","message":{"model":"claude-opus-5-5","usage":{"input_tokens":0,"cache_read_input_tokens":400000,"cache_creation_input_tokens":0}}}"#;
        assert_eq!(claude_usage(big).unwrap().context_left, Some(60.0));
        assert_eq!(claude_usage("not json\n"), None);
    }

    #[test]
    fn codex_context_and_limits() {
        let log = concat!(
            r#"{"type":"turn_context","payload":{"model":"gpt-5.5"}}"#,
            "\n",
            r#"{"type":"event_msg","payload":{"type":"token_count","info":{"last_token_usage":{"input_tokens":90,"total_tokens":100000},"model_context_window":250000},"rate_limits":{"primary":{"used_percent":23.0,"window_minutes":300},"secondary":{"used_percent":10.0,"window_minutes":10080}}}}"#,
            "\n",
            r#"{"type":"event_msg","payload":{"type":"token_count","info":null,"rate_limits":{"primary":null,"secondary":null}}}"#,
            "\n",
        );
        let usage = codex_usage(log).unwrap();
        assert_eq!(usage.model.as_deref(), Some("gpt-5.5"));
        assert_eq!(usage.context_left, Some(60.0));
        assert_eq!(usage.limits, vec![(300, 77.0), (10_080, 90.0)]);
        assert_eq!(codex_usage("{}\n"), None);
    }

    #[test]
    fn plan_limits() {
        let value = serde_json::json!({
            "five_hour": {"utilization": 23.0, "resets_at": "2026-11-28T10:00:00Z"},
            "seven_day": {"utilization": 7.0},
        });
        assert_eq!(parse_plan(&value), vec![(300, 77.0), (10_080, 93.0)]);
        assert!(parse_plan(&serde_json::json!({})).is_empty());
    }

    #[test]
    fn reads_only_the_tail() {
        let dir = std::env::temp_dir().join(format!("cozzle-usage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("s.jsonl");
        let mut log = String::from(
            r#"{"type":"assistant","message":{"model":"old","usage":{"input_tokens":1}}}"#,
        );
        log.push('\n');
        log.push_str(&"x".repeat(300 << 10));
        log.push('\n');
        log.push_str(
            r#"{"type":"assistant","message":{"model":"new","usage":{"input_tokens":2}}}"#,
        );
        log.push('\n');
        std::fs::write(&path, log).unwrap();
        let usage = from_tail(&path, claude_usage).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(usage.model.as_deref(), Some("new"));
    }

    #[test]
    fn formats() {
        assert_eq!(window_label(300), "5시간");
        assert_eq!(window_label(10_080), "주간");
    }
}
