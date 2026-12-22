//! Draws an SVG file nobody vouches for, in a short-lived process of its own (`cozzle draw-svg`). A
//! small file can ask the renderer for endless work or memory, so that process ends itself at a memory
//! and a time limit, and a crash stays in it. The renderer gets no way to load anything outside the
//! file, so no path, share or address is ever opened.

use std::io::{Read as _, Write as _};
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use image::{Frame, RgbaImage};
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Font, FontData, FontKey, FontResolver, FontdbResolver, ImageHrefResolver, Options, Resolvers, Tree, fontdb};

use crate::media::{PrivateDir, Problem, failed, run_for};

/// First argument that makes the app draw an SVG instead of opening a window.
pub const ARG: &str = "draw-svg";
const TIMEOUT: Duration = Duration::from_secs(10);
/// Far above what exported drawings take.
const MAX_MEMORY: usize = 512 * 1024 * 1024;
const LIMIT_CHECK: Duration = Duration::from_millis(5);
/// How the drawing process says the file is no SVG. Any other failure means it gave up.
const EXIT_CORRUPT: i32 = 1;
const EXIT_GAVE_UP: i32 = 2;
/// The renderer calls itself once per level.
const STACK: usize = 64 * 1024 * 1024;
/// A drawing is made this much larger than its own size, within these sides, so zooming stays sharp.
const OVERSAMPLE: f32 = 4.;
const SIDES: (f32, f32) = (1024., 4096.);

/// The drawing, blue first as the app's renderer takes it, and the size the file gives itself.
pub struct Drawing {
    pub frame: Frame,
    pub width: f32,
    pub height: f32,
}

impl Drawing {
    fn to_bytes(&self) -> Vec<u8> {
        let pixels = self.frame.buffer();
        let sides = [pixels.width().to_le_bytes(), pixels.height().to_le_bytes()];
        [&self.width.to_le_bytes(), &self.height.to_le_bytes(), &sides[0], &sides[1], &pixels.as_raw()[..]].concat()
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let (head, pixels) = bytes.split_at_checked(16)?;
        let part = |at: usize| head[at..at + 4].try_into().ok();
        let frame = RgbaImage::from_raw(u32::from_le_bytes(part(8)?), u32::from_le_bytes(part(12)?), pixels.to_vec())?;
        Some(Self { frame: Frame::new(frame), width: f32::from_le_bytes(part(0)?), height: f32::from_le_bytes(part(4)?) })
    }
}

/// Draws the SVG file at `path` in another process.
pub fn draw(path: &Path) -> Result<Drawing, Problem> {
    // The test program has no `draw-svg`; `tests/draw_svg.rs` covers the process.
    if cfg!(test) {
        return draw_here(&std::fs::read(path).map_err(failed)?);
    }
    let dir = PrivateDir::new().map_err(failed)?;
    let out = dir.0.join("out");
    // On Linux an update may have replaced the file of the running app; this link still leads to it.
    let app: std::path::PathBuf = if cfg!(target_os = "linux") { "/proc/self/exe".into() } else { std::env::current_exe().map_err(failed)? };
    let mut command = crate::background::command(app);
    command.arg(ARG).stdin(std::fs::File::open(path).map_err(failed)?);
    command.stdout(std::fs::File::create(&out).map_err(failed)?).stderr(Stdio::null());
    match run_for(&mut command, TIMEOUT * 2, &out).map_err(failed)? {
        Some(0) => Drawing::from_bytes(&std::fs::read(&out).map_err(failed)?).ok_or(Problem::TooComplex),
        Some(EXIT_CORRUPT) => Err(Problem::Corrupt),
        _ => Err(Problem::TooComplex),
    }
}

/// The drawing process: an SVG on standard input, `Drawing::to_bytes` on standard output.
pub fn run() -> ! {
    end_quietly_on_crash();
    std::thread::spawn(|| {
        let started = Instant::now();
        loop {
            if memory_in_use() > MAX_MEMORY || started.elapsed() > TIMEOUT {
                std::process::exit(EXIT_GAVE_UP);
            }
            std::thread::sleep(LIMIT_CHECK);
        }
    });
    let mut bytes = Vec::new();
    let is_read = std::io::stdin().read_to_end(&mut bytes).is_ok();
    // Its own thread for the larger stack.
    let work = std::thread::Builder::new().stack_size(STACK).spawn(move || draw_here(&bytes));
    let code = match work.map(|work| work.join()) {
        Ok(Ok(Ok(drawing))) if is_read && std::io::stdout().write_all(&drawing.to_bytes()).is_ok() => 0,
        Ok(Ok(Err(Problem::Corrupt))) => EXIT_CORRUPT,
        _ => EXIT_GAVE_UP,
    };
    std::process::exit(code);
}

/// Without this the system tells the user that cozzle crashed.
fn end_quietly_on_crash() {
    #[cfg(unix)]
    {
        extern "C" fn end(_: libc::c_int) {
            // SAFETY: `_exit` is allowed in a signal handler and does not return.
            unsafe { libc::_exit(EXIT_GAVE_UP) }
        }
        // SAFETY: `action` is plain data, and the handler makes one call that signal handlers may make. It
        // runs on the spare stack that Rust gives every thread, because the thread's own may be full.
        unsafe {
            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = end as extern "C" fn(libc::c_int) as usize;
            action.sa_flags = libc::SA_ONSTACK;
            for signal in [libc::SIGSEGV, libc::SIGBUS, libc::SIGABRT] {
                libc::sigaction(signal, &action, std::ptr::null_mut());
            }
        }
    }
    #[cfg(windows)]
    // SAFETY: sets a flag of this process.
    unsafe {
        use windows_sys::Win32::System::Diagnostics::Debug::{SEM_NOGPFAULTERRORBOX, SetErrorMode};
        SetErrorMode(SEM_NOGPFAULTERRORBOX);
    }
}

/// Memory of this process in bytes, without files it only maps (fonts).
#[cfg(target_os = "macos")]
fn memory_in_use() -> usize {
    // SAFETY: the call fills plain data of the kind its second argument names.
    unsafe {
        let mut info: libc::rusage_info_v4 = std::mem::zeroed();
        libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V4, (&raw mut info).cast());
        info.ri_phys_footprint as usize
    }
}

#[cfg(target_os = "linux")]
fn memory_in_use() -> usize {
    // Pages: total, resident, shared with files.
    let pages = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    let mut pages = pages.split(' ').skip(1).map(|n| n.parse::<usize>().unwrap_or(0));
    let own = pages.next().unwrap_or(0).saturating_sub(pages.next().unwrap_or(0));
    // SAFETY: reads a constant of the system.
    own * unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize
}

#[cfg(windows)]
fn memory_in_use() -> usize {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    // SAFETY: the call fills plain data of the size given with it.
    unsafe {
        let mut info: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        let size = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        K32GetProcessMemoryInfo(windows_sys::Win32::System::Threading::GetCurrentProcess(), &mut info, size);
        info.PagefileUsage
    }
}

fn draw_here(bytes: &[u8]) -> Result<Drawing, Problem> {
    use resvg::usvg::{Error, roxmltree::Error::NodesLimitReached};
    let tree = Tree::from_data(bytes, &Options::default(), &sealed_resolvers()).map_err(|e| match e {
        Error::ElementsLimitReached | Error::ParsingFailed(NodesLimitReached) => Problem::TooComplex,
        _ => Problem::Corrupt,
    })?;
    let (width, height) = (tree.size().width(), tree.size().height());
    let longest = width.max(height);
    let scale = (longest * OVERSAMPLE).clamp(SIDES.0, SIDES.1) / longest;
    let side = |length: f32| (length * scale).round().max(1.) as u32;
    let mut pixmap = Pixmap::new(side(width), side(height)).ok_or(Problem::TooComplex)?;
    resvg::render(&tree, Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let mut image = RgbaImage::new(pixmap.width(), pixmap.height());
    for (to, from) in image.pixels_mut().zip(pixmap.pixels()) {
        let color = from.demultiply();
        to.0 = [color.blue(), color.green(), color.red(), color.alpha()];
    }
    Ok(Drawing { frame: Frame::new(image), width: width.round(), height: height.round() })
}

/// Only what is embedded in the file gets loaded. Drawings embedded in it get the same rule.
fn sealed_resolvers() -> Resolvers<'static> {
    static FONTS: LazyLock<SystemFonts> = LazyLock::new(|| SystemFonts(FontdbResolver::new(|| system_fonts().clone())));
    Resolvers {
        image_href: ImageHrefResolver {
            resolve_string: Box::new(|_, _, _| None),
            resolve_data: ImageHrefResolver::default_data_resolver(),
        },
        font: &*FONTS,
    }
}

/// The computer's fonts, listed only when a drawing has text.
fn system_fonts() -> &'static Arc<fontdb::Database> {
    static SYSTEM: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
        let mut fonts = fontdb::Database::new();
        fonts.load_system_fonts();
        Arc::new(fonts)
    });
    &SYSTEM
}

/// The asked font, else a plain one, so text shows even where the asked and serif fonts are missing.
struct SystemFonts(FontdbResolver);

impl FontResolver for SystemFonts {
    fn select_font(&self, font: &Font) -> Option<FontKey> {
        self.0.select_font(font).or_else(plain_font)
    }

    fn select_fallback(&self, c: char, font: &Font, used: &[FontKey]) -> Option<FontKey> {
        self.0.select_fallback(c, font, used)
    }

    fn load(&self, key: FontKey) -> Option<FontData> {
        self.0.load(key)
    }
}

/// A sans-serif face, else any. `FontdbResolver` keys a face by its place in `faces()`.
fn plain_font() -> Option<FontKey> {
    let fonts = system_fonts();
    let plain = fontdb::Query { families: &[fontdb::Family::SansSerif], ..Default::default() };
    let place = |id| fonts.faces().position(|face| face.id == id);
    let found = fonts.query(&plain).and_then(place).or_else(|| (!fonts.is_empty()).then_some(0));
    found.map(|place| FontKey(place as u64))
}

#[cfg(test)]
mod tests {
    use super::{Drawing, draw_here};

    fn svg(body: &str) -> String {
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' \
             width='20' height='10'>{body}</svg>"
        )
    }

    fn drawn(text: &str) -> Drawing {
        draw_here(text.as_bytes()).unwrap_or_else(|problem| panic!("{problem:?}: {text:.300}"))
    }

    fn is_blank(drawing: &Drawing) -> bool {
        drawing.frame.buffer().pixels().all(|p| p[3] == 0)
    }

    fn base64(data: &[u8]) -> String {
        const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let groups = data.chunks(3).map(|three| {
            let bits = three.iter().fold(0, |bits, b| bits << 8 | usize::from(*b)) << (8 * (3 - three.len()));
            (0..4).map(|n| if n > three.len() { '=' } else { LETTERS[bits >> (18 - 6 * n) & 63] as char }).collect()
        });
        groups.collect::<Vec<String>>().concat()
    }

    fn red_png() -> Vec<u8> {
        let mut png = std::io::Cursor::new(Vec::new());
        let red = image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]));
        red.write_to(&mut png, image::ImageFormat::Png).expect("encodes");
        png.into_inner()
    }

    #[test]
    fn draws_shapes_text_and_embedded_pictures() {
        let drawing = drawn(&svg("<rect width='20' height='10' fill='#f00'/>"));
        assert_eq!((drawing.width, drawing.height), (20., 10.));
        assert_eq!(drawing.frame.buffer().get_pixel(500, 200).0, [0, 0, 255, 255], "blue comes first");
        assert!(!is_blank(&drawn(&svg("<text y='9' font-size='9'>Hi</text>"))));
        let data = base64(&red_png());
        let picture = format!("<image width='20' height='10' xlink:href='data:image/png;base64,{data}'/>");
        assert!(!is_blank(&drawn(&svg(&picture))));
        let inner = base64(svg("<rect width='9' height='9'/>").as_bytes());
        let nested = format!("<image width='9' height='9' href='data:image/svg+xml;base64,{inner}'/>");
        assert!(!is_blank(&drawn(&svg(&nested))));
    }

    #[test]
    fn a_drawing_survives_the_way_between_processes() {
        let drawing = drawn(&svg("<rect width='20' height='10' fill='#f00'/>"));
        let copy = Drawing::from_bytes(&drawing.to_bytes()).expect("the same form");
        assert_eq!((copy.width, copy.height), (20., 10.));
        assert_eq!(copy.frame.buffer(), drawing.frame.buffer());
        assert!(Drawing::from_bytes(b"short").is_none());
    }

    /// Every way to name a file, aimed at a real picture and at a pipe: opening the pipe would wait
    /// forever, and the picture would show.
    #[cfg(unix)]
    #[test]
    fn a_hostile_drawing_opens_no_file() {
        let dir = std::env::temp_dir().join(format!("cozzle-svg-{}", crate::ipc::token()));
        std::fs::create_dir(&dir).expect("temp dir is writable");
        let (picture, pipe) = (dir.join("red.png"), dir.join("pipe.png"));
        std::fs::write(&picture, red_png()).expect("temp dir is writable");
        let made = std::process::Command::new("mkfifo").arg(&pipe).status().expect("mkfifo runs");
        assert!(made.success());
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port");
        listener.set_nonblocking(true).expect("a listener");
        let site = format!("http://{}/a.png", listener.local_addr().expect("an address"));
        let mut targets = vec![site, r"\\127.0.0.1\share\a.png".to_owned()];
        for path in [&picture, &pipe] {
            let path = path.to_string_lossy();
            let up = "../".repeat(40);
            targets.extend([path.to_string(), format!("file://{path}"), format!("#/{up}{path}"), format!("{up}{path}")]);
        }
        for target in targets {
            let hidden: String = target.chars().map(|c| format!("&#{};", c as u32)).collect();
            let inner = base64(svg(&format!("<image width='20' height='10' href='{target}'/>")).as_bytes());
            let bodies = [
                format!("<image width='20' height='10' href='data:image/svg+xml;base64,{inner}'/>"),
                format!("<image width='20' height='10' href='{target}'/>"),
                format!("<image width='20' height='10' xlink:href='{target}'/>"),
                format!("<image width='20' height='10' href='{hidden}'/>"),
                "<image width='20' height='10' href='&e;'/>".to_owned(),
                format!("<filter id='f'><feImage href='{target}'/></filter><rect width='9' height='9' filter='url(#f)'/>"),
                format!("<style>@import url({target}); rect {{ fill: url({target}) none }}</style><rect width='9' height='9'/>"),
                format!("<use href='{target}#a'/><script href='{target}'/><foreignObject><img src='{target}'/></foreignObject>"),
            ];
            for body in bodies {
                let entity = format!("<!DOCTYPE svg SYSTEM '{target}' [<!ENTITY e '{target}'><!ENTITY x SYSTEM '{target}'>]>");
                let text = format!("{entity}{}", svg(&body));
                let (done, result) = std::sync::mpsc::channel();
                std::thread::spawn(move || done.send(draw_here(text.as_bytes())));
                let result = result.recv_timeout(std::time::Duration::from_secs(60)).expect("opened the pipe");
                let is_red = |d: Drawing| d.frame.buffer().pixels().any(|p| p[2] > 0);
                assert!(!result.is_ok_and(is_red), "{body}");
            }
        }
        assert!(listener.accept().is_err(), "connected");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The plain font's key must load that face, or text without its fonts shows in a wrong one.
    #[test]
    fn the_plain_font_loads_the_face_it_names() {
        let Some(key) = super::plain_font() else { return };
        let fonts = super::system_fonts();
        let face = fonts.faces().nth(key.0 as usize).expect("a key names a listed face").id;
        let loaded = super::sealed_resolvers().font.load(key).expect("the face loads");
        let expected = fonts.with_face_data(face, |data, index| (data.to_vec(), index)).expect("the face reads");
        assert_eq!((loaded.as_bytes().to_vec(), loaded.index), expected);
    }

    proptest::proptest! {
        #[test]
        fn any_text_is_safe(text in "[ -~]{0,200}") {
            let _ = draw_here(svg(&text).as_bytes());
        }
    }
}
