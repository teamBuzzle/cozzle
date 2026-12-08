//! Browser tab screenshots as PNG files: drawn here from WKWebView snapshots on macOS and WebKitGTK
//! snapshots on Linux, and saved as they come on Windows (`browser_world_win::screenshot`). Files live in cozzle's cache folder; ones
//! older than a day and all but the newest 50 are removed at each shot.

#[cfg(target_os = "macos")]
use std::cell::Cell;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

#[cfg(target_os = "macos")]
use block2::RcBlock;
#[cfg(target_os = "macos")]
use objc2::rc::Retained;
#[cfg(target_os = "macos")]
use objc2::runtime::{AnyClass, AnyObject, Bool};
#[cfg(target_os = "macos")]
use objc2::{msg_send, sel};
#[cfg(target_os = "macos")]
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

const KEEP: usize = 50;
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);

#[cfg(target_os = "macos")]
pub fn dir() -> PathBuf {
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_default();
    home.join("Library/Caches/cozzle/screenshots")
}

#[cfg(not(target_os = "macos"))]
pub fn dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("cozzle")
        .join("screenshots")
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
#[cfg(target_os = "macos")]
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
#[cfg(target_os = "macos")]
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

#[cfg(target_os = "macos")]
const FAIL: &str = "그림을 PNG로 바꾸지 못했습니다";

/// NSBitmapImageRep을 PNG 바이트로.
#[cfg(target_os = "macos")]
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
/// Writes one PNG shot and returns its path.
pub fn write(bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    prune(&dir);
    write_new(&dir, bytes)
}

/// Writes under a name no other shot has. Two shots in the same millisecond get different counters,
/// and `create_new` never overwrites a file another process left there.
fn write_new(dir: &std::path::Path, bytes: &[u8]) -> Result<PathBuf, String> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU32, Ordering};
    static SEQ: AtomicU32 = AtomicU32::new(0);
    let stamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    loop {
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("shot-{stamp}-{n}.png"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                file.write_all(bytes).map_err(|e| e.to_string())?;
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// NSImage를 PNG 파일로 쓴다.
#[cfg(target_os = "macos")]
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

/// 문서 전체(`rect`, 웹뷰 포인트)를 한 장으로 찍는다. `takeSnapshot`은 보이는 영역만 그리므로
/// `createPDF`로 그 영역을 PDF로 받아 쪽마다 비트맵 하나에 위에서부터 이어 그린다.
/// 스크롤하지 않아 붙어 있는 머리글이 한 번만 나오고, 웹뷰 크기와 사용자가 보던 자리도 그대로다.
#[cfg(target_os = "macos")]
pub fn full_page(
    webview: &AnyObject,
    rect: NSRect,
    done: impl FnOnce(Result<PathBuf, String>) + 'static,
) {
    let selector = sel!(createPDFWithConfiguration:completionHandler:);
    let responds: Bool = unsafe { msg_send![webview, respondsToSelector: selector] };
    let class = AnyClass::get(c"WKPDFConfiguration").filter(|_| responds.as_bool());
    let Some(class) = class else {
        return done(Err("이 macOS는 문서 전체 찍기를 지원하지 않습니다".into()));
    };
    // 화면과 같은 선명도로 그린다.
    let scale: f64 = unsafe {
        let window: Option<Retained<AnyObject>> = msg_send![webview, window];
        window.map_or(2., |w| msg_send![&w, backingScaleFactor])
    };
    // SAFETY: WKPDFConfiguration은 NSObject이고 rect 속성이 있다.
    let config: Retained<AnyObject> = unsafe { msg_send![class, new] };
    let _: () = unsafe { msg_send![&config, setRect: rect] };
    let done = Cell::new(Some(done));
    let block = RcBlock::new(move |data: *mut AnyObject, error: *mut AnyObject| {
        let Some(done) = done.take() else {
            return;
        };
        // SAFETY: WebKit이 넘긴 NSData·NSError이거나 nil이다.
        let result = match unsafe { data.as_ref() } {
            Some(data) => unsafe { pdf_png(data, scale) }.and_then(|bytes| write(&bytes)),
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
    // SAFETY: webview는 WKWebView이고, 블록은 (NSData*, NSError*) -> void다.
    let _: () = unsafe {
        msg_send![webview, createPDFWithConfiguration: &*config, completionHandler: &*block]
    };
}

/// PDF의 쪽들을 위에서부터 이어 그린 PNG. `scale`은 포인트 하나의 픽셀 수다.
#[cfg(target_os = "macos")]
unsafe fn pdf_png(data: &AnyObject, scale: f64) -> Result<Vec<u8>, String> {
    // SAFETY: 호출자가 data가 PDF NSData임을 보장한다. 나머지는 AppKit 공개 API다.
    unsafe {
        let pdf_class = AnyClass::get(c"NSPDFImageRep").ok_or(FAIL)?;
        let pdf: Option<Retained<AnyObject>> = msg_send![pdf_class, imageRepWithData: data];
        let pdf = pdf.ok_or(FAIL)?;
        let pages: isize = msg_send![&pdf, pageCount];
        let mut sizes = Vec::new();
        for page in 0..pages.max(1) {
            let _: () = msg_send![&pdf, setCurrentPage: page];
            let bounds: NSRect = msg_send![&pdf, bounds];
            sizes.push(bounds.size);
        }
        let width = sizes.iter().map(|s| s.width).fold(0., f64::max);
        let height: f64 = sizes.iter().map(|s| s.height).sum();
        if width <= 0. || height <= 0. {
            return Err(FAIL.into());
        }
        let canvas = canvas(width, height, scale)?;
        let gc_class = AnyClass::get(c"NSGraphicsContext").ok_or(FAIL)?;
        let gc: Option<Retained<AnyObject>> =
            msg_send![gc_class, graphicsContextWithBitmapImageRep: &*canvas];
        let gc = gc.ok_or(FAIL)?;
        let _: () = msg_send![gc_class, saveGraphicsState];
        let _: () = msg_send![gc_class, setCurrentContext: &*gc];
        // 비트맵은 아래가 0이다. 첫 쪽이 맨 위에 온다.
        let mut top = 0.;
        for (page, size) in sizes.iter().enumerate() {
            let _: () = msg_send![&pdf, setCurrentPage: page as isize];
            let at = NSRect::new(NSPoint::new(0., height - top - size.height), *size);
            let _: Bool = msg_send![&pdf, drawInRect: at];
            top += size.height;
        }
        let _: () = msg_send![gc_class, restoreGraphicsState];
        png_bytes(&canvas)
    }
}

/// 그림 한 장의 픽셀 상한(RGBA라 약 480MB). 페이지가 정한 크기로 메모리를 다 쓰지 않게 한다.
const MAX_PIXELS: f64 = 120_000_000.;

/// 크기·배율이 그릴 만한지. 음수·무한·상한 넘는 넓이는 거절한다.
fn canvas_ok(width: f64, height: f64, scale: f64) -> bool {
    [width, height, scale].iter().all(|v| v.is_finite() && *v > 0.)
        && width * scale * height * scale <= MAX_PIXELS
}

/// 크기(포인트)와 배율로 빈 RGBA 비트맵을 만든다.
#[cfg(target_os = "macos")]
unsafe fn canvas(width: f64, height: f64, scale: f64) -> Result<Retained<AnyObject>, String> {
    if !canvas_ok(width, height, scale) {
        return Err(FAIL.into());
    }
    // SAFETY: NSBitmapImageRep 공개 API다.
    unsafe {
        let rep_class = AnyClass::get(c"NSBitmapImageRep").ok_or(FAIL)?;
        let alloc: objc2::rc::Allocated<AnyObject> = msg_send![rep_class, alloc];
        let space = NSString::from_str("NSDeviceRGBColorSpace");
        let canvas: Option<Retained<AnyObject>> = msg_send![
            alloc,
            initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>(),
            pixelsWide: (width * scale).round() as isize,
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
        let _: () = msg_send![&canvas, setSize: NSSize::new(width, height)];
        Ok(canvas)
    }
}

/// 스크롤하며 찍은 화면 조각들을 위에서부터 이어 한 장으로 쓴다.
/// `parts`는 (그림, 문서 위에서 떨어진 거리(포인트)), `height`는 전체 높이(포인트)다.
/// 겹치는 곳은 나중 조각이 덮는다.
#[cfg(target_os = "macos")]
pub fn stitch(parts: &[(Retained<AnyObject>, f64)], height: f64) -> Result<PathBuf, String> {
    let (first, _) = parts.first().ok_or(FAIL)?;
    // SAFETY: 모두 NSImage·NSBitmapImageRep·NSGraphicsContext 공개 API이고 메인 스레드에서 부른다.
    let bytes = unsafe {
        let size: NSSize = msg_send![first, size];
        let reps: Retained<AnyObject> = msg_send![first, representations];
        let rep: Option<Retained<AnyObject>> = msg_send![&reps, firstObject];
        let pixels: isize = msg_send![&rep.ok_or(FAIL)?, pixelsWide];
        let scale = (pixels as f64 / size.width).max(1.);
        let canvas = canvas(size.width, height, scale)?;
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

/// A snapshot of the visible page (Linux). Keeps the snapshot's device scale.
#[cfg(target_os = "linux")]
pub type Image = cairo::ImageSurface;

/// The visible page of `webview` (Linux, `webkit_web_view_get_snapshot`). Only the visible region:
/// a whole-document capture would size its image from the page before any limit applies.
#[cfg(target_os = "linux")]
pub fn capture(webview: &webkit2gtk::WebView, done: impl FnOnce(Result<Image, String>) + 'static) {
    use webkit2gtk::WebViewExt as _;
    let region = webkit2gtk::SnapshotRegion::Visible;
    let options = webkit2gtk::SnapshotOptions::NONE;
    webview.snapshot(region, options, None::<&webkit2gtk::gio::Cancellable>, move |result| {
        done(
            result
                .map_err(|e| format!("the page could not be captured: {e}"))
                .and_then(|surface| {
                    Image::try_from(surface).map_err(|_| "the capture is not an image".to_owned())
                }),
        )
    });
}

/// A PNG of the visible page. `rect` is in web view points from its top left, cut to the visible
/// page; None keeps all of it.
#[cfg(target_os = "linux")]
pub fn take(
    webview: &webkit2gtk::WebView,
    rect: Option<(f64, f64, f64, f64)>,
    done: impl FnOnce(Result<PathBuf, String>) + 'static,
) {
    capture(webview, move |image| {
        done(image.and_then(|image| {
            let (sx, sy) = image.device_scale();
            let size = (f64::from(image.width()) / sx, f64::from(image.height()) / sy);
            let (x, y, w, h) = clip(rect.unwrap_or((0., 0., size.0, size.1)), size)
                .ok_or("the area is outside the page")?;
            let out = blank(w, h, (sx, sy))?;
            paint(&out, &image, -x, -y)?;
            save(&out)
        }))
    });
}

/// Pieces captured while scrolling, each with its top in points, joined top to bottom into one PNG
/// `height` points high.
#[cfg(target_os = "linux")]
pub fn stitch(parts: &[(Image, f64)], height: f64) -> Result<PathBuf, String> {
    let (first, _) = parts.first().ok_or("nothing was captured")?;
    let scale = first.device_scale();
    let width = f64::from(first.width()) / scale.0;
    let out = blank(width, height, scale)?;
    for (part, top) in parts {
        paint(&out, part, 0., *top)?;
    }
    save(&out)
}

/// An empty image of `w` × `h` points at `scale`, refused when it would be too large.
#[cfg(target_os = "linux")]
fn blank(w: f64, h: f64, (sx, sy): (f64, f64)) -> Result<Image, String> {
    if !canvas_ok(w, h, sx.max(sy)) {
        return Err("the area is too large to capture".into());
    }
    let out = Image::create(cairo::Format::ARgb32, (w * sx).ceil() as i32, (h * sy).ceil() as i32)
        .map_err(|e| format!("the capture failed: {e}"))?;
    out.set_device_scale(sx, sy);
    Ok(out)
}

/// Paints `part` onto `out` with its top left at (x, y) points.
#[cfg(target_os = "linux")]
fn paint(out: &Image, part: &Image, x: f64, y: f64) -> Result<(), String> {
    let fail = |e: cairo::Error| format!("the capture failed: {e}");
    let cr = cairo::Context::new(out).map_err(fail)?;
    cr.set_source_surface(part, x, y).map_err(fail)?;
    cr.paint().map_err(fail)
}

#[cfg(target_os = "linux")]
fn save(image: &Image) -> Result<PathBuf, String> {
    let mut bytes = Vec::new();
    image
        .write_to_png(&mut bytes)
        .map_err(|e| format!("the capture could not be turned into a PNG: {e}"))?;
    write(&bytes)
}

/// `rect` cut to a `size` area from (0, 0). None when nothing of it is inside.
#[cfg(any(target_os = "linux", test))]
fn clip((x, y, w, h): (f64, f64, f64, f64), (width, height): (f64, f64)) -> Option<(f64, f64, f64, f64)> {
    if ![x, y, w, h].iter().all(|v| v.is_finite()) {
        return None;
    }
    let (left, top) = (x.max(0.), y.max(0.));
    let (right, bottom) = ((x + w).min(width), (y + h).min(height));
    (left < right && top < bottom).then_some((left, top, right - left, bottom - top))
}


#[cfg(test)]
mod tests {
    use super::{canvas_ok, write_new};

    #[test]
    fn capture_areas_are_cut_to_the_page() {
        use super::clip;
        let page = (800., 600.);
        assert_eq!(clip((10., 20., 30., 40.), page), Some((10., 20., 30., 40.)));
        assert_eq!(clip((-10., 590., 30., 40.), page), Some((0., 590., 20., 10.)));
        assert_eq!(clip((0., 0., 2000., 16_000.), page), Some((0., 0., 800., 600.)));
        assert_eq!(clip((900., 0., 10., 10.), page), None);
        assert_eq!(clip((10., 10., 0., 5.), page), None);
        assert_eq!(clip((f64::NAN, 0., 10., 10.), page), None);
    }

    #[test]
    fn shots_in_the_same_millisecond_keep_their_own_files() {
        let dir = std::env::temp_dir().join(format!("cozzle-shot-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = write_new(&dir, b"a").unwrap();
        let b = write_new(&dir, b"b").unwrap();
        assert_ne!(a, b);
        assert_eq!(std::fs::read(&a).unwrap(), b"a");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn rejects_huge_or_broken_sizes() {
        assert!(canvas_ok(1280., 16_000., 2.));
        assert!(!canvas_ok(1e7, 16_000., 2.));
        assert!(!canvas_ok(f64::NAN, 100., 1.));
        assert!(!canvas_ok(100., -1., 1.));
        assert!(!canvas_ok(100., 100., f64::INFINITY));
    }
}
