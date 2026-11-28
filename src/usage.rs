//! 하단 상태 줄에 띄울 Claude Code·Codex의 모델과 사용량.
//!
//! 두 도구가 디스크에 남긴 기록만 읽는다. 계정 토큰으로 서버에 묻지 않는다.
//! - Claude Code: 응답마다 `message.model`과 `message.usage`
//! - Codex: `turn_context.model`, `token_count`의 누적 토큰과 `rate_limits`

use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

const WINDOW: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Default, PartialEq)]
pub struct AgentUsage {
    pub model: Option<String>,
    /// 최근 24시간에 쓴 토큰.
    pub tokens: u64,
    /// 요금제 한도를 쓴 비율과 그 한도의 기간(분). Codex만 기록한다.
    pub limit: Option<(f64, u64)>,
}

#[derive(Clone, Default, PartialEq)]
pub struct Usage {
    pub claude: AgentUsage,
    pub codex: AgentUsage,
}

pub fn load() -> Usage {
    let Some(home) = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
    else {
        return Usage::default();
    };
    let now = SystemTime::now();
    let cutoff = now
        .checked_sub(WINDOW)
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs());
    Usage {
        claude: claude(&home.join(".claude/projects"), cutoff),
        codex: codex(&home.join(".codex/sessions"), cutoff, now),
    }
}

/// 24시간 안에 고친 `.jsonl` 파일. 하위 폴더까지 본다.
fn recent_logs(dir: &Path, cutoff: u64, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            recent_logs(&path, cutoff, out);
        } else if path.extension().is_some_and(|e| e == "jsonl")
            && meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .is_some_and(|d| d.as_secs() >= cutoff)
        {
            out.push(path);
        }
    }
}

/// 찾는 낱말이 든 줄만 JSON으로 읽는다. 기록 파일이 수백 MB라 전부 파싱하면 느리다.
fn lines_with(path: &Path, needle: &str) -> impl Iterator<Item = Value> {
    let needle = needle.to_owned();
    File::open(path)
        .into_iter()
        .flat_map(|f| BufReader::new(f).lines().map_while(Result::ok))
        .filter(move |line| line.contains(&needle))
        .filter_map(|line| serde_json::from_str(&line).ok())
}

fn timestamp(value: &Value) -> Option<u64> {
    value.get("timestamp")?.as_str().and_then(parse_utc)
}

fn number(value: &Value, pointer: &str) -> u64 {
    value.pointer(pointer).and_then(Value::as_u64).unwrap_or(0)
}

// ponytail: 열 때마다 24시간 치 기록을 처음부터 다시 읽는다. 느려지면 파일별 읽은 위치를 기억할 것.
fn claude(dir: &Path, cutoff: u64) -> AgentUsage {
    let mut files = Vec::new();
    recent_logs(dir, cutoff, &mut files);
    let mut usage = AgentUsage::default();
    let mut latest = 0;
    for path in files {
        for value in lines_with(&path, "\"usage\"") {
            let Some(at) = timestamp(&value).filter(|&at| at >= cutoff) else {
                continue;
            };
            let Some(message) = value.get("message") else {
                continue;
            };
            usage.tokens += number(message, "/usage/input_tokens")
                + number(message, "/usage/cache_creation_input_tokens")
                + number(message, "/usage/output_tokens");
            if at >= latest
                && let Some(model) = message.get("model").and_then(Value::as_str)
            {
                latest = at;
                usage.model = Some(model.to_owned());
            }
        }
    }
    usage
}

fn codex(dir: &Path, cutoff: u64, now: SystemTime) -> AgentUsage {
    let now = now.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let mut files = Vec::new();
    recent_logs(dir, cutoff, &mut files);
    let mut usage = AgentUsage::default();
    let (mut model_at, mut limit_at) = (0, 0);
    for path in files {
        let mut session_tokens = 0;
        for value in lines_with(&path, "\"type\":\"") {
            let at = timestamp(&value).unwrap_or(0);
            let payload = &value["payload"];
            match payload["type"].as_str() {
                Some("token_count") => {
                    // 세션 안에서 누적되는 값이라 마지막 값이 그 세션의 합이다.
                    let total = number(payload, "/info/total_token_usage/total_tokens");
                    session_tokens = session_tokens.max(total);
                    let primary = &payload["rate_limits"]["primary"];
                    let resets = number(primary, "/resets_at");
                    if let Some(percent) = primary["used_percent"].as_f64()
                        && at >= limit_at
                        && (resets == 0 || resets > now)
                    {
                        limit_at = at;
                        usage.limit = Some((percent, number(primary, "/window_minutes")));
                    }
                }
                _ if value["type"] == "turn_context" && at >= model_at => {
                    if let Some(model) = payload["model"].as_str() {
                        model_at = at;
                        usage.model = Some(model.to_owned());
                    }
                }
                _ => {}
            }
        }
        usage.tokens += session_tokens;
    }
    usage
}

/// `2026-11-28T03:23:54.628Z` 꼴의 UTC 시각을 유닉스 초로 바꾼다.
fn parse_utc(text: &str) -> Option<u64> {
    let field = |range: std::ops::Range<usize>| text.get(range)?.parse::<i64>().ok();
    let (y, m, d) = (field(0..4)?, field(5..7)?, field(8..10)?);
    let (h, min, s) = (field(11..13)?, field(14..16)?, field(17..19)?);
    // Howard Hinnant의 days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days * 86_400 + h * 3600 + min * 60 + s).ok()
}

/// `1234567` → `1.2M`
pub fn compact(tokens: u64) -> String {
    match tokens {
        0..1_000 => tokens.to_string(),
        1_000..1_000_000 => format!("{:.1}K", tokens as f64 / 1e3),
        _ => format!("{:.1}M", tokens as f64 / 1e6),
    }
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
    fn parses_utc() {
        assert_eq!(parse_utc("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_utc("2026-11-28T03:23:54.628Z"), Some(1_795_836_234));
        assert_eq!(parse_utc("nonsense"), None);
    }

    #[test]
    fn formats() {
        assert_eq!(compact(950), "950");
        assert_eq!(compact(1_250_000), "1.2M");
        assert_eq!(window_label(300), "5시간");
        assert_eq!(window_label(10_080), "주간");
    }
}
