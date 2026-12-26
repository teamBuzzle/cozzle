//! 탭 터미널이 마지막으로 출력을 받은 때와 사용자가 마지막으로 건드린 때.
//!
//! 에이전트 상태를 알리지 않는 Claude Code·Codex도 일하는 동안에는 화면을 계속 다시 그리므로,
//! 출력이 이어지는지로 작업 중인지 가늠한다(`agent_state::stream_step`).
//! 엔진은 출력을 받은 뒤에만(최대 50ms마다) 앞 프로그램을 묻는다. 그 물음을 출력 신호로 쓴다.
//! 숨은 탭은 화면을 그리지 않아 화면 갱신으로는 알 수 없다.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use gpui_cn::terminal::frame::{CellSelection, CursorShape};
use gpui_cn::terminal::input::{KeyAction, MouseAction};
use gpui_cn::terminal::{
    ByteHandle, ByteSink, ByteSource, ExitStatus, ForegroundProcess, FrameHandle, FrameSink, FrameSource,
    InputRejected, StartOptions, TerminalColors, TerminalInput, TerminalState, Viewport,
};

/// 탭 하나의 (마지막 출력, 마지막 입력·크기 바꿈·포커스).
#[derive(Clone, Copy, Debug, Default)]
pub struct Times {
    pub output: Option<Instant>,
    pub input: Option<Instant>,
    /// Last bytes the user sent to the program (keys, paste), apart from resizes and focus.
    pub typed: Option<Instant>,
    /// Last input of the user that can answer a prompt (`answers`), not text the app sent.
    pub answered: Option<Instant>,
    /// Last key, text or paste of the user, arrow keys too.
    pub pressed: Option<Instant>,
    /// Last key that switches the mode of an agent (`switches_mode`), whoever sent it, until the screen showed the
    /// mode after it (`mode_was_shown`).
    pub switched: Option<SystemTime>,
    /// Columns and rows the window last gave the terminal.
    pub size: Option<(u16, u16)>,
}

static TIMES: Mutex<Option<HashMap<usize, Times>>> = Mutex::new(None);

fn with(tab: usize, f: impl FnOnce(&mut Times)) {
    let mut map = TIMES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    f(map.get_or_insert_with(HashMap::new).entry(tab).or_default());
}

pub fn times(tab: usize) -> Times {
    let mut times = Times::default();
    with(tab, |t| times = *t);
    times
}

/// How long an agent gets to draw its new mode after the key. Sooner, the screen can still show the old one.
const MODE_DRAWN: Duration = Duration::from_secs(1);

/// The screen, read at `at` or later, shows the mode of the agent in `tab`.
pub fn mode_was_shown(tab: usize, at: SystemTime) {
    with(tab, |t| t.switched = t.switched.filter(|key| at.duration_since(*key).unwrap_or_default() < MODE_DRAWN));
}

#[cfg(test)]
pub fn set_output(tab: usize, output: Option<Instant>) {
    with(tab, |t| t.output = output);
}

/// Forgets the tabs `keep` rejects (closed tabs).
pub fn retain(keep: impl Fn(usize) -> bool) {
    let mut map = TIMES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(map) = map.as_mut() {
        map.retain(|tab, _| keep(*tab));
    }
    inputs().retain(|tab, _| keep(*tab));
}

/// Inputs kept for each tab.
const INPUTS: usize = 200;
/// Input this soon after a key event is taken to come from it.
const FROM_EVENT: Duration = Duration::from_millis(250);

/// One input that went to a tab's program, to find out where unexpected letters come from. Never its text or
/// which key it was: an agent that the user allows can read the record. In memory only, until `cozzle tab input-log` writes it.
struct Input {
    at: SystemTime,
    source: &'static str,
    /// Characters, events of the mouse or bytes of a reply.
    count: usize,
    is_by_app: bool,
    /// The key event it came with, and how long before this input the app handled that. `note` drops the
    /// event of another tab.
    event: Option<(crate::key_route::KeyEvent, Duration)>,
    /// An earlier input of this tab came with the same event.
    is_same_event: bool,
}

fn inputs() -> MutexGuard<'static, HashMap<usize, VecDeque<Input>>> {
    static RECORD: LazyLock<Mutex<HashMap<usize, VecDeque<Input>>>> = LazyLock::new(Mutex::default);
    RECORD.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Input {
    /// None for a released key, which types nothing.
    fn new(input: &TerminalInput) -> Option<Self> {
        let (source, count) = match input {
            TerminalInput::Key(k) if k.action == KeyAction::Release => return None,
            TerminalInput::Key(_) => ("key", 1),
            TerminalInput::Text(text) => ("text", text.chars().count()),
            TerminalInput::Paste(text) => ("paste", text.chars().count()),
            TerminalInput::Mouse(_) => ("mouse", 1),
            TerminalInput::Focus(_) => ("focus", 1),
            _ => ("other", 1),
        };
        let is_by_app = BY_APP.get();
        let event = crate::key_route::last_event()
            .filter(|_| !is_by_app && is_typed(source))
            .map(|event| (event, event.handled.elapsed()));
        Some(Self { at: SystemTime::now(), source, count, is_by_app, event, is_same_event: false })
    }

    /// What the engine wrote to the program by itself.
    fn reply(bytes: usize) -> Self {
        Self { at: SystemTime::now(), source: "reply", count: bytes, is_by_app: true, event: None, is_same_event: false }
    }

    /// The exact length of a text could be a password's, so it goes in steps.
    fn size(&self) -> String {
        match (self.source, self.count) {
            ("text" | "paste", 2..=9) => "2-9".into(),
            ("text" | "paste", 10..=99) => "10-99".into(),
            // A reply can hold what was copied.
            ("text" | "paste" | "reply", 100..) => "100+".into(),
            (_, count) => count.to_string(),
        }
    }

    fn note(mut self, tab: usize) {
        let mut all = inputs();
        let list = all.entry(tab).or_default();
        // The events are the whole app's: one that gave this tab nothing in time went to another tab or field,
        // and the record must not tell of keys typed there.
        let last = list.iter().rev().find_map(|i| i.event).map(|(event, _)| event.number);
        self.is_same_event = self.event.is_some_and(|(event, _)| Some(event.number) == last);
        self.event = self.event.filter(|(_, before)| self.is_same_event || *before < FROM_EVENT);
        // Moving the mouse, or a program that keeps asking, would push everything else out.
        let continues = |last: &Input| match self.source {
            "mouse" => last.source == "mouse",
            "reply" => last.source == "reply" && self.at.duration_since(last.at).is_ok_and(|d| d < Duration::from_secs(1)),
            _ => false,
        };
        if let Some(last) = list.back_mut().filter(|last| continues(last)) {
            *last = Self { count: last.count + self.count, ..self };
            return;
        }
        if list.len() == INPUTS {
            list.pop_front();
        }
        list.push_back(self);
    }
}

/// Whether a key can be behind the input.
fn is_typed(source: &str) -> bool {
    matches!(source, "key" | "text" | "paste")
}

/// The tab's last inputs, oldest first, one on each line. The key event is "new", the "same" as that of an
/// earlier line, or "none" when the tab got no key then.
fn input_log(tab: usize) -> String {
    let mut out = String::from("time\tsource\tsize\tby\tkey event\thandled before\twaited\tflags\n");
    for i in inputs().get(&tab).into_iter().flatten() {
        let by = if i.is_by_app { "app" } else { "user" };
        out += &format!("{}\t{}\t{}\t{by}", crate::audit::rfc3339(i.at), i.source, i.size());
        if let Some((event, before)) = &i.event {
            let flags = match (event.is_repeat, event.is_from_program) {
                (true, true) => "repeat,program",
                (true, false) => "repeat",
                (false, true) => "program",
                (false, false) => "-",
            };
            let (before, late) = (before.as_millis(), event.late.as_millis());
            let event = if i.is_same_event { "same" } else { "new" };
            out += &format!("\t{event}\t{before} ms\t{late} ms\t{flags}");
        } else if cfg!(target_os = "macos") && !i.is_by_app && is_typed(i.source) {
            out += "\tnone";
        }
        out.push('\n');
    }
    out
}

/// Writes the tab's record beside the crash reports, over the last one of that tab, and returns its path.
pub fn write_input_log(tab: usize) -> io::Result<PathBuf> {
    let path = crate::crash::dir().ok_or(io::ErrorKind::NotFound)?.join(format!("{}{tab}.txt", crate::crash::INPUT_LOG));
    crate::session::write_private(&path, &input_log(tab))?;
    Ok(path)
}

/// 사용자가 그 탭에 키를 누르거나 크기·포커스를 바꿨다. 그 직후의 출력은 메아리라 일로 치지 않는다.
pub fn note_input(tab: usize) {
    with(tab, |t| t.input = Some(Instant::now()));
}

thread_local! {
    /// The app itself is sending text to a terminal now (`by_app`).
    static BY_APP: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `send`, whose text goes to a terminal for the app or a command and so answers no prompt for the user.
pub fn by_app<R>(send: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            BY_APP.set(self.0);
        }
    }
    let _restore = Restore(BY_APP.replace(true));
    send()
}

/// Sends `text` to a terminal for the app or a command.
#[allow(clippy::disallowed_methods, reason = "this is the marked way")]
pub fn send_text(state: &mut TerminalState, text: impl Into<String>, cx: &mut gpui_kit::Context<TerminalState>) {
    by_app(|| state.send_text(text, cx));
}

/// Pastes `text` into a terminal for the app or a command.
#[allow(clippy::disallowed_methods, reason = "this is the marked way")]
pub fn paste_text(state: &mut TerminalState, text: impl Into<String>, cx: &mut gpui_kit::Context<TerminalState>) {
    by_app(|| state.paste_text(text, cx));
}

/// Whether this input, on its way to the program, can be the user's answer to a prompt: a character, Enter,
/// Esc or Space, composed or pasted text. Arrow and other keys answer nothing.
fn answers(input: &TerminalInput) -> bool {
    match input {
        TerminalInput::Key(k) => {
            let combined = k.modifiers.control && (k.modifiers.alt || k.modifiers.shift);
            k.action != KeyAction::Release
                && !combined
                && (k.key.chars().count() == 1 || matches!(k.key.as_str(), "enter" | "escape" | "space"))
        }
        TerminalInput::Text(text) | TerminalInput::Paste(text) => !text.is_empty(),
        _ => false,
    }
}

/// Whether Claude Code takes this input as its key for the next permission mode: Shift+Tab, or Alt+M on Windows. The
/// app and commands send it as text.
fn switches_mode(input: &TerminalInput) -> bool {
    const AS_TEXT: [&str; 2] = ["\x1b[Z", "\x1b[9;2u"];
    match input {
        TerminalInput::Key(k) if k.action != KeyAction::Release => {
            (k.key == "tab" && k.modifiers.shift) || (cfg!(windows) && k.key == "m" && k.modifiers.alt)
        }
        TerminalInput::Text(text) => AS_TEXT.iter().any(|key| text.contains(key)),
        _ => false,
    }
}

/// A terminal's engine that notes when the user answers. All input passes here on its way to the program, and
/// keys that a shortcut took do not arrive.
pub struct Typing<S> {
    pub tab: usize,
    /// Columns and rows to start with; None starts at the engine's default until the window is laid out.
    pub size: Option<(u16, u16)>,
    /// Sends what the engine had no room for. None (tests) leaves it to the next input.
    pub cx: Option<gpui_kit::AsyncApp>,
    pub inner: S,
}

impl<S: FrameSource> FrameSource for Typing<S> {
    fn start(self: Box<Self>, sink: FrameSink, options: StartOptions) -> io::Result<Box<dyn FrameHandle>> {
        // Known limit: the state still believes in its default grid, so a pane of exactly 80x24 with 8x16 pixel
        // cells keeps the saved size until it changes; needs an initial viewport in gpui-cn's TerminalState.
        let cell = options.viewport();
        let options = match self.size.and_then(|(columns, rows)| {
            Viewport::new(columns, rows, cell.cell_width(), cell.cell_height())
        }) {
            Some(viewport) => options.with_viewport(viewport),
            None => options,
        };
        let inner = Box::new(self.inner).start(sink, options)?;
        Ok(Box::new(TypingHandle::new(self.tab, inner, self.cx)))
    }
}

struct TypingHandle {
    tab: usize,
    line: Rc<Line>,
    cx: Option<gpui_kit::AsyncApp>,
}

/// The way into the engine. Its queue is short and it refuses input when that is full, which the terminal
/// ignores: keys typed while the app or the program hung would be lost. They wait here instead.
struct Line {
    inner: Box<dyn FrameHandle>,
    waiting: RefCell<VecDeque<TerminalInput>>,
}

/// The most text the engine takes at once.
const ENGINE_BYTES: usize = 1 << 20;
const RETRY: Duration = Duration::from_millis(10);
/// While the program reads nothing at all.
const SLOW_RETRY: Duration = Duration::from_millis(250);

impl Line {
    /// Sends what waits, in order. False while some is left.
    fn flush(&self) -> Result<bool, InputRejected> {
        let mut waiting = self.waiting.borrow_mut();
        while let Some(next) = waiting.front() {
            match self.inner.input(next.clone()) {
                Ok(()) => drop(waiting.pop_front()),
                Err(InputRejected::QueueFull) => return Ok(false),
                Err(closed) => {
                    waiting.clear();
                    return Err(closed);
                }
            }
        }
        Ok(true)
    }

    fn push(&self, input: TerminalInput) {
        let mut waiting = self.waiting.borrow_mut();
        // As in the engine: Ctrl+C goes first and drops what waits.
        if input.is_interrupt() {
            waiting.clear();
        }
        let is_move = |i: &TerminalInput| matches!(i, TerminalInput::Mouse(m) if m.action == MouseAction::Move);
        match input {
            // Only the last place of the pointer matters.
            input if is_move(&input) && waiting.back().is_some_and(is_move) => {
                waiting.pop_back();
                waiting.push_back(input);
            }
            TerminalInput::Text(text) => waiting.extend(pieces(&text).map(|t| TerminalInput::Text(t.into()))),
            TerminalInput::Paste(text) => waiting.extend(pieces(&text).map(|t| TerminalInput::Paste(t.into()))),
            input => waiting.push_back(input),
        }
    }
}

/// `text` in parts the engine takes, cut between characters.
fn pieces(text: &str) -> impl Iterator<Item = &str> {
    let mut rest = text;
    std::iter::from_fn(move || {
        let (piece, tail) = rest.split_at(rest.floor_char_boundary(ENGINE_BYTES));
        rest = tail;
        (!piece.is_empty()).then_some(piece)
    })
}

impl TypingHandle {
    fn new(tab: usize, inner: Box<dyn FrameHandle>, cx: Option<gpui_kit::AsyncApp>) -> Self {
        Self { tab, line: Rc::new(Line { inner, waiting: RefCell::default() }), cx }
    }

    fn send(&self, input: TerminalInput) -> Result<(), InputRejected> {
        // Otherwise the loop below already runs.
        let was_empty = self.line.waiting.borrow().is_empty();
        self.line.push(input);
        if self.line.flush()? || !was_empty {
            return Ok(());
        }
        if let Some(cx) = &self.cx {
            let line = Rc::downgrade(&self.line);
            cx.spawn(async move |cx| {
                let mut wait = RETRY;
                loop {
                    cx.background_executor().timer(wait).await;
                    let Some(line) = line.upgrade() else { break };
                    let before = line.waiting.borrow().len();
                    if !matches!(line.flush(), Ok(false)) {
                        break;
                    }
                    let is_stuck = line.waiting.borrow().len() >= before;
                    wait = if is_stuck { (wait * 2).min(SLOW_RETRY) } else { RETRY };
                }
            })
            .detach();
        }
        Ok(())
    }
}

impl FrameHandle for TypingHandle {
    fn input(&self, input: TerminalInput) -> Result<(), InputRejected> {
        let answered = !BY_APP.get() && answers(&input);
        let record = Input::new(&input);
        let is_pressed = record.as_ref().is_some_and(|input| !input.is_by_app && is_typed(input.source));
        // Before it is sent: a request that comes right after it must find it.
        if switches_mode(&input) {
            with(self.tab, |t| t.switched = Some(SystemTime::now()));
        }
        self.send(input)?;
        if is_pressed {
            with(self.tab, |t| t.pressed = Some(Instant::now()));
        }
        if let Some(record) = record {
            record.note(self.tab);
        }
        if answered {
            with(self.tab, |t| t.answered = Some(Instant::now()));
        }
        Ok(())
    }

    fn input_backlog(&self) -> usize {
        self.line.inner.input_backlog() + self.line.waiting.borrow().iter().map(TerminalInput::budget).sum::<usize>()
    }

    fn resize(&self, viewport: Viewport) {
        with(self.tab, |t| t.size = Some((viewport.columns(), viewport.rows())));
        self.line.inner.resize(viewport);
    }

    fn set_visible(&self, visible: bool) {
        self.line.inner.set_visible(visible);
    }

    fn request_frame(&self) {
        self.line.inner.request_frame();
    }

    fn set_colors(&self, colors: TerminalColors) {
        self.line.inner.set_colors(colors);
    }

    fn set_cursor(&self, shape: CursorShape, blinking: bool) {
        self.line.inner.set_cursor(shape, blinking);
    }

    fn copy(&self, selection: CellSelection) -> Option<gpui_kit::base::async_util::Receiver<io::Result<String>>> {
        self.line.inner.copy(selection)
    }

    fn close(&self) {
        self.line.waiting.borrow_mut().clear();
        self.line.inner.close();
    }
}

/// 출력이 오고 간 때를 적는 바이트 원천. 안의 원천이 하는 일은 그대로 둔다.
pub struct Tap<S> {
    pub tab: usize,
    pub inner: S,
}

impl<S: ByteSource> ByteSource for Tap<S> {
    fn start(
        self: Box<Self>,
        sink: ByteSink,
        viewport: Viewport,
    ) -> io::Result<Box<dyn ByteHandle>> {
        let inner = Box::new(self.inner).start(sink, viewport)?;
        note_ssh_child(self.tab, inner.as_ref());
        Ok(Box::new(TapHandle {
            tab: self.tab,
            inner,
        }))
    }
}

/// Tells the sign-in broker which process the app just started. A program that just got its own
/// terminal leads the foreground group there, so that group's id is the process.
fn note_ssh_child(tab: usize, handle: &dyn ByteHandle) {
    let until = Instant::now() + std::time::Duration::from_secs(1);
    let mut named = None;
    while crate::ssh_auth::expects_child(tab) && Instant::now() < until {
        named = handle.foreground().map(|program| program.pid());
        if let Some(pid) = named {
            crate::ssh_auth::child_started(tab, pid);
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // ssh asks in the terminal then, and nothing else says why.
    if crate::ssh_auth::expects_child(tab) {
        let process = named.and_then(crate::ssh_peer::proc);
        eprintln!("cozzle: the ssh of tab {tab} was not found, the terminal named {named:?}: {process:?}");
    }
}

struct TapHandle {
    tab: usize,
    inner: Box<dyn ByteHandle>,
}

/// Whether the engine wrote this as an answer to the program. Keys start with ESC too, but end otherwise;
/// only F3 with a modifier looks like a cursor position.
fn is_reply(bytes: &[u8]) -> bool {
    match bytes {
        // Alt with one of these keys is just the two bytes.
        [0x1b, b']' | b'P' | b'_', _, ..] | [0x1b, b'[', b'?' | b'>', ..] => true,
        [0x1b, b'[', rest @ ..] => {
            let end = rest.iter().find(|b| (0x40..0x7f).contains(*b));
            matches!(end, Some(b'c' | b'n' | b'R' | b't' | b'x' | b'y'))
        }
        _ => false,
    }
}

impl ByteHandle for TapHandle {
    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        // Replies the engine writes to a program's queries start with ESC; so do arrow keys,
        // which do not answer a prompt anyway.
        if bytes.first().is_some_and(|b| *b != 0x1b) {
            with(self.tab, |t| t.typed = Some(Instant::now()));
        }
        let written = self.inner.write(bytes)?;
        // The engine writes its replies apart from input, and offers what was not taken again.
        if written > 0 && is_reply(bytes) {
            Input::reply(written).note(self.tab);
        }
        Ok(written)
    }

    fn resize(&self, viewport: Viewport) -> io::Result<()> {
        note_input(self.tab);
        self.inner.resize(viewport)
    }

    fn try_wait(&self) -> io::Result<Option<ExitStatus>> {
        self.inner.try_wait()
    }

    fn close(&self) {
        self.inner.close();
    }

    fn foreground(&self) -> Option<ForegroundProcess> {
        with(self.tab, |t| t.output = Some(Instant::now()));
        self.inner.foreground()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// What the wrapped handle saw.
    #[derive(Default)]
    struct Seen {
        written: Mutex<Vec<u8>>,
        resized: Mutex<u32>,
        closed: Mutex<bool>,
    }

    struct Fake(Arc<Seen>);

    impl ByteHandle for Fake {
        fn write(&self, bytes: &[u8]) -> io::Result<usize> {
            self.0.written.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn resize(&self, _: Viewport) -> io::Result<()> {
            *self.0.resized.lock().unwrap() += 1;
            Ok(())
        }
        fn try_wait(&self) -> io::Result<Option<ExitStatus>> {
            Ok(Some(ExitStatus::new(Some(0), None::<String>)))
        }
        fn close(&self) {
            *self.0.closed.lock().unwrap() = true;
        }
        fn foreground(&self) -> Option<ForegroundProcess> {
            Some(ForegroundProcess::new(9, "vim"))
        }
    }

    #[test]
    fn tap_records_typing_resizes_and_output_and_passes_everything_on() {
        let tab = 66_001;
        let seen = Arc::new(Seen::default());
        let handle = TapHandle { tab, inner: Box::new(Fake(seen.clone())) };
        // A query reply or arrow key (ESC first) is not typing.
        assert_eq!(handle.write(b"\x1b[A").unwrap(), 3);
        assert!(times(tab).typed.is_none());
        assert_eq!(handle.write(b"ls\r").unwrap(), 3);
        assert!(times(tab).typed.is_some() && times(tab).input.is_none());
        handle.resize(Viewport::new(80, 24, 8, 16).unwrap()).unwrap();
        assert!(times(tab).input.is_some());
        assert!(times(tab).output.is_none());
        assert_eq!(handle.foreground(), Some(ForegroundProcess::new(9, "vim")));
        assert!(times(tab).output.is_some());
        assert_eq!(handle.try_wait().unwrap(), Some(ExitStatus::new(Some(0), None::<String>)));
        handle.close();
        assert_eq!(*seen.written.lock().unwrap(), b"\x1b[Als\r");
        assert_eq!(*seen.resized.lock().unwrap(), 1);
        assert!(*seen.closed.lock().unwrap());
    }

    struct Sunk;

    impl FrameHandle for Sunk {
        fn input(&self, _: TerminalInput) -> Result<(), InputRejected> {
            Ok(())
        }
        fn resize(&self, _: Viewport) {}
        fn set_visible(&self, _: bool) {}
        fn request_frame(&self) {}
        fn close(&self) {}
    }

    /// An engine with room for two, until the program reads again.
    struct Narrow {
        room: Rc<std::cell::Cell<usize>>,
        got: Rc<RefCell<Vec<TerminalInput>>>,
    }

    impl FrameHandle for Narrow {
        fn input(&self, input: TerminalInput) -> Result<(), InputRejected> {
            if self.room.get() == 0 || input.budget() > ENGINE_BYTES {
                return Err(InputRejected::QueueFull);
            }
            self.room.set(self.room.get() - 1);
            self.got.borrow_mut().push(input);
            Ok(())
        }
        fn resize(&self, _: Viewport) {}
        fn set_visible(&self, _: bool) {}
        fn request_frame(&self) {}
        fn close(&self) {}
    }

    #[gpui_kit::test]
    fn input_waits_while_the_engine_is_full(cx: &mut gpui_kit::TestAppContext) {
        use gpui_cn::terminal::input::{KeyInput, Modifiers, MouseInput};
        let (room, got) = (Rc::new(std::cell::Cell::new(2)), Rc::new(RefCell::new(Vec::new())));
        let inner = Box::new(Narrow { room: room.clone(), got: got.clone() });
        let handle = TypingHandle::new(66_501, inner, Some(cx.to_async()));
        let text = |t: &str| TerminalInput::Text(t.into());
        let enter = || TerminalInput::Key(KeyInput::new("enter"));
        let moved = |x| TerminalInput::Mouse(MouseInput::new(MouseAction::Move, x, 0.));
        for input in [text("안"), text("녕"), text("하"), moved(1.), moved(2.), enter(), text("세요")] {
            handle.input(input).unwrap();
        }
        assert_eq!(got.borrow().len(), 2);
        assert!(handle.input_backlog() > 0);
        cx.executor().advance_clock(RETRY * 5);
        assert_eq!(got.borrow().len(), 2, "still full");
        room.set(1000);
        cx.executor().advance_clock(SLOW_RETRY);
        let expected = [text("안"), text("녕"), text("하"), moved(2.), enter(), text("세요")];
        assert_eq!(*got.borrow(), expected, "all of it, in order, without another key");
        // More than the engine takes at once comes in parts.
        got.borrow_mut().clear();
        let long = "가".repeat(ENGINE_BYTES / 2);
        handle.input(TerminalInput::Paste(long.clone())).unwrap();
        let parts: Vec<String> =
            got.borrow().iter().map(|i| if let TerminalInput::Paste(t) = i { t.clone() } else { panic!("{i:?}") }).collect();
        assert!(parts.len() == 2 && parts.concat() == long);
        // Ctrl+C drops what waits and goes first.
        got.borrow_mut().clear();
        room.set(0);
        handle.input(text("never")).unwrap();
        room.set(2);
        let mut control = Modifiers::default();
        control.control = true;
        let ctrl_c = TerminalInput::Key(KeyInput::new("c").with_modifiers(control));
        handle.input(ctrl_c.clone()).unwrap();
        assert_eq!(*got.borrow(), [ctrl_c]);
    }

    struct StartsAt(Arc<Mutex<Option<Viewport>>>);

    impl FrameSource for StartsAt {
        fn start(self: Box<Self>, _: FrameSink, options: StartOptions) -> io::Result<Box<dyn FrameHandle>> {
            *self.0.lock().unwrap() = Some(options.viewport());
            Ok(Box::new(Sunk))
        }
    }

    #[test]
    fn a_restored_terminal_starts_at_its_last_size() {
        let tab = 66_301;
        let start = |size| {
            let at = Arc::new(Mutex::new(None));
            let source = Box::new(Typing { tab, size, cx: None, inner: StartsAt(at.clone()) });
            let handle = source.start(FrameSink::new().0, StartOptions::default()).unwrap();
            let viewport = at.lock().unwrap().expect("started");
            (handle, (viewport.columns(), viewport.rows()))
        };
        let (handle, size) = start(None);
        assert_eq!(size, (80, 24));
        handle.resize(Viewport::new(111, 45, 8, 16).unwrap());
        let last = times(tab).size;
        assert_eq!(last, Some((111, 45)));
        assert_eq!(start(last).1, (111, 45));
        // A session file edited to a size no grid can have.
        assert_eq!(start(Some((0, 45))).1, (80, 24));
    }

    #[test]
    fn only_input_of_the_user_that_reaches_the_program_answers() {
        use gpui_cn::terminal::input::{KeyInput, Modifiers};
        let tab = 66_201;
        let handle = TypingHandle::new(tab, Box::new(Sunk), None);
        let key = |name: &str| {
            let mut modifiers = Modifiers::default();
            let mut rest = name;
            while let Some((modifier, key)) = rest.split_once('-') {
                match modifier {
                    "ctrl" => modifiers.control = true,
                    "alt" => modifiers.alt = true,
                    _ => modifiers.shift = true,
                }
                rest = key;
            }
            TerminalInput::Key(KeyInput::new(rest).with_modifiers(modifiers))
        };
        let released = TerminalInput::Key(KeyInput::new("y").with_action(KeyAction::Release));
        for input in [key("up"), key("f5"), TerminalInput::Text("한".into()), TerminalInput::Paste("yes".into())] {
            with(tab, |t| t.pressed = None);
            by_app(|| handle.input(input.clone())).unwrap();
            handle.input(released.clone()).unwrap();
            handle.input(TerminalInput::Focus(true)).unwrap();
            assert!(times(tab).pressed.is_none());
            handle.input(input.clone()).unwrap();
            assert!(times(tab).pressed.is_some(), "{input:?}");
        }
        for (input, expected) in [
            (key("y"), true),
            (key("shift-y"), true),
            (key("enter"), true),
            (key("escape"), true),
            (key("ctrl-c"), true),
            (key("up"), false),
            (key("f5"), false),
            (key("ctrl-shift-g"), false),
            (key("ctrl-alt-c"), false),
            (released, false),
            (TerminalInput::Text("한".into()), true),
            (TerminalInput::Paste("yes".into()), true),
            (TerminalInput::Focus(true), false),
        ] {
            with(tab, |t| t.answered = None);
            by_app(|| handle.input(input.clone())).unwrap();
            assert!(times(tab).answered.is_none(), "sent by the app: {input:?}");
            handle.input(input.clone()).unwrap();
            assert_eq!(times(tab).answered.is_some(), expected, "{input:?}");
        }
    }

    #[test]
    fn a_key_that_switches_the_mode_counts_until_the_screen_showed_the_mode_after_it() {
        use gpui_cn::terminal::input::{KeyInput, Modifiers};
        let tab = 66_601;
        let handle = TypingHandle::new(tab, Box::new(Sunk), None);
        let mut shift = Modifiers::default();
        shift.shift = true;
        let shift_tab = TerminalInput::Key(KeyInput::new("tab").with_modifiers(shift));
        for other in [TerminalInput::Key(KeyInput::new("tab")), TerminalInput::Text("[Z".into()), TerminalInput::Focus(true)] {
            handle.input(other).unwrap();
        }
        assert_eq!(times(tab).switched, None);
        // A command can press it too.
        by_app(|| handle.input(TerminalInput::Text("\x1b[Z".into()))).unwrap();
        assert!(times(tab).switched.is_some());
        with(tab, |t| t.switched = None);
        handle.input(shift_tab).unwrap();
        let key = times(tab).switched.expect("noted");
        for too_soon in [key - MODE_DRAWN, key, key + MODE_DRAWN / 2] {
            mode_was_shown(tab, too_soon);
            assert_eq!(times(tab).switched, Some(key));
        }
        mode_was_shown(tab, key + MODE_DRAWN);
        assert_eq!(times(tab).switched, None);
        retain(|t| t != tab);
    }

    #[test]
    fn the_input_record_tells_counts_and_sources_but_no_text() {
        use gpui_cn::terminal::input::KeyInput;
        let tab = 66_401;
        let handle = TypingHandle::new(tab, Box::new(Sunk), None);
        let key = |action| TerminalInput::Key(KeyInput::new("q").with_text("q").with_action(action));
        handle.input(key(KeyAction::Press)).unwrap();
        handle.input(key(KeyAction::Release)).unwrap();
        handle.input(TerminalInput::Text("비밀".into())).unwrap();
        by_app(|| handle.input(TerminalInput::Paste("hunter2".into()))).unwrap();
        handle.input(TerminalInput::Paste("hunter2hunter2".into())).unwrap();
        let log = input_log(tab);
        let rows: Vec<Vec<&str>> = log.lines().skip(1).map(|l| l.split('\t').skip(1).take(3).collect()).collect();
        let expected = [["key", "1", "user"], ["text", "2-9", "user"], ["paste", "2-9", "app"], ["paste", "10-99", "user"]];
        assert_eq!(rows, expected, "a password's exact length stays out");
        assert!(!["비밀", "hunter2", "q"].iter().any(|typed| log.contains(typed)), "{log}");
        for _ in 0..INPUTS {
            handle.input(TerminalInput::Text("a".into())).unwrap();
        }
        assert_eq!(input_log(tab).lines().count(), INPUTS + 1, "only the last ones stay");
        retain(|t| t != tab);
        assert_eq!(input_log(tab).lines().count(), 1, "a closed tab is forgotten");
    }

    /// Keys typed elsewhere, perhaps a password in another tab, must not show: not how many, nor when.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_input_record_tells_only_of_key_events_of_its_own_tab() {
        use crate::key_route::{KeyEvent, simulate_key_event};
        let (mine, other) = (66_403, 66_404);
        let handle = |tab| TypingHandle::new(tab, Box::new(Sunk), None);
        let (mine_handle, other_handle) = (handle(mine), handle(other));
        let press = |number, ago: Duration, is_repeat| {
            let (handled, late) = (Instant::now() - ago, Duration::from_millis(7));
            simulate_key_event(KeyEvent { number, handled, late, is_repeat, is_from_program: is_repeat });
        };
        let typed = |handle: &TypingHandle| handle.input(TerminalInput::Text("a".into())).unwrap();
        press(4_101, Duration::ZERO, false);
        typed(&mine_handle);
        // The same event gives a second letter, and a third one much later.
        typed(&mine_handle);
        press(4_101, Duration::from_secs(90), false);
        typed(&mine_handle);
        for number in 4_102..4_110 {
            press(number, Duration::ZERO, false);
            typed(&other_handle);
        }
        // The app sends text just after a key went elsewhere, and a letter comes long after it.
        by_app(|| typed(&mine_handle));
        press(4_109, Duration::from_secs(3), false);
        typed(&mine_handle);
        press(4_110, Duration::ZERO, true);
        typed(&mine_handle);
        let log = input_log(mine);
        let rows: Vec<Vec<&str>> = log.lines().skip(1).map(|l| l.split('\t').skip(3).collect()).collect();
        let events: Vec<_> = rows.iter().map(|row| (row[0], row.get(1).copied())).collect();
        let expected = [
            ("user", Some("new")),
            ("user", Some("same")),
            ("user", Some("same")),
            ("app", None),
            ("user", Some("none")),
            ("user", Some("new")),
        ];
        assert_eq!(events, expected, "{log}");
        assert!(rows[2][2].starts_with("90"), "how long after its key a letter came: {log}");
        assert_eq!(rows[4].len(), 2, "nothing about a key that went elsewhere: {log}");
        assert_eq!(rows[5][3..], ["7 ms", "repeat,program"], "{log}");
        retain(|t| t != mine && t != other);
    }

    /// A late or repeated answer to a query is what letters that nobody typed often are.
    #[test]
    fn the_input_record_holds_the_engines_replies_but_no_keys_as_replies() {
        let tab = 66_402;
        let handle = TapHandle { tab, inner: Box::new(Fake(Arc::default())) };
        for key in ["a", "\x1b", "\x1b[A", "\x1b[1;5C", "\x1b[3~", "\x1b[97;5u", "\x1bOP", "\x1bP", "\x1b]", "\x1b[<0;3;4M",
            "\x1b[I", "\x1b[200~abc\x1b[201~"]
        {
            handle.write(key.as_bytes()).unwrap();
        }
        assert_eq!(input_log(tab).lines().count(), 1, "{}", input_log(tab));
        let replies = ["\x1b[?62;22c", "\x1b[0n", "\x1b[1;1R", "\x1b[?2026;2$y", "\x1b[8;24;80t", "\x1b]11;rgb:28/2c/34\x07",
            "\x1bP>|gpui-cn\x1b\\", "\x1b_Gi=1;OK\x1b\\"];
        for reply in replies {
            handle.write(reply.as_bytes()).unwrap();
        }
        let log = input_log(tab);
        let row: Vec<&str> = log.lines().nth(1).expect("a reply").split('\t').skip(1).collect();
        let size = replies.iter().map(|reply| reply.len()).sum::<usize>();
        assert_eq!(row, ["reply", &size.to_string(), "app"], "replies in a row share a line: {log}");
        assert_eq!(log.lines().count(), 2, "{log}");
        retain(|t| t != tab);
    }

    #[test]
    fn closed_tabs_are_forgotten() {
        let (kept, closed) = (66_101, 66_102);
        note_input(kept);
        note_input(closed);
        retain(|tab| tab != closed);
        assert!(times(kept).input.is_some());
        assert!(times(closed).input.is_none());
    }
}
