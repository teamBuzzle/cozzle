//! 하단 상태 줄에 띄울 Claude Code·Codex의 모델, 남은 컨텍스트, 남은 한도.
//!
//! - 컨텍스트와 Codex 한도: 그 터미널의 세션 기록 끝부분만 읽는다. Claude Code는 터미널 앞 프로세스가
//!   남긴 세션 정보로 기록을 고르고, 없으면 그 폴더의 최신 대화형 기록을 쓴다.
//! - Claude Code 상태 값: Cozzle 터미널의 `claude`는 상태 줄 명령으로 `cozzle statusline`을 받아
//!   모델·컨텍스트 창·요금제 한도를 세션마다 파일에 남긴다. 있으면 이것이 먼저다.
//! - Claude 요금제 한도: 위 파일에서 읽는다. 사용자가 설정에서 켠 경우에만, 파일이 없을 때
//!   Claude Code가 저장한 OAuth 토큰으로 사용량 API에 묻는다(5분 캐시).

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
/// 상태 파일이 기록 파일보다 이만큼 넘게 오래되면 기록 쪽 계산을 쓴다.
const STATUS_LAG: Duration = Duration::from_secs(2 * 60);
/// 요금제 한도는 어느 세션의 상태 파일이든 이 안에 쓴 것만 쓴다.
const STATUS_LIMITS_TTL: Duration = Duration::from_secs(60 * 60);
const CLAUDE_WINDOW: u64 = 200_000;
const CLAUDE_WINDOW_1M: u64 = 1_000_000;
/// Claude 모델별 컨텍스트 창. 모델 ID에 앞 글자가 들어 있으면 그 창이다. 위에서부터 본다.
/// Claude Code 2.1.311부터 1M 모델도 `[1m]`을 붙이지 않는다. 5 세대(Opus·Sonnet·Haiku 5.x)와 Fable은 1M이다.
/// 여기 없는 모델은 Claude Code 2.1.323 기본값처럼 1M으로 본다. 200K 모델이라도 기록에 그보다 많이 쓴 흔적이 있으면 1M.
const CLAUDE_WINDOWS: &[(&str, u64)] = &[
    ("[1m]", CLAUDE_WINDOW_1M),
    ("fable", CLAUDE_WINDOW_1M),
    ("opus-5", CLAUDE_WINDOW_1M),
    ("sonnet-5", CLAUDE_WINDOW_1M),
    ("haiku-5", CLAUDE_WINDOW_1M),
    ("opus-4", CLAUDE_WINDOW),
    ("sonnet-4", CLAUDE_WINDOW),
    ("haiku-4", CLAUDE_WINDOW),
    ("claude-3", CLAUDE_WINDOW),
];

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

/// 에이전트가 도는 터미널의 (앞 프로세스 번호, 작업 폴더)를 받아 사용량을 읽는다. 안 도는 쪽은 비워 둔다.
pub fn load(claude: Option<(Option<u32>, &Path)>, codex_cwd: Option<&Path>) -> Usage {
    Usage {
        claude: claude.map_or_else(AgentUsage::default, |(pid, cwd)| {
            let session = match pid {
                Some(pid) => crate::subagents::session_file(pid, cwd),
                None => sessions::latest_file(Agent::Claude, cwd),
            };
            let dir = sessions::statusline_dir();
            let status = session
                .as_deref()
                .zip(dir.as_deref())
                .and_then(|(session, dir)| session_status(session, dir));
            let mut usage = status
                .as_ref()
                .and_then(status_usage)
                .or_else(|| {
                    let one_m = !one_m_disabled(cwd);
                    session.and_then(|path| from_tail(&path, |text| claude_usage(text, one_m)))
                })
                .unwrap_or_default();
            usage.limits = dir.as_deref().map(status_limits).unwrap_or_default();
            if usage.limits.is_empty() && crate::settings::Settings::load().claude_plan_keychain {
                usage.limits = claude_plan();
            }
            usage
        }),
        codex: codex_cwd
            .and_then(|cwd| sessions::latest_file(Agent::Codex, cwd))
            .and_then(|path| from_tail(&path, codex_usage))
            .unwrap_or_default(),
    }
}

/// 파일 끝부분을 점점 넓혀 읽으며 `parse`가 값을 낼 때까지 해 본다.
fn from_tail(path: &Path, parse: impl Fn(&str) -> Option<AgentUsage>) -> Option<AgentUsage> {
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
/// `one_m`이 거짓이면(`CLAUDE_CODE_DISABLE_1M_CONTEXT`) 모든 모델을 200K로 본다.
fn claude_usage(text: &str, one_m: bool) -> Option<AgentUsage> {
    let message = text
        .lines()
        .rev()
        .filter(|line| line.contains("\"usage\""))
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|value| value["type"] == "assistant")
        .find_map(|value| {
            let message = value.get("message")?;
            message.get("usage")?;
            // 오류 안내처럼 Claude Code가 지어낸 응답은 토큰이 0이라 건너뛴다.
            (message["model"] != "<synthetic>").then(|| message.clone())
        })?;
    let used = number(&message, "/usage/input_tokens")
        + number(&message, "/usage/cache_read_input_tokens")
        + number(&message, "/usage/cache_creation_input_tokens");
    let model = message["model"].as_str().map(str::to_owned);
    // ponytail: 창 크기는 모델 표와 관측값으로 어림한다. 기록에 창 크기가 남으면 그걸 쓸 것.
    let window = if !one_m {
        CLAUDE_WINDOW
    } else if used > CLAUDE_WINDOW {
        CLAUDE_WINDOW_1M
    } else {
        model
            .as_deref()
            .and_then(claude_window)
            .unwrap_or(CLAUDE_WINDOW_1M)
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

/// 이 세션(기록 파일 이름이 세션 id)의 상태 파일. 기록보다 `STATUS_LAG` 넘게 뒤처졌으면 버린다.
fn session_status(session: &Path, dir: &Path) -> Option<Value> {
    let path = dir.join(session.file_stem()?).with_extension("json");
    let status_at = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?;
    let log_at = std::fs::metadata(session).and_then(|m| m.modified()).ok();
    if log_at.is_some_and(|at| at.duration_since(status_at).unwrap_or_default() > STATUS_LAG) {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// 상태 JSON의 모델과 남은 컨텍스트. 첫 응답 전처럼 컨텍스트 값이 없으면 `None`.
fn status_usage(status: &Value) -> Option<AgentUsage> {
    let window = &status["context_window"];
    let left = window["remaining_percentage"]
        .as_f64()
        .or_else(|| window["used_percentage"].as_f64().map(|used| 100.0 - used))
        .or_else(|| {
            let size = number(window, "/context_window_size");
            let usage = &window["current_usage"];
            (size > 0 && usage.is_object()).then(|| {
                let used = number(usage, "/input_tokens")
                    + number(usage, "/cache_read_input_tokens")
                    + number(usage, "/cache_creation_input_tokens");
                100.0 - used as f64 * 100.0 / size as f64
            })
        })?;
    Some(AgentUsage {
        model: status["model"]["id"].as_str().map(str::to_owned),
        context_left: Some(left.clamp(0.0, 100.0)),
        limits: Vec::new(),
    })
}

/// 가장 최근 상태 파일의 5시간·주간 남은 한도. 요금제 한도는 계정 전체라 어느 세션 것이든 같다.
fn status_limits(dir: &Path) -> Vec<(u64, f64)> {
    let now = SystemTime::now();
    let newest = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .filter(|(at, _)| now.duration_since(*at).unwrap_or_default() < STATUS_LIMITS_TTL)
        .max_by_key(|(at, _)| *at);
    newest
        .and_then(|(_, path)| std::fs::read(path).ok())
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .map(|status| parse_status_limits(&status, now))
        .unwrap_or_default()
}

fn parse_status_limits(status: &Value, now: SystemTime) -> Vec<(u64, f64)> {
    let now = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    [("five_hour", 300), ("seven_day", 10_080)]
        .into_iter()
        .filter_map(|(key, minutes)| {
            let limit = &status["rate_limits"][key];
            let used = limit["used_percentage"].as_f64()?;
            // 초기화 시각이 지났으면 그 값은 이미 틀렸다.
            if limit["resets_at"].as_u64().is_some_and(|at| at <= now) {
                return None;
            }
            Some((minutes, (100.0 - used).clamp(0.0, 100.0)))
        })
        .collect()
}

fn claude_window(model: &str) -> Option<u64> {
    CLAUDE_WINDOWS
        .iter()
        .find(|(key, _)| model.contains(key))
        .map(|(_, window)| *window)
}

/// `CLAUDE_CODE_DISABLE_1M_CONTEXT`가 켜졌는지. Cozzle(곧 터미널) 환경과 Claude Code 설정 파일의 `env`를 본다.
/// 터미널 안에서 나중에 export한 값은 다른 프로세스라 읽지 못한다.
fn one_m_disabled(cwd: &Path) -> bool {
    const KEY: &str = "CLAUDE_CODE_DISABLE_1M_CONTEXT";
    if std::env::var(KEY).is_ok_and(|v| truthy(&v)) {
        return true;
    }
    let Some(home) = sessions::home_dir() else {
        return false;
    };
    let mut files = vec![
        sessions::claude_dir(&home).join("settings.json"),
        cwd.join(".claude/settings.json"),
        cwd.join(".claude/settings.local.json"),
    ];
    files.extend(sessions::claude_managed_settings());
    files.iter().any(|path| {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .is_some_and(|value| match &value["env"][KEY] {
                Value::String(v) => truthy(v),
                Value::Bool(b) => *b,
                Value::Number(n) => n.as_u64() == Some(1),
                _ => false,
            })
    })
}

fn truthy(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

fn number(value: &Value, pointer: &str) -> u64 {
    value.pointer(pointer).and_then(Value::as_u64).unwrap_or(0)
}

fn left(used: u64, window: u64) -> f64 {
    (100.0 - used as f64 * 100.0 / window as f64).clamp(0.0, 100.0)
}

/// Claude 요금제의 5시간·주간 남은 한도(키체인·사용량 API, 사용자가 켰을 때만). 실패하면 조용히 비운다.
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
    // 앱으로 띄우면 PATH가 짧아 `claude`를 못 찾을 수 있다.
    let claude = crate::agent_bin::find("claude").unwrap_or_else(|| "claude".into());
    let version = Command::new(claude)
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

/// Claude Code가 저장한 OAuth 접근 토큰. macOS는 키체인, 그 밖은 `<설정 폴더>/.credentials.json`.
/// 토큰은 사용량 요청 말고는 어디에도 내보내지 않는다(출력·기록·파일 금지).
fn oauth_token() -> Option<String> {
    use std::sync::atomic::{AtomicBool, Ordering};
    // 키체인이 거절하면(허용하지 않음·접근 목록에 없음) 이번 실행 동안 다시 묻지 않는다.
    // 계속 물으면 5분마다 암호 창이 뜬다.
    static REFUSED: AtomicBool = AtomicBool::new(false);
    if REFUSED.load(Ordering::Relaxed) {
        return None;
    }
    let json = if cfg!(target_os = "macos") {
        let out = std::process::Command::new("security")
            .args(["find-generic-password", "-a", &keychain_account(), "-s"])
            .arg(keychain_service(
                std::env::var("CLAUDE_SECURESTORAGE_CONFIG_DIR").ok(),
                std::env::var("CLAUDE_CONFIG_DIR").ok(),
            ))
            .arg("-w")
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        if !out.status.success() {
            REFUSED.store(true, Ordering::Relaxed);
            return None;
        }
        String::from_utf8(out.stdout).ok()?
    } else {
        let claude = sessions::claude_dir(&sessions::home_dir()?);
        std::fs::read_to_string(claude.join(".credentials.json")).ok()?
    };
    let value: Value = serde_json::from_str(json.trim()).ok()?;
    // 자격 증명이 커서 `<항목>-overflow-<칸>`에 암호화해 나눠 둔 경우(`keychainOverflow`)
    // 본 항목에 토큰이 없을 수 있다. 그때는 풀지 않고 조용히 비운다.
    let oauth = value.get("claudeAiOauth")?;
    let now_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64);
    if oauth["expiresAt"].as_u64().is_some_and(|at| at <= now_ms) {
        return None;
    }
    oauth["accessToken"].as_str().map(str::to_owned)
}

/// Claude Code 키체인 항목 이름. 설정 폴더를 바꿔 쓰면 그 경로 sha256 앞 8자가 붙는다.
/// (Claude Code 2.1.332: `Claude Code-credentials[-<해시>]`, `CLAUDE_SECURESTORAGE_CONFIG_DIR`가 먼저다.)
fn keychain_service(secure_dir: Option<String>, config_dir: Option<String>) -> String {
    use sha2::{Digest, Sha256};
    let dir = match secure_dir {
        Some(dir) => Some(dir).filter(|d| !d.is_empty()),
        None => config_dir.filter(|d| !d.is_empty()),
    };
    let suffix = dir.map_or_else(String::new, |dir| {
        let hash = Sha256::digest(dir.as_bytes());
        let hex: String = hash.iter().take(4).map(|b| format!("{b:02x}")).collect();
        format!("-{hex}")
    });
    format!("Claude Code-credentials{suffix}")
}

/// 키체인 항목의 계정 이름. Claude Code는 `$USER`를 쓰고, 이상한 글자가 있으면 고정 이름을 쓴다.
fn keychain_account() -> String {
    std::env::var("USER")
        .ok()
        .filter(|u| {
            !u.is_empty()
                && u.chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        })
        .unwrap_or_else(|| "claude-code-user".into())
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
        let usage = claude_usage(log, true).unwrap();
        assert_eq!(usage.model.as_deref(), Some("claude-opus-5-5"));
        // Opus 5.5는 1M 창이다.
        assert_eq!(usage.context_left, Some(90.0));
        // `CLAUDE_CODE_DISABLE_1M_CONTEXT`면 200K.
        assert_eq!(claude_usage(log, false).unwrap().context_left, Some(50.0));
    }

    #[test]
    fn claude_switches_to_1m_window() {
        let big = r#"{"type":"assistant","message":{"model":"claude-opus-5-5","usage":{"input_tokens":0,"cache_read_input_tokens":400000,"cache_creation_input_tokens":0}}}"#;
        assert_eq!(claude_usage(big, true).unwrap().context_left, Some(60.0));
        assert_eq!(claude_usage("not json\n", true), None);
    }

    #[test]
    fn claude_windows_by_model() {
        let line = |model: &str, used: u64| {
            format!(
                r#"{{"type":"assistant","message":{{"model":"{model}","usage":{{"input_tokens":{used}}}}}}}"#
            )
        };
        let left =
            |model: &str, used: u64| claude_usage(&line(model, used), true).unwrap().context_left;
        for model in [
            "claude-sonnet-5-5",
            "claude-haiku-5-5",
            "claude-fable-5-2",
            "claude-sonnet-4-5[1m]",
        ] {
            assert_eq!(left(model, 100_000), Some(90.0), "{model}");
        }
        assert_eq!(left("claude-opus-4-5", 100_000), Some(50.0));
        // 모르는 모델은 Claude Code처럼 1M으로 본다.
        assert_eq!(left("claude-next", 100_000), Some(90.0));
        assert_eq!(left("claude-next", 400_000), Some(60.0));
        let synthetic = format!(
            "{}\n{}\n",
            line("claude-opus-5-5", 100_000),
            line("<synthetic>", 0)
        );
        assert_eq!(
            claude_usage(&synthetic, true).unwrap().context_left,
            Some(90.0)
        );
    }

    #[test]
    fn keychain_service_names() {
        let plain = "Claude Code-credentials";
        assert_eq!(keychain_service(None, None), plain);
        assert_eq!(keychain_service(None, Some(String::new())), plain);
        // printf '/tmp/x' | shasum -a 256 → 2e56aa36…
        let name = keychain_service(None, Some("/tmp/x".into()));
        assert_eq!(name, "Claude Code-credentials-2e56aa36");
        assert_eq!(
            keychain_service(Some("/tmp/x".into()), Some("/other".into())),
            name
        );
        assert_eq!(
            keychain_service(Some(String::new()), Some("/other".into())),
            plain
        );
    }

    /// 실제 `~/.claude` 기록으로 계산이 되는지 본다. 기록 내용은 찍지 않고 남은 비율만 본다.
    /// 폴더는 `COZZLE_SCAN_ROOT`(없으면 지금 폴더). `cargo test -- --ignored --nocapture real_claude_usage`.
    #[test]
    #[ignore]
    fn real_claude_usage() {
        let cwd = std::env::var_os("COZZLE_SCAN_ROOT")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap());
        let path = sessions::latest_file(Agent::Claude, &cwd).expect("이 폴더의 대화형 기록");
        let usage = from_tail(&path, |t| claude_usage(t, true)).expect("assistant 응답");
        let left = usage.context_left.unwrap();
        assert!((0.0..=100.0).contains(&left));
        println!("model={:?} left={left:.1}%", usage.model);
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
        let usage = from_tail(&path, |t| claude_usage(t, true)).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(usage.model.as_deref(), Some("new"));
    }

    #[test]
    fn status_line_values() {
        let status = serde_json::json!({
            "session_id": "s1",
            "model": {"id": "claude-opus-5-5", "display_name": "Opus 5.5"},
            "context_window": {"context_window_size": 1_000_000, "used_percentage": 12.5, "remaining_percentage": 87.5},
            "rate_limits": {
                "five_hour": {"used_percentage": 23.0, "resets_at": 4_102_444_800u64},
                "seven_day": {"used_percentage": 7.0, "resets_at": 1_000u64},
            },
        });
        let usage = status_usage(&status).unwrap();
        assert_eq!(usage.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(usage.context_left, Some(87.5));
        // 초기화 시각이 지난 주간 한도는 버린다.
        assert_eq!(
            parse_status_limits(&status, SystemTime::now()),
            vec![(300, 77.0)]
        );
        // 비율이 없으면 현재 사용 토큰과 창 크기로 계산한다.
        let tokens = serde_json::json!({"context_window": {"context_window_size": 200_000, "used_percentage": null,
            "current_usage": {"input_tokens": 50_000, "cache_read_input_tokens": 50_000, "cache_creation_input_tokens": 0}}});
        assert_eq!(status_usage(&tokens).unwrap().context_left, Some(50.0));
        // 첫 응답 전에는 값이 없다.
        let empty = serde_json::json!({"context_window": {"context_window_size": 200_000, "used_percentage": null, "current_usage": null}});
        assert_eq!(status_usage(&empty), None);
    }

    #[test]
    fn status_file_by_session() {
        let dir = std::env::temp_dir().join(format!("cozzle-status-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let session = dir.join("abc.jsonl");
        std::fs::write(&session, "").unwrap();
        assert_eq!(session_status(&session, &dir), None);
        std::fs::write(
            dir.join("abc.json"),
            r#"{"context_window":{"remaining_percentage":40},"rate_limits":{"five_hour":{"used_percentage":50}}}"#,
        )
        .unwrap();
        let status = session_status(&session, &dir).unwrap();
        assert_eq!(status_usage(&status).unwrap().context_left, Some(40.0));
        assert_eq!(status_limits(&dir), vec![(300, 50.0)]);
        // 기록이 상태 파일보다 한참 뒤에 바뀌었으면(상태 줄이 멈춤) 기록 쪽을 쓴다.
        let later = SystemTime::now() + Duration::from_secs(10 * 60);
        File::options()
            .write(true)
            .open(&session)
            .unwrap()
            .set_modified(later)
            .unwrap();
        assert_eq!(session_status(&session, &dir), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn formats() {
        assert_eq!(window_label(300), "5시간");
        assert_eq!(window_label(10_080), "주간");
    }
}
