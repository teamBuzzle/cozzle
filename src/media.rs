//! Image files for viewer tabs (`media_view.rs`): which files are images, decoding them within memory
//! limits, and the details shown under them. Files are outside input, and `load` does slow work, so
//! call it off the UI thread.

use std::io::Cursor;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use gpui_kit::{DevicePixels, RenderImage, SvgRenderer, SvgSize, size};
use image::codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder};
use image::{AnimationDecoder as _, ColorType, DynamicImage, Frame, ImageDecoder, ImageFormat, ImageReader, Limits};

use crate::i18n::tr;
use crate::media_meta::{self as meta, Fields};

const IMAGES: [&str; 12] =
    ["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp", "ico", "tif", "tiff", "heic", "avif"];

/// Bigger files are not read into memory.
const MAX_FILE: u64 = 256 * 1024 * 1024;
/// Memory one decoded picture, or all frames of an animation, may take.
const MAX_DECODED: u64 = 512 * 1024 * 1024;
/// Longest side a file may claim.
const MAX_SIDE: u32 = 65_535;
/// Longest side handed to the graphics card. Larger pictures are drawn from a reduced copy.
// ponytail: zooming past this copy looks soft; draw tiles if people inspect pictures over 8192 px.
const MAX_TEXTURE: u32 = 8192;
/// An SVG is drawn this much larger than its own size, within the side limits, so zooming in stays sharp.
const SVG_OVERSAMPLE: f32 = 4.;
const SVG_SIDES: (f32, f32) = (1024., 4096.);
/// Text size from which an SVG no longer gets drawn.
const MAX_SVG: usize = 50 * 1024 * 1024;
/// How long the system's converter may work on one HEIC or AVIF file.
const CONVERT_TIMEOUT: Duration = Duration::from_secs(20);

fn extension(path: &Path) -> String {
    path.extension().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// Whether the file opens in a viewer tab.
pub fn is_media(path: &Path) -> bool {
    IMAGES.contains(&extension(path).as_str())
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
    Read(String),
}

impl Problem {
    pub fn text(&self) -> String {
        match self {
            Self::Empty => tr("media.problem.empty").into(),
            Self::Corrupt => tr("media.problem.corrupt").into(),
            Self::Unsupported => tr("media.problem.unsupported").into(),
            Self::TooLarge => tr("media.problem.too_large").into(),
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

pub fn load(path: &Path, svg: &SvgRenderer) -> Loaded {
    let mut details: Fields = vec![("format", extension(path).to_uppercase())];
    let picture = read(path, &mut details).and_then(|bytes| {
        if is_svg(path) { draw_svg(&bytes, svg, &mut details) } else { decode(path, bytes, &mut details) }
    });
    sort(&mut details);
    Loaded { details, picture }
}

/// Facts first, then what describes the picture, then how it was taken.
const ORDER: [&str; 16] = [
    "format", "dimensions", "size", "modified", "title", "description", "author", "copyright", "keywords", "date_taken",
    "location", "camera", "lens", "exposure", "color", "profile",
];

fn sort(details: &mut Fields) {
    details.sort_by_key(|(name, _)| ORDER.iter().position(|o| o == name));
}

fn read(path: &Path, details: &mut Fields) -> Result<Vec<u8>, Problem> {
    let failed = |e: std::io::Error| Problem::Read(crate::workspace::io_reason(&e));
    let info = std::fs::metadata(path).map_err(failed)?;
    details.push(("size", bytes_text(info.len())));
    details.extend(info.modified().ok().and_then(local_time).map(|t| ("modified", t)));
    match info.len() {
        0 => Err(Problem::Empty),
        n if n > MAX_FILE => Err(Problem::TooLarge),
        _ => std::fs::read(path).map_err(failed),
    }
}

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_DECODED);
    limits
}

fn decode(path: &Path, bytes: Vec<u8>, details: &mut Fields) -> Result<Picture, Problem> {
    let format = match image::guess_format(&bytes) {
        Ok(ImageFormat::Avif) => None,
        Ok(format) => Some(format),
        Err(_) if bytes.get(4..8) == Some(b"ftyp") => None,
        Err(_) => return Err(Problem::Corrupt),
    };
    let Some(format) = format else {
        return decode(path, system_png(path, &bytes)?, details);
    };
    if let (Some(name), false) = (format.extensions_str().first(), matches!(extension(path).as_str(), "heic" | "avif")) {
        // The content decides, so a JPEG named .png says JPEG.
        let name = if *name == "jpg" { "JPEG" } else { name };
        details.retain(|(n, _)| *n != "format");
        details.push(("format", name.to_uppercase()));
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
    let frames = match animation(format, &bytes) {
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

/// The frames of an animated file, as many as fit in memory. A broken frame ends the animation.
fn animation(format: ImageFormat, bytes: &[u8]) -> Option<Vec<Frame>> {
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
        used += u64::from(width) * u64::from(height) * 4;
        if used > MAX_DECODED || width.max(height) > MAX_TEXTURE {
            break;
        }
        kept.push(frame);
    }
    Some(kept)
}

fn describe(decoder: &mut impl ImageDecoder, format: ImageFormat, bytes: &[u8], details: &mut Fields) {
    let exif = match format {
        // A TIFF file is itself the structure EXIF uses.
        ImageFormat::Tiff => Some(bytes.to_vec()),
        _ => decoder.exif_metadata().ok().flatten(),
    };
    if let Some(xmp) = decoder.xmp_metadata().ok().flatten() {
        meta::merge(details, meta::xmp(&xmp));
    }
    if let Some(exif) = exif {
        meta::merge(details, meta::exif(&exif));
    }
    let profile = decoder.icc_profile().ok().flatten();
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

/// Draws an SVG. The renderer runs no scripts, and references outside the file are removed first.
fn draw_svg(bytes: &[u8], svg: &SvgRenderer, details: &mut Fields) -> Result<Picture, Problem> {
    if bytes.len() > MAX_SVG {
        return Err(Problem::TooLarge);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Problem::Corrupt)?;
    let sealed = meta::seal_svg(text, is_small_embed).ok_or(Problem::Corrupt)?;
    let tree = svg.parse_svg(sealed.as_bytes()).map_err(|_| Problem::Corrupt)?;
    // The renderer doubles the factor, so a half is the drawing's own size.
    let own = svg.render_parsed(&tree, SvgSize::ScaleFactor(0.5)).map_err(|_| Problem::Corrupt)?.size(0);
    let (width, height) = (i32::from(own.width) as f32, i32::from(own.height) as f32);
    let longest = width.max(height);
    let scale = (longest * SVG_OVERSAMPLE).clamp(SVG_SIDES.0, SVG_SIDES.1) / longest;
    let target = size(DevicePixels((width * scale) as i32), DevicePixels((height * scale) as i32));
    let image = svg.render_parsed(&tree, SvgSize::Size(target)).map_err(|_| Problem::Corrupt)?;
    details.push(("dimensions", format!("{width} × {height}")));
    Ok(Picture { image, width, height, is_transparent: true })
}

/// Whether a reference is a `data:` picture small enough to decode while drawing an SVG.
fn is_small_embed(reference: &str) -> bool {
    let Some((head, body)) = reference.strip_prefix("data:").and_then(|r| r.split_once(',')) else {
        return false;
    };
    if !head.ends_with(";base64") {
        return false;
    }
    let body: String = body.chars().filter(|c| !c.is_whitespace()).collect();
    let Some(bytes) = crate::browser::base64_decode(&body) else { return false };
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format();
    let sides = reader.ok().and_then(|r| r.into_dimensions().ok());
    sides.is_some_and(|(w, h)| w.max(h) <= MAX_TEXTURE)
}

/// A HEIC or AVIF file as PNG, made by the system's own converter in its own process. Systems without
/// one answer `Unsupported`.
fn system_png(path: &Path, bytes: &[u8]) -> Result<Vec<u8>, Problem> {
    if claimed_pixels(bytes) * 4 > MAX_DECODED {
        return Err(Problem::TooLarge);
    }
    let out = std::env::temp_dir().join(format!("cozzle-image-{}.png", crate::ipc::token()));
    let mut command = if cfg!(target_os = "macos") {
        let mut sips = Command::new("/usr/bin/sips");
        sips.args(["-s", "format", "png"]).arg(path).arg("--out").arg(&out);
        sips
    } else if cfg!(target_os = "linux") {
        let mut thumbnailer = Command::new("gdk-pixbuf-thumbnailer");
        thumbnailer.args(["-s", &MAX_TEXTURE.to_string()]).arg(path).arg(&out);
        thumbnailer
    } else {
        return Err(Problem::Unsupported);
    };
    let done = run_for(command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()), CONVERT_TIMEOUT);
    let png = std::fs::read(&out).ok().filter(|png| done && !png.is_empty());
    let _ = std::fs::remove_file(&out);
    png.ok_or(Problem::Unsupported)
}

/// Pixels of the largest picture a HEIC or AVIF file claims (its `ispe` boxes).
fn claimed_pixels(bytes: &[u8]) -> u64 {
    let head = &bytes[..bytes.len().min(1024 * 1024)];
    let side = |b: &[u8]| u64::from(u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let sizes = head.windows(16).filter(|w| w.starts_with(b"ispe")).map(|w| side(&w[8..12]).saturating_mul(side(&w[12..])));
    sizes.max().unwrap_or(0).min(u64::MAX / 4)
}

fn run_for(command: &mut Command, limit: Duration) -> bool {
    let Ok(mut child) = command.spawn() else { return false };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if started.elapsed() < limit => std::thread::sleep(Duration::from_millis(15)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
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
    use image::{ImageEncoder as _, Rgba, RgbaImage};

    fn renderer() -> SvgRenderer {
        SvgRenderer::new(Arc::new(()))
    }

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
            load(&path, &renderer())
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
        assert!(matches!(load(&dir.0.join("gone.png"), &renderer()).picture, Err(Problem::Read(_))));
        let broken = dir.load("e.heic", b"\0\0\0\x18ftypheic\0\0\0\0mif1heic");
        assert_eq!(broken.picture.err(), Some(Problem::Unsupported));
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
        let mut heic = b"\0\0\0\x18ftypheic\0\0\0\0mif1heic\0\0\0\x14ispe\0\0\0\0".to_vec();
        heic.extend([0xff; 8]);
        assert_eq!(dir.load("b.heic", &heic).picture.err(), Some(Problem::TooLarge));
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
    fn sizes_read_like_the_file_manager() {
        assert_eq!(bytes_text(999), "999 B");
        assert_eq!(bytes_text(24_300), "24.3 KB");
        assert_eq!(bytes_text(999_990), "1.0 MB");
    }
}
