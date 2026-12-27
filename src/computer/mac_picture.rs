//! A picture of one window of the confirmed app. The filter holds that window alone, so nothing beside, above or behind
//! it gets in: not other apps, not cozzle's marks. One pixel is one point, so places in the picture are places for
//! `cozzle computer draw`.

use std::ffi::c_void;
use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use block2::RcBlock;
use objc2::encode::{Encoding, RefEncode};
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSRect};

const TOO_OLD: &str = "pictures need macOS 14 or later; use `cozzle computer snapshot` or `text`";
const NOT_ALLOWED: &str = "the user has not allowed Screen Recording for cozzle Computer Use; use `snapshot` or `text`, or ask them to allow it in cozzle's Settings > Permissions";
const FAILED: &str = "the system made no picture of the window; use `cozzle computer snapshot`";
/// How long the system may take for one step.
const STEP: Duration = Duration::from_secs(5);

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

/// Whether the person allowed pictures. Asks nobody.
pub fn is_allowed() -> bool {
    // SAFETY: takes nothing and only reads.
    unsafe { CGPreflightScreenCaptureAccess() }
}

/// Lets macOS ask the person and list the helper in System Settings.
pub fn request() {
    // SAFETY: takes nothing; the answer comes from the person later.
    unsafe { CGRequestScreenCaptureAccess() };
}

#[repr(C)]
struct CGImage([u8; 0]);
// SAFETY: the encoding AppKit declares for a `CGImageRef`.
unsafe impl RefEncode for CGImage {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}

/// An object handed from the system's queue to the thread that waits for it.
struct Handed(Option<Retained<AnyObject>>);
// SAFETY: the sender keeps nothing: one thread at a time holds the only reference made here.
unsafe impl Send for Handed {}

fn class(name: &std::ffi::CStr) -> Result<&'static AnyClass, String> {
    /// Not linked, because macOS 12 has no such framework.
    const FRAMEWORK: &std::ffi::CStr = c"/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit";
    // SAFETY: loads a framework of the system; it stays loaded.
    unsafe { libc::dlopen(FRAMEWORK.as_ptr(), libc::RTLD_LAZY) };
    AnyClass::get(name).ok_or_else(|| TOO_OLD.to_owned())
}

/// Saves the picture of window `window` of process `pid` in a new file that only this user can read.
pub fn save(pid: i32, window: u32, path: &Path) -> Result<(), String> {
    if !is_allowed() {
        return Err(NOT_ALLOWED.into());
    }
    let png = autoreleasepool(|_| picture(pid, window))?;
    let file = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path);
    file.and_then(|mut file| file.write_all(&png)).map_err(|e| format!("could not save the picture: {e}"))
}

fn picture(pid: i32, window: u32) -> Result<Vec<u8>, String> {
    let manager = class(c"SCScreenshotManager")?;
    let (content, configuration, filter) =
        (class(c"SCShareableContent")?, class(c"SCStreamConfiguration")?, class(c"SCContentFilter")?);

    let (send, wait) = mpsc::channel();
    let block = RcBlock::new(move |found: *mut AnyObject, _: *mut NSError| {
        // SAFETY: the system passes a live object or null; retained before the block returns.
        send.send(Handed(unsafe { Retained::retain(found) })).ok();
    });
    // SAFETY: the documented class method; the system copies the block.
    let () = unsafe {
        msg_send![content, getShareableContentExcludingDesktopWindows: Bool::YES, onScreenWindowsOnly: Bool::YES, completionHandler: &*block]
    };
    let found = wait.recv_timeout(STEP).ok().and_then(|h| h.0).ok_or(FAILED)?;
    // SAFETY: `SCShareableContent.windows` is an array of `SCWindow`.
    let windows: Retained<NSArray<AnyObject>> = unsafe { msg_send![&*found, windows] };
    let is_it = |w: &Retained<AnyObject>| {
        // SAFETY: properties of `SCWindow` and `SCRunningApplication` with their types; the owner can be missing.
        unsafe {
            let id: u32 = msg_send![&**w, windowID];
            let owner: Option<Retained<AnyObject>> = msg_send![&**w, owningApplication];
            id == window && owner.is_some_and(|o| { let owner: i32 = msg_send![&*o, processID]; owner == pid })
        }
    };
    let window = windows.iter().find(is_it).ok_or("the window is gone; list them with `cozzle computer windows`")?;

    // SAFETY: the documented initializers and setters of these classes; sizes are whole and above 0.
    let (filter, configuration) = unsafe {
        let frame: NSRect = msg_send![&*window, frame];
        let empty: Allocated<AnyObject> = msg_send![filter, alloc];
        let filter: Retained<AnyObject> = msg_send![empty, initWithDesktopIndependentWindow: &*window];
        let configuration: Retained<AnyObject> = msg_send![configuration, new];
        let () = msg_send![&*configuration, setWidth: frame.size.width.max(1.) as usize];
        let () = msg_send![&*configuration, setHeight: frame.size.height.max(1.) as usize];
        let () = msg_send![&*configuration, setShowsCursor: Bool::NO];
        let () = msg_send![&*configuration, setIgnoreShadowsSingleWindow: Bool::YES];
        (filter, configuration)
    };
    let (send, wait) = mpsc::channel::<Option<Vec<u8>>>();
    let block = RcBlock::new(move |image: *mut c_void, _: *mut NSError| {
        send.send(png_of(image.cast())).ok();
    });
    // SAFETY: as above. The block's first argument is a `CGImageRef` that lives during the call.
    let () = unsafe {
        msg_send![manager, captureImageWithFilter: &*filter, configuration: &*configuration, completionHandler: &*block]
    };
    wait.recv_timeout(STEP).ok().flatten().ok_or_else(|| FAILED.to_owned())
}

fn png_of(image: *const CGImage) -> Option<Vec<u8>> {
    /// `NSBitmapImageFileTypePNG`
    const PNG: usize = 4;
    if image.is_null() {
        return None;
    }
    // SAFETY: a live image; the initializer copies or retains it, and the data is ours.
    unsafe {
        let empty: Allocated<AnyObject> = msg_send![class!(NSBitmapImageRep), alloc];
        let bitmap: Option<Retained<AnyObject>> = msg_send![empty, initWithCGImage: image];
        let options = NSDictionary::<AnyObject, AnyObject>::new();
        let data: Option<Retained<NSData>> = msg_send![&*bitmap?, representationUsingType: PNG, properties: &*options];
        data.map(|d| d.to_vec())
    }
}
