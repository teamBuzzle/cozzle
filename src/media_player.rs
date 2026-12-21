//! The player of a video tab: the system's web view on a page that holds one `<video>`. The page can
//! read that file and nothing else, and it never starts playing by itself.

use std::borrow::Cow;
use std::cell::Cell;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui_cn::webview::WebView;
use gpui_kit::{App, Entity, Window};
use wry::http::{Request, Response, StatusCode, header};

use crate::theme;

/// Served per request. The web view asks again for the rest.
const CHUNK: u64 = 1024 * 1024;

#[cfg(windows)]
const PAGE: &str = "http://cozzle-media.localhost/";
#[cfg(not(windows))]
const PAGE: &str = "cozzle-media://player/";

/// Where the page may load from.
#[cfg(windows)]
const SOURCE: &str = "http://cozzle-media.localhost";
#[cfg(not(windows))]
#[cfg_attr(target_os = "linux", allow(dead_code))]
const SOURCE: &str = "cozzle-media:";

/// What the page reports: `error`, `no-picture` for a video of which only the sound plays, `full:true`
/// and `full:false` when the player wants the whole window, or a key as JSON (`browser::page_key`).
pub type Report = Box<dyn Fn(String)>;

pub struct Player {
    pub view: Entity<WebView>,
    file: Arc<Mutex<PathBuf>>,
    is_in_view: Cell<bool>,
}

impl Player {
    pub fn open(path: &Path, report: Report, window: &mut Window, cx: &mut App) -> wry::Result<Self> {
        let file = Arc::new(Mutex::new(path.to_path_buf()));
        #[cfg(not(windows))]
        let view = crate::browser::build_view(|builder| page(builder, &file, report), None, window, cx)?;
        #[cfg(windows)]
        let view = {
            let folder = folder();
            let mut context = wry::WebContext::new(folder.clone());
            let builder = page(wry::WebViewBuilder::new_with_web_context(&mut context), &file, report);
            crate::browser::bounded(folder.as_deref(), || WebView::build(builder, window, cx))?
        };
        #[cfg(target_os = "macos")]
        allow_full_screen(&view);
        let player = Self { view: gpui_kit::AppContext::new(cx, |_| view), file, is_in_view: Cell::new(true) };
        #[cfg(target_os = "linux")]
        player.load(cx);
        Ok(player)
    }

    /// Shows the file again, from `path` when it moved.
    pub fn reload(&self, path: &Path, cx: &App) {
        self.set_file(path);
        self.load(cx);
    }

    /// Follows a moved file without starting over.
    pub fn set_file(&self, path: &Path) {
        if let Ok(mut file) = self.file.lock() {
            *file = path.to_path_buf();
        }
    }

    #[cfg(not(target_os = "linux"))]
    fn load(&self, cx: &App) {
        let _ = self.view.read(cx).raw().load_url(PAGE);
    }

    /// The media stack of Linux does not read custom schemes, so the page names the file itself.
    #[cfg(target_os = "linux")]
    fn load(&self, cx: &App) {
        use webkit2gtk::WebViewExt as _;
        use wry::WebViewExtUnix as _;
        let Ok(file) = self.file.lock() else { return };
        let address = address(&file);
        self.view.read(cx).raw().webview().load_html(&html(&address, "file:"), Some(&address));
    }

    /// Does what the page does for a key of its `keys`.
    pub fn press(&self, key: &str, cx: &App) {
        let _ = self.view.read(cx).raw().evaluate_script(&format!("keys['{key}']()"));
    }

    /// Tabs out of view fall silent. A player under a menu (`is_covered`) only hides.
    pub fn set_shown(&self, is_in_view: bool, is_covered: bool, cx: &App) {
        let view = self.view.read(cx);
        if self.is_in_view.replace(is_in_view) && !is_in_view {
            let _ = view.raw().evaluate_script("video.pause(); full(false)");
        }
        let is_shown = is_in_view && !is_covered;
        if view.visible() != is_shown {
            let _ = view.set_visible(is_shown);
        }
    }
}

/// Views that share a data folder must all start with the same options, or WebView2 refuses the later
/// one. Browser tabs allow extensions and the player does not, so it has a folder of its own.
#[cfg(windows)]
fn folder() -> Option<PathBuf> {
    Some(crate::browser_data::data_dir()?.with_file_name("VideoPlayer"))
}

#[cfg(target_os = "linux")]
fn address(file: &Path) -> String {
    format!("file://{}", crate::browser::percent_encode(&file.to_string_lossy(), b"/"))
}

/// Other pages in the app stay inside their tab; a video may fill the screen when asked.
#[cfg(target_os = "macos")]
fn allow_full_screen(view: &WebView) {
    use objc2_foundation::{NSNumber, NSObjectNSKeyValueCoding as _, ns_string};
    use wry::WebViewExtMacOS as _;
    // SAFETY: called on the main thread, and WebKit has known this preference since macOS 10.11.
    unsafe {
        let preferences = view.raw().webview().configuration().preferences();
        preferences.setValue_forKey(Some(&NSNumber::numberWithBool(true)), ns_string!("fullScreenEnabled"));
    }
}

fn page<'a>(builder: wry::WebViewBuilder<'a>, file: &Arc<Mutex<PathBuf>>, report: Report) -> wry::WebViewBuilder<'a> {
    let builder = builder
        .with_devtools(false)
        .with_ipc_handler(move |message| report(message.into_body()))
        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny);
    #[cfg(target_os = "linux")]
    {
        let file = file.clone();
        builder.with_navigation_handler(move |url| {
            file.lock().is_ok_and(|f| url == address(&f))
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        let file = file.clone();
        builder
            .with_navigation_handler(|url| url == PAGE)
            .with_asynchronous_custom_protocol("cozzle-media".into(), move |_, request, responder| {
                let path = file.lock().map(|f| f.clone()).unwrap_or_default();
                // Disks can be slow; the window must not wait for them.
                std::thread::spawn(move || responder.respond(answer(&request, &path)));
            })
            .with_url(PAGE)
    }
}

/// `keys` also serves `Player::press`. WebKit on macOS shows a full screen video in a window of its own;
/// elsewhere, and where the system refuses, the app makes its window full screen.
const SCRIPT: &str = r#"
const video = document.querySelector("video");
const send = (text) => window.ipc.postMessage(text);
let isFilling = false;
const fill = (on) => {
  if (on !== isFilling) send("full:" + (isFilling = on));
};
const full = (on) => {
  if (on) (video.requestFullscreen?.() ?? Promise.reject()).catch(() => fill(true));
  else if (document.fullscreenElement) document.exitFullscreen();
  else fill(false);
};
const turn = (by) => {
  video.muted = false;
  video.volume = Math.min(1, Math.max(0, video.volume + by));
};
const keys = {
  " ": () => (video.paused ? video.play() : video.pause()),
  arrowleft: () => (video.currentTime -= 5),
  arrowright: () => (video.currentTime += 5),
  arrowup: () => turn(0.1),
  arrowdown: () => turn(-0.1),
  f: () => full(!isFilling && !document.fullscreenElement),
  escape: () => full(false),
};
if (!hasOwnWindow) document.addEventListener("fullscreenchange", () => fill(!!document.fullscreenElement));
video.addEventListener("error", () => send("error"));
video.addEventListener("loadedmetadata", () => video.videoWidth || send("no-picture"));
addEventListener("keydown", (e) => {
  const key = e.key.toLowerCase();
  // The video's own controls know the other keys.
  const isOurs = e.target !== video || key === "f" || key === "escape";
  if (e.metaKey || e.ctrlKey) {
    e.preventDefault();
    const name = key.replace("arrow", "");
    send(JSON.stringify({ kind: "key", key: name, cmd: e.metaKey, shift: e.shiftKey, alt: e.altKey, ctrl: e.ctrlKey }));
  } else if (isOurs && !e.altKey && !e.defaultPrevented && Object.hasOwn(keys, key)) {
    e.preventDefault();
    keys[key]();
  }
});
"#;

fn html(source: &str, allowed: &str) -> String {
    let back = u32::from(theme::background()) >> 8;
    let source = source.replace('&', "&amp;").replace('"', "&quot;");
    format!(
        r#"<!doctype html><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; media-src {allowed}; style-src 'unsafe-inline'; script-src 'unsafe-inline'">
<style>html,body{{margin:0;height:100%;background:#{back:06x};overflow:hidden}}video{{width:100%;height:100%;outline:none}}</style>
<video controls playsinline preload="metadata" src="{source}"></video>
<script>const hasOwnWindow = {};{SCRIPT}</script>"#,
        cfg!(target_os = "macos"),
    )
}

/// The page for `/`, and a part of the file for anything else.
#[cfg_attr(target_os = "linux", allow(dead_code))]
fn answer(request: &Request<Vec<u8>>, path: &Path) -> Response<Cow<'static, [u8]>> {
    if request.uri().path() == "/" {
        // A new address each time, so a changed file is not taken from the cache.
        let source = format!("video?{}", crate::ipc::token());
        return respond(StatusCode::OK, "text/html; charset=utf-8", None, html(&source, SOURCE).into_bytes());
    }
    let range = request.headers().get(header::RANGE).and_then(|r| r.to_str().ok());
    match part(path, range) {
        Some((bytes, range)) => respond(StatusCode::PARTIAL_CONTENT, mime(path), Some(range), bytes),
        None => respond(StatusCode::RANGE_NOT_SATISFIABLE, mime(path), None, Vec::new()),
    }
}

fn respond(status: StatusCode, kind: &str, range: Option<String>, body: Vec<u8>) -> Response<Cow<'static, [u8]>> {
    let mut response = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, kind)
        .header(header::CONTENT_LENGTH, body.len())
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::ACCEPT_RANGES, "bytes");
    if let Some(range) = range {
        response = response.header(header::CONTENT_RANGE, range);
    }
    response.body(Cow::Owned(body)).unwrap_or_default()
}

fn mime(path: &Path) -> &'static str {
    match path.extension().unwrap_or_default().to_string_lossy().to_lowercase().as_str() {
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        _ => "video/mp4",
    }
}

/// The bytes a `Range` header asks for, at most `CHUNK`, with the `Content-Range` to answer.
fn part(path: &Path, range: Option<&str>) -> Option<(Vec<u8>, String)> {
    let mut file = std::fs::File::open(path).ok()?;
    let length = file.metadata().ok()?.len();
    let (first, last) = range.and_then(|r| r.strip_prefix("bytes=")).and_then(|r| r.split_once('-')).unwrap_or(("0", ""));
    let (start, end) = match (first.parse::<u64>(), last.parse::<u64>()) {
        (Ok(start), Ok(end)) => (start, end),
        (Ok(start), Err(_)) => (start, u64::MAX),
        // The last N bytes.
        (Err(_), Ok(tail)) => (length.saturating_sub(tail), u64::MAX),
        _ => return None,
    };
    let end = end.min(length.checked_sub(1)?).min(start.saturating_add(CHUNK - 1));
    if start > end {
        return None;
    }
    let mut bytes = Vec::new();
    file.seek(SeekFrom::Start(start)).ok()?;
    file.take(end - start + 1).read_to_end(&mut bytes).ok()?;
    let end = start + bytes.len().checked_sub(1)? as u64;
    Some((bytes, format!("bytes {start}-{end}/{length}")))
}

#[cfg(test)]
mod tests {
    use super::{CHUNK, html, part};

    #[test]
    fn ranges_give_only_what_was_asked() {
        let path = std::env::temp_dir().join(format!("cozzle-player-{}", crate::ipc::token()));
        std::fs::write(&path, vec![7; CHUNK as usize + 100]).expect("temp dir is writable");
        let whole = CHUNK + 100;
        let ask = |range| part(&path, range).map(|(bytes, text)| (bytes.len() as u64, text));
        assert_eq!(ask(Some("bytes=0-1")), Some((2, format!("bytes 0-1/{whole}"))));
        assert_eq!(ask(Some("bytes=10-")), Some((CHUNK, format!("bytes 10-{}/{whole}", CHUNK + 9))));
        assert_eq!(ask(Some("bytes=-5")), Some((5, format!("bytes {}-{}/{whole}", whole - 5, whole - 1))));
        assert_eq!(ask(None).map(|(n, _)| n), Some(CHUNK));
        for bad in ["bytes=9-2", "bytes=99999999-", "bytes=x-y"] {
            assert_eq!(ask(Some(bad)), None, "{bad}");
        }
        let _ = std::fs::remove_file(&path);
        assert_eq!(part(&path, None), None);
    }

    #[test]
    fn a_file_name_cannot_add_to_the_page() {
        let page = html("file:///a\"><script>x()</script>.mp4", "file:");
        assert!(page.contains("src=\"file:///a&quot;><script>"), "{page}");
        assert!(!page.contains("autoplay"));
    }
}
