//! Reading input, never making it: who made an event, and the key that stops an agent from any app.

use std::ffi::c_void;
use std::sync::OnceLock;

use objc2::encode::{Encoding, RefEncode};
use objc2::msg_send;
use objc2_app_kit::NSEvent;
use objc2_foundation::NSPoint as CGPoint;

#[repr(C)]
struct CGEvent([u8; 0]);
// SAFETY: the encoding AppKit declares for `-[NSEvent CGEvent]`.
unsafe impl RefEncode for CGEvent {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("__CGEvent", &[]));
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventGetIntegerValueField(event: *const CGEvent, field: u32) -> i64;
    fn CGEventCreate(source: *const c_void) -> *const CGEvent;
    fn CGEventGetLocation(event: *const CGEvent) -> CGPoint;
}

/// Where the pointer is, counted from the top left of the first screen. Needs no permission.
pub fn pointer() -> Option<(f64, f64)> {
    // SAFETY: an empty event, which tells the place of the pointer and is never sent. It is freed here.
    unsafe {
        let event = CGEventCreate(std::ptr::null());
        if event.is_null() {
            return None;
        }
        let at = CGEventGetLocation(event);
        core_foundation::base::CFRelease(event.cast());
        Some((at.x, at.y))
    }
}

/// Stands for "not known", which is no person.
const UNKNOWN: i64 = -1;

/// The process that made the event, 0 for a device.
pub fn source_pid(event: &NSEvent) -> i64 {
    /// `kCGEventSourceUnixProcessID`
    const SOURCE_UNIX_PROCESS_ID: u32 = 41;
    // SAFETY: the Quartz event belongs to `event` and lives as long; not read when null.
    unsafe {
        let native: *const CGEvent = msg_send![event, CGEvent];
        if native.is_null() { UNKNOWN } else { CGEventGetIntegerValueField(native, SOURCE_UNIX_PROCESS_ID) }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct EventType {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

type Handler = unsafe extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(target: *mut c_void, handler: Handler, count: usize, types: *const EventType, data: *mut c_void, out: *mut *mut c_void) -> i32;
    fn RegisterEventHotKey(code: u32, modifiers: u32, id: HotKeyId, target: *mut c_void, options: u32, out: *mut *mut c_void) -> i32;
}

static STOP: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

unsafe extern "C" fn stop_pressed(_: *mut c_void, _: *mut c_void, _: *mut c_void) -> i32 {
    if let Some(stop) = STOP.get() {
        stop();
    }
    0
}

/// Calls `stop` when Control+Option+Escape is pressed in any app. The system sends only this one combination, so no
/// other key is seen, and it needs no permission. Returns whether the system took it.
pub fn on_stop_key(stop: impl Fn() + Send + Sync + 'static) -> bool {
    const ESCAPE: u32 = 53;
    const CONTROL_OPTION: u32 = 0x1000 | 0x0800;
    /// 'keyb', and `kEventHotKeyPressed`.
    static PRESSED: EventType = EventType { class: 0x6B65_7962, kind: 5 };
    /// 'cozz'
    const ID: HotKeyId = HotKeyId { signature: 0x636F_7A7A, id: 1 };
    if STOP.set(Box::new(stop)).is_err() {
        return false;
    }
    let mut out = std::ptr::null_mut();
    // SAFETY: called once on the main thread with a handler and an event list that live as long as the program.
    unsafe {
        let target = GetApplicationEventTarget();
        InstallEventHandler(target, stop_pressed, 1, &raw const PRESSED, std::ptr::null_mut(), std::ptr::null_mut()) == 0
            && RegisterEventHotKey(ESCAPE, CONTROL_OPTION, ID, target, 0, &raw mut out) == 0
    }
}
