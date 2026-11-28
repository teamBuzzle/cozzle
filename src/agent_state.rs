//! 탭에서 도는 Claude Code의 작업 상태(작업 중·입력 대기).
//!
//! Claude Code는 `<설정 폴더>/sessions/<pid>.json`의 `status`(`busy`·`waiting`·`idle`·`shell`)와
//! `waitingFor`(예: `input needed`)를 갱신한다. 이 파일만 읽는다.

use std::time::{Duration, Instant};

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
pub fn read(pid: u32) -> Option<State> {
    parse(&sessions::claude_pid_info(pid)?)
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
