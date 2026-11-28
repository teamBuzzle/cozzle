//! 브라우저 탭 화면을 PNG 파일로 찍는다(WKWebView `takeSnapshotWithConfiguration`).
//! 파일은 Cozzle 캐시 폴더에 두고, 하루 넘은 것과 50장을 넘는 오래된 것은 찍을 때 지운다.

use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{msg_send, sel};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

const KEEP: usize = 50;
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

pub fn dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Library/Caches/cozzle/screenshots")
}

/// 오래된 스크린샷을 지운다.
fn prune(dir: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut shots: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "png"))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    shots.sort_by_key(|s| std::cmp::Reverse(s.0));
    let now = SystemTime::now();
    for (i, (when, path)) in shots.iter().enumerate() {
        let old = now.duration_since(*when).is_ok_and(|age| age > MAX_AGE);
        if i >= KEEP || old {
            std::fs::remove_file(path).ok();
        }
    }
}

/// 웹뷰 화면(보기 좌표 포인트, 위가 0)의 `rect`를 찍어 PNG 파일로 둔다. None이면 보이는 화면 전체.
/// WebKit은 웹뷰에 보이는 영역만 그린다. 그 밖은 비어 나오므로 문서 전체는 `stitch`로 잇는다.
pub fn take(
    webview: &AnyObject,
    rect: Option<NSRect>,
    done: impl FnOnce(Result<PathBuf, String>) + 'static,
) {
    capture(webview, rect, move |image| {
        done(image.and_then(|image| save(&image)))
    });
}

/// `take`와 같지만 그림(NSImage)을 돌려준다.
pub fn capture(
    webview: &AnyObject,
    rect: Option<NSRect>,
    done: impl FnOnce(Result<Retained<AnyObject>, String>) + 'static,
) {
    let selector = sel!(takeSnapshotWithConfiguration:completionHandler:);
    let responds: Bool = unsafe { msg_send![webview, respondsToSelector: selector] };
    let class = AnyClass::get(c"WKSnapshotConfiguration").filter(|_| responds.as_bool());
    let Some(class) = class else {
        return done(Err("이 macOS는 화면 찍기를 지원하지 않습니다".into()));
    };
    // SAFETY: WKSnapshotConfiguration은 NSObject이고 rect·afterScreenUpdates 속성이 있다.
    let config: Retained<AnyObject> = unsafe { msg_send![class, new] };
    if let Some(rect) = rect {
        let _: () = unsafe { msg_send![&config, setRect: rect] };
    }
    let _: () = unsafe { msg_send![&config, setAfterScreenUpdates: Bool::YES] };
    let done = Cell::new(Some(done));
    let block = RcBlock::new(move |image: *mut AnyObject, error: *mut AnyObject| {
        let Some(done) = done.take() else {
            return;
        };
        // SAFETY: WebKit이 넘긴 NSImage·NSError이거나 nil이다.
        let result = match unsafe { Retained::retain(image) } {
            Some(image) => Ok(image),
            None => Err(unsafe { error.as_ref() }.map_or_else(
                || "화면을 찍지 못했습니다".to_owned(),
                |e| {
                    let text: Retained<NSString> = unsafe { msg_send![e, localizedDescription] };
                    format!("화면을 찍지 못했습니다: {text}")
                },
            )),
        };
        done(result);
    });
    // SAFETY: webview는 WKWebView이고, 블록은 (NSImage*, NSError*) -> void다.
    let _: () = unsafe {
        msg_send![webview, takeSnapshotWithConfiguration: &*config, completionHandler: &*block]
    };
}

const FAIL: &str = "그림을 PNG로 바꾸지 못했습니다";

/// NSBitmapImageRep을 PNG 바이트로.
unsafe fn png_bytes(rep: &AnyObject) -> Result<Vec<u8>, String> {
    // SAFETY: 호출자가 rep이 NSBitmapImageRep임을 보장한다.
    unsafe {
        let dict_class = AnyClass::get(c"NSDictionary").ok_or(FAIL)?;
        let props: Retained<AnyObject> = msg_send![dict_class, dictionary];
        // NSBitmapImageFileTypePNG = 4
        let png: Option<Retained<AnyObject>> =
            msg_send![rep, representationUsingType: 4usize, properties: &*props];
        let png = png.ok_or(FAIL)?;
        let len: usize = msg_send![&png, length];
        let ptr: *const u8 = msg_send![&png, bytes];
        if ptr.is_null() || len == 0 {
            return Err(FAIL.into());
        }
        Ok(std::slice::from_raw_parts(ptr, len).to_vec())
    }
}

/// PNG를 캐시 폴더에 쓴다.
fn write(bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    prune(&dir);
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let path = dir.join(format!("shot-{stamp}.png"));
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

/// NSImage를 PNG 파일로 쓴다.
pub fn save(image: &AnyObject) -> Result<PathBuf, String> {
    // SAFETY: NSImage → TIFF NSData → NSBitmapImageRep. 모두 AppKit 공개 API다.
    let bytes = unsafe {
        let tiff: Option<Retained<AnyObject>> = msg_send![image, TIFFRepresentation];
        let tiff = tiff.ok_or(FAIL)?;
        let rep_class = AnyClass::get(c"NSBitmapImageRep").ok_or(FAIL)?;
        let rep: Option<Retained<AnyObject>> = msg_send![rep_class, imageRepWithData: &*tiff];
        png_bytes(&*rep.ok_or(FAIL)?)?
    };
    write(&bytes)
}

/// 스크롤하며 찍은 화면 조각들을 위에서부터 이어 한 장으로 쓴다.
/// `parts`는 (그림, 문서 위에서 떨어진 거리(포인트)), `height`는 전체 높이(포인트)다.
/// 겹치는 곳은 나중 조각이 덮는다.
pub fn stitch(parts: &[(Retained<AnyObject>, f64)], height: f64) -> Result<PathBuf, String> {
    let (first, _) = parts.first().ok_or(FAIL)?;
    // SAFETY: 모두 NSImage·NSBitmapImageRep·NSGraphicsContext 공개 API이고 메인 스레드에서 부른다.
    let bytes = unsafe {
        let size: NSSize = msg_send![first, size];
        let reps: Retained<AnyObject> = msg_send![first, representations];
        let rep: Option<Retained<AnyObject>> = msg_send![&reps, firstObject];
        let pixels: isize = msg_send![&rep.ok_or(FAIL)?, pixelsWide];
        let scale = (pixels as f64 / size.width).max(1.);
        let rep_class = AnyClass::get(c"NSBitmapImageRep").ok_or(FAIL)?;
        let alloc: objc2::rc::Allocated<AnyObject> = msg_send![rep_class, alloc];
        let space = NSString::from_str("NSDeviceRGBColorSpace");
        let canvas: Option<Retained<AnyObject>> = msg_send![
            alloc,
            initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>(),
            pixelsWide: (size.width * scale).round() as isize,
            pixelsHigh: (height * scale).round() as isize,
            bitsPerSample: 8isize,
            samplesPerPixel: 4isize,
            hasAlpha: Bool::YES,
            isPlanar: Bool::NO,
            colorSpaceName: &*space,
            bytesPerRow: 0isize,
            bitsPerPixel: 0isize
        ];
        let canvas = canvas.ok_or(FAIL)?;
        let _: () = msg_send![&canvas, setSize: NSSize::new(size.width, height)];
        let gc_class = AnyClass::get(c"NSGraphicsContext").ok_or(FAIL)?;
        let gc: Option<Retained<AnyObject>> =
            msg_send![gc_class, graphicsContextWithBitmapImageRep: &*canvas];
        let gc = gc.ok_or(FAIL)?;
        let _: () = msg_send![gc_class, saveGraphicsState];
        let _: () = msg_send![gc_class, setCurrentContext: &*gc];
        for (image, top) in parts {
            let part: NSSize = msg_send![image, size];
            // 비트맵은 아래가 0이다.
            let at = NSRect::new(NSPoint::new(0., height - top - part.height), part);
            let zero = NSRect::new(NSPoint::new(0., 0.), NSSize::new(0., 0.));
            // NSCompositingOperationCopy = 1
            let _: () = msg_send![image, drawInRect: at, fromRect: zero, operation: 1usize, fraction: 1.0f64];
        }
        let _: () = msg_send![gc_class, restoreGraphicsState];
        png_bytes(&canvas)?
    };
    write(&bytes)
}
