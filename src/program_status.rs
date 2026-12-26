//! Claude Code의 프로그램 상태 알림(OSC 7501, Claude Code 2.1.295+).
//!
//! Claude Code는 시작할 때 `ESC ] 7501 ; ? BEL`로 터미널에 묻고, `ESC ] 7501 ; ?…`로 답하는 터미널에만
//! `ESC ] 7501 ; state=working|blocked|done|idle|error:app=claude-code[:id=…][:kind=…][:progress=N][:title=…][:msg=…] BEL`
//! 을 쓴다(끝낼 때 `state=clear`). 답이 `?`로 시작하는지만 본다(2.1.332 실행 파일에서 확인).
//! 터미널 엔진은 이 물음에 답하지 않으므로 터미널 호스트가 대신 답하고, 알린 상태를 앱에 넘긴다.
//! A report with `id=` is about one piece of work in the session (a background command, monitor, subagent) and
//! comes once when it starts and as `state=clear:id=…` when it ends (2.1.326 and later).

/// 물음에 대한 답. Claude Code는 `?`로 시작하는 7501 답이면 켠다.
pub const REPLY: &[u8] = b"\x1b]7501;?\x07";
const PREFIX: &[u8] = b"\x1b]7501;";
/// 끝나지 않은 알림을 이보다 길게 붙잡지 않는다(msg는 base64로 2KB 남짓).
const CARRY_MAX: usize = 8 * 1024;

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// 터미널이 7501을 아는지 물었다.
    Query,
    /// 세션 상태. `state`는 `working`·`blocked`·`done`·`idle`·`error`·`clear`.
    Status { state: String, kind: Option<String> },
    /// Work inside the session: it runs, or it has ended (`is_live` false). `title` is base64 as it came.
    Task { id: String, title: String, is_live: bool },
}

/// 출력 조각을 이어 읽으며 7501 물음·알림을 찾는다. 조각 경계에 걸친 것도 잇는다.
#[derive(Default)]
pub struct Scanner {
    carry: Vec<u8>,
}

impl Scanner {
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<Event> {
        if self.carry.is_empty() && !bytes.contains(&0x1b) {
            return Vec::new();
        }
        let mut data = std::mem::take(&mut self.carry);
        data.extend_from_slice(bytes);
        let mut events = Vec::new();
        let mut at = 0;
        while let Some(start) = find(&data[at..], PREFIX).map(|i| i + at) {
            let body_start = start + PREFIX.len();
            let Some((end, next)) = terminator(&data[body_start..]) else {
                if data.len() - start <= CARRY_MAX {
                    self.carry = data[start..].to_vec();
                }
                return events;
            };
            events.extend(parse(&data[body_start..body_start + end]));
            at = body_start + next;
        }
        // 끝에 걸린 머리(`ESC ]75…`)는 다음 조각과 잇는다.
        let tail = &data[at..];
        if let Some(esc) = tail.iter().rposition(|b| *b == 0x1b)
            && PREFIX.starts_with(&tail[esc..])
        {
            self.carry = tail[esc..].to_vec();
        }
        events
    }
}

fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

/// 본문 끝과 그다음 자리. BEL 또는 ESC \.
fn terminator(body: &[u8]) -> Option<(usize, usize)> {
    for (i, b) in body.iter().enumerate() {
        match b {
            0x07 => return Some((i, i + 1)),
            0x1b if body.get(i + 1) == Some(&b'\\') => return Some((i, i + 2)),
            0x1b if i + 1 == body.len() => return None,
            _ => {}
        }
    }
    None
}

fn parse(body: &[u8]) -> Option<Event> {
    let text = std::str::from_utf8(body).ok()?;
    if text.starts_with('?') {
        return Some(Event::Query);
    }
    let mut state = None;
    let mut kind = None;
    let mut id = None;
    let mut title = String::new();
    for field in text.split(':') {
        match field.split_once('=') {
            Some(("state", v)) => state = Some(v.to_owned()),
            Some(("kind", v)) => kind = Some(v.to_owned()),
            Some(("id", v)) => id = Some(v.to_owned()),
            Some(("title", v)) => title = v.to_owned(),
            _ => {}
        }
    }
    if let Some(id) = id {
        let is_live = !matches!(state?.as_str(), "clear" | "done" | "error");
        return crate::sessions::safe_id(&id).then_some(Event::Task { id, title, is_live });
    }
    Some(Event::Status {
        state: state?,
        kind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::fixtures;

    /// Contract: the OSC 7501 bodies Claude Code writes (one per line in the fixture), framed as
    /// in the terminal, plus a field and a state a newer version might add.
    #[test]
    fn contract_program_status() {
        let mut bytes = Vec::new();
        for body in fixtures::text("claude-code/program-status.txt").lines() {
            bytes.extend_from_slice(PREFIX);
            bytes.extend_from_slice(body.as_bytes());
            bytes.push(0x07);
        }
        assert_eq!(
            Scanner::default().feed(&bytes),
            vec![
                Event::Query,
                status("working", None),
                status("blocked", Some("permission")),
                Event::Task { id: "task-1".into(), title: String::new(), is_live: true },
                Event::Task { id: "bwoq4k5cn".into(), title: "TG9uZyB3YWl0".into(), is_live: true },
                Event::Task { id: "bwoq4k5cn".into(), title: String::new(), is_live: false },
                status("done", None),
                status("idle", None),
                status("clear", None),
            ]
        );
        let newer = b"\x1b]7501;state=paused:app=claude-code:future=1\x07\x1b]7501;state=working:future=1\x07";
        assert_eq!(
            Scanner::default().feed(newer),
            vec![status("paused", None), status("working", None)]
        );
        // A state this version does not know leaves the tab to its other signals.
        assert_eq!(crate::agent_state::from_program_status("paused", None), None);
    }

    fn status(state: &str, kind: Option<&str>) -> Event {
        Event::Status {
            state: state.into(),
            kind: kind.map(Into::into),
        }
    }

    #[test]
    fn finds_queries_and_states() {
        let mut s = Scanner::default();
        assert_eq!(s.feed(b"plain output"), vec![]);
        assert_eq!(s.feed(b"a\x1b]7501;?\x07b"), vec![Event::Query]);
        assert_eq!(
            s.feed(b"\x1b]7501;state=working:app=claude-code\x07\x1b]7501;state=blocked:app=claude-code:kind=permission:msg=SGk=\x1b\\"),
            vec![status("working", None), status("blocked", Some("permission"))]
        );
        // An id that is no plain name is dropped.
        assert_eq!(s.feed(b"\x1b]7501;state=working:app=claude-code:id=../t1\x07"), vec![]);
        assert_eq!(s.feed(b"\x1b]7501;state=clear\x07"), vec![status("clear", None)]);
        // 다른 OSC는 건드리지 않는다.
        assert_eq!(s.feed(b"\x1b]0;title\x07\x1b]9;hi\x07"), vec![]);
    }

    #[test]
    fn joins_split_chunks() {
        let mut s = Scanner::default();
        let whole = b"xx\x1b]7501;state=done:app=claude-code\x1b\\yy";
        for cut in 1..whole.len() {
            let mut s2 = Scanner::default();
            let mut got = s2.feed(&whole[..cut]);
            got.extend(s2.feed(&whole[cut..]));
            assert_eq!(got, vec![status("done", None)], "cut {cut}");
        }
        // 끝나지 않은 채 너무 길면 버린다.
        let mut long = b"\x1b]7501;state=".to_vec();
        long.extend(std::iter::repeat_n(b'a', CARRY_MAX + 10));
        assert_eq!(s.feed(&long), vec![]);
        assert!(s.carry.is_empty());
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    fn output() -> impl Strategy<Value = Vec<u8>> {
        let piece = prop_oneof![
            Just(b"\x1b]7501;".to_vec()),
            Just(b"state=working:kind=x".to_vec()),
            Just(b"?".to_vec()),
            Just(b"\x07".to_vec()),
            Just(b"\x1b\\".to_vec()),
            Just(b"\x1b".to_vec()),
            Just("가".as_bytes().to_vec()),
            proptest::collection::vec(any::<u8>(), 0..4),
        ];
        proptest::collection::vec(piece, 0..12).prop_map(|p| p.concat())
    }

    proptest! {
        /// Terminal output arrives in pieces of any size: splitting it does not change the events.
        #[test]
        fn pieces_give_the_same_events(data in output(), cuts in proptest::collection::vec(any::<usize>(), 0..4)) {
            let whole = Scanner::default().feed(&data);
            let mut cuts: Vec<usize> = cuts.into_iter().map(|c| c % (data.len() + 1)).collect();
            cuts.sort();
            let mut scanner = Scanner::default();
            let mut events = Vec::new();
            let mut from = 0;
            for cut in cuts.into_iter().chain([data.len()]) {
                events.extend(scanner.feed(&data[from..cut]));
                from = cut;
            }
            prop_assert_eq!(events, whole);
        }
    }
}
