//! 하단 상태 줄에 띄울 Claude Code·Codex의 모델, 남은 컨텍스트, 남은 한도.
//!
//! - 컨텍스트와 Codex 한도: 그 터미널의 세션 기록 끝부분만 읽는다. Claude Code는 터미널 앞 프로세스가
//!   남긴 세션 정보로 기록을 고르고, 없으면 그 폴더의 최신 대화형 기록을 쓴다.
//! - Claude Code 상태 값: cozzle 터미널의 `claude`는 상태 줄 명령으로 `cozzle statusline`을 받아
//!   모델·컨텍스트 창·요금제 한도를 세션마다 파일에 남긴다. 있으면 이것이 먼저다.
//! - Claude 요금제 한도: 위 파일에서만 읽는다. 네트워크는 쓰지 않는다.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::i18n::{tr, tr_args};
use crate::sessions::{self, Agent};

/// 기록 끝에서 거꾸로 읽어 볼 크기. 앞에서 못 찾으면 다음 크기로 다시 읽는다.
/// Claude 기록은 도구 결과 한 줄이 수 MB일 때가 있다.
const TAIL_STEPS: [u64; 3] = [256 << 10, 4 << 20, 32 << 20];
/// 상태 파일이 기록 파일보다 이만큼 넘게 오래되면 기록 쪽 계산을 쓴다.
const STATUS_LAG: Duration = Duration::from_secs(2 * 60);
/// Plan limits reported longer ago than this say when in their tooltip: an idle session does not
/// see what other sessions spent since.
pub const LIMITS_FRESH: Duration = Duration::from_secs(5 * 60);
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
    /// 상태 줄이 준 모델 이름(`Opus 5.5`). 없으면 모델 ID로 보인다.
    pub model_name: Option<String>,
    /// 상태 줄이 준 추론 노력 단계(`medium`).
    pub effort: Option<String>,
    /// 빠른 모드가 켜졌는지.
    pub fast: bool,
    /// 컨텍스트 창에서 남은 비율(%).
    pub context_left: Option<f64>,
    /// 요금제 한도. 상태 줄 순서대로.
    pub limits: Vec<Limit>,
    /// When the agent last reported `limits` (unix seconds).
    pub limits_at: Option<u64>,
}

/// 요금제 한도 하나.
#[derive(Clone, PartialEq, Debug)]
pub struct Limit {
    pub kind: LimitKind,
    /// 남은 비율(%).
    pub left: f64,
    /// 초기화 시각(유닉스 초).
    pub resets_at: Option<u64>,
}

#[derive(Clone, PartialEq, Debug)]
pub enum LimitKind {
    /// 기간(분)으로 도는 한도.
    Window(u64),
    /// 한 모델 계열의 주간 한도. 계열 이름은 첫 글자만 대문자.
    ModelWeekly(String),
    /// 요금제 밖 추가 사용(달러).
    Spend { used: f64, limit: f64 },
}

impl Limit {
    pub fn has_reset(&self, now: u64) -> bool {
        self.resets_at.is_some_and(|at| at <= now)
    }

    /// A window that reset is unused until the next report.
    fn since_reset(mut self, now: u64) -> Self {
        if self.has_reset(now) {
            self.left = 100.0;
            if let LimitKind::Spend { used, .. } = &mut self.kind {
                *used = 0.0;
            }
        }
        self
    }

    pub fn label(&self) -> String {
        match &self.kind {
            LimitKind::Window(minutes) => window_label(*minutes),
            LimitKind::ModelWeekly(model) => {
                tr_args("usage.window.model_weekly", &[("model", model)])
            }
            LimitKind::Spend { used, limit } => tr_args(
                "usage.window.spend",
                &[
                    ("used", &format!("{used:.2}")),
                    ("limit", &format!("{limit:.0}")),
                ],
            ),
        }
    }
}

impl LimitKind {
    fn is_same_window(&self, other: &Self) -> bool {
        matches!((self, other), (Self::Spend { .. }, Self::Spend { .. })) || self == other
    }
}

/// `seven_day_<계열>` 중 이름을 믿고 보일 수 있는 모델 계열. 여기 없는 코드명(예: omelette)은 숨긴다.
const MODEL_FAMILIES: &[&str] = &["opus", "sonnet", "haiku", "fable", "mythos"];
/// 자기 주간 한도가 따로 있는데 상태 줄에는 아직 안 나올 수 있는 계열.
const OWN_WEEKLY: &[&str] = &["fable", "mythos"];

#[derive(Clone, Default, PartialEq)]
pub struct Usage {
    pub claude: AgentUsage,
    pub codex: AgentUsage,
    /// Another agent whose cozzle hooks reported model or context: (its `agent_cli` id, usage).
    pub other: Option<(&'static str, AgentUsage)>,
}

/// 에이전트가 도는 터미널의 (앞 프로세스 번호, 작업 폴더)를 받아 사용량을 읽는다. 안 도는 쪽은 비워 둔다.
/// `other` is another agent with cozzle hooks: (its id, its pid).
pub fn load(
    claude: Option<(Option<u32>, &Path)>,
    codex_cwd: Option<&Path>,
    other: Option<(&'static str, u32)>,
) -> Usage {
    Usage {
        other: other.and_then(|(id, pid)| {
            Some((id, hook_usage(&crate::agent_state::hook_usage(pid)?)?))
        }),
        claude: claude.map_or_else(AgentUsage::default, |(pid, cwd)| {
            // Only the session this process owns: the folder's latest record may be another tab's.
            let session = pid.and_then(|pid| crate::subagents::session_file(pid, cwd));
            let dir = sessions::statusline_dir();
            let status = session
                .as_deref()
                .zip(dir.as_deref())
                .and_then(|(session, dir)| session_status(session, dir));
            // 모델·노력·빠른 모드는 상태 줄 값이 먼저다. 컨텍스트가 아직 없으면 기록에서 계산한다.
            let mut usage = status.as_ref().map(status_usage).unwrap_or_default();
            if usage.context_left.is_none() {
                let one_m = !one_m_disabled(cwd);
                if let Some(log) =
                    session.as_deref().and_then(|path| from_tail(path, |text| claude_usage(text, one_m)))
                {
                    usage.context_left = log.context_left;
                    usage.model = usage.model.or(log.model);
                }
            }
            // Another configuration folder can have another account.
            let config = session.as_deref().and_then(config_dir).map(Path::to_path_buf);
            let config = config.or_else(|| sessions::home_dir().map(|home| sessions::claude_dir(&home)));
            (usage.limits, usage.limits_at) =
                dir.as_deref().map(|dir| status_limits(dir, config.as_deref())).unwrap_or_default();
            usage
        }),
        codex: codex_cwd
            .and_then(|cwd| sessions::latest_file(Agent::Codex, cwd))
            .and_then(|path| {
                let mut usage = from_tail(&path, codex_usage)?;
                if !usage.limits.is_empty() {
                    usage.limits_at = modified_secs(&path);
                }
                Some(usage)
            })
            .unwrap_or_default(),
    }
}

/// Keeps the plan limits of Codex that `prev` knew and a new read lacks (a new session before its first turn).
/// Those of Claude Code are all in its status files.
pub fn keep_known_limits(prev: &Usage, next: &mut Usage, now: u64) {
    let reports = [&next.codex, &prev.codex].into_iter().flat_map(|usage| {
        let at = usage.limits_at.unwrap_or_default();
        usage.limits.iter().map(move |limit| Report { limit: limit.clone().since_reset(now), at, seen: at, is_exact: true })
    });
    (next.codex.limits, next.codex.limits_at) = newest_limits(reports.collect(), now);
}

/// A limit as one session reported it.
struct Report {
    limit: Limit,
    /// When the value came (unix seconds). An idle session writes its old values again.
    at: u64,
    /// When the session wrote it last.
    seen: u64,
    /// `at` is known. Otherwise it is `seen`.
    is_exact: bool,
}

/// The best report of each window, with when the oldest of them was written. A window that reset stays, until the
/// account reports others without it.
fn newest_limits(reports: Vec<Report>, now: u64) -> (Vec<Limit>, Option<u64>) {
    let mut best: Vec<Report> = Vec::new();
    for report in reports {
        let rank = |r: &Report| (!r.limit.has_reset(now), r.at, r.limit.resets_at);
        match best.iter_mut().find(|other| other.limit.kind.is_same_window(&report.limit.kind)) {
            Some(other) if rank(&report) > rank(other) => *other = report,
            Some(_) => {}
            None => best.push(report),
        }
    }
    let answered = best.iter().filter(|r| r.is_exact).map(|r| r.at).max().unwrap_or_default();
    best.retain(|r| !r.limit.has_reset(now) || r.limit.resets_at.is_some_and(|reset| answered <= reset));
    best.sort_by_key(|r| match &r.limit.kind {
        LimitKind::Window(minutes) => (0, *minutes, String::new()),
        LimitKind::ModelWeekly(model) => (1, 0, model.clone()),
        LimitKind::Spend { .. } => (2, 0, String::new()),
    });
    let seen = best.iter().filter(|r| !r.limit.has_reset(now)).map(|r| r.seen).min();
    (best.into_iter().map(|r| r.limit).collect(), seen)
}

fn modified_secs(path: &Path) -> Option<u64> {
    let at = std::fs::metadata(path).and_then(|m| m.modified()).ok()?;
    at.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

/// The `usage` another agent's hooks left in its state record (`agent_hooks`). None when it has
/// neither model nor context.
fn hook_usage(value: &Value) -> Option<AgentUsage> {
    let usage = AgentUsage {
        model: value["model"].as_str().map(str::to_owned),
        context_left: value["context_left"].as_f64(),
        ..AgentUsage::default()
    };
    (usage.model.is_some() || usage.context_left.is_some()).then_some(usage)
}

/// 파일 끝부분을 점점 넓혀 읽으며 `parse`가 값을 낼 때까지 해 본다.
/// Read every 15 s, so an unchanged record (an idle agent) is not read again.
// ponytail: keyed by file only; the Claude parser's 1M-context switch takes effect on the next write.
fn from_tail(path: &Path, parse: impl Fn(&str) -> Option<AgentUsage>) -> Option<AgentUsage> {
    static READ: sessions::VersionCache<Option<AgentUsage>> = sessions::VersionCache::new();
    let meta = std::fs::metadata(path).ok()?;
    READ.get(path, &meta, || read_tail_usage(path, parse))
}

fn read_tail_usage(path: &Path, parse: impl Fn(&str) -> Option<AgentUsage>) -> Option<AgentUsage> {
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
        ..Default::default()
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
                let resets = limit["resets_at"].as_u64().filter(|at| *at > 0);
                if let Some(percent) = limit["used_percent"].as_f64()
                {
                    let limit = Limit {
                        kind: LimitKind::Window(number(limit, "/window_minutes")),
                        left: (100.0 - percent).clamp(0.0, 100.0),
                        resets_at: resets,
                    };
                    usage.limits.push(limit.since_reset(now));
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

/// When the prompt cache of the Claude Code session in process `pid` runs out (unix seconds). None when
/// Claude Code does not say, or when going on then costs nothing extra.
pub fn cache_ends(pid: u32, cwd: &Path) -> Option<u64> {
    let session = crate::subagents::session_file(pid, cwd)?;
    cache_end(&session_status(&session, &sessions::statusline_dir()?)?)
}

/// From `prompt_cache` of the status line (2.1.251 and later).
fn cache_end(status: &Value) -> Option<u64> {
    let cache = &status["prompt_cache"];
    cache["recache_tokens_if_cold"].as_u64().filter(|tokens| *tokens > 0)?;
    cache["expires_at"].as_u64()
}

/// The version of the Claude Code that reported to the status line last.
pub fn claude_version() -> Option<[u64; 3]> {
    let files = std::fs::read_dir(sessions::statusline_dir()?).ok()?.flatten();
    let mut files: Vec<_> = files
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|(at, _)| std::cmp::Reverse(*at));
    files.into_iter().find_map(|(_, path)| {
        let status = serde_json::from_slice::<Value>(&std::fs::read(path).ok()?).ok()?;
        parse_version(status["version"].as_str()?)
    })
}

fn parse_version(text: &str) -> Option<[u64; 3]> {
    let parts: Vec<u64> = text.split('.').map(|part| part.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// 상태 JSON의 모델·노력·빠른 모드와 남은 컨텍스트. 첫 응답 전처럼 컨텍스트 값이 없으면 `context_left`가 `None`.
fn status_usage(status: &Value) -> AgentUsage {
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
        });
    let text = |pointer: &str| {
        status
            .pointer(pointer)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    AgentUsage {
        model: text("/model/id"),
        model_name: text("/model/display_name"),
        effort: text("/effort/level"),
        fast: status["fast_mode"] == true,
        context_left: left.map(|left| left.clamp(0.0, 100.0)),
        ..AgentUsage::default()
    }
}

/// The configuration folder a transcript is in: `<folder>/projects/<project>/<session>.jsonl`.
fn config_dir(transcript: &Path) -> Option<&Path> {
    transcript.ancestors().find(|dir| dir.file_name().is_some_and(|name| name == "projects"))?.parent()
}

/// The plan limits of the account in the configuration folder `config`, from the status files of all its sessions.
/// Each window counts by itself: Claude Code sends none before a session's first answer, may leave out any of them,
/// and drops one from an idle session once it reset, while another session has a newer value.
fn status_limits(dir: &Path, config: Option<&Path>) -> (Vec<Limit>, Option<u64>) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let files = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut reports = Vec::new();
    for path in files.filter(|path| path.extension().is_some_and(|x| x == "json")) {
        let Some(seen) = modified_secs(&path) else {
            continue;
        };
        let Some(status) = std::fs::read(&path).ok().and_then(|text| serde_json::from_slice::<Value>(&text).ok()) else {
            continue;
        };
        let own = status["transcript_path"].as_str().and_then(|path| config_dir(Path::new(path)));
        if own.zip(config).is_some_and(|(own, config)| own != config) {
            continue;
        }
        reports.extend(status_reports(&status).into_iter().map(|(key, limit)| {
            let at = status[sessions::LIMITS_AT][&key].as_u64();
            Report { limit: limit.since_reset(now), at: at.unwrap_or(seen), seen, is_exact: at.is_some() }
        }));
    }
    newest_limits(reports, now)
}

/// `rate_limits` 아래 한도를 모두: 5시간, 주간, 모델별 주간(`seven_day_<계열>`), 추가 사용(`spend_limit`).
fn status_reports(status: &Value) -> Vec<(String, Limit)> {
    let Some(limits) = status["rate_limits"].as_object() else {
        return Vec::new();
    };
    let mut keys: Vec<(&str, LimitKind)> = vec![
        ("five_hour", LimitKind::Window(300)),
        ("seven_day", LimitKind::Window(10_080)),
    ];
    for key in limits.keys() {
        if let Some(family) = key.strip_prefix("seven_day_")
            && MODEL_FAMILIES.contains(&family)
        {
            let mut name = family.to_owned();
            name[..1].make_ascii_uppercase();
            keys.push((key, LimitKind::ModelWeekly(name)));
        }
    }
    if let Some(spend) = limits.get("spend_limit")
        && let (Some(used), Some(limit)) = (spend["used_usd"].as_f64(), spend["limit_usd"].as_f64())
    {
        keys.push(("spend_limit", LimitKind::Spend { used, limit }));
    }
    keys.into_iter()
        .filter_map(|(key, kind)| {
            let limit = limits.get(key)?;
            let used = limit["used_percentage"].as_f64().or(match kind {
                LimitKind::Spend { used, limit } if limit > 0.0 => Some(used * 100.0 / limit),
                _ => None,
            })?;
            let left = (100.0 - used).clamp(0.0, 100.0);
            Some((key.to_owned(), Limit { kind, left, resets_at: limit["resets_at"].as_u64() }))
        })
        .collect()
}

/// 지금 모델이 자기 주간 한도를 따로 갖는데(Fable 등) 상태 줄에 그 한도가 없으면 그 계열 이름.
pub fn missing_model_window(usage: &AgentUsage) -> Option<&'static str> {
    let model = usage.model.as_deref()?.to_ascii_lowercase();
    let family = OWN_WEEKLY.iter().find(|f| model.contains(*f))?;
    let shown = usage.limits.iter().any(
        |l| matches!(&l.kind, LimitKind::ModelWeekly(name) if name.eq_ignore_ascii_case(family)),
    );
    (!shown).then_some(*family)
}

/// 초기화까지 남은 시간. "3시간 12분 후 초기화".
pub fn resets_in(at: u64, now: u64) -> String {
    if at <= now {
        return tr("usage.resets.done").into();
    }
    let mins = at.saturating_sub(now).div_ceil(60);
    let (d, h, m) = (mins / 1440, mins / 60 % 24, mins % 60);
    if d > 0 {
        tr_args("usage.resets.days", &[("d", &d), ("h", &h)])
    } else if h > 0 {
        tr_args("usage.resets.hours", &[("h", &h), ("m", &m)])
    } else {
        tr_args("usage.resets.mins", &[("m", &m)])
    }
}

fn claude_window(model: &str) -> Option<u64> {
    CLAUDE_WINDOWS
        .iter()
        .find(|(key, _)| model.contains(key))
        .map(|(_, window)| *window)
}

/// `CLAUDE_CODE_DISABLE_1M_CONTEXT`가 켜졌는지. cozzle(곧 터미널) 환경과 Claude Code 설정 파일의 `env`를 본다.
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

/// 사용량 막대에 보일 값(%). `used`면 사용한 양, 아니면 남은 양. 채움도 이 값만큼 찬다.
pub fn shown(left: f64, used: bool) -> f64 {
    let left = left.clamp(0.0, 100.0);
    if used { 100.0 - left } else { left }
}

/// 한도 기간을 사람이 읽는 말로.
pub fn window_label(minutes: u64) -> String {
    match minutes {
        10_080 => tr("usage.window.weekly").into(),
        43_200 => tr("usage.window.monthly").into(),
        m if m >= 60 && m % 60 == 0 => tr_args("usage.window.hours", &[("n", &(m / 60))]),
        m => tr_args("usage.window.mins", &[("n", &m)]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::fixtures;

    /// Contract: context and limits from both transcripts and from the statusLine JSON, unchanged
    /// when a newer CLI adds fields, records and limit kinds.
    fn parse_status_limits(status: &Value, now: SystemTime) -> Vec<Limit> {
        let now = now.duration_since(UNIX_EPOCH).unwrap().as_secs();
        status_reports(status).into_iter().map(|(_, limit)| limit.since_reset(now)).collect()
    }

    #[test]
    fn contract_usage_formats() {
        let codex = "codex/rollout-2026-11-30T09-00-00-019a0b1c-2d3e-7f40-8152-6374a5b6c7d8.jsonl";
        for unknowns in [false, true] {
            let text = |rel: &str| {
                let text = fixtures::text(rel);
                if unknowns { fixtures::with_unknowns(&text) } else { text }
            };
            let claude = claude_usage(&text("claude-code/session.jsonl"), true).unwrap();
            assert_eq!(claude.model.as_deref(), Some("claude-opus-5-5"));
            assert_eq!(claude.context_left, Some(96.0));

            let codex = codex_usage(&text(codex)).unwrap();
            assert_eq!(codex.model.as_deref(), Some("gpt-5.5"));
            assert_eq!(codex.context_left, Some(80.0));
            assert_eq!(
                codex.limits,
                vec![
                    Limit { kind: LimitKind::Window(300), left: 75.0, resets_at: Some(4102444800) },
                    Limit { kind: LimitKind::Window(10_080), left: 90.0, resets_at: Some(4102963200) },
                ]
            );
        }

        let status = fixtures::json("claude-code/statusline.json");
        let now = UNIX_EPOCH + Duration::from_secs(1_796_000_000);
        for status in [status.clone(), fixtures::with_unknown_field(&status)] {
            let usage = status_usage(&status);
            assert_eq!(usage.model.as_deref(), Some("claude-opus-5-5"));
            assert_eq!(usage.model_name.as_deref(), Some("Opus 5.5"));
            assert_eq!(usage.effort.as_deref(), Some("medium"));
            assert!(!usage.fast);
            assert_eq!(usage.context_left, Some(96.0));
            let limits = parse_status_limits(&status, now);
            let kinds: Vec<_> = limits.iter().map(|l| (l.kind.clone(), l.left)).collect();
            assert_eq!(
                kinds,
                vec![
                    (LimitKind::Window(300), 58.0),
                    (LimitKind::Window(10_080), 82.0),
                    (LimitKind::ModelWeekly("Opus".into()), 70.0),
                    (LimitKind::Spend { used: 5.0, limit: 20.0 }, 75.0),
                ]
            );
        }
        // A limit kind this version does not know is skipped, not shown as a window.
        let mut status = fixtures::json("claude-code/statusline.json");
        status["rate_limits"]["seven_day_future_model"] =
            serde_json::json!({"used_percentage": 99, "resets_at": 4102963200u64});
        assert_eq!(parse_status_limits(&status, now).len(), 4);
    }

    #[test]
    fn reads_another_agents_hook_usage() {
        let usage = hook_usage(&serde_json::json!({"model": "gemini-2.5-pro", "context_left": 90.0})).unwrap();
        assert_eq!(usage.model.as_deref(), Some("gemini-2.5-pro"));
        assert_eq!(usage.context_left, Some(90.0));
        assert!(usage.limits.is_empty());
        let context_only = hook_usage(&serde_json::json!({"model": null, "context_left": 58.0})).unwrap();
        assert_eq!(context_only.model, None);
        assert_eq!(hook_usage(&serde_json::json!({"model": null, "context_left": null})), None);
    }

    #[test]
    fn shown_follows_display_mode() {
        assert_eq!(shown(70.0, false), 70.0);
        assert_eq!(shown(70.0, true), 30.0);
        assert_eq!(shown(0.0, true), 100.0);
        // 범위를 벗어난 값은 0~100 안으로.
        assert_eq!(shown(120.0, false), 100.0);
        assert_eq!(shown(-5.0, true), 100.0);
    }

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
        assert_eq!(short(&usage.limits), ["5시간 77", "주간 90"]);
        assert_eq!(codex_usage("{}\n"), None);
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
        let usage = status_usage(&status);
        assert_eq!(usage.model.as_deref(), Some("claude-opus-5-5"));
        assert_eq!(usage.model_name.as_deref(), Some("Opus 5.5"));
        assert_eq!(usage.context_left, Some(87.5));
        assert_eq!((usage.effort, usage.fast), (None, false));
        // Claude Code 2.1.332 상태 줄 입력의 노력 단계와 빠른 모드.
        let fast = serde_json::json!({"model": {"id": "claude-opus-5-5"}, "effort": {"level": "medium"}, "fast_mode": true});
        let fast = status_usage(&fast);
        assert_eq!((fast.effort.as_deref(), fast.fast), (Some("medium"), true));
        // The weekly one reset: unused until the next report.
        assert_eq!(short(&parse_status_limits(&status, SystemTime::now())), ["5시간 77", "주간 100"]);
        // 비율이 없으면 현재 사용 토큰과 창 크기로 계산한다.
        let tokens = serde_json::json!({"context_window": {"context_window_size": 200_000, "used_percentage": null,
            "current_usage": {"input_tokens": 50_000, "cache_read_input_tokens": 50_000, "cache_creation_input_tokens": 0}}});
        assert_eq!(status_usage(&tokens).context_left, Some(50.0));
        // 첫 응답 전에는 값이 없다.
        let empty = serde_json::json!({"context_window": {"context_window_size": 200_000, "used_percentage": null, "current_usage": null}});
        assert_eq!(status_usage(&empty).context_left, None);
    }

    #[test]
    fn cache_end_only_when_claude_code_says_it() {
        let status = |cache: Value| cache_end(&serde_json::json!({ "prompt_cache": cache }));
        let warm = serde_json::json!({"warm": true, "ttl": "1h", "expires_at": 1_738_429_200u64, "recache_tokens_if_cold": 45_000});
        assert_eq!(status(warm), Some(1_738_429_200));
        // No caching, right after a compaction, and before 2.1.251.
        assert_eq!(status(serde_json::json!({"expires_at": null, "recache_tokens_if_cold": 45_000})), None);
        assert_eq!(status(serde_json::json!({"expires_at": 1_738_429_200u64, "recache_tokens_if_cold": null})), None);
        assert_eq!(cache_end(&serde_json::json!({})), None);
        assert!(parse_version("2.1.276") < Some([2, 1, 277]) && parse_version("next").is_none());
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
        assert_eq!(status_usage(&status).context_left, Some(40.0));
        assert_eq!(short(&status_limits(&dir, None).0), ["5시간 50"]);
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

    /// Limits stay known when the newest status file has none (Claude Code leaves `rate_limits`
    /// out before a session's first answer) and when every file is older than a few minutes.
    #[test]
    fn status_limits_keep_the_last_reported_value() {
        let dir = std::env::temp_dir().join(format!("cozzle-limits-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = SystemTime::now() - Duration::from_secs(40 * 60);
        let write = |name: &str, text: &str, at: SystemTime| {
            let path = dir.join(name);
            std::fs::write(&path, text).unwrap();
            File::options().write(true).open(&path).unwrap().set_modified(at).unwrap();
        };
        assert_eq!(status_limits(&dir, None), (Vec::new(), None));
        write("a.json", r#"{"rate_limits":{"five_hour":{"used_percentage":30}}}"#, old);
        write("b.json", r#"{"context_window":{"remaining_percentage":90}}"#, SystemTime::now());
        let (limits, at) = status_limits(&dir, None);
        assert_eq!(short(&limits), ["5시간 70"]);
        assert_eq!(at, old.duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs()));
        // A newer report wins.
        write("c.json", r#"{"rate_limits":{"five_hour":{"used_percentage":40}}}"#, SystemTime::now());
        assert_eq!(short(&status_limits(&dir, None).0), ["5시간 60"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Claude Code drops a window from the status line of an idle session once it reset (#251). That file is the
    /// newest one until another session answers, so the 5-hour limit came and went.
    #[test]
    fn a_window_missing_from_the_newest_report_stays() {
        let dir = std::env::temp_dir().join(format!("cozzle-limits-window-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now();
        let later = now.duration_since(UNIX_EPOCH).unwrap().as_secs() + 3_600;
        let write = |name: &str, limits: Value, ago: u64| {
            let path = dir.join(name);
            std::fs::write(&path, serde_json::json!({ "rate_limits": limits }).to_string()).unwrap();
            let at = now - Duration::from_secs(ago);
            File::options().write(true).open(&path).unwrap().set_modified(at).unwrap();
        };
        let week = serde_json::json!({"used_percentage": 10, "resets_at": later + 90_000});
        write("answers.json", serde_json::json!({"five_hour": {"used_percentage": 30, "resets_at": later}, "seven_day": week}), 60);
        assert_eq!(short(&status_limits(&dir, None).0), ["5시간 70", "주간 90"]);
        write("idle.json", serde_json::json!({ "seven_day": week }), 0);
        assert_eq!(short(&status_limits(&dir, None).0), ["5시간 70", "주간 90"], "the newest file has no 5-hour window");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The 5-hour window ended, and no session has answered since.
    #[test]
    fn a_window_that_reset_does_not_disappear() {
        let dir = std::env::temp_dir().join(format!("cozzle-limits-reset-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let limits = serde_json::json!({"rate_limits": {
            "five_hour": {"used_percentage": 80, "resets_at": now - 60},
            "seven_day": {"used_percentage": 10, "resets_at": now + 90_000},
        }});
        std::fs::write(dir.join("a.json"), limits.to_string()).unwrap();
        File::options().write(true).open(dir.join("a.json")).unwrap()
            .set_modified(UNIX_EPOCH + Duration::from_secs(now - 600)).unwrap();
        assert_eq!(short(&status_limits(&dir, None).0), ["5시간 100", "주간 90"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn keeps_known_limits_until_they_reset() {
        let limit = |left, resets_at| Limit { kind: LimitKind::Window(300), left, resets_at };
        let week = |left, resets_at| Limit { kind: LimitKind::Window(10_080), left, resets_at };
        let prev = Usage {
            codex: AgentUsage {
                limits: vec![limit(70.0, Some(2_000)), week(90.0, Some(4_000))],
                limits_at: Some(100),
                ..Default::default()
            },
            ..Default::default()
        };
        // A new Codex session before its first turn: the old values stay.
        let mut next = Usage::default();
        keep_known_limits(&prev, &mut next, 1_000);
        assert_eq!(next.codex.limits, prev.codex.limits);
        assert_eq!(next.codex.limits_at, Some(100));
        assert!(next.claude.limits.is_empty() && next.claude.limits_at.is_none());
        // A new report replaces its window.
        let mut next = Usage::default();
        next.codex.limits = vec![limit(50.0, Some(2_000))];
        next.codex.limits_at = Some(900);
        keep_known_limits(&prev, &mut next, 1_000);
        assert_eq!(next.codex.limits, vec![limit(50.0, Some(2_000)), week(90.0, Some(4_000))]);
        // One that reset stays, unused, until an answer comes without it.
        let mut next = Usage::default();
        keep_known_limits(&prev, &mut next, 3_000);
        assert_eq!(next.codex.limits, vec![limit(100.0, Some(2_000)), week(90.0, Some(4_000))]);
        let mut next = Usage::default();
        next.codex.limits = vec![week(80.0, Some(4_000))];
        next.codex.limits_at = Some(2_500);
        keep_known_limits(&prev, &mut next, 3_000);
        assert_eq!(next.codex.limits, vec![week(80.0, Some(4_000))]);
        // The account of Claude Code is not guessed from what another tab showed.
        let prev = Usage { claude: prev.codex.clone(), ..Default::default() };
        let mut next = Usage::default();
        keep_known_limits(&prev, &mut next, 1_000);
        assert!(next.claude.limits.is_empty());
    }

    /// Two sessions of one account take turns (#251): one answers, the other only draws its line again.
    #[test]
    fn an_idle_session_does_not_change_the_limits() {
        let dir = std::env::temp_dir().join(format!("cozzle-limits-turns-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        // What cozzle-cli saves for `id` at `at`.
        let save = |id: &str, home: &str, limits: Value, at: u64| {
            let path = dir.join(id).with_extension("json");
            let before = std::fs::read(&path).ok().map(|text| serde_json::from_slice::<Value>(&text).unwrap());
            let saved = modified_secs(&path).unwrap_or_default();
            let mut status = serde_json::json!({"transcript_path": format!("{home}/projects/p/{id}.jsonl"), "rate_limits": limits});
            sessions::stamp_limits(&mut status, before.as_ref().map(|status| (status, saved)), at);
            std::fs::write(&path, status.to_string()).unwrap();
            File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(at)).unwrap();
        };
        let shown = |home: &str| short(&status_limits(&dir, Some(Path::new(home))).0);
        let window = |used: u64, resets_at: u64| serde_json::json!({"used_percentage": used, "resets_at": resets_at});
        let both = |five: Value, week: u64| serde_json::json!({"five_hour": five, "seven_day": window(week, now + 90_000)});
        let old = both(window(80, now - 100), 10);
        save("idle", "/max", old.clone(), now - 900);
        save("busy", "/max", old, now - 800);
        assert_eq!(shown("/max"), ["5시간 100", "주간 90"], "it reset, and nobody has answered since");
        // The idle one draws its line without the window that reset.
        save("idle", "/max", serde_json::json!({"seven_day": window(10, now + 90_000)}), now - 90);
        assert_eq!(shown("/max"), ["5시간 100", "주간 90"]);
        let fresh = both(window(5, now + 9_000), 11);
        for turn in 0..3 {
            save("busy", "/max", fresh.clone(), now - 60 + turn * 10);
            assert_eq!(shown("/max"), ["5시간 95", "주간 89"], "{turn}");
            save("idle", "/max", serde_json::json!({"seven_day": window(10, now + 90_000)}), now - 55 + turn * 10);
            assert_eq!(shown("/max"), ["5시간 95", "주간 89"], "{turn}: the idle one wrote last");
        }
        // Another configuration folder has its own account, or none with limits.
        save("work", "/work", both(window(50, now + 5_000), 60), now);
        assert_eq!(shown("/max"), ["5시간 95", "주간 89"]);
        assert_eq!(shown("/work"), ["5시간 50", "주간 40"]);
        assert!(shown("/api-key").is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// A plan without the 5-hour window: it goes with the first answer after its reset, not before.
    #[test]
    fn a_window_the_plan_no_longer_has_goes() {
        let now = 10_000;
        let report = |minutes, resets_at, at| Report {
            limit: Limit { kind: LimitKind::Window(minutes), left: 50.0, resets_at: Some(resets_at) }.since_reset(now),
            at,
            seen: at,
            is_exact: true,
        };
        let of = |week_at| short(&newest_limits(vec![report(300, 9_000, 8_000), report(10_080, 90_000, week_at)], now).0);
        assert_eq!(of(8_500), ["5시간 100", "주간 50"]);
        assert_eq!(of(9_500), ["주간 50"]);
    }

    fn short(limits: &[Limit]) -> Vec<String> {
        limits
            .iter()
            .map(|l| format!("{} {}", l.label(), l.left))
            .collect()
    }

    #[test]
    fn status_line_every_window() {
        let status = serde_json::json!({
            "model": {"id": "claude-fable-5"},
            "rate_limits": {
                "five_hour": {"used_percentage": 23.0, "resets_at": 4_102_444_800u64},
                "seven_day": {"used_percentage": 7.0},
                "seven_day_opus": {"used_percentage": 40.0},
                "seven_day_fable": {"used_percentage": 85.0, "resets_at": 4_102_444_800u64},
                "seven_day_omelette": {"used_percentage": 1.0},
                "seven_day_sonnet": null,
                "spend_limit": {"used_usd": 3.2, "limit_usd": 50.0, "used_percentage": 6.4},
            },
        });
        let limits = parse_status_limits(&status, SystemTime::now());
        assert_eq!(
            short(&limits),
            [
                "5시간 77",
                "주간 93",
                "Opus 주간 60",
                "Fable 주간 15",
                "추가 사용 $3.20/$50 93.6",
            ]
        );
        assert_eq!(limits[0].resets_at, Some(4_102_444_800));
        let mut usage = AgentUsage {
            model: Some("claude-fable-5".into()),
            limits,
            ..Default::default()
        };
        assert_eq!(missing_model_window(&usage), None);
        usage
            .limits
            .retain(|l| !matches!(l.kind, LimitKind::ModelWeekly(_)));
        assert_eq!(missing_model_window(&usage), Some("fable"));
        usage.model = Some("claude-opus-5-5".into());
        assert_eq!(missing_model_window(&usage), None);
        // 비율이 없는 추가 사용은 금액으로 계산한다.
        let spend = serde_json::json!({"rate_limits": {"spend_limit": {"used_usd": 25.0, "limit_usd": 100.0}}});
        assert_eq!(parse_status_limits(&spend, SystemTime::now())[0].left, 75.0);
        assert!(parse_status_limits(&serde_json::json!({}), SystemTime::now()).is_empty());
    }

    #[test]
    fn formats() {
        assert_eq!(window_label(300), "5시간");
        assert_eq!(window_label(10_080), "주간");
        assert_eq!(window_label(43_200), "월간");
        assert_eq!(
            resets_in(1_000 + 3 * 3600 + 12 * 60, 1_000),
            "3시간 12분 후 초기화"
        );
        assert_eq!(
            resets_in(1_000 + 2 * 86_400 + 3600, 1_000),
            "2일 1시간 후 초기화"
        );
        assert_eq!(resets_in(1_030, 1_000), "1분 후 초기화");
    }
}
