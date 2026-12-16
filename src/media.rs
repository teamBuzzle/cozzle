//! Image files for viewer tabs (`media_view.rs`): which files are images, decoding them within memory
//! limits, and the details shown under them. Files are outside input, and `load` does slow work, so
//! call it off the UI thread.

use std::io::Cursor;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::RenderImage;
use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
use image::{AnimationDecoder as _, DynamicImage, Frame, ImageDecoder, ImageFormat, ImageReader, Limits};

use crate::i18n::tr;
use crate::media_meta::{self as meta, Fields};

const IMAGES: [&str; 12] =
    ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "ico", "tif", "tiff", "heic", "avif"];

/// What the system's web view may play. It answers for each file.
const VIDEOS: [&str; 4] = ["mp4", "m4v", "mov", "webm"];

/// Bigger files are not read into memory.
const MAX_FILE: u64 = 256 * 1024 * 1024;
/// Memory one decoded picture, or all frames of an animation, may take.
const MAX_DECODED: u64 = 512 * 1024 * 1024;
/// What a frame takes beside its pixels, so a million tiny frames count too.
const FRAME_COST: u64 = 1024;
/// Longest side a file may claim.
const MAX_SIDE: u32 = 65_535;
/// Longest side handed to the graphics card. Larger pictures are drawn from a reduced copy.
// ponytail: zooming past this copy looks soft; draw tiles if people inspect pictures over 8192 px.
const MAX_TEXTURE: u32 = 8192;
/// How long the system's converter may work on one HEIC or AVIF file.
const CONVERT_TIMEOUT: Duration = Duration::from_secs(20);

pub fn extension(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// Whether the file opens in a viewer tab.
pub fn is_media(path: &Path) -> bool {
    IMAGES.contains(&extension(path).as_str()) || is_video(path)
}

pub fn is_video(path: &Path) -> bool {
    VIDEOS.contains(&extension(path).as_str())
}

/// Whether the viewer offers the file's text too.
pub fn is_svg(path: &Path) -> bool {
    extension(path) == "svg"
}

/// Why a file has no picture.
#[derive(Clone, Debug, PartialEq)]
pub enum Problem {
    Empty,
    Corrupt,
    /// This computer has no decoder for the format.
    Unsupported,
    TooLarge,
    /// An SVG that takes too much time or memory.
    TooComplex,
    Read(String),
}

impl Problem {
    pub fn text(&self) -> String {
        match self {
            Self::Empty => tr("media.problem.empty").into(),
            Self::Corrupt => tr("media.problem.corrupt").into(),
            Self::Unsupported => tr("media.problem.unsupported").into(),
            Self::TooLarge => tr("media.problem.too_large").into(),
            Self::TooComplex => tr("media.problem.too_complex").into(),
            Self::Read(reason) => reason.clone(),
        }
    }
}

impl From<image::ImageError> for Problem {
    fn from(error: image::ImageError) -> Self {
        match error {
            image::ImageError::Limits(_) => Self::TooLarge,
            image::ImageError::Unsupported(_) => Self::Unsupported,
            _ => Self::Corrupt,
        }
    }
}

#[derive(Clone)]
pub struct Picture {
    pub image: Arc<RenderImage>,
    /// The size people know the picture by, not that of a reduced or enlarged copy.
    pub width: f32,
    pub height: f32,
    pub is_transparent: bool,
}

pub struct Loaded {
    pub details: Fields,
    pub picture: Result<Picture, Problem>,
}

pub fn load(path: &Path) -> Loaded {
    let mut details: Fields = vec![("format", extension(path).to_uppercase())];
    let picture = read(path, &mut details).and_then(|bytes| {
        if is_svg(path) { draw_svg(path, &mut details) } else { decode(path, bytes, &mut details) }
    });
    sort(&mut details);
    Loaded { details, picture }
}

/// `cozzle media info <file>`, for files inside the workspace at `root`.
pub fn command(words: &[String], root: &Path) -> Result<serde_json::Value, String> {
    let [action, file] = words else { return Err("media info <file>".into()) };
    if action != "info" {
        return Err("media info <file>".into());
    }
    let path = dunce::canonicalize(file).map_err(|e| format!("{file}: {e}"))?;
    let root = dunce::canonicalize(root).map_err(|e| e.to_string())?;
    if !path.starts_with(&root) {
        return Err(format!("{file} is outside this workspace"));
    }
    if !is_media(&path) {
        return Err(format!("{file} is not an image or video file cozzle can show"));
    }
    let (details, problem) = if is_video(&path) {
        let (details, read) = load_video(&path);
        (details, read.err())
    } else {
        let loaded = load(&path);
        (loaded.details, loaded.picture.err())
    };
    let mut out = serde_json::Map::new();
    out.insert("file".into(), path.to_string_lossy().into());
    out.extend(details.into_iter().map(|(name, value)| (name.to_owned(), value.into())));
    if let Some(problem) = problem {
        out.insert("problem".into(), problem.text().into());
    }
    Ok(out.into())
}

/// Facts first, then what describes the picture, then how it was taken.
const ORDER: [&str; 20] = [
    "format", "dimensions", "duration", "size", "modified", "title", "description", "author", "copyright", "keywords", "date_taken",
    "location", "camera", "lens", "exposure", "codec", "frame_rate", "bit_rate", "color", "profile",
];

/// The facts of a video file, and why it cannot be played if its headers already tell.
pub fn load_video(path: &Path) -> (Fields, Result<(), Problem>) {
    let mut details: Fields = vec![("format", extension(path).to_uppercase())];
    let read = stat(path, &mut details).and_then(|length| {
        let mut file = std::fs::File::open(path).map_err(failed)?;
        details.extend(crate::media_video::read(&mut file, length).ok_or(Problem::Corrupt)?);
        Ok(())
    });
    sort(&mut details);
    (details, read)
}

fn sort(details: &mut Fields) {
    details.sort_by_key(|(name, _)| ORDER.iter().position(|o| o == name));
}

pub fn failed(error: std::io::Error) -> Problem {
    Problem::Read(crate::workspace::io_reason(&error))
}

/// Adds the facts every file has and tells its length.
fn stat(path: &Path, details: &mut Fields) -> Result<u64, Problem> {
    let info = std::fs::metadata(path).map_err(failed)?;
    details.push(("size", bytes_text(info.len())));
    details.extend(info.modified().ok().and_then(local_time).map(|t| ("modified", t)));
    if info.len() == 0 { Err(Problem::Empty) } else { Ok(info.len()) }
}

fn read(path: &Path, details: &mut Fields) -> Result<Vec<u8>, Problem> {
    match stat(path, details)? {
        n if n > MAX_FILE => Err(Problem::TooLarge),
        _ => std::fs::read(path).map_err(failed),
    }
}

pub fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODED);
    limits
}

fn decode(path: &Path, mut bytes: Vec<u8>, details: &mut Fields) -> Result<Picture, Problem> {
    let format = match image::guess_format(&bytes) {
        Ok(ImageFormat::Avif) => None,
        Ok(format) => Some(format),
        Err(_) if bytes.get(4..8) == Some(b"ftyp") => None,
        Err(_) => return Err(Problem::Corrupt),
    };
    // The content decides, so a JPEG named .png says JPEG.
    let name = match format.map(|f| f.extensions_str().first().copied().unwrap_or_default()) {
        Some("jpg") => "JPEG".to_owned(),
        Some(name) => name.to_uppercase(),
        None if matches!(bytes.get(8..12), Some(b"avif" | b"avis")) => "AVIF".to_owned(),
        None => "HEIC".to_owned(),
    };
    let set_name = |details: &mut Fields| {
        details.retain(|(n, _)| *n != "format");
        details.push(("format", name.clone()));
    };
    set_name(details);
    let Some(format) = format else {
        let picture = decode(path, system_png(path, &bytes)?, details);
        set_name(details);
        return picture;
    };
    if format == ImageFormat::Ico {
        bytes = icon_picture(bytes).ok_or(Problem::Corrupt)?;
        if bytes.starts_with(PNG) {
            let picture = decode(path, bytes, details);
            set_name(details);
            return picture;
        }
    }
    let mut reader = ImageReader::with_format(Cursor::new(&bytes), format);
    reader.limits(limits());
    let mut decoder = reader.into_decoder()?;
    let color = decoder.original_color_type();
    let (width, height) = decoder.dimensions();
    describe(&mut decoder, format, &bytes, details);
    let orientation = decoder.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let turned = orientation.to_exif() >= 5;
    let (width, height) = if turned { (height, width) } else { (width, height) };
    details.push(("dimensions", format!("{width} × {height}")));
    details.push(("color", color_text(color)));
    if decoder.total_bytes().max(u64::from(width) * u64::from(height) * 4) > MAX_DECODED {
        return Err(Problem::TooLarge);
    }
    let frames = match animation(format, &bytes, MAX_DECODED) {
        Some(frames) if frames.len() > 1 => frames,
        _ => {
            let mut still = DynamicImage::from_decoder(decoder)?;
            still.apply_orientation(orientation);
            vec![Frame::new(reduced(still).into_rgba8())]
        }
    };
    let is_transparent = frames.iter().any(|f| f.buffer().pixels().any(|p| p[3] < 255));
    let frames: Vec<Frame> = frames.into_iter().map(to_bgra).collect();
    Ok(Picture { image: Arc::new(RenderImage::new(frames)), width: width as f32, height: height as f32, is_transparent })
}

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The best picture of an icon: a PNG file, or an icon with that one picture. The icon decoder reads
/// an embedded PNG with no limit on memory, so it must never see one.
fn icon_picture(mut bytes: Vec<u8>) -> Option<Vec<u8>> {
    const HEAD: usize = 6;
    const ENTRY: usize = 16;
    let count = usize::from(u16::from_le_bytes([*bytes.get(4)?, *bytes.get(5)?]));
    let entries = bytes.get(HEAD..HEAD + count * ENTRY)?.as_chunks::<ENTRY>().0;
    let side = |n: u8| if n == 0 { 256 } else { u32::from(n) };
    let best = *entries.iter().max_by_key(|e| (u16::from_le_bytes([e[6], e[7]]), side(e[0]) * side(e[1])))?;
    let start = u32::from_le_bytes([best[12], best[13], best[14], best[15]]) as usize;
    // Inside the list of pictures, the change below could turn other data into a PNG.
    let picture = bytes.get(start..).filter(|_| start >= HEAD + count * ENTRY)?;
    if picture.starts_with(PNG) {
        return Some(picture.to_vec());
    }
    bytes[4..HEAD].copy_from_slice(&[1, 0]);
    bytes[HEAD..HEAD + ENTRY].copy_from_slice(&best);
    Some(bytes)
}

fn reduced(image: DynamicImage) -> DynamicImage {
    if image.width().max(image.height()) <= MAX_TEXTURE { image } else { image.thumbnail(MAX_TEXTURE, MAX_TEXTURE) }
}

/// The renderer takes blue first.
fn to_bgra(frame: Frame) -> Frame {
    let delay = frame.delay();
    let mut buffer = frame.into_buffer();
    for pixel in buffer.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Frame::from_parts(buffer, 0, 0, delay)
}

/// The frames of an animated file, as many as fit in `room` bytes. A broken frame ends the animation.
fn animation(format: ImageFormat, bytes: &[u8], room: u64) -> Option<Vec<Frame>> {
    let data = Cursor::new(bytes);
    let frames = match format {
        ImageFormat::Gif => {
            let mut decoder = GifDecoder::new(data).ok()?;
            decoder.set_limits(limits()).ok()?;
            decoder.into_frames()
        }
        ImageFormat::WebP => {
            let decoder = WebPDecoder::new(data).ok()?;
            decoder.has_animation().then(|| decoder.into_frames())?
        }
        ImageFormat::Png => {
            let decoder = PngDecoder::with_limits(data, limits()).ok()?;
            decoder.is_apng().ok()?.then(|| decoder.apng().ok())??.into_frames()
        }
        _ => return None,
    };
    let mut used = 0;
    let mut kept = Vec::new();
    for frame in frames.map_while(Result::ok) {
        let (width, height) = frame.buffer().dimensions();
        used += u64::from(width) * u64::from(height) * 4 + FRAME_COST;
        if used > room || width.max(height) > MAX_TEXTURE {
            break;
        }
        kept.push(frame);
    }
    Some(kept)
}

fn describe(decoder: &mut impl ImageDecoder, format: ImageFormat, bytes: &[u8], details: &mut Fields) {
    // A TIFF file is itself the structure EXIF uses, and its decoder refuses to read the others.
    let (exif, xmp, profile) = if format == ImageFormat::Tiff {
        let tag = |tag| meta::tiff_tag(bytes, tag).map(<[u8]>::to_vec);
        (Some(bytes.to_vec()), tag(0x02bc), tag(0x8773))
    } else {
        let exif = decoder.exif_metadata().ok().flatten();
        (exif, decoder.xmp_metadata().ok().flatten(), decoder.icc_profile().ok().flatten())
    };
    if let Some(xmp) = xmp {
        meta::merge(details, meta::xmp(&xmp));
    }
    if let Some(exif) = exif {
        meta::merge(details, meta::exif(&exif));
    }
    details.extend(profile.as_deref().and_then(meta::profile_name).map(|name| ("profile", name)));
}

fn color_text(color: image::ExtendedColorType) -> String {
    let channels = color.channel_count();
    let bits = color.bits_per_pixel() / u16::from(channels.max(1));
    let kind = match channels {
        1 => tr("media.color.gray"),
        2 => tr("media.color.gray_alpha"),
        4 if color == image::ExtendedColorType::Cmyk8 => "CMYK",
        4 => "RGBA",
        _ => "RGB",
    };
    format!("{kind}, {bits}-bit")
}

fn draw_svg(path: &Path, details: &mut Fields) -> Result<Picture, Problem> {
    let drawing = crate::media_svg::draw(path)?;
    let (width, height) = (drawing.width, drawing.height);
    details.push(("dimensions", format!("{width} × {height}")));
    Ok(Picture { image: Arc::new(RenderImage::new([drawing.frame])), width, height, is_transparent: true })
}

/// A HEIC or AVIF file as PNG, made by the system's own converter in its own process. Systems without
/// one answer `Unsupported`.
fn system_png(path: &Path, bytes: &[u8]) -> Result<Vec<u8>, Problem> {
    let pixels = claimed_pixels(bytes).ok_or(Problem::Corrupt)?;
    if pixels.saturating_mul(4) > MAX_DECODED {
        return Err(Problem::TooLarge);
    }
    let (tool, is_mac) = match std::env::consts::OS {
        "macos" => ("/usr/bin/sips", true),
        "linux" => ("/usr/bin/gdk-pixbuf-thumbnailer", false),
        _ => return Err(Problem::Unsupported),
    };
    // The converter gets a copy of the bytes checked above, under a name that cannot be an option.
    let dir = PrivateDir::new().map_err(failed)?;
    let (from, to) = (dir.0.join(format!("in.{}", extension(path))), dir.0.join("out.png"));
    std::fs::write(&from, bytes).map_err(failed)?;
    let mut command = crate::background::command(tool);
    if is_mac {
        command.args(["-s", "format", "png"]).arg(&from).arg("--out").arg(&to);
    } else {
        command.args(["-s", &MAX_TEXTURE.to_string()]).arg(&from).arg(&to);
    }
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if !matches!(run_for(&mut command, CONVERT_TIMEOUT, &to), Ok(Some(0))) {
        return Err(Problem::Unsupported);
    }
    match std::fs::metadata(&to).map(|m| m.len()) {
        Ok(1..=MAX_FILE) => std::fs::read(&to).map_err(|_| Problem::Unsupported),
        _ => Err(Problem::Unsupported),
    }
}

/// A folder only this user can open, gone when dropped.
pub struct PrivateDir(pub std::path::PathBuf);

impl PrivateDir {
    pub fn new() -> std::io::Result<Self> {
        let path = std::env::temp_dir().join(format!("cozzle-image-{}", crate::ipc::token()));
        #[allow(unused_mut)]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for PrivateDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Pixels of the largest picture a HEIC or AVIF file claims: the `ispe` boxes in its `meta` box. None
/// when it claims none.
fn claimed_pixels(bytes: &[u8]) -> Option<u64> {
    let number = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?));
    let mut at = 0;
    let meta = loop {
        let size = match number(at)? {
            0 => bytes.len() - at,
            1 => usize::try_from(u64::from(number(at + 8)?) << 32 | u64::from(number(at + 12)?)).ok()?,
            size => size as usize,
        };
        let end = at.checked_add(size).filter(|end| size >= 8 && *end <= bytes.len())?;
        if &bytes[at + 4..at + 8] == b"meta" {
            break at..end;
        }
        at = end;
    };
    // Found by name, so one in a place this code does not know counts too.
    let sizes = meta.clone().filter(|at| bytes[*at..meta.end].starts_with(b"ispe"));
    sizes.filter_map(|at| Some(u64::from(number(at + 8)?) * u64::from(number(at + 12)?))).max().filter(|n| *n > 0)
}

/// Runs a converter that writes to `out` and tells its exit code. One that takes too long or writes too
/// much is stopped and has none. An error means that it did not start.
pub fn run_for(command: &mut Command, limit: Duration, out: &Path) -> std::io::Result<Option<i32>> {
    let mut child = command.spawn()?;
    let started = Instant::now();
    let is_too_big = || std::fs::metadata(out).is_ok_and(|m| m.len() > MAX_FILE);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.code()),
            Ok(None) if started.elapsed() < limit && !is_too_big() => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Ok(None);
            }
        }
    }
}

pub fn bytes_text(bytes: u64) -> String {
    let units = ["KB", "MB", "GB"];
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1000.;
    let mut unit = 0;
    while value >= 999.95 && unit + 1 < units.len() {
        value /= 1000.;
        unit += 1;
    }
    format!("{value:.1} {}", units[unit])
}

/// `2026-12-16 09:30` on this computer's clock.
#[cfg(unix)]
fn local_time(time: SystemTime) -> Option<String> {
    let seconds = time.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs() as libc::time_t;
    // SAFETY: `tm` is plain data that `localtime_r` fills; both pointers live for the call.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&seconds, &mut tm).is_null() {
            return None;
        }
        tm
    };
    let (year, month) = (tm.tm_year + 1900, tm.tm_mon + 1);
    Some(format!("{year}-{month:02}-{:02} {:02}:{:02}", tm.tm_mday, tm.tm_hour, tm.tm_min))
}

#[cfg(windows)]
fn local_time(time: SystemTime) -> Option<String> {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    /// Seconds between 1601 (FILETIME) and 1970.
    const EPOCH_GAP: u64 = 11_644_473_600;
    let ticks = (time.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_secs() + EPOCH_GAP) * 10_000_000;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    // SAFETY: the structs are plain data that the calls fill; every pointer lives for its call.
    let local = unsafe {
        let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = std::mem::zeroed();
        if FileTimeToSystemTime(&file, &mut utc) == 0
            || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0
        {
            return None;
        }
        local
    };
    Some(format!("{}-{:02}-{:02} {:02}:{:02}", local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use image::{ColorType, ImageEncoder as _, Rgba, RgbaImage};

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("cozzle-media-{}", crate::ipc::token()));
            std::fs::create_dir_all(&dir).expect("temp dir is writable");
            Self(dir)
        }

        fn load(&self, name: &str, bytes: &[u8]) -> Loaded {
            let path = self.0.join(name);
            std::fs::write(&path, bytes).expect("temp dir is writable");
            load(&path)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn field<'a>(loaded: &'a Loaded, name: &str) -> Option<&'a str> {
        loaded.details.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
    }

    fn encoded(format: ImageFormat, width: u32, height: u32) -> Vec<u8> {
        let picture = DynamicImage::from(RgbaImage::from_pixel(width, height, Rgba([200, 40, 10, 255])));
        let picture = if format == ImageFormat::Jpeg { DynamicImage::from(picture.into_rgb8()) } else { picture };
        let mut out = Cursor::new(Vec::new());
        picture.write_to(&mut out, format).expect("a small picture encodes");
        out.into_inner()
    }

    #[test]
    fn common_formats_decode_with_their_facts() {
        let dir = Folder::new();
        for (name, format) in [
            ("a.png", ImageFormat::Png),
            ("a.JPG", ImageFormat::Jpeg),
            ("a.gif", ImageFormat::Gif),
            ("a.webp", ImageFormat::WebP),
            ("a.bmp", ImageFormat::Bmp),
            ("a.ico", ImageFormat::Ico),
            ("a.tiff", ImageFormat::Tiff),
        ] {
            let loaded = dir.load(name, &encoded(format, 40, 20));
            let picture = loaded.picture.as_ref().unwrap_or_else(|e| panic!("{name}: {e:?}"));
            assert_eq!((picture.width, picture.height), (40., 20.), "{name}");
            assert!(!picture.is_transparent, "{name}");
            assert_eq!(field(&loaded, "dimensions"), Some("40 × 20"), "{name}");
            assert!(field(&loaded, "size").is_some() && field(&loaded, "modified").is_some(), "{name}");
            // Blue first, as the renderer reads it.
            let first = &picture.image.as_bytes(0).expect("one frame")[..3];
            assert!(first[0] < 60 && first[2] > 150, "{name}: {first:?}");
        }
    }

    #[test]
    fn the_content_names_the_format() {
        let loaded = Folder::new().load("photo.png", &encoded(ImageFormat::Jpeg, 4, 4));
        assert_eq!(field(&loaded, "format"), Some("JPEG"));
        assert!(loaded.picture.is_ok());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_photo_the_system_converts_keeps_its_format_name() {
        let dir = Folder::new();
        let (from, to) = (dir.0.join("a.png"), dir.0.join("photo.jpg"));
        std::fs::write(&from, encoded(ImageFormat::Png, 64, 48)).expect("temp dir is writable");
        let made = Command::new("/usr/bin/sips").args(["-s", "format", "heic"]).arg(&from).arg("--out").arg(&to).output();
        if made.is_ok_and(|m| m.status.success()) {
            let loaded = load(&to);
            assert_eq!((field(&loaded, "format"), field(&loaded, "dimensions")), (Some("HEIC"), Some("64 × 48")));
        }
    }

    #[test]
    fn an_animation_keeps_its_frames() {
        let mut out = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut out);
            for shade in [0, 120, 240] {
                encoder.encode_frame(Frame::new(RgbaImage::from_pixel(8, 8, Rgba([shade, 0, 0, 255])))).expect("encodes");
            }
        }
        let picture = Folder::new().load("a.gif", &out).picture.expect("decodes");
        assert_eq!(picture.image.frame_count(), 3);
    }

    #[test]
    fn exif_is_read_and_turns_the_picture() {
        let mut out = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut out);
        encoder.set_exif_metadata(crate::media_meta::tests::sample_exif()).expect("JPEG holds EXIF");
        encoder.write_image(&[90; 40 * 20 * 3], 40, 20, ColorType::Rgb8.into()).expect("encodes");
        let dir = Folder::new();
        let loaded = dir.load("a.jpg", &out);
        assert_eq!(field(&loaded, "camera"), Some("Example Camera One"));
        assert_eq!(field(&loaded, "location"), Some("37.56650, 126.97800"));

        // One entry: orientation 6, a quarter turn.
        let turned = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        let mut out = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut out);
        encoder.set_exif_metadata(turned).expect("JPEG holds EXIF");
        encoder.write_image(&[90; 40 * 20 * 3], 40, 20, ColorType::Rgb8.into()).expect("encodes");
        assert_eq!(field(&dir.load("b.jpg", &out), "dimensions"), Some("20 × 40"));
    }

    #[test]
    fn files_without_a_picture_say_why() {
        let dir = Folder::new();
        assert_eq!(dir.load("a.png", b"").picture.err(), Some(Problem::Empty));
        assert_eq!(dir.load("b.png", b"not a picture").picture.err(), Some(Problem::Corrupt));
        let png = encoded(ImageFormat::Png, 64, 64);
        assert_eq!(dir.load("c.png", &png[..40]).picture.err(), Some(Problem::Corrupt));
        assert_eq!(dir.load("d.svg", b"<svg").picture.err(), Some(Problem::Corrupt));
        assert!(matches!(load(&dir.0.join("gone.png")).picture, Err(Problem::Read(_))));
        let broken = dir.load("e.heic", b"\0\0\0\x18ftypheic\0\0\0\0mif1heic");
        assert_eq!(broken.picture.err(), Some(Problem::Corrupt));
    }

    #[test]
    fn huge_claims_are_refused_before_memory_is_taken() {
        let dir = Folder::new();
        // A BMP header that claims 60000 x 60000 with no pixels behind it.
        let mut bmp = encoded(ImageFormat::Bmp, 1, 1);
        bmp[18..22].copy_from_slice(&60_000u32.to_le_bytes());
        bmp[22..26].copy_from_slice(&60_000u32.to_le_bytes());
        let loaded = dir.load("a.bmp", &bmp);
        assert_eq!(loaded.picture.err(), Some(Problem::TooLarge));
        // The size sits behind more than 1 MB of picture data.
        let heic = |size: &[u8]| {
            let mut file = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic".to_vec();
            file.extend(2_000_008u32.to_be_bytes());
            file.extend(b"mdat");
            file.resize(file.len() + 2_000_000, 0);
            file.extend((size.len() as u32 + 8).to_be_bytes());
            file.extend(b"meta");
            file.extend(size);
            file
        };
        let claim = |side: u32| [&b"\0\0\0\x14ispe\0\0\0\0"[..], &side.to_be_bytes(), &side.to_be_bytes()].concat();
        assert_eq!(dir.load("b.heic", &heic(&claim(u32::MAX))).picture.err(), Some(Problem::TooLarge));
        assert_eq!(dir.load("c.heic", &heic(&claim(30_000))).picture.err(), Some(Problem::TooLarge));
        for silent in [heic(b""), heic(&claim(0)), heic(b"\0\0\0\x14ispe")] {
            assert_eq!(dir.load("d.heic", &silent).picture.err(), Some(Problem::Corrupt));
        }
    }

    #[test]
    fn animations_stop_at_the_memory_limit() {
        // Frames of one pixel on a huge canvas, each decoded to the whole canvas.
        let mut gif = b"GIF89a\0\x20\0\x20\x80\0\0\0\0\0\xff\xff\xff".to_vec();
        for _ in 0..40 {
            gif.extend(b"\x2c\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0");
        }
        gif.push(0x3b);
        let picture = Folder::new().load("a.gif", &gif).picture;
        assert!(picture.is_ok_and(|p| p.image.frame_count() == 1), "two do not fit");
        // The same on a canvas of 512 x 512: 1 MB a frame.
        gif[6..10].copy_from_slice(&[0, 2, 0, 2]);
        assert_eq!(animation(ImageFormat::Gif, &gif, 3_500_000).map(|f| f.len()), Some(3));
        assert_eq!(animation(ImageFormat::Gif, &gif, MAX_DECODED).map(|f| f.len()), Some(40));
    }

    #[test]
    fn a_converter_that_hangs_or_floods_is_stopped() {
        if cfg!(unix) {
            let nowhere = std::env::temp_dir().join("cozzle-no-such-file");
            assert_eq!(run_for(Command::new("/bin/sleep").arg("30"), Duration::from_millis(100), &nowhere).expect("starts"), None);
            let dir = PrivateDir::new().expect("temp dir is writable");
            let big = dir.0.join("out.png");
            let file = std::fs::File::create(&big).expect("temp dir is writable");
            file.set_len(MAX_FILE + 1).expect("a sparse file");
            let started = Instant::now();
            assert_eq!(run_for(Command::new("/bin/sleep").arg("30"), Duration::from_secs(20), &big).expect("starts"), None);
            assert!(started.elapsed() < Duration::from_secs(10));
            assert!(run_for(&mut Command::new(&nowhere), Duration::from_secs(1), &big).is_err());
        }
    }

    #[test]
    fn cut_or_damaged_files_never_panic() {
        let dir = Folder::new();
        for format in [ImageFormat::Png, ImageFormat::Gif, ImageFormat::WebP, ImageFormat::Ico, ImageFormat::Tiff] {
            let whole = encoded(format, 9, 7);
            for at in (0..whole.len()).step_by(5) {
                let mut bad = whole.clone();
                bad[at] ^= 0xff;
                let _ = dir.load("a.png", &whole[..at]);
                let _ = dir.load("a.png", &bad);
            }
        }
    }

    #[test]
    fn an_svg_is_drawn_at_its_own_size_without_outside_files() {
        let dir = Folder::new();
        let outside = dir.0.join("red.png");
        std::fs::write(&outside, encoded(ImageFormat::Png, 10, 10)).expect("temp dir is writable");
        let svg = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='20'><script>alert(1)</script>\
             <image href='{}' width='10' height='20' preserveAspectRatio='none'/></svg>",
            outside.display()
        );
        let picture = dir.load("a.svg", svg.as_bytes()).picture.expect("draws");
        assert_eq!((picture.width, picture.height), (10., 20.));
        assert!(picture.image.as_bytes(0).expect("one frame").iter().all(|b| *b == 0), "nothing from red.png");
    }

    #[test]
    fn a_small_file_cannot_unpack_into_endless_memory() {
        // Honest headers with almost no data behind them: 60000 x 60000 in a file of a few bytes.
        let dir = Folder::new();
        let mut png = encoded(ImageFormat::Png, 1, 1);
        png[16..20].copy_from_slice(&60_000u32.to_be_bytes());
        png[20..24].copy_from_slice(&60_000u32.to_be_bytes());
        let check = crc(&png[12..29]).to_be_bytes();
        png[29..33].copy_from_slice(&check);
        let loaded = dir.load("a.png", &png);
        assert_eq!(loaded.picture.err(), Some(Problem::TooLarge));
        let mut gif = encoded(ImageFormat::Gif, 1, 1);
        gif[6..10].copy_from_slice(&[0xff; 4]);
        assert_eq!(dir.load("a.gif", &gif).picture.err(), Some(Problem::TooLarge));
    }

    /// An icon whose list names the size, depth and place of each picture.
    fn icon(pictures: &[(u8, u16, &[u8])]) -> Vec<u8> {
        let mut head = [&[0, 0, 1, 0][..], &(pictures.len() as u16).to_le_bytes()].concat();
        let mut data: Vec<u8> = Vec::new();
        for (side, depth, picture) in pictures {
            let start = 6 + pictures.len() * 16 + data.len();
            head.extend([*side, *side, 0, 0, 1, 0]);
            head.extend(depth.to_le_bytes());
            head.extend((picture.len() as u32).to_le_bytes());
            head.extend((start as u32).to_le_bytes());
            data.extend(*picture);
        }
        head.extend(data);
        head
    }

    #[test]
    fn a_png_in_an_icon_has_the_limits_of_a_png() {
        // A color profile of zeros: each 13 bytes unpack to 2064. 4 MB, so the test stays fast.
        const UNPACKED: u64 = 4 * 1024 * 1024;
        let repeats = UNPACKED as usize / 2064 + 1;
        let length = 1 + repeats * 2064;
        // One zero, then "copy 258 bytes from one byte back" in the fixed code (RFC 1951), 13 bits each.
        let mut bits = vec![true, true, false];
        bits.extend([false, false, true, true, false, false, false, false]);
        for _ in 0..repeats * 8 {
            bits.extend([true, true, false, false, false, true, false, true, false, false, false, false, false]);
        }
        bits.extend([false; 7]);
        let pack = |bits: &[bool]| bits.iter().rev().fold(0, |byte, bit| byte << 1 | u8::from(*bit));
        let mut profile = b"a\0\0\x78\x01".to_vec();
        profile.extend(bits.chunks(8).map(pack));
        profile.extend((((length % 65521) as u32) << 16 | 1).to_be_bytes());
        let mut chunk = (profile.len() as u32).to_be_bytes().to_vec();
        chunk.extend(b"iCCP");
        chunk.extend(&profile);
        chunk.extend(crc(&chunk[4..]).to_be_bytes());
        let mut bomb = encoded(ImageFormat::Png, 16, 16);
        bomb.splice(33..33, chunk);

        let profile_of = |limits| PngDecoder::with_limits(Cursor::new(&bomb), limits).ok()?.icc_profile().ok()?;
        assert!(profile_of(Limits::no_limits()).is_some_and(|p| p.len() > UNPACKED as usize), "it unpacks");
        let mut less = limits();
        less.max_alloc = Some(UNPACKED);
        assert_eq!(profile_of(less), None, "the limit covers the profile");

        let small = encoded(ImageFormat::Png, 8, 8);
        let file = icon(&[(8, 32, &small), (16, 32, &bomb)]);
        assert_eq!(icon_picture(file.clone()).as_deref(), Some(&bomb[..]), "read as a PNG");
        let loaded = Folder::new().load("a.ico", &file);
        assert!(loaded.picture.is_ok_and(|p| p.width == 16.));
        assert!(loaded.details.contains(&("format", "ICO".into())));

        // The icon decoder gets a list of one, so it cannot choose the PNG by itself.
        let plain = icon(&[(16, 8, &bomb), (16, 32, b"(\0\0\0 a bitmap")]);
        let left = icon_picture(plain).expect("an icon");
        assert_eq!((left[4], left[6 + 6]), (1, 32));
        // A picture inside the list: copying the entry must not make a PNG of it.
        let mut inside = icon(&[(16, 8, b"-"), (1, 1, b"-")]);
        inside[22..30].copy_from_slice(PNG);
        inside[34..38].copy_from_slice(&6u32.to_le_bytes());
        assert_eq!(icon_picture(inside), None);
        assert_eq!(icon_picture(b"\0\0\x01\0\x05\0".to_vec()), None);
    }

    fn crc(data: &[u8]) -> u32 {
        !data.iter().fold(!0, |crc, byte| {
            (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { crc >> 1 ^ 0xedb8_8320 } else { crc >> 1 })
        })
    }

    #[test]
    fn sizes_read_like_the_file_manager() {
        assert_eq!(bytes_text(999), "999 B");
        assert_eq!(bytes_text(24_300), "24.3 KB");
        assert_eq!(bytes_text(999_990), "1.0 MB");
    }
}
