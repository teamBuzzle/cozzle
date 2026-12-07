//! 키 입력이 입력기·터미널로 가기 전에 앱이 먼저 볼 것.
//!
//! - ⌥+숫자(워크스페이스 고르기): gpui는 한글 같은 조합형 입력기가 켜져 있으면 글자 키를 입력기에 먼저 주고,
//!   입력기가 그 키를 글자로 넣어 버리면 단축키가 돌지 않는다. 그래서 창의 `sendEvent:`에서 입력기보다 먼저 받는다.
//! - 조합 중 마지막 자모의 ⌫: 입력기가 조합 글을 지운 뒤 같은 키로 지우기(deleteBackward)를 따로 보내면
//!   터미널이 앞 글자를 하나 더 지운다. 같은 키 이벤트에서 조합이 끝났으면 그 지우기는 버린다.
//!
//! macOS 밖은 운영체제 키를 여기서 받지 않아 둘 다 하는 일이 없다.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

use std::cell::Cell;
use std::sync::OnceLock;

thread_local! {
    /// 창에 들어온 keyDown 수. 같은 키 이벤트인지 가리는 데 쓴다. macOS 밖은 0에 머문다.
    static KEY_SEQ: Cell<u64> = const { Cell::new(0) };
    /// 터미널의 입력기 조합이 끝난 키 이벤트 번호.
    static COMPOSITION_ENDED: Cell<Option<u64>> = const { Cell::new(None) };
}

static WORKSPACE_KEYS: OnceLock<(smol::channel::Sender<char>, smol::channel::Receiver<char>)> =
    OnceLock::new();

fn workspace_channel() -> &'static (smol::channel::Sender<char>, smol::channel::Receiver<char>) {
    WORKSPACE_KEYS.get_or_init(smol::channel::unbounded)
}

/// 입력기보다 먼저 받은 ⌥+숫자의 숫자. 앱이 단축키 표에서 동작을 찾아 돌린다.
pub fn workspace_keys() -> smol::channel::Receiver<char> {
    workspace_channel().1.clone()
}

/// Tests stand in for the key monitor: an ⌥+digit taken before the input method.
#[cfg(test)]
pub(crate) fn simulate_workspace_key(digit: char) {
    workspace_channel().0.try_send(digit).ok();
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
    KEY_SEQ.set(KEY_SEQ.get() + 1);
    let (flags, key_code): (usize, u16) =
        unsafe { (msg_send![event, modifierFlags], msg_send![event, keyCode]) };
    let Some(digit) = option_digit(flags, key_code) else {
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
            return false;
        }
    }
    workspace_channel().0.try_send(digit).is_ok()
}

/// 터미널의 입력기 조합 글이 사라졌을 때(확정·지움) 부른다.
pub fn composition_ended() {
    COMPOSITION_ENDED.set(Some(KEY_SEQ.get()));
}

/// 지금 받은 ⌫가 조합을 끝낸 바로 그 키 이벤트에서 왔는지. 그러면 입력기가 조합 글을 지운 것으로 끝이다.
pub fn backspace_ended_composition() -> bool {
    same_key_event(COMPOSITION_ENDED.get(), KEY_SEQ.get())
}

/// 0은 아직 운영체제 키를 받지 않은 것(macOS 밖)이라 같은 이벤트로 치지 않는다.
fn same_key_event(ended: Option<u64>, seq: u64) -> bool {
    seq != 0 && ended == Some(seq)
}

#[cfg(test)]
mod tests {
    use super::{COMMAND, CONTROL, OPTION, SHIFT, option_digit, same_key_event};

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

    #[test]
    fn backspace_cancels_only_in_the_same_key_event() {
        assert!(same_key_event(Some(7), 7));
        // 조합을 끝낸 키 다음에 누른 ⌫는 지운다.
        assert!(!same_key_event(Some(7), 8));
        assert!(!same_key_event(None, 7));
        // 운영체제 키 번호가 없으면(macOS 밖) 버리지 않는다.
        assert!(!same_key_event(Some(0), 0));
    }
}
