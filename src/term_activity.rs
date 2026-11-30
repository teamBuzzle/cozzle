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
