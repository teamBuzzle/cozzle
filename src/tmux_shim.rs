//! 에이전트 팀을 cozzle 터미널 탭으로 띄우는 `tmux` 흉내.
//!
//! Claude Code는 tmux 안(`TMUX`가 있음)에서 돌면 팀원을 tmux 칸으로 띄운다. cozzle 터미널은
//! 진짜 tmux 밖일 때만 `TMUX=cozzle,…`·`TMUX_PANE=%<탭>`을 주고, 앱 bin 폴더의 `tmux`(cozzle-cli)가
//! 그 표시가 있을 때만 팀원 칸 명령을 앱에 넘긴다. 표시가 없거나 모르는 명령이면 진짜 tmux를 그대로 돌린다
//! (사용자가 치는 tmux, 기존 팀원 창 붙기).
//! 해석은 여기 순수 함수로 두고 실제 일(탭 만들기 등)은 앱의 `team` 명령이 한다.

/// `TMUX` 첫 칸(소켓 자리)에 넣는 표시. Claude Code는 이것을 `-S`로 되돌려 준다.
pub const MARK: &str = "cozzle";

/// `TMUX` 값이 cozzle 터미널의 표시인지.
pub fn is_ours(tmux: Option<&str>) -> bool {
    tmux.and_then(|v| v.split(',').next()) == Some(MARK)
}

#[derive(Debug, PartialEq)]
pub enum Shim {
    /// 진짜 tmux를 돌린다.
    Real,
    /// 아무것도 하지 않고 성공한다(레이아웃·색처럼 칸 모양만 바꾸는 명령).
    Quiet,
    /// 이 글을 찍고 성공한다.
    Print(String),
    /// 앱에 `cozzle` 명령으로 보낸다. `print`면 답을 찍는다.
    App { args: Vec<String>, print: bool },
    /// 오류로 끝낸다.
    Fail(String),
}

/// 명령 뒤 인자를 옵션과 나머지로 나눈다. `values`는 값을 받는 옵션 글자.
/// 돌려주는 것: (값 옵션들, 켜고 끄는 옵션들, 나머지 인자).
fn options(rest: &[String], values: &str) -> (Vec<(char, String)>, String, Vec<String>) {
    let (mut valued, mut flags) = (Vec::new(), String::new());
    let mut i = 0;
    while i < rest.len() {
        let arg = &rest[i];
        if arg == "--" {
            i += 1;
            break;
        }
        let Some(letters) = arg.strip_prefix('-').filter(|l| !l.is_empty()) else {
            break;
        };
        // `-dP`처럼 붙여 쓴 옵션. 값 옵션이 나오면 뒤 글자나 다음 인자가 값이다.
        for (at, c) in letters.char_indices() {
            if values.contains(c) {
                let tail = &letters[at + c.len_utf8()..];
                let value = if tail.is_empty() {
                    i += 1;
                    rest.get(i).cloned().unwrap_or_default()
                } else {
                    tail.to_owned()
                };
                valued.push((c, value));
                break;
            }
            flags.push(c);
        }
        i += 1;
    }
    (valued, flags, rest[i.min(rest.len())..].to_vec())
}

fn value(valued: &[(char, String)], c: char) -> Option<&str> {
    valued
        .iter()
        .rev()
        .find(|(k, _)| *k == c)
        .map(|(_, v)| v.as_str())
}

/// tmux 대상(`%3`, `@3`, 자기 칸)을 앱 탭 이름(`self`, 탭 id)으로. 없으면 자기 칸.
fn target(raw: Option<&str>, own: Option<&str>) -> Option<String> {
    let raw = match raw {
        None => return Some("self".into()),
        Some(raw) => raw,
    };
    if Some(raw) == own {
        return Some("self".into());
    }
    let digits = raw.strip_prefix('%').or_else(|| raw.strip_prefix('@'))?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| digits.to_owned())
}

/// `send-keys`의 키 이름을 터미널에 보낼 글로. `literal`(`-l`)이면 그대로 잇는다.
pub fn keys_text(keys: &[String], literal: bool) -> String {
    if literal {
        return keys.concat();
    }
    keys.iter()
        .map(|key| match key.as_str() {
            "Enter" | "C-m" | "KPEnter" => "\r".to_owned(),
            "Tab" | "C-i" => "\t".to_owned(),
            "Escape" | "C-[" => "\x1b".to_owned(),
            "Space" => " ".to_owned(),
            "BSpace" => "\x7f".to_owned(),
            k if k.len() == 3 && k.starts_with("C-") => {
                let c = k.as_bytes()[2].to_ascii_lowercase();
                if c.is_ascii_lowercase() {
                    ((c - b'a' + 1) as char).to_string()
                } else {
                    k.to_owned()
                }
            }
            k => k.to_owned(),
        })
        .collect()
}

/// 셸 명령 한 줄. tmux처럼 인자가 하나면 셸 명령 그대로, 여럿이면 인용해 잇는다.
fn command_line(words: &[String]) -> String {
    match words {
        [one] => one.clone(),
        many => many
            .iter()
            .map(|w| crate::sessions::shell_quote(w))
            .collect::<Vec<_>>()
            .join(" "),
    }
}

/// `tmux <args>`를 무엇으로 할지. `own`은 이 셸의 `TMUX_PANE`.
pub fn parse(args: &[String], own: Option<&str>) -> Shim {
    // 앞의 전역 옵션(소켓·설정 파일)은 건너뛴다.
    let mut i = 0;
    while let Some(arg) = args.get(i) {
        match arg.as_str() {
            "-S" | "-L" | "-f" | "-T" | "-c" => i += 2,
            "-V" => return Shim::Print("tmux 3.4\n".into()),
            a if a.starts_with('-') && a.len() > 1 => i += 1,
            _ => break,
        }
    }
    let Some(command) = args.get(i) else {
        return Shim::Real;
    };
    let rest = &args[i + 1..];
    let app = |args: Vec<String>, print: bool| Shim::App { args, print };
    let team = |op: &str, target: String| vec!["team".to_owned(), op.to_owned(), target];
    let bad_target = || Shim::Fail("cozzle: tmux target is not a cozzle pane".into());
    match command.as_str() {
        "split-window" | "splitw" => {
            let (valued, flags, words) = options(rest, "celptF");
            let Some(at) = target(value(&valued, 't'), own) else {
                return bad_target();
            };
            let mut args = team("split", at);
            if let Some(cwd) = value(&valued, 'c') {
                args.extend(["--cwd".into(), cwd.into()]);
            }
            // Claude Code는 빈 칸을 `cat`으로 띄워 두었다가 respawn-pane으로 바꾼다.
            if !words.is_empty() && words != ["cat"] {
                args.extend(["--run".into(), command_line(&words)]);
            }
            app(args, flags.contains('P'))
        }
        "respawn-pane" | "respawnp" => {
            let (valued, _, words) = options(rest, "cet");
            let Some(at) = target(value(&valued, 't'), own) else {
                return bad_target();
            };
            if words.is_empty() {
                return Shim::Fail("cozzle: respawn-pane needs a command".into());
            }
            let mut args = team("respawn", at);
            if let Some(cwd) = value(&valued, 'c') {
                args.extend(["--cwd".into(), cwd.into()]);
            }
            args.extend(["--run".into(), command_line(&words)]);
            app(args, false)
        }
        "send-keys" | "send" => {
            let (valued, flags, words) = options(rest, "Nt");
            let Some(at) = target(value(&valued, 't'), own) else {
                return bad_target();
            };
            let mut args = team("keys", at);
            args.extend(["--text".into(), keys_text(&words, flags.contains('l'))]);
            app(args, false)
        }
        "select-pane" | "selectp" => {
            let (valued, _, _) = options(rest, "tT");
            match value(&valued, 'T') {
                Some(title) => {
                    let Some(at) = target(value(&valued, 't'), own) else {
                        return bad_target();
                    };
                    let mut args = team("title", at);
                    args.extend(["--name".into(), title.into()]);
                    app(args, false)
                }
                None => Shim::Quiet,
            }
        }
        "kill-pane" | "killp" => {
            let (valued, _, _) = options(rest, "t");
            match target(value(&valued, 't'), own) {
                Some(at) => app(team("kill", at), false),
                None => bad_target(),
            }
        }
        "display-message" | "display" => {
            let (valued, _, words) = options(rest, "tFcd");
            let format = value(&valued, 'F')
                .map(str::to_owned)
                .or_else(|| words.first().cloned())
                .unwrap_or_default();
            let raw = value(&valued, 't');
            match format.as_str() {
                "#{pane_id}" => match raw.or(own) {
                    Some(pane) => Shim::Print(format!("{pane}\n")),
                    None => bad_target(),
                },
                "#{window_id}" => match target(raw, own) {
                    Some(at) => app(team("window", at), true),
                    None => bad_target(),
                },
                // 그 밖의 형식(그림 표시 확인 등)은 모른다고 답해 Claude Code가 기본값을 쓰게 한다.
                _ => Shim::Fail("cozzle: unsupported tmux format".into()),
            }
        }
        "list-panes" | "lsp" => {
            let (valued, _, _) = options(rest, "tF");
            if value(&valued, 'F') != Some("#{pane_id}") {
                return Shim::Fail("cozzle: unsupported tmux format".into());
            }
            match target(value(&valued, 't'), own) {
                Some(at) => app(team("panes", at), true),
                None => bad_target(),
            }
        }
        "set-option" | "set" | "set-window-option" | "setw" | "select-layout" | "selectl"
        | "resize-pane" | "resizep" | "show-options" | "show" | "refresh-client" | "refresh" => {
            Shim::Quiet
        }
        _ => Shim::Real,
    }
}

/// tmux 통과 묶음(`ESC P tmux; … ESC \`, 안의 ESC는 두 번)을 풀어 안의 글만 남긴다.
/// cozzle 터미널에 `TMUX` 표시가 있으면 프로그램이 알림·제목·클립보드 같은 OSC를 이렇게 싸서 보내는데,
/// 바깥 터미널(cozzle)이 풀지 않으면 버려진다. 읽은 조각이 끊겨 와도 이어서 푼다.
#[derive(Default)]
pub struct Unwrap {
    state: State,
    held: Vec<u8>,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum State {
    #[default]
    Text,
    Prefix,
    Inside,
    InsideEsc,
}

const PREFIX: &[u8] = b"\x1bPtmux;";

impl Unwrap {
    pub fn feed(&mut self, input: &[u8]) -> Vec<u8> {
        let mut out = Vec::with_capacity(input.len());
        for &b in input {
            self.step(b, &mut out);
        }
        out
    }

    fn step(&mut self, b: u8, out: &mut Vec<u8>) {
        match self.state {
            State::Text if b == 0x1b => {
                self.held.push(b);
                self.state = State::Prefix;
            }
            State::Text => out.push(b),
            State::Prefix => {
                self.held.push(b);
                if !PREFIX.starts_with(&self.held) {
                    // 통과 묶음이 아니다. 잡아 둔 글을 내보내고 마지막 바이트를 다시 본다.
                    let last = self.held.pop().unwrap_or_default();
                    out.append(&mut self.held);
                    self.state = State::Text;
                    self.step(last, out);
                } else if self.held.len() == PREFIX.len() {
                    self.held.clear();
                    self.state = State::Inside;
                }
            }
            State::Inside if b == 0x1b => self.state = State::InsideEsc,
            State::Inside => out.push(b),
            State::InsideEsc => match b {
                b'\\' => self.state = State::Text,
                0x1b => {
                    out.push(0x1b);
                    self.state = State::Inside;
                }
                other => {
                    out.extend([0x1b, other]);
                    self.state = State::Inside;
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|w| (*w).to_owned()).collect()
    }

    fn app(list: &[&str], print: bool) -> Shim {
        Shim::App {
            args: words(list),
            print,
        }
    }

    #[test]
    fn marks_only_cozzle_terminals() {
        assert!(is_ours(Some("cozzle,123,0")));
        assert!(!is_ours(Some("/private/tmp/tmux-501/default,123,0")));
        assert!(!is_ours(None));
    }

    /// Claude Code 2.1.332가 리더 옆에 팀원을 띄울 때 부르는 순서 그대로.
    #[test]
    fn agent_team_commands() {
        let own = Some("%7");
        let parse = |list: &[&str]| parse(&words(list), own);
        assert_eq!(parse(&["-V"]), Shim::Print("tmux 3.4\n".into()));
        assert_eq!(
            parse(&["-S", "cozzle", "display-message", "-t", "%7", "-p", "#{window_id}"]),
            app(&["team", "window", "self"], true)
        );
        assert_eq!(
            parse(&["-S", "cozzle", "display-message", "-p", "#{pane_id}"]),
            Shim::Print("%7\n".into())
        );
        assert_eq!(
            parse(&["-S", "cozzle", "list-panes", "-t", "@7", "-F", "#{pane_id}"]),
            app(&["team", "panes", "7"], true)
        );
        assert_eq!(
            parse(&[
                "-S", "cozzle", "split-window", "-d", "-t", "%7", "-h", "-l", "70%", "-P", "-F",
                "#{pane_id}", "--", "cat"
            ]),
            app(&["team", "split", "self"], true)
        );
        assert_eq!(
            parse(&["-S", "cozzle", "set-option", "-p", "-t", "%9", "pane-border-style", "fg=red"]),
            Shim::Quiet
        );
        assert_eq!(
            parse(&["-S", "cozzle", "select-pane", "-t", "%9", "-T", "researcher"]),
            app(&["team", "title", "9", "--name", "researcher"], false)
        );
        assert_eq!(
            parse(&["-S", "cozzle", "select-layout", "-t", "@7", "main-vertical"]),
            Shim::Quiet
        );
        assert_eq!(
            parse(&["-S", "cozzle", "respawn-pane", "-k", "-t", "%9", "--", "cd /x && claude --agent-id a"]),
            app(
                &["team", "respawn", "9", "--run", "cd /x && claude --agent-id a"],
                false
            )
        );
        assert_eq!(
            parse(&["respawn-pane", "-k", "-t", "%9", "--", "/bin/sh", "-c", "it's"]),
            app(
                &["team", "respawn", "9", "--run", r"'/bin/sh' '-c' 'it'\''s'"],
                false
            )
        );
        assert_eq!(
            parse(&["send-keys", "-t", "%9", "hi", "Enter", "C-c"]),
            app(&["team", "keys", "9", "--text", "hi\r\x03"], false)
        );
        assert_eq!(
            parse(&["send-keys", "-t", "%9", "-l", "Enter"]),
            app(&["team", "keys", "9", "--text", "Enter"], false)
        );
        assert_eq!(
            parse(&["-S", "cozzle", "kill-pane", "-t", "%9"]),
            app(&["team", "kill", "9"], false)
        );
        // 그림 표시 확인처럼 모르는 형식은 실패로 답한다.
        assert!(matches!(
            parse(&["display-message", "-p", "-t", "%7", "#{client_termtype}\t#{status}"]),
            Shim::Fail(_)
        ));
        // 다른 tmux 서버의 대상은 넘기지 않는다.
        assert!(matches!(parse(&["kill-pane", "-t", "main:0.1"]), Shim::Fail(_)));
        // 사용자가 치는 tmux(새 세션, 붙기, 목록)는 진짜 tmux로.
        for real in [&[][..], &["attach"], &["new-session", "-s", "x"], &["ls"]] {
            assert_eq!(parse(real), Shim::Real, "{real:?}");
        }
    }

    #[test]
    fn unwraps_passthrough() {
        let mut u = Unwrap::default();
        // 알림 OSC 9를 통과 묶음으로 싼 것. 안의 ESC는 두 번 적힌다.
        let wrapped = b"a\x1bPtmux;\x1b\x1b]9;done\x07\x1b\\b";
        assert_eq!(u.feed(wrapped), b"a\x1b]9;done\x07b");
        // 조각이 아무 데서나 끊겨도 같다.
        for cut in 1..wrapped.len() {
            let mut u = Unwrap::default();
            let mut out = u.feed(&wrapped[..cut]);
            out.extend(u.feed(&wrapped[cut..]));
            assert_eq!(out, b"a\x1b]9;done\x07b", "cut at {cut}");
        }
        // 다른 ESC 글은 그대로 지나간다.
        let mut u = Unwrap::default();
        assert_eq!(u.feed(b"\x1b[31mx\x1bPq\x1b\\\x1b\x1b[0m"), b"\x1b[31mx\x1bPq\x1b\\\x1b\x1b[0m");
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Agents call the shim with any arguments.
        #[test]
        fn any_arguments_never_panic(
            args in proptest::collection::vec("-?[a-zA-Z%@0-9가 ;-]{0,6}", 0..8),
            own in proptest::option::of("%[0-9]"),
        ) {
            parse(&args, own.as_deref());
            keys_text(&args, false);
        }

        /// Terminal output arrives in pieces: where it splits does not change what comes out.
        #[test]
        fn unwrap_is_the_same_in_pieces(
            data in proptest::collection::vec(prop_oneof![Just(0x1bu8), Just(b'\\'), Just(b'P'), any::<u8>()], 0..40),
            cut in any::<usize>(),
        ) {
            let data = [b"\x1bPtmux;".as_slice(), &data].concat();
            let cut = cut % (data.len() + 1);
            let whole = Unwrap::default().feed(&data);
            let mut u = Unwrap::default();
            let mut pieces = u.feed(&data[..cut]);
            pieces.extend(u.feed(&data[cut..]));
            prop_assert_eq!(pieces, whole);
        }
    }
}
