//! 탭 터미널이 마지막으로 출력을 받은 때와 사용자가 마지막으로 건드린 때.
//!
//! 에이전트 상태를 알리지 않는 Claude Code·Codex도 일하는 동안에는 화면을 계속 다시 그리므로,
//! 출력이 이어지는지로 작업 중인지 가늠한다(`agent_state::stream_step`).
//! 엔진은 출력을 받은 뒤에만(최대 50ms마다) 앞 프로그램을 묻는다. 그 물음을 출력 신호로 쓴다.
//! 숨은 탭은 화면을 그리지 않아 화면 갱신으로는 알 수 없다.

use std::collections::HashMap;
use std::io;
use std::sync::Mutex;
use std::time::Instant;

use gpui_cn::terminal::frame::{CellSelection, CursorShape};
use gpui_cn::terminal::input::KeyAction;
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

/// Forgets the tabs `keep` rejects (closed tabs).
pub fn retain(keep: impl Fn(usize) -> bool) {
    let mut map = TIMES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(map) = map.as_mut() {
        map.retain(|tab, _| keep(*tab));
    }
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

/// A terminal's engine that notes when the user answers. All input passes here on its way to the program, and
/// keys that a shortcut took do not arrive.
pub struct Typing<S> {
    pub tab: usize,
    /// Columns and rows to start with; None starts at the engine's default until the window is laid out.
    pub size: Option<(u16, u16)>,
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
        Ok(Box::new(TypingHandle { tab: self.tab, inner }))
    }
}

struct TypingHandle {
    tab: usize,
    inner: Box<dyn FrameHandle>,
}

impl FrameHandle for TypingHandle {
    fn input(&self, input: TerminalInput) -> Result<(), InputRejected> {
        let answered = !BY_APP.get() && answers(&input);
        self.inner.input(input)?;
        if answered {
            with(self.tab, |t| t.answered = Some(Instant::now()));
        }
        Ok(())
    }

    fn input_backlog(&self) -> usize {
        self.inner.input_backlog()
    }

    fn resize(&self, viewport: Viewport) {
        with(self.tab, |t| t.size = Some((viewport.columns(), viewport.rows())));
        self.inner.resize(viewport);
    }

    fn set_visible(&self, visible: bool) {
        self.inner.set_visible(visible);
    }

    fn request_frame(&self) {
        self.inner.request_frame();
    }

    fn set_colors(&self, colors: TerminalColors) {
        self.inner.set_colors(colors);
    }

    fn set_cursor(&self, shape: CursorShape, blinking: bool) {
        self.inner.set_cursor(shape, blinking);
    }

    fn copy(&self, selection: CellSelection) -> Option<gpui_kit::base::async_util::Receiver<io::Result<String>>> {
        self.inner.copy(selection)
    }

    fn close(&self) {
        self.inner.close();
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
    while crate::ssh_auth::expects_child(tab) && Instant::now() < until {
        if let Some(program) = handle.foreground() {
            crate::ssh_auth::child_started(tab, program.pid());
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

struct TapHandle {
    tab: usize,
    inner: Box<dyn ByteHandle>,
}

impl ByteHandle for TapHandle {
    fn write(&self, bytes: &[u8]) -> io::Result<usize> {
        // Replies the engine writes to a program's queries start with ESC; so do arrow keys,
        // which do not answer a prompt anyway.
        if bytes.first().is_some_and(|b| *b != 0x1b) {
            with(self.tab, |t| t.typed = Some(Instant::now()));
        }
        self.inner.write(bytes)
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
            let source = Box::new(Typing { tab, size, inner: StartsAt(at.clone()) });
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
        let handle = TypingHandle { tab, inner: Box::new(Sunk) };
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
    fn closed_tabs_are_forgotten() {
        let (kept, closed) = (66_101, 66_102);
        note_input(kept);
        note_input(closed);
        retain(|tab| tab != closed);
        assert!(times(kept).input.is_some());
        assert!(times(closed).input.is_none());
    }
}
