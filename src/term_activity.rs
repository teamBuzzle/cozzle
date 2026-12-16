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

use gpui_cn::terminal::{
    ByteHandle, ByteSink, ByteSource, ExitStatus, ForegroundProcess, Viewport,
};

/// 탭 하나의 (마지막 출력, 마지막 입력·크기 바꿈·포커스).
#[derive(Clone, Copy, Debug, Default)]
pub struct Times {
    pub output: Option<Instant>,
    pub input: Option<Instant>,
    /// Last bytes the user sent to the program (keys, paste), apart from resizes and focus.
    pub typed: Option<Instant>,
    /// Last key the user pressed that can answer a prompt. Text an app command sends does not count.
    pub answered: Option<Instant>,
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

/// The user pressed `key` in that tab's terminal. Arrow keys and shortcuts answer no prompt.
pub fn note_key(tab: usize, key: &gpui_kit::Keystroke) {
    note_input(tab);
    let answers = key.key.chars().count() == 1 || matches!(key.key.as_str(), "enter" | "escape" | "space");
    if answers && !key.modifiers.platform {
        with(tab, |t| t.answered = Some(Instant::now()));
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
        Ok(Box::new(TapHandle {
            tab: self.tab,
            inner,
        }))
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
        // Only a key of the user answers a prompt, not text that was sent.
        assert!(times(tab).answered.is_none());
        for (key, answers) in [("up", false), ("cmd-v", false), ("f5", false), ("enter", true), ("y", true), ("ctrl-c", true)] {
            with(tab, |t| t.answered = None);
            note_key(tab, &gpui_kit::Keystroke::parse(key).unwrap());
            assert_eq!(times(tab).answered.is_some(), answers, "{key}");
        }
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
