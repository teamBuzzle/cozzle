//! 키 입력이 입력기·터미널로 가기 전에 앱이 먼저 볼 것.
//!
//! - ⌥+숫자(워크스페이스 고르기): gpui는 한글 같은 조합형 입력기가 켜져 있으면 글자 키를 입력기에 먼저 주고,
//!   입력기가 그 키를 글자로 넣어 버리면 단축키가 돌지 않는다. 그래서 창의 `sendEvent:`에서 입력기보다 먼저 받는다.
//! - Any key pressed with a modifier, to hide the shortcut hints: an input method can take it first.
//! - Repeats of a held key that waited while the app did not respond: dropped.
//! - The number of the key event being handled, for `terminal_ime` to tell one key from the next.
//! - When that event came, for the input record (`term_activity`).
//!
//! macOS 밖은 운영체제 키를 여기서 받지 않아 둘 다 하는 일이 없다.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::cell::Cell;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

thread_local! {
    /// 창에 들어온 keyDown 수. 같은 키 이벤트인지 가리는 데 쓴다. macOS 밖은 0에 머문다.
    static KEY_SEQ: Cell<u64> = const { Cell::new(0) };
    static LAST_EVENT: Cell<Option<KeyEvent>> = const { Cell::new(None) };
}

/// A keyDown the window got, without which key it was.
#[derive(Clone, Copy, Debug)]
pub struct KeyEvent {
    /// As `key_seq`.
    pub number: u64,
    pub handled: Instant,
    /// How long it waited before the app handled it.
    pub late: Duration,
    pub is_repeat: bool,
    /// Another program made it, not the keyboard.
    pub is_from_program: bool,
}

/// The last keyDown of the whole app. Input that comes long after it, or twice for one, was not typed. None
/// outside macOS.
pub fn last_event() -> Option<KeyEvent> {
    LAST_EVENT.get()
}

/// The process that made the event, 0 for the keyboard.
#[cfg(target_os = "macos")]
fn source_pid(event: &objc2::runtime::AnyObject) -> i64 {
    use objc2::encode::{Encoding, RefEncode};
    #[repr(C)]
    struct CGEvent([u8; 0]);
    // SAFETY: the encoding AppKit declares for `-[NSEvent CGEvent]`.
    unsafe impl RefEncode for CGEvent {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CGEvent", &[]));
    }
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventGetIntegerValueField(event: *const CGEvent, field: u32) -> i64;
    }
    const SOURCE_UNIX_PROCESS_ID: u32 = 41;
    // SAFETY: `event` is an NSEvent. Its CGEvent lives as long, and is not read when null.
    unsafe {
        let native: *const CGEvent = objc2::msg_send![event, CGEvent];
        if native.is_null() { 0 } else { CGEventGetIntegerValueField(native, SOURCE_UNIX_PROCESS_ID) }
    }
}

type EarlyKeys = (smol::channel::Sender<Option<char>>, smol::channel::Receiver<Option<char>>);

static EARLY_KEYS: OnceLock<EarlyKeys> = OnceLock::new();

fn early_channel() -> &'static EarlyKeys {
    EARLY_KEYS.get_or_init(smol::channel::unbounded)
}

/// Keys pressed with a modifier, seen before the input method. An ⌥+digit comes with its digit, and the
/// app runs its action from the shortcut table; any other key comes as None and goes its usual way.
pub fn early_keys() -> smol::channel::Receiver<Option<char>> {
    early_channel().1.clone()
}

/// Tests stand in for the key monitor: an ⌥+digit taken before the input method.
#[cfg(test)]
pub(crate) fn simulate_workspace_key(digit: char) {
    early_channel().0.try_send(Some(digit)).ok();
}

/// NSEventModifierFlags: Shift·Control·Option·Command.
const SHIFT: usize = 1 << 17;
const CONTROL: usize = 1 << 18;
const OPTION: usize = 1 << 19;
const COMMAND: usize = 1 << 20;

/// ⌥만 누른 숫자 키면 그 숫자. 자판과 상관없이 물리 키(US 배열 자리)로 본다.
fn option_digit(flags: usize, key_code: u16) -> Option<char> {
    if flags & (SHIFT | CONTROL | OPTION | COMMAND) != OPTION {
        return None;
    }
    // kVK_ANSI_1…kVK_ANSI_0
    Some(match key_code {
        18 => '1',
        19 => '2',
        20 => '3',
        21 => '4',
        23 => '5',
        22 => '6',
        26 => '7',
        28 => '8',
        25 => '9',
        29 => '0',
        _ => return None,
    })
}

/// How old a repeat may be, in seconds. The system queues the repeats of a held key while the app does not
/// respond; sent afterwards, they would type or press Enter many times at once.
const STALE_REPEAT: f64 = 1.0;

/// Whether to drop a keyDown of this age in seconds. Never a real press, however late it comes.
fn is_stale_repeat(is_repeat: bool, age: f64) -> bool {
    is_repeat && age > STALE_REPEAT
}

/// gpui 창의 `sendEvent:`가 받은 이벤트. true면 앱이 가져갔으니 원래 길로 보내지 않는다.
#[cfg(target_os = "macos")]
pub fn send_event(window: &objc2::runtime::AnyObject, event: &objc2::runtime::AnyObject) -> bool {
    use objc2::msg_send;
    use objc2::runtime::{AnyObject, Bool};
    // NSEventTypeKeyDown
    const KEY_DOWN: usize = 10;
    // SAFETY: AppKit이 넘긴 이벤트·창이다. keyCode는 키 이벤트에서만 읽는다.
    let kind: usize = unsafe { msg_send![event, type] };
    if kind != KEY_DOWN {
        return false;
    }
    // SAFETY: a key event answers both; its timestamp counts from the same start as the uptime.
    let (is_repeat, age) = unsafe {
        let is_repeat: Bool = msg_send![event, isARepeat];
        let sent: f64 = msg_send![event, timestamp];
        let info: *mut AnyObject = msg_send![objc2::class!(NSProcessInfo), processInfo];
        let now: f64 = msg_send![info, systemUptime];
        // An event that a program made can have no time.
        (is_repeat.as_bool(), if sent > 0. { now - sent } else { 0. })
    };
    if is_stale_repeat(is_repeat, age) {
        return true;
    }
    KEY_SEQ.set(KEY_SEQ.get() + 1);
    LAST_EVENT.set(Some(KeyEvent {
        number: KEY_SEQ.get(),
        handled: Instant::now(),
        late: Duration::try_from_secs_f64(age).unwrap_or_default(),
        is_repeat,
        is_from_program: source_pid(event) != 0,
    }));
    let (flags, key_code): (usize, u16) =
        unsafe { (msg_send![event, modifierFlags], msg_send![event, keyCode]) };
    let Some(digit) = option_digit(flags, key_code) else {
        if flags & (SHIFT | CONTROL | OPTION | COMMAND) != 0 {
            early_channel().0.try_send(None).ok();
        }
        return false;
    };
    // 입력기가 조합 중이면 그 키는 입력기 몫이다.
    let responder: *mut AnyObject = unsafe { msg_send![window, firstResponder] };
    if let Some(responder) = unsafe { responder.as_ref() } {
        let answers: Bool =
            unsafe { msg_send![responder, respondsToSelector: objc2::sel!(hasMarkedText)] };
        let composing: Bool = if answers.as_bool() {
            unsafe { msg_send![responder, hasMarkedText] }
        } else {
            Bool::NO
        };
        if composing.as_bool() {
            early_channel().0.try_send(None).ok();
            return false;
        }
    }
    early_channel().0.try_send(Some(digit)).is_ok()
}

/// The number of the key event being handled. Stays 0 outside macOS.
pub fn key_seq() -> u64 {
    KEY_SEQ.get()
}

/// Tests stand in for the window: it got this keyDown.
#[cfg(test)]
pub(crate) fn simulate_key_event(event: KeyEvent) {
    LAST_EVENT.set(Some(event));
}

/// Tests stand in for the window: the next key was pressed.
#[cfg(test)]
pub(crate) fn simulate_key_down() {
    KEY_SEQ.set(KEY_SEQ.get() + 1);
}

#[cfg(test)]
mod tests {
    use super::{COMMAND, CONTROL, OPTION, SHIFT, option_digit};

    /// Events like those the system queues while the app does not respond.
    #[cfg(target_os = "macos")]
    #[test]
    fn repeats_that_waited_are_dropped_and_presses_never() {
        use objc2::runtime::{AnyObject, Bool};
        use objc2::{class, msg_send};
        use objc2_foundation::{NSPoint, NSString};
        // SAFETY: the process's own object, which answers this.
        let now: f64 = unsafe {
            let info: *mut AnyObject = msg_send![class!(NSProcessInfo), processInfo];
            msg_send![info, systemUptime]
        };
        let taken = |sent: f64, is_repeat: bool| {
            let enter = NSString::from_str("\r");
            // SAFETY: a class method of NSEvent with its documented arguments; the event outlives its use.
            unsafe {
                let event: *mut AnyObject = msg_send![
                    class!(NSEvent),
                    keyEventWithType: 10usize,
                    location: NSPoint::new(0., 0.),
                    modifierFlags: 0usize,
                    timestamp: sent,
                    windowNumber: 0isize,
                    context: std::ptr::null::<AnyObject>(),
                    characters: &*enter,
                    charactersIgnoringModifiers: &*enter,
                    isARepeat: Bool::new(is_repeat),
                    keyCode: 36u16
                ];
                let event = event.as_ref().expect("an event");
                super::send_event(event, event)
            }
        };
        assert!(taken(now - 5., true), "a repeat from before the app responded again");
        assert!(!taken(now, true), "a key held now repeats");
        assert!(!taken(0., true), "a repeat that a program made without a time did not wait");
        assert!(!taken(now - 100., false), "a real press always arrives");
        let last = super::last_event().expect("the press");
        assert!(last.late.as_secs() >= 99 && !last.is_repeat);
    }

    #[test]
    fn only_bare_option_digits_are_taken() {
        assert_eq!(option_digit(OPTION, 18), Some('1'));
        assert_eq!(option_digit(OPTION, 29), Some('0'));
        assert_eq!(option_digit(OPTION, 23), Some('5'));
        // 다른 보조 키가 함께면 앱 단축키가 아니다(터미널·입력기 몫).
        for other in [SHIFT, CONTROL, COMMAND] {
            assert_eq!(option_digit(OPTION | other, 18), None);
        }
        assert_eq!(option_digit(0, 18), None);
        // ⌥+글자는 앱 단축키가 없으니 그대로 보낸다.
        assert_eq!(option_digit(OPTION, 1), None);
        // Caps Lock(1<<16)·숫자 패드(1<<21) 같은 표시는 상관없다.
        assert_eq!(option_digit(OPTION | 1 << 16 | 1 << 21, 19), Some('2'));
    }
}
