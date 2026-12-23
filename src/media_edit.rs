//! Changes the descriptive metadata stored in image and video files (`media_edit_video.rs`): title, description, author, copyright,
//! keywords, date taken, and removing the place. Picture data is copied as it is, never decoded and
//! written again. Files are outside input; a block this code cannot follow makes it refuse.
//!
//! Every field is written as XMP, which all supported formats can hold. EXIF and IPTC copies of a
//! field are changed or dropped too, so no reader finds the old value.
//!
//! Removing the place works the other way round, because cameras and programs write it in more forms than
//! anyone can list: only the parts known to be harmless stay, and the fields above are written anew.

use std::ffi::OsStr;
use std::io::{Cursor, Read as _, Seek as _, SeekFrom, Write as _};
use std::path::Path;

use image::{DynamicImage, ImageDecoder as _, ImageFormat, ImageReader};

use crate::file_ops;
use crate::media_meta::{self as meta, DC, EXIF_IFD, PHOTOSHOP, RDF, XMP_EXIF, kind_size};
use crate::safe_dir::SafeDir;

/// Fields a file can be asked to change. A place can only be removed.
const FIELDS: [&str; 7] = ["title", "description", "author", "copyright", "keywords", "date_taken", "location"];
/// What the picture or the streams are, not what is said about them.
const FACTS: [&str; 15] = [
    "name", "format", "width", "height", "dimensions", "size", "modified", "duration", "codec", "frame_rate", "bit_rate",
    "color", "profile", "camera", "lens",
];
const MAX_VALUE: usize = 4000;
/// The same limit as the viewer's.
const MAX_IMAGE: u64 = 256 * 1024 * 1024;

pub const DAMAGED: &str = "the file or its metadata is damaged; nothing was changed";

pub const PLACE_LEFT: &str = "the location may still be in this file; nothing was changed";

/// A motion photo.
pub const MOTION: &str = "a clip (motion photo) is attached to this picture and may hold the location; nothing was changed";

pub type Result<T> = std::result::Result<T, String>;

pub fn damaged<T>(value: Option<T>) -> Result<T> {
    value.ok_or_else(|| DAMAGED.to_owned())
}

/// Lets a photo lose its further pictures together with the place.
const DROP_HDR: &str = "--drop-hdr";
/// Lets the original go without a copy in the Trash.
pub const FOR_GOOD: &str = "--replace-for-good";

/// Moves a file to the Trash.
type Trash<'a> = &'a dyn Fn(&Path) -> Result<()>;

#[derive(Debug, PartialEq)]
pub struct Edit {
    /// Field values to write; None removes the field.
    pub changes: Vec<(&'static str, Option<String>)>,
    /// Also drop what has no field here, such as the camera.
    pub is_all: bool,
    /// Also drop the further pictures inside a photo, which make it brighter on some screens.
    pub drops_hdr: bool,
}

impl Edit {
    /// From `name=value` words; an empty value removes the field.
    pub fn set(words: &[String]) -> Result<Self> {
        let mut changes: Vec<(&'static str, Option<String>)> = Vec::new();
        for word in words {
            let (name, value) = word.split_once('=').ok_or_else(|| format!("{word}: write name=value"))?;
            let name = field(name)?;
            let value = checked(name, value)?;
            if name == "location" && value.is_some() {
                return Err("location can only be removed: cozzle media remove <file> location".into());
            }
            if changes.iter().any(|(n, _)| *n == name) {
                return Err(format!("{name} is given twice"));
            }
            changes.push((name, value));
        }
        if changes.is_empty() {
            return Err(format!("no field given; fields: {}", FIELDS.join(", ")));
        }
        Ok(Self { changes, is_all: false, drops_hdr: false })
    }

    /// From field names, or `all`.
    pub fn remove(names: &[String]) -> Result<Self> {
        if names.iter().any(|n| n == "all") {
            return Ok(Self { changes: FIELDS.map(|f| (f, None)).to_vec(), is_all: true, drops_hdr: false });
        }
        Self::set(&names.iter().map(|n| format!("{n}=")).collect::<Vec<_>>())
    }

    pub fn get(&self, name: &str) -> Option<Option<&str>> {
        self.changes.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_deref())
    }

    /// The same fields, only removed.
    pub fn removals(&self) -> Self {
        Self { changes: self.changes.iter().map(|(name, _)| (*name, None)).collect(), is_all: self.is_all, drops_hdr: self.drops_hdr }
    }

    pub fn drops_place(&self) -> bool {
        self.get("location").is_some()
    }

    /// What to write into a file that was stripped to its harmless parts, when it said `old` before. No
    /// check can tell which text names a place, so of the old fields only the date stays.
    pub fn after_strip(&self, old: meta::Fields) -> Self {
        let mut changes: Vec<_> = self.changes.iter().filter(|(_, value)| value.is_some()).cloned().collect();
        if !self.is_all && self.get("date_taken").is_none() {
            let date = old.into_iter().find(|(name, _)| *name == "date_taken").and_then(|(_, text)| zoned_date(&text));
            changes.extend(date.map(|date| ("date_taken", Some(date))));
        }
        Self { changes, is_all: false, drops_hdr: false }
    }
}

fn field(name: &str) -> Result<&'static str> {
    if FACTS.contains(&name) {
        return Err(format!("{name} comes from the content of the file, so it cannot be edited"));
    }
    let known = FIELDS.iter().find(|f| **f == name).copied();
    known.ok_or_else(|| format!("unknown field {name}; fields: {}", FIELDS.join(", ")))
}

fn checked(name: &str, value: &str) -> Result<Option<String>> {
    // Before `clean`, which cuts long text.
    if value.len() > MAX_VALUE {
        return Err(format!("{name} is longer than {MAX_VALUE} bytes"));
    }
    let Some(value) = meta::clean(value) else { return Ok(None) };
    Ok(Some(match name {
        "date_taken" => date(&value).ok_or("date_taken must look like 2026-12-16 09:30:00")?,
        "keywords" => value.split(',').map(str::trim).filter(|k| !k.is_empty()).collect::<Vec<_>>().join(", "),
        _ => value,
    })
    .filter(|v| !v.is_empty()))
}

/// `2026-12-16 09:30:00` from that or with a `T`, with or without seconds.
fn date(text: &str) -> Option<String> {
    let (day, time) = text.split_once([' ', 'T'])?;
    let numbers = |text: &str, sign, widths: &[usize]| -> Option<Vec<u32>> {
        let parts: Vec<&str> = text.split(sign).collect();
        let is_shaped = parts.len() == widths.len()
            && parts.iter().zip(widths).all(|(p, w)| p.len() == *w && p.bytes().all(|b| b.is_ascii_digit()));
        is_shaped.then(|| parts.iter().filter_map(|p| p.parse().ok()).collect())
    };
    let day = numbers(day, '-', &[4, 2, 2])?;
    let time = numbers(time, ':', &[2, 2, 2]).or_else(|| numbers(&format!("{time}:00"), ':', &[2, 2, 2]))?;
    let (year, month) = (day[0], day[1]);
    let is_leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let last = match month {
        2 => 28 + u32::from(is_leap),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let is_real = year > 0 && (1..=12).contains(&month) && (1..=last).contains(&day[2]);
    let is_time = time[0] < 24 && time[1] < 60 && time[2] < 60;
    (is_real && is_time).then(|| format!("{year:04}-{month:02}-{:02} {:02}:{:02}:{:02}", day[2], time[0], time[1], time[2]))
}

/// A date with its time zone, as other programs write it, and nothing else that stands there.
fn zoned_date(text: &str) -> Option<String> {
    let (day, rest) = text.split_once([' ', 'T'])?;
    let (time, zone) = rest.split_at(rest.find(['+', '-', 'Z']).unwrap_or(rest.len()));
    let day = date(&format!("{day} {}", time.split('.').next()?))?;
    let hours = zone.get(1..).unwrap_or_default().replace(':', "");
    let is_zone = zone == "Z" || (hours.len() == 4 && hours.bytes().all(|b| b.is_ascii_digit()) && &hours[..2] < "15");
    Some(if is_zone { day + zone } else { day })
}

/// The fields that can be changed in a file like this one. Empty when its format is read only here.
fn editable(path: &Path) -> &'static [&'static str] {
    match crate::media::extension(path).as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "tif" | "tiff" | "heic" | "avif" | "mp4" | "m4v" | "mov" => &FIELDS,
        _ => &[],
    }
}

/// Changes the file at `path` and keeps the original in the `trash`, if any. On any error the file is exactly
/// as it was.
fn apply(path: &Path, edit: &Edit, trash: Option<Trash>, allowed: Option<&[u8]>) -> Result<()> {
    if editable(path).is_empty() {
        let kind = crate::media::extension(path).to_uppercase();
        let hint = match kind.as_str() {
            "SVG" => "; edit its <title> and <desc> as text",
            _ => "",
        };
        return Err(format!("cozzle cannot change metadata in {kind} files (only JPEG, PNG, WebP, TIFF, HEIC, AVIF, MP4, MOV){hint}"));
    }
    if edit.drops_place() && names(path).is_some_and(|n| n > 1) {
        return Err("this file has other names (hard links, maybe in the Trash) that would keep the location; nothing was changed".into());
    }
    if crate::media::is_video(path) {
        return replace(path, trash, allowed, |copy| {
            if edit.drops_place() {
                bare_attributes(copy)?;
            }
            let mut original = std::fs::File::open(path).map_err(text)?;
            crate::media_edit_video::edit(&mut original, copy, edit)
        });
    }
    replace(path, trash, allowed, |temp| {
        if edit.drops_place() {
            bare_attributes(temp)?;
        }
        let mut old = Vec::new();
        let length = temp.metadata().map_err(text)?.len();
        if length > MAX_IMAGE {
            return Err("the file is too large to edit".into());
        }
        temp.read_to_end(&mut old).map_err(text)?;
        let new = image(&old, edit)?;
        if old.get(4..8) == Some(b"ftyp") && !crate::media::is_shown_alike(path, &old, &new) {
            return Err("the system would not show the changed picture like the old one; nothing was changed".into());
        }
        temp.seek(SeekFrom::Start(0)).map_err(text)?;
        temp.set_len(0).map_err(text)?;
        temp.write_all(&new).map_err(text)
    })
}

/// Drops what macOS programs store beside the content, such as a place set by hand in a photo library,
/// comments and tags.
#[cfg(target_os = "macos")]
fn bare_attributes(file: &std::fs::File) -> Result<()> {
    use std::os::fd::AsRawFd as _;
    /// Marks of the system: where the file may run, who made it and when it was opened.
    const KEPT: [&[u8]; 4] =
        [b"com.apple.quarantine", b"com.apple.provenance", b"com.apple.macl", b"com.apple.lastuseddate#PS"];
    let fd = file.as_raw_fd();
    let others = || -> Result<Vec<std::ffi::CString>> {
        // SAFETY: a null buffer only asks for the size.
        let size = unsafe { libc::flistxattr(fd, std::ptr::null_mut(), 0, 0) };
        let mut names = vec![0u8; usize::try_from(size).map_err(|_| text(std::io::Error::last_os_error()))?];
        // SAFETY: the buffer is as long as the size given, and the file is open for the call.
        let size = unsafe { libc::flistxattr(fd, names.as_mut_ptr().cast(), names.len(), 0) };
        names.truncate(usize::try_from(size).map_err(|_| text(std::io::Error::last_os_error()))?);
        let others = names.split(|b| *b == 0).filter(|name| !name.is_empty() && !KEPT.contains(name));
        Ok(others.filter_map(|name| std::ffi::CString::new(name).ok()).collect())
    };
    for name in others()? {
        // SAFETY: the name ends with NUL and the file is open; the list below shows whether it worked.
        unsafe { libc::fremovexattr(fd, name.as_ptr(), 0) };
    }
    if others()?.is_empty() { Ok(()) } else { Err(PLACE_LEFT.into()) }
}

/// Linux copies no attributes, and programs on Windows write no place into them.
#[cfg(not(target_os = "macos"))]
fn bare_attributes(_: &std::fs::File) -> Result<()> {
    Ok(())
}

/// How many names (hard links) the file has. An edited file takes one; the others stay with the old content.
fn names(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    return std::fs::metadata(path).ok().map(|m| std::os::unix::fs::MetadataExt::nlink(&m));
    #[cfg(windows)]
    SafeDir::count_names(&std::fs::File::open(path).ok()?)
}

/// Sends the original in `folder` to the `trash` under a second name, so that `path` never goes missing.
fn keep_original(path: &Path, folder: &SafeDir, name: &OsStr, trash: Trash) -> Result<()> {
    let failed = |why: String| {
        format!(
            "the original could not be kept in the Trash ({why}); nothing was changed; only if the user agrees to lose the original \
             for good, add {FOR_GOOD}"
        )
    };
    let part = |part: Option<&std::ffi::OsStr>| part.unwrap_or_default().to_string_lossy().into_owned();
    let (stem, extension) = (part(path.file_stem()), part(path.extension()));
    let mut number = 1;
    let second = loop {
        let count = if number > 1 { format!(" {number}") } else { String::new() };
        let second = format!("{stem} original{count}.{extension}");
        match folder.name_again(name, second.as_ref()) {
            Ok(()) => break second,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && number < 100 => number += 1,
            Err(e) => return Err(failed(text(e))),
        }
    };
    let before = names(path);
    if let Err(why) = trash(&path.with_file_name(&second)) {
        let _ = folder.remove(second.as_ref());
        return Err(failed(why));
    }
    // Windows deletes a file for good, without an error, on a drive that has no Recycle Bin.
    if before.is_none() || names(path) != before {
        return Err(failed("this drive has none".into()));
    }
    Ok(())
}

pub fn text(error: std::io::Error) -> String {
    error.to_string()
}

/// Lets `write` change a copy next to the file, then puts the copy in the file's place. `path` is a real path, so no
/// link leads to another file. `allowed`: only while the file holds what this `digest` stands for.
fn replace(
    path: &Path,
    trash: Option<Trash>,
    allowed: Option<&[u8]>,
    write: impl FnOnce(&mut std::fs::File) -> Result<()>,
) -> Result<()> {
    struct Temp(SafeDir, std::ffi::OsString);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = self.0.remove(&self.1);
        }
    }
    let state = || std::fs::metadata(path).and_then(|m| Ok((m.len(), m.modified()?)));
    let before = state().map_err(text)?;
    if std::fs::metadata(path).map_err(text)?.permissions().readonly() {
        return Err("the file is read only".into());
    }
    let (folder, name) = file_ops::open_parent(path)?;
    let temp = Temp(folder.keep().map_err(text)?, format!(".cozzle-media-{}", crate::ipc::token()).into());
    // A copy keeps the permissions and, where the system has them, the extended attributes.
    temp.0.copy_file(&temp.0, name, &temp.1).map_err(text)?;
    // From here on this open file counts, whatever has its name.
    let mut file = temp.0.change(&temp.1).map_err(text)?;
    if let Some(allowed) = allowed {
        if file_ops::file_digest(&file_ops::hash_rest(&mut file, path, &mut None)?) != allowed {
            return Err(file_ops::CHANGED.into());
        }
        file.seek(SeekFrom::Start(0)).map_err(text)?;
    }
    write(&mut file)?;
    file.sync_all().map_err(text)?;
    let check = || match state().map_err(text)? == before {
        true => Ok(()),
        false => Err("the file changed meanwhile; nothing was changed".to_owned()),
    };
    check()?;
    if let Some(trash) = trash {
        keep_original(path, &temp.0, name, trash)?;
        check()?;
    }
    temp.0.is_only(&file, &temp.1).map_err(text)?;
    drop(file);
    temp.0.rename(&temp.1, name).map_err(text)
}

fn image(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    // Phones and transfers often give such a file the name of a JPEG.
    if old.get(4..8) == Some(b"ftyp") {
        return crate::media_edit_heif::edit(old, edit);
    }
    let format = image::guess_format(old).map_err(|_| DAMAGED)?;
    let new = if edit.drops_place() {
        let parts = harmless(old, format, edit.is_all)?;
        let fields = parts.0;
        write(&bare(old, format, parts.1, parts.2, edit.drops_hdr)?, format, &edit.after_strip(fields))?
    } else {
        write(old, format, edit)?
    };
    // Nothing above touches picture data; this catches a file laid out to make it happen.
    let mut before = pixels(old, format)?;
    if edit.drops_place() {
        before.1 = bare_profile(before.1)?;
    }
    if before != pixels(&new, format)? {
        return Err("the change would alter the picture; nothing was changed".into());
    }
    if edit.drops_place() && (holds_place(&new) || profile_names_place(&new, format)?) {
        return Err(PLACE_LEFT.into());
    }
    Ok(new)
}

fn write(old: &[u8], format: ImageFormat, edit: &Edit) -> Result<Vec<u8>> {
    match format {
        ImageFormat::Jpeg => jpeg(old, edit),
        ImageFormat::Png => png(old, edit),
        ImageFormat::WebP => webp(old, edit),
        ImageFormat::Tiff => tiff(old, edit),
        _ => Err("the content is not JPEG, PNG, WebP or TIFF".into()),
    }
}

const UNREADABLE: &str = "cozzle cannot read this kind of picture, so it cannot check the result; nothing was changed";

fn unread(error: image::ImageError) -> &'static str {
    match error {
        image::ImageError::Unsupported(_) => UNREADABLE,
        _ => DAMAGED,
    }
}

fn bare_profile(old: Option<Vec<u8>>) -> Result<Option<Vec<u8>>> {
    const TABLES: &str = "this file has a color profile that cozzle cannot check for a location; nothing was changed";
    old.map(|old| crate::media_profile::bare(&old).ok_or_else(|| TABLES.to_owned())).transpose()
}

type Parts = (meta::Fields, Option<Vec<u8>>, Option<Vec<u8>>);

/// The fields of a picture, and a new EXIF block and color profile with the harmless parts of its own.
fn harmless(old: &[u8], format: ImageFormat, is_all: bool) -> Result<Parts> {
    let mut reader = ImageReader::with_format(Cursor::new(old), format);
    reader.limits(crate::media::limits());
    let mut decoder = reader.into_decoder().map_err(unread)?;
    let mut fields = meta::Fields::new();
    crate::media::describe(&mut decoder, format, old, &mut fields);
    let block = decoder.exif_metadata().ok().flatten();
    let profile = bare_profile(decoder.icc_profile().ok().flatten())?;
    Ok((fields, block.and_then(|b| meta::harmless_exif(b.strip_prefix(EXIF_HEAD).unwrap_or(&b), is_all)), profile))
}

/// The file with only the parts that are known to be harmless, `block` as its EXIF and `profile` for its
/// colors. Each part is checked for size and count.
///
/// Copied as they are, because the picture needs them, so data hidden there on purpose stays: the packed
/// picture, the tables it uses, the colors of a palette, the places and times of frames, and numbers on
/// color, such as the curves of a profile.
fn bare(old: &[u8], format: ImageFormat, block: Option<Vec<u8>>, profile: Option<Vec<u8>>, drops_hdr: bool) -> Result<Vec<u8>> {
    match format {
        ImageFormat::Jpeg => bare_jpeg(old, block, profile, drops_hdr),
        ImageFormat::Png => bare_png(old, block, profile),
        ImageFormat::WebP => bare_webp(old, block, profile),
        ImageFormat::Tiff => bare_tiff(old, profile),
        _ => write(old, format, &Edit { changes: Vec::new(), is_all: false, drops_hdr: false }),
    }
}

/// Whether a place is left anywhere in an edited file. Looks at all its bytes, not at the parts the code
/// above knows, so that a mistake there is found.
pub fn holds_place(bytes: &[u8]) -> bool {
    const MAX_HEADERS: usize = 1000;
    let is_head = |at: &usize| matches!(&bytes[*at..at + 4], b"II*\0" | b"MM\0*");
    let mut heads = (0..bytes.len().saturating_sub(8)).filter(is_head).enumerate();
    meta::names_place(bytes) || heads.any(|(n, at)| n > MAX_HEADERS || meta::has_place(&bytes[at..]))
}

/// PNG packs its color profile, and the texts in one use two bytes a letter.
fn profile_names_place(bytes: &[u8], format: ImageFormat) -> Result<bool> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(crate::media::limits());
    let profile = reader.into_decoder().map_err(|_| DAMAGED)?.icc_profile().ok().flatten().unwrap_or_default();
    let letters: Vec<u8> = profile.iter().copied().filter(|b| *b != 0).collect();
    Ok(meta::names_place(&profile) || meta::names_place(&letters))
}

/// The decoded picture with the facts that decide how it looks.
fn pixels(bytes: &[u8], format: ImageFormat) -> Result<(DynamicImage, Option<Vec<u8>>, u8)> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(crate::media::limits());
    let mut decoder = reader.into_decoder().map_err(unread)?;
    let profile = decoder.icc_profile().ok().flatten();
    let turn = decoder.orientation().map_or(1, |o| o.to_exif());
    let picture = DynamicImage::from_decoder(decoder).map_err(unread)?;
    Ok((picture, profile, turn))
}

// XMP

/// The properties that hold each field, and near copies that would contradict it.
fn properties(name: &str) -> &'static [(&'static str, &'static str)] {
    match name {
        "title" => &[(DC, "title")],
        "description" => &[(DC, "description")],
        "author" => &[(DC, "creator")],
        "copyright" => &[(DC, "rights")],
        "keywords" => &[(DC, "subject")],
        "date_taken" => &[(XMP_EXIF, "DateTimeOriginal"), (PHOTOSHOP, "DateCreated")],
        _ => &[],
    }
}

/// The packet after `edit`, or None when the file needs none.
pub fn xmp(old: Option<&[u8]>, edit: &Edit) -> Result<Option<Vec<u8>>> {
    let added = described(edit);
    let Some(old) = old else {
        return Ok((!added.is_empty()).then(|| packet(&description("", &added))));
    };
    let old = damaged(std::str::from_utf8(old).ok())?.trim_end_matches('\0');
    let doc = damaged(meta::xmp_document(old))?;
    let is_dropped = |space: Option<&str>, name: &str| {
        edit.changes.iter().any(|(field, _)| properties(field).iter().any(|(s, n)| space == Some(s) && name == *n))
    };
    let mut cuts = Vec::new();
    let mut subject = "";
    for block in meta::descriptions(&doc) {
        subject = block.attribute((RDF, "about")).unwrap_or(subject);
        cuts.extend(block.attributes().filter(|a| is_dropped(a.namespace(), a.name())).map(|a| a.range()));
        let children = block.children().filter(|n| n.is_element());
        cuts.extend(children.filter(|n| is_dropped(n.tag_name().namespace(), n.tag_name().name())).map(|n| n.range()));
    }
    cuts.sort_by_key(|r| (r.start, r.end));
    let root = damaged(doc.descendants().find(|n| n.has_tag_name((RDF, "RDF"))))?;
    let mut new = old.to_owned();
    if !added.is_empty() {
        let block = description(subject, &added);
        let inside = &old[root.range()];
        // `<rdf:RDF/>` has no end tag to write in front of.
        let Some(end) = inside.rfind("</") else { return Ok(Some(packet(&block))) };
        new.insert_str(root.range().start + end, &block);
    }
    for cut in cuts.into_iter().rev() {
        new.replace_range(cut, "");
    }
    damaged(meta::xmp_document(&new))?;
    Ok(Some(new.into_bytes()))
}

fn described(edit: &Edit) -> String {
    let mut out = String::new();
    for (name, value) in &edit.changes {
        let Some(value) = value else { continue };
        let value = value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let list = |tag: &str, kind: &str, items: &str| format!("<dc:{tag}><rdf:{kind}>{items}</rdf:{kind}></dc:{tag}>");
        let local = format!("<rdf:li xml:lang=\"x-default\">{value}</rdf:li>");
        out += &match *name {
            "title" => list("title", "Alt", &local),
            "description" => list("description", "Alt", &local),
            "copyright" => list("rights", "Alt", &local),
            "author" => list("creator", "Seq", &format!("<rdf:li>{value}</rdf:li>")),
            "keywords" => {
                let items: String = value.split(", ").map(|k| format!("<rdf:li>{k}</rdf:li>")).collect();
                list("subject", "Bag", &items)
            }
            _ => format!("<exif:DateTimeOriginal>{}</exif:DateTimeOriginal>", value.replacen(' ', "T", 1)),
        };
    }
    out
}

fn description(subject: &str, properties: &str) -> String {
    let subject = subject.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    format!(
        "<rdf:Description xmlns:rdf=\"{RDF}\" xmlns:dc=\"{DC}\" xmlns:exif=\"{XMP_EXIF}\" rdf:about=\"{subject}\">\
         {properties}</rdf:Description>"
    )
}

pub fn packet(block: &str) -> Vec<u8> {
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\
         <rdf:RDF xmlns:rdf=\"{RDF}\">{block}</rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>"
    )
    .into_bytes()
}

// EXIF and TIFF

const ASCII: u16 = 2;
const BYTE: u16 = 1;
const XMP_TAG: u16 = 0x02bc;
const IPTC_TAG: u16 = 0x83bb;
const IRB_TAG: u16 = 0x8649;
type TagChange = (u16, Option<(u16, Vec<u8>)>);

/// A TIFF structure that can grow. Nothing already in it moves, so offsets that only its maker
/// understands stay right.
struct Dirs {
    data: Vec<u8>,
    little: bool,
}

impl Dirs {
    fn new(data: &[u8]) -> Option<Self> {
        let little = match data.get(..4)? {
            b"II*\0" => true,
            b"MM\0*" => false,
            _ => return None,
        };
        Some(Self { data: data.to_vec(), little })
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let b = self.data.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }

    fn u32(&self, at: usize) -> Option<usize> {
        let b = self.data.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) } as usize)
    }

    fn short(&self, n: u16) -> [u8; 2] {
        if self.little { n.to_le_bytes() } else { n.to_be_bytes() }
    }

    fn long(&self, n: usize) -> Option<[u8; 4]> {
        let n = u32::try_from(n).ok()?;
        Some(if self.little { n.to_le_bytes() } else { n.to_be_bytes() })
    }

    fn put(&mut self, at: usize, bytes: &[u8]) -> Option<()> {
        self.data.get_mut(at..at.checked_add(bytes.len())?)?.copy_from_slice(bytes);
        Some(())
    }

    /// Adds bytes at the end and tells where they are.
    fn append(&mut self, bytes: &[u8]) -> usize {
        if self.data.len() % 2 == 1 {
            self.data.push(0);
        }
        let at = self.data.len();
        self.data.extend_from_slice(bytes);
        at
    }

    /// Where the entries of a directory start, one per tag.
    fn entries(&self, dir: usize) -> Option<Vec<(u16, usize)>> {
        let count = usize::from(self.u16(dir)?);
        (0..count).map(|n| Some((self.u16(dir + 2 + n * 12)?, dir + 2 + n * 12))).collect()
    }

    fn value(&self, entry: usize) -> Option<std::ops::Range<usize>> {
        let length = self.u32(entry + 4)?.checked_mul(kind_size(self.u16(entry + 2)?)?)?;
        let start = if length <= 4 { entry + 8 } else { self.u32(entry + 8)? };
        let range = start..start.checked_add(length)?;
        self.data.get(range.clone())?;
        Some(range)
    }

    /// Overwrites what an entry says, so an old value is not still in the file.
    fn wipe(&mut self, entry: usize) -> Option<()> {
        // A type from a later standard has no known length; its few bytes stay unreachable.
        let Some(range) = self.value(entry).filter(|r| r.start >= 8) else { return Some(()) };
        self.data.get_mut(range)?.fill(0);
        Some(())
    }

    /// Changes the directory whose offset is stored at `slot`.
    fn edit(&mut self, slot: usize, changes: Vec<TagChange>) -> Option<()> {
        let dir = self.u32(slot)?;
        let entries = self.entries(dir)?;
        let old_length = 2 + entries.len() * 12 + 4;
        let next: [u8; 4] = self.data.get(dir + old_length - 4..dir + old_length)?.try_into().ok()?;
        let mut kept: Vec<(u16, [u8; 12])> = Vec::new();
        for (tag, at) in entries {
            if changes.iter().any(|(t, _)| *t == tag) {
                self.wipe(at)?;
            } else {
                kept.push((tag, self.data.get(at..at + 12)?.try_into().ok()?));
            }
        }
        for (tag, value) in changes {
            let Some((kind, value)) = value else { continue };
            let mut raw = [0; 12];
            raw[..2].copy_from_slice(&self.short(tag));
            raw[2..4].copy_from_slice(&self.short(kind));
            raw[4..8].copy_from_slice(&self.long(value.len() / kind_size(kind)?)?);
            if value.len() <= 4 {
                raw[8..8 + value.len()].copy_from_slice(&value);
            } else {
                let at = self.append(&value);
                raw[8..].copy_from_slice(&self.long(at)?);
            }
            kept.push((tag, raw));
        }
        kept.sort_by_key(|(tag, _)| *tag);
        let mut new = self.short(u16::try_from(kept.len()).ok()?).to_vec();
        kept.iter().for_each(|(_, raw)| new.extend_from_slice(raw));
        new.extend(next);
        self.put(dir, &vec![0; old_length])?;
        if new.len() <= old_length {
            return self.put(dir, &new);
        }
        let at = self.append(&new);
        let at = self.long(at)?;
        self.put(slot, &at)
    }
}

fn ascii(value: Option<&str>) -> Option<(u16, Vec<u8>)> {
    value.map(|v| (ASCII, [v.as_bytes(), b"\0"].concat()))
}

/// Changes to the first directory, then to the one about the exposure.
fn tag_changes(edit: &Edit) -> (Vec<TagChange>, Vec<TagChange>) {
    let (mut main, mut shot): (Vec<TagChange>, Vec<TagChange>) = (Vec::new(), Vec::new());
    for (name, value) in &edit.changes {
        let value = value.as_deref();
        match *name {
            "title" => main.push((0x9c9b, None)),
            "description" => main.push((0x010e, ascii(value))),
            "author" => main.extend([(0x013b, ascii(value)), (0x9c9d, None)]),
            "copyright" => main.push((0x8298, ascii(value))),
            "keywords" => main.push((0x9c9e, None)),
            "date_taken" => {
                // Without a time zone or a fraction, which other formats write behind the time.
                let value = value.and_then(zoned_date).map(|v| v[..19].replace('-', ":"));
                // The fraction and the time zone belong to the old date.
                shot.extend([(0x9003, ascii(value.as_deref())), (0x9291, None), (0x9011, None)]);
            }
            _ => {}
        }
    }
    (main, shot)
}

fn edit_dirs(dirs: &mut Dirs, edit: &Edit, more: Vec<TagChange>) -> Option<()> {
    let (mut main, shot) = tag_changes(edit);
    if let Some((_, at)) = dirs.entries(dirs.u32(4)?)?.into_iter().find(|(t, _)| *t == EXIF_IFD)
        && !shot.is_empty()
    {
        dirs.edit(at + 8, shot)?;
    }
    main.extend(more);
    dirs.edit(4, main)
}

/// An EXIF block after `edit`, without the marker some formats put in front.
pub fn exif(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    let mut dirs = damaged(Dirs::new(old))?;
    damaged(edit_dirs(&mut dirs, edit, Vec::new()))?;
    Ok(dirs.data)
}

/// What a TIFF picture is made of, beside the places and lengths of its parts.
const TIFF_KNOWN: [u16; 29] = [
    254, 256, 257, 258, 259, 262, 266, 274, 277, 278, 282, 283, 284, 292, 293, 296, 301, 317, 318, 319, 320, 322, 323,
    332, 338, 339, 347, 530, 34675,
];

/// Puts the first picture of a TIFF file into a new one. Nothing the old file had outside it comes along.
fn bare_tiff(old: &[u8], profile: Option<Vec<u8>>) -> Result<Vec<u8>> {
    const UNKNOWN: &str = "this TIFF file has parts cozzle does not know; nothing was changed";
    const SUB_IFDS: u16 = 0x014a;
    const OLD_JPEG: u16 = 0x0201;
    const PROFILE: u16 = 34675;
    let dirs = Dirs::new(old).ok_or("this kind of TIFF file cannot be edited")?;
    let main = damaged(dirs.u32(4))?;
    let entries = damaged(dirs.entries(main))?;
    let next = damaged(dirs.u32(main + 2 + entries.len() * 12))?;
    if entries.iter().enumerate().any(|(n, (tag, _))| entries[..n].iter().any(|(other, _)| other == tag)) {
        return Err(UNKNOWN.into());
    }
    if next != 0 || entries.iter().any(|(tag, _)| matches!(*tag, SUB_IFDS | OLD_JPEG)) {
        return Err("this TIFF file has more than one picture, and each may hold the location; nothing was changed".into());
    }
    // Values in the byte order of the new file.
    let value = |entry: usize| -> Option<(u16, Vec<u8>)> {
        let kind = dirs.u16(entry + 2)?;
        let mut value = dirs.data.get(dirs.value(entry)?)?.to_vec();
        let width = match kind {
            5 | 10 => 4,
            _ => kind_size(kind)?,
        };
        if !dirs.little {
            value.chunks_exact_mut(width).for_each(<[u8]>::reverse);
        }
        Some((kind, value))
    };
    let numbers = |tag: u16| -> Option<Vec<usize>> {
        let (_, at) = entries.iter().find(|(t, _)| *t == tag)?;
        let (kind, value) = value(*at)?;
        let number = |b: &[u8]| b.iter().rev().fold(0, |n, b| n << 8 | usize::from(*b));
        matches!(kind, 3 | 4).then(|| value.chunks_exact(if kind == 3 { 2 } else { 4 }).map(number).collect())
    };
    let is_tiled = entries.iter().any(|(tag, _)| *tag == 324);
    let (places, lengths) = if is_tiled { (324, 325) } else { (273, 279) };
    let parts = damaged(numbers(places).zip(numbers(lengths)).filter(|(p, l)| p.len() == l.len()))?;
    let samples = numbers(277).and_then(|n| n.first().copied()).unwrap_or(1);
    let bits = numbers(258).and_then(|n| n.first().copied()).unwrap_or(1).min(16);
    let first = |tag: u16| numbers(tag).and_then(|n| n.first().copied());
    let is_jpeg = first(259) == Some(7);
    let mut pieces = Vec::new();
    for (from, length) in parts.0.iter().zip(&parts.1) {
        // Parts that overlap could ask for far more than the file holds.
        if pieces.iter().map(Vec::len).sum::<usize>() > old.len().saturating_mul(2) {
            return Err(DAMAGED.into());
        }
        let piece = damaged(old.get(*from..from.saturating_add(*length)))?;
        pieces.push(if is_jpeg { bare_jpeg(piece, None, None, false)? } else { piece.to_vec() });
    }
    let shared_tables = |value: &[u8]| -> Option<Vec<u8>> {
        let inside = value.strip_prefix(&[0xff, 0xd8])?.strip_suffix(&[0xff, 0xd9])?;
        let whole = [&[0xff, 0xd8], inside, &[0xff, 0xda, 0, 2]].concat();
        let (list, rest) = segments(&whole).ok()?;
        let mut tables = Vec::new();
        for (marker, body) in &list {
            matches!(marker, 0xc4 | 0xdb).then(|| collect_tables(&mut tables, *marker, body))??;
        }
        let (heads, streams) = segments(pieces.first()?).ok()?;
        let (_, size) = heads.iter().find(|(marker, _)| is_size(*marker))?;
        let used = Used::new(size, &scans(streams)?.1)?;
        tables.retain(|(marker, table)| used.has(*marker, table));
        (rest.len() == 4).then(|| join(tables, &[0xff, 0xd9]).ok())?
    };
    let look = first(262);
    let mut new: Vec<(u16, u16, Vec<u8>)> = Vec::new();
    for (tag, at) in entries.iter().filter(|(tag, _)| TIFF_KNOWN.contains(tag)) {
        let (kind, mut value) = damaged(value(*at))?;
        let is_used = match *tag {
            // The colors of a palette, and the numbers of a picture in brightness and two colors.
            320 => look == Some(3),
            529 | 530 | 532 => look == Some(6),
            347 => is_jpeg,
            PROFILE | 301 => false,
            _ => true,
        };
        if !is_used {
            continue;
        }
        if *tag == 347 {
            value = shared_tables(&value).ok_or(UNKNOWN)?;
        }
        let numbers = value.len() / kind_size(kind).unwrap_or(1);
        let is_fit = match tag {
            347 => kind == 7,
            320 => kind == 3 && numbers == 3 << bits,
            282 | 283 => kind == 5 && numbers == 1,
            318 => kind == 5 && numbers == 2,
            319 | 529 | 532 => kind == 5 && numbers <= 6,
            258 | 338 | 339 => kind == 3 && numbers <= samples,
            297 | 321 | 530 => kind == 3 && numbers == 2,
            _ => matches!(kind, 3 | 4) && numbers == 1,
        };
        if !is_fit {
            return Err(UNKNOWN.into());
        }
        new.push((*tag, kind, value));
    }
    new.extend(profile.map(|profile| (PROFILE, 7, profile)));
    let start = meta::TIFF_HEAD.len();
    let long = |list: &[usize]| -> Option<Vec<u8>> {
        let list = list.iter().map(|n| Some(u32::try_from(*n).ok()?.to_le_bytes()));
        Some(list.collect::<Option<Vec<_>>>()?.concat())
    };
    let sizes: Vec<usize> = pieces.iter().map(Vec::len).collect();
    new.push((lengths, 4, damaged(long(&sizes))?));
    new.push((places, 4, vec![0; parts.0.len() * 4]));
    new.sort_by_key(|(tag, ..)| *tag);
    let mut at = start + damaged(meta::directory(start, &new))?.len();
    let mut moved = Vec::new();
    for length in &sizes {
        moved.push(at);
        at = damaged(at.checked_add(*length))?.next_multiple_of(2);
    }
    let slot = damaged(new.iter_mut().find(|(tag, ..)| *tag == places))?;
    slot.2 = damaged(long(&moved))?;
    let mut out = [meta::TIFF_HEAD, &damaged(meta::directory(start, &new))?[..]].concat();
    for piece in &pieces {
        out.extend_from_slice(piece);
        out.resize(out.len().next_multiple_of(2), 0);
    }
    Ok(out)
}

fn tiff(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    let mut dirs = Dirs::new(old).ok_or("this kind of TIFF file cannot be edited")?;
    let main = damaged(dirs.u32(4))?;
    let entries = damaged(dirs.entries(main))?;
    let read = |tag| {
        let (_, at) = entries.iter().find(|(t, _)| *t == tag)?;
        Some(dirs.data[dirs.value(*at)?].to_vec())
    };
    let mut more: Vec<TagChange> = Vec::new();
    more.push((XMP_TAG, xmp(read(XMP_TAG).as_deref(), edit)?.map(|x| (BYTE, x))));
    if let Some(old) = read(IPTC_TAG) {
        more.push((IPTC_TAG, Some((7, iptc(&old, edit)?))));
    }
    if let Some(old) = read(IRB_TAG) {
        more.push((IRB_TAG, Some((BYTE, resources(&old, edit)?))));
    }
    damaged(edit_dirs(&mut dirs, edit, more))?;
    Ok(dirs.data)
}

// IPTC

/// An IPTC block without the datasets of the changed fields. XMP holds their new values.
pub fn iptc(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    let sets = |name: &str| -> &[u8] {
        match name {
            "title" => &[5],
            "description" => &[120],
            "author" => &[80],
            "copyright" => &[116],
            "keywords" => &[25],
            "date_taken" => &[55, 60],
            _ => &[],
        }
    };
    let mut new = Vec::new();
    let mut at = 0;
    while old.get(at) == Some(&0x1c) {
        let head = damaged(old.get(at..at + 5))?;
        let length = usize::from(u16::from_be_bytes([head[3], head[4]]));
        // The top bit announces a length of more than two bytes, which no text here needs.
        let whole = damaged(old.get(at..at + 5 + length).filter(|_| length < 0x8000))?;
        if head[1] != 2 || !edit.changes.iter().any(|(name, _)| sets(name).contains(&head[2])) {
            new.extend_from_slice(whole);
        }
        at += 5 + length;
    }
    Ok(new)
}

/// Photoshop's list of resources, with the IPTC one edited and its checksum dropped.
fn resources(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    let mut new = Vec::new();
    let mut at = 0;
    while old.len().saturating_sub(at) >= 12 && old[at..].iter().any(|b| *b != 0) {
        let item = &old[at..];
        // A name with its length, filled up to an even size.
        let name = (usize::from(item[6]) + 2) & !1;
        let start = 6 + name + 4;
        let length = damaged(item.get(6 + name..start).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes))? as usize;
        let body = damaged(item.get(start..start.saturating_add(length)).filter(|_| item.starts_with(b"8BIM")))?;
        let next = (start + length).next_multiple_of(2);
        match u16::from_be_bytes([item[4], item[5]]) {
            0x0404 => {
                let body = iptc(body, edit)?;
                new.extend_from_slice(&item[..6 + name]);
                new.extend((body.len() as u32).to_be_bytes());
                new.extend_from_slice(&body);
                new.resize(new.len().next_multiple_of(2), 0);
            }
            // The checksum, and copies of EXIF and XMP.
            0x0422..=0x0425 => {}
            _ => new.extend_from_slice(item.get(..next).unwrap_or(item)),
        }
        at += next;
    }
    Ok(new)
}

// JPEG

pub const EXIF_HEAD: &[u8] = b"Exif\0\0";
const XMP_HEAD: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const XMP_MORE_HEAD: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";
const XMP_MORE_IDS: usize = 40;
const IRB_HEAD: &[u8] = b"Photoshop 3.0\0";

const APP0: u8 = 0xe0;
const APP1: u8 = 0xe1;
const APP2: u8 = 0xe2;
const APP13: u8 = 0xed;

/// Marker and body of each segment in front of the picture's streams, and the streams with all behind them.
fn segments(old: &[u8]) -> Result<(Vec<(u8, Vec<u8>)>, &[u8])> {
    const SCAN: u8 = 0xda;
    let mut segments = Vec::new();
    let mut at = 2;
    loop {
        let head = damaged(old.get(at..at + 4).filter(|h| h[0] == 0xff))?;
        if head[1] == 0xff {
            at += 1;
            continue;
        }
        if head[1] == SCAN {
            return Ok((segments, &old[at..]));
        }
        let length = usize::from(u16::from_be_bytes([head[2], head[3]]));
        segments.push((head[1], damaged(old.get(at + 4..at + 2 + length))?.to_vec()));
        at += 2 + length;
    }
}

fn join(segments: Vec<(u8, Vec<u8>)>, streams: &[u8]) -> Result<Vec<u8>> {
    let mut out = vec![0xff, 0xd8];
    for (marker, body) in segments {
        let length = u16::try_from(body.len() + 2).map_err(|_| "the metadata does not fit in a JPEG file")?;
        out.extend([0xff, marker]);
        out.extend(length.to_be_bytes());
        out.extend(body);
    }
    out.extend_from_slice(streams);
    Ok(out)
}

/// The tables in a segment of them, each with its id first. None when they do not fill it.
fn split_tables(marker: u8, body: &[u8]) -> Option<Vec<&[u8]>> {
    let mut tables = Vec::new();
    let mut rest = body;
    while let Some(id) = rest.first() {
        let length = match marker {
            0xc4 => 17 + rest.get(1..17)?.iter().map(|n| usize::from(*n)).sum::<usize>(),
            _ if *id < 16 => 65,
            _ => 129,
        };
        let (table, next) = rest.split_at_checked(length)?;
        tables.push(table);
        rest = next;
    }
    Some(tables)
}

/// Adds the tables of one segment to `list`. A later one with the same id takes the place of the first.
fn collect_tables(list: &mut Vec<(u8, Vec<u8>)>, marker: u8, body: &[u8]) -> Option<()> {
    // The upper half of a quantization table's id is its precision.
    let id = |marker: u8, table: &[u8]| if marker == 0xc4 { table[0] } else { table[0] & 15 };
    for table in split_tables(marker, body)? {
        list.retain(|(m, old)| *m != marker || id(*m, old) != id(marker, table));
        list.push((marker, table.to_vec()));
    }
    Some(())
}

/// The ids of the tables in front of the picture that its parts use.
struct Used {
    quantization: Vec<u8>,
    huffman: Vec<u8>,
}

impl Used {
    /// None when a table between the scans is not used: it could hold anything.
    fn new(size: &[u8], scans: &[(u8, &[u8])]) -> Option<Self> {
        let parts = size.get(6..)?.as_chunks::<3>().0;
        let mut huffman = Vec::new();
        let (mut defined, mut waiting) = (Vec::new(), Vec::new());
        for (marker, body) in scans {
            if *marker == 0xc4 {
                for table in split_tables(*marker, body)? {
                    if waiting.contains(&table[0]) {
                        return None;
                    }
                    waiting.push(table[0]);
                    defined.push(table[0]);
                }
                continue;
            }
            let [parts @ .., first, last, step] = body.get(1..)? else { return None };
            for part in parts.as_chunks::<2>().0 {
                let dc = (*first == 0 && step >> 4 == 0).then_some(part[1] >> 4);
                let ac = (*last > 0).then_some(0x10 | part[1] & 15);
                for id in dc.into_iter().chain(ac) {
                    waiting.retain(|other| *other != id);
                    if !defined.contains(&id) {
                        huffman.push(id);
                    }
                }
            }
        }
        waiting.is_empty().then(|| Self { quantization: parts.iter().map(|part| part[2]).collect(), huffman })
    }

    fn has(&self, marker: u8, table: &[u8]) -> bool {
        if marker == 0xc4 { self.huffman.contains(&table[0]) } else { self.quantization.contains(&(table[0] & 15)) }
    }
}

fn is_size(marker: u8) -> bool {
    matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf)
}

/// Where the streams of a JPEG picture end, and the heads of its scans with the tables between them. None
/// when anything else lies there.
fn scans(streams: &[u8]) -> Option<(usize, Vec<(u8, &[u8])>)> {
    let mut at = 0;
    let mut list = Vec::new();
    loop {
        // Inside a stream, 0xff is followed by a zero or a restart mark.
        let mark = |w: &[u8]| w[0] == 0xff && !matches!(w[1], 0 | 0xff | 0xd0..=0xd7);
        at += streams.get(at..)?.windows(2).position(mark)?;
        let marker = streams[at + 1];
        if marker == 0xd9 {
            return Some((at + 2, list));
        }
        let length = usize::from(u16::from_be_bytes(streams.get(at + 2..at + 4)?.try_into().ok()?));
        let body = streams.get(at + 4..at + 2 + length)?;
        let is_scan = |parts: u8| body.len() == 4 + usize::from(parts) * 2 && parts <= 4;
        if !(marker == 0xc4 || marker == 0xda && body.first().is_some_and(|parts| is_scan(*parts))) {
            return None;
        }
        list.push((marker, body));
        at += 2 + length;
    }
}

pub fn bare_jpeg(old: &[u8], block: Option<Vec<u8>>, profile: Option<Vec<u8>>, drops_hdr: bool) -> Result<Vec<u8>> {
    const UNKNOWN: &str = "this JPEG file has parts cozzle does not know; nothing was changed";
    const PROFILE: &[u8] = b"ICC_PROFILE\0";
    const PIECE: usize = 65_000;
    let (mut segments, streams) = segments(old)?;
    let (end, scans) = scans(streams).ok_or(UNKNOWN)?;
    let mut tables = Vec::new();
    let mut size = None;
    let mut has_restarts = false;
    for (marker, body) in &segments {
        let is_fit = match *marker {
            0xc4 | 0xdb => collect_tables(&mut tables, *marker, body).is_some(),
            0xdd => !std::mem::replace(&mut has_restarts, true) && body.len() == 2,
            marker if is_size(marker) => {
                let is_fit = body.get(5).is_some_and(|parts| body.len() == 6 + usize::from(*parts) * 3 && *parts <= 4);
                size.replace(body.clone()).is_none() && is_fit
            }
            0xc0..=0xdf => false,
            _ => true,
        };
        if !is_fit {
            return Err(UNKNOWN.into());
        }
    }
    let used = size.and_then(|size| Used::new(&size, &scans)).ok_or(UNKNOWN)?;
    tables.retain(|(marker, table)| used.has(*marker, table));
    // Phones put their own notes behind the picture. Those go, but a clip or a picture is more than a detail.
    if crate::media_edit_video::contains(&streams[end..], b"ftyp") {
        return Err(MOTION.into());
    }
    if !drops_hdr && crate::media_edit_video::contains(&streams[end..], &[0xff, 0xd8, 0xff]) {
        return Err(format!(
            "this photo holds further pictures, such as HDR data, which may hold the location and would be lost for good; nothing was \
             changed; only if the user agrees to lose them, add {DROP_HDR}"
        ));
    }
    let mut seen = Vec::new();
    segments.retain_mut(|(marker, body)| match marker {
        // Only the first counts.
        0xe0 | 0xee if seen.contains(marker) => false,
        // The tables come back below, without those no part of the picture uses.
        0xc4 | 0xdb => false,
        0xc0..=0xdf => true,
        0xe0 if body.starts_with(b"JFIF\0") && body.len() >= 14 => {
            body.truncate(14);
            // No small picture behind it.
            body[12..].fill(0);
            seen.push(0xe0);
            true
        }
        0xee if body.starts_with(b"Adobe") => {
            body.truncate(12);
            seen.push(0xee);
            true
        }
        _ => false,
    });
    if let Some(block) = block {
        let place = usize::from(segments.first().is_some_and(|(marker, _)| *marker == APP0));
        segments.insert(place, (APP1, [EXIF_HEAD, &block].concat()));
    }
    let place = segments.iter().position(|(marker, _)| is_size(*marker)).unwrap_or(segments.len());
    segments.splice(place..place, tables);
    let profile = profile.unwrap_or_default();
    let count = u8::try_from(profile.len().div_ceil(PIECE)).map_err(|_| DAMAGED)?;
    let place = segments.iter().position(|(marker, _)| !matches!(*marker, APP0 | APP1)).unwrap_or(segments.len());
    let pieces = (1..=count).zip(profile.chunks(PIECE)).map(|(n, piece)| (APP2, [PROFILE, &[n, count], piece].concat()));
    segments.splice(place..place, pieces);
    join(segments, &streams[..end])
}

fn jpeg(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    let (segments, streams) = segments(old)?;
    let packet = segments.iter().find_map(|(m, body)| body.strip_prefix(XMP_HEAD).filter(|_| *m == APP1));
    let mut packet = xmp(packet, edit)?;
    // What does not fit into one packet goes on in further parts, each with an id, a length and a place.
    let more = segments.iter().filter_map(|(m, body)| body.strip_prefix(XMP_MORE_HEAD).filter(|_| *m == APP1)?.get(XMP_MORE_IDS..));
    let more = more.collect::<Vec<_>>().concat();
    if let Some((name, _)) = meta::xmp(&more).into_iter().find(|(name, _)| edit.get(name).is_some()) {
        return Err(format!("{name} is in a long XMP block that cozzle cannot change; nothing was changed"));
    }
    let mut new: Vec<(u8, Vec<u8>)> = Vec::new();
    let has_more = segments.iter().any(|(_, body)| body.starts_with(b"MPF\0"));
    for (marker, body) in &segments {
        let body = match *marker {
            APP1 if body.starts_with(EXIF_HEAD) => Some([EXIF_HEAD, &exif(&body[EXIF_HEAD.len()..], edit)?].concat()),
            APP1 if body.starts_with(XMP_HEAD) => packet.take().map(|p| [XMP_HEAD, &p].concat()),
            APP13 if body.starts_with(IRB_HEAD) => {
                let list = resources(&body[IRB_HEAD.len()..], edit)?;
                let mut new_body = [IRB_HEAD, &list].concat();
                // Filled up to its old size, as the places of further pictures count from in front of it.
                if has_more && new_body.len() < body.len() {
                    new_body.resize(body.len(), 0);
                }
                (has_more || !list.is_empty()).then_some(new_body)
            }
            _ => Some(body.clone()),
        };
        new.extend(body.map(|body| (*marker, body)));
    }
    if let Some(packet) = packet {
        let first = |(m, b): &(u8, Vec<u8>)| *m != APP0 && !(*m == APP1 && b.starts_with(EXIF_HEAD));
        let place = new.iter().position(first).unwrap_or(new.len());
        new.insert(place, (APP1, [XMP_HEAD, &packet].concat()));
    }
    // A list of further pictures counts their places from itself.
    let rest = |list: &[(u8, Vec<u8>)]| {
        let place = list.iter().position(|(_, body)| body.starts_with(b"MPF\0"));
        place.map(|n| list[n..].iter().map(|(_, body)| body.len() + 4).sum::<usize>())
    };
    if rest(&segments) != rest(&new) {
        return Err("the pictures inside this file would be lost; nothing was changed".into());
    }
    join(new, streams)
}

// PNG

fn crc(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| if crc & 1 == 1 { crc >> 1 ^ 0xedb8_8320 } else { crc >> 1 })
    })
}

/// Chunks that tell how the picture looks and moves, with the bytes each has.
const PNG_KNOWN: [(&[u8], usize); 8] =
    [(b"gAMA", 4), (b"cHRM", 32), (b"sRGB", 1), (b"cICP", 4), (b"mDCV", 24), (b"cLLI", 8), (b"pHYs", 9), (b"acTL", 8)];
const PNG_XMP: &[u8] = b"XML:com.adobe.xmp\0";

/// Kind and body of each chunk up to the last one of the picture.
fn chunks(old: &[u8]) -> Result<Vec<(&[u8], &[u8])>> {
    let mut chunks = Vec::new();
    let mut at = 8;
    while at < old.len() && chunks.last().is_none_or(|(kind, _)| *kind != b"IEND") {
        let length = damaged(old.get(at..at + 4).and_then(|b| b.try_into().ok()).map(u32::from_be_bytes))? as usize;
        let body = damaged(old.get(at + 8..(at + 8).saturating_add(length)))?;
        chunks.push((&old[at + 4..at + 8], body));
        at += 12 + length;
    }
    Ok(chunks)
}

fn chunk(kind: &[u8], body: &[u8]) -> Vec<u8> {
    let sum = crc(&[kind, body].concat());
    [&(body.len() as u32).to_be_bytes()[..], kind, body, &sum.to_be_bytes()].concat()
}

/// Whether the pieces of a packed picture end where its last row ends.
fn is_whole_picture(head: &[u8], (width, height): (u32, u32), pieces: &[&[u8]]) -> bool {
    let (Some(depth), Some(color), Some(is_woven)) = (head.get(8), head.get(9), head.get(12)) else { return false };
    let samples = match color {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        _ => 4,
    };
    let bits = u64::from(*depth) * samples;
    // Each pass: its first column and row, and the steps to the next.
    let passes: &[[u32; 4]] = match is_woven {
        0 => &[[0, 0, 1, 1]],
        _ => &[[0, 0, 8, 8], [4, 0, 8, 8], [0, 4, 4, 8], [2, 0, 4, 4], [0, 2, 2, 4], [1, 0, 2, 2], [0, 1, 1, 2]],
    };
    let size = passes.iter().map(|[x, y, across, down]| {
        let (columns, rows) = (width.saturating_sub(*x).div_ceil(*across), height.saturating_sub(*y).div_ceil(*down));
        if columns == 0 { 0 } else { u64::from(rows).saturating_mul(1 + (u64::from(columns) * bits).div_ceil(8)) }
    });
    let size = size.fold(0, u64::saturating_add);
    let mut reader = flate2::Decompress::new(true);
    let mut room = vec![0; 64 * 1024];
    let mut has_ended = false;
    for piece in pieces {
        let mut rest = *piece;
        while !rest.is_empty() {
            let (read, made) = (reader.total_in(), reader.total_out());
            let Ok(status) = reader.decompress(rest, &mut room, flate2::FlushDecompress::None) else { return false };
            let read = (reader.total_in() - read) as usize;
            if has_ended || reader.total_out() > size || (read == 0 && reader.total_out() == made) {
                return false;
            }
            has_ended = status == flate2::Status::StreamEnd;
            rest = &rest[read..];
        }
    }
    // The last bytes may be read and not unpacked yet.
    while !has_ended {
        let made = reader.total_out();
        let Ok(status) = reader.decompress(&[], &mut room, flate2::FlushDecompress::None) else { return false };
        has_ended = status == flate2::Status::StreamEnd;
        if reader.total_out() > size || (!has_ended && reader.total_out() == made) {
            return false;
        }
    }
    reader.total_out() == size
}

fn bare_png(old: &[u8], block: Option<Vec<u8>>, profile: Option<Vec<u8>>) -> Result<Vec<u8>> {
    use std::io::Write as _;
    const UNKNOWN: &str = "this PNG file has parts cozzle does not know; nothing was changed";
    let chunks = chunks(old)?;
    let Some((b"IHDR", head)) = chunks.first().filter(|(_, body)| body.len() == 13) else { return Err(DAMAGED.into()) };
    let size = |body: &[u8], at: usize| Some((long(body, at)?, long(body, at + 4)?));
    let mut out = [&old[..8], &chunk(b"IHDR", head)].concat();
    out.extend(block.iter().flat_map(|block| chunk(b"eXIf", block)));
    if let Some(profile) = profile {
        let mut packed = flate2::write::ZlibEncoder::new(b"ICC\0\0".to_vec(), flate2::Compression::default());
        packed.write_all(&profile).map_err(text)?;
        out.extend(chunk(b"iCCP", &packed.finish().map_err(text)?));
    }
    let mut seen: Vec<&[u8]> = Vec::new();
    // The pictures: the first one, and each further one of an animation.
    let mut pictures: Vec<((u32, u32), Vec<&[u8]>)> = vec![(damaged(size(head, 0))?, Vec::new())];
    let mut colors = 0;
    for (kind, body) in &chunks[1..] {
        let is_once = !matches!(*kind, b"IDAT" | b"fcTL" | b"fdAT");
        let is_first = !seen.contains(kind);
        let is_before = !seen.contains(&&b"IDAT"[..]);
        let exact = match *kind {
            // Only a hint where the picture has its own colors.
            b"PLTE" if head[9] != 3 => continue,
            b"PLTE" => {
                colors = body.len() / 3;
                is_before && body.len().is_multiple_of(3) && (1..=256).contains(&colors)
            }
            b"tRNS" => is_before && body.len() == match head[9] { 0 => 2, 2 => 6, _ => body.len().min(colors).max(1) },
            b"IDAT" => {
                pictures[0].1.push(body);
                is_first || seen.last() == Some(&&b"IDAT"[..])
            }
            b"fcTL" => {
                let ((width, height), (left, top)) = damaged(size(body, 4).zip(size(body, 12)))?;
                let whole = pictures[0].0;
                if !is_before {
                    pictures.push(((width, height), Vec::new()));
                }
                let is_inside = |from: u32, length: u32, whole: u32| from.checked_add(length).is_some_and(|end| end <= whole);
                body.len() == 26 && is_inside(left, width, whole.0) && is_inside(top, height, whole.1)
            }
            b"fdAT" => {
                let last = pictures.len() - 1;
                pictures[last].1.push(damaged(body.get(4..))?);
                last > 0
            }
            b"IEND" => body.is_empty(),
            _ => match PNG_KNOWN.iter().find(|(known, _)| known == kind) {
                Some((_, length)) => is_before && body.len() == *length,
                None => continue,
            },
        };
        if !exact || (is_once && !is_first) {
            return Err(UNKNOWN.into());
        }
        seen.push(kind);
        out.extend(chunk(kind, body));
    }
    let is_whole = pictures.iter().all(|(size, pieces)| is_whole_picture(head, *size, pieces));
    if is_whole && seen.last() == Some(&&b"IEND"[..]) { Ok(out) } else { Err(UNKNOWN.into()) }
}

fn long(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?))
}

fn png(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    /// The words PNG itself gives these fields.
    fn keyword(name: &str) -> &'static str {
        match name {
            "title" => "Title",
            "description" => "Description",
            "author" => "Author",
            "copyright" => "Copyright",
            "date_taken" => "Creation Time",
            _ => "",
        }
    }
    let mut decoder = image::codecs::png::PngDecoder::with_limits(Cursor::new(old), crate::media::limits())
        .map_err(|_| DAMAGED)?;
    let mut packet = decoder.xmp_metadata().ok().flatten();
    // Some programs write it behind the picture, where the decoder does not look.
    if packet.is_none()
        && let Some(late) = chunks(old)?.iter().find_map(|(kind, body)| body.strip_prefix(PNG_XMP).filter(|_| *kind == b"iTXt"))
    {
        let late = late
            .strip_prefix(&[0; 4])
            .ok_or("the XMP block of this file is written in a way cozzle cannot change; nothing was changed")?;
        packet = Some(late.to_vec());
    }
    let packet = xmp(packet.as_deref(), edit)?;
    let mut out = old[..8].to_vec();
    for (kind, body) in chunks(old)? {
        let name = body.split(|b| *b == 0).next().unwrap_or_default();
        match kind {
            b"iTXt" if body.starts_with(PNG_XMP) => {}
            b"tEXt" | b"zTXt" | b"iTXt" if edit.changes.iter().any(|(field, _)| name == keyword(field).as_bytes()) => {}
            b"eXIf" => out.extend(chunk(kind, &exif(body, edit)?)),
            _ => out.extend(chunk(kind, body)),
        }
        if kind == b"IHDR"
            && let Some(packet) = &packet
        {
            // Not compressed, no language, no translated name.
            out.extend(chunk(b"iTXt", &[PNG_XMP, &[0; 4], packet].concat()));
        }
    }
    Ok(out)
}

// WebP

type Riff = Vec<([u8; 4], Vec<u8>)>;

/// Kind and body of each chunk in `data`.
fn riff(data: &[u8]) -> Result<Riff> {
    let mut chunks = Vec::new();
    let mut at = 0;
    while at + 8 <= data.len() {
        let kind = damaged(data[at..at + 4].try_into().ok())?;
        let length = u32::from_le_bytes(damaged(data[at + 4..at + 8].try_into().ok())?) as usize;
        chunks.push((kind, damaged(data.get(at + 8..(at + 8).saturating_add(length)))?.to_vec()));
        at += 8 + length.next_multiple_of(2);
    }
    Ok(chunks)
}

fn join_riff(chunks: &Riff) -> Vec<u8> {
    let mut out = Vec::new();
    for (kind, body) in chunks {
        out.extend(kind);
        out.extend((body.len() as u32).to_le_bytes());
        out.extend(body);
        out.resize(out.len().next_multiple_of(2), 0);
    }
    out
}

fn join_webp(chunks: &Riff) -> Result<Vec<u8>> {
    let body = join_riff(chunks);
    let length = u32::try_from(body.len() + 4).map_err(|_| DAMAGED)?;
    Ok([b"RIFF", &length.to_le_bytes()[..], b"WEBP", &body].concat())
}

fn bare_webp(old: &[u8], block: Option<Vec<u8>>, profile: Option<Vec<u8>>) -> Result<Vec<u8>> {
    const UNKNOWN: &str = "this WebP file has parts cozzle does not know; nothing was changed";
    const HAS_PROFILE: u8 = 0x20;
    /// Whether it has see-through parts, and whether it moves.
    const LOOKS: u8 = 0x12;
    /// A frame starts with its place, size and time; chunks follow.
    const FRAME_HEAD: usize = 16;
    type Chunks = Vec<([u8; 4], Vec<u8>)>;
    let count = |list: &Chunks, kind: &[u8; 4]| list.iter().filter(|(k, _)| k == kind).count();
    let is_picture = |list: &Chunks| count(list, b"VP8 ") + count(list, b"VP8L") == 1 && count(list, b"ALPH") <= count(list, b"VP8 ");
    let mut chunks = riff(damaged(old.get(12..))?)?;
    let has_exif_head = chunks.iter().any(|(kind, body)| kind == b"EXIF" && body.starts_with(EXIF_HEAD));
    let exif_head = if has_exif_head { EXIF_HEAD } else { &b""[..] };
    chunks.retain(|(kind, _)| matches!(kind, b"VP8X" | b"VP8 " | b"VP8L" | b"ALPH" | b"ANIM" | b"ANMF"));
    // Without this mark nothing reads the see-through parts.
    let has_holes = chunks.first().is_some_and(|(kind, body)| kind == b"VP8X" && body.first().is_some_and(|b| b & 0x10 != 0));
    let is_shown = |kind: &[u8; 4]| kind != b"ALPH" || has_holes;
    let is_behind = |list: &Chunks| list.windows(2).any(|two| two[1].0 == *b"ALPH" && two[0].0 == *b"VP8 ");
    chunks.retain(|(kind, _)| is_shown(kind));
    for (_, body) in chunks.iter_mut().filter(|(kind, _)| kind == b"ANMF") {
        let mut inner = riff(damaged(body.get(FRAME_HEAD..))?)?;
        inner.retain(|(kind, _)| matches!(kind, b"VP8 " | b"VP8L" | b"ALPH") && is_shown(kind));
        if !is_picture(&inner) || is_behind(&inner) {
            return Err(UNKNOWN.into());
        }
        body.truncate(FRAME_HEAD);
        body.extend(join_riff(&inner));
    }
    let moves = count(&chunks, b"ANIM") == 1 && count(&chunks, b"ANMF") > 0;
    let pictures = count(&chunks, b"VP8 ") + count(&chunks, b"VP8L") + count(&chunks, b"ALPH");
    let is_still = count(&chunks, b"ANIM") + count(&chunks, b"ANMF") == 0 && is_picture(&chunks);
    let sizes = chunks.iter().all(|(kind, body)| match kind {
        b"VP8X" => body.len() == 10,
        b"ANIM" => body.len() == 6,
        _ => true,
    });
    if !(is_still || (moves && pictures == 0)) || is_behind(&chunks) || !sizes || count(&chunks, b"VP8X") > 1 {
        return Err(UNKNOWN.into());
    }
    if let Some((_, head)) = chunks.first_mut().filter(|(kind, _)| kind == b"VP8X") {
        head[0] = head[0] & LOOKS | if profile.is_some() { HAS_PROFILE } else { 0 };
        head[1..4].fill(0);
        chunks.splice(1..1, profile.map(|profile| (*b"ICCP", profile)));
    }
    chunks.extend(block.map(|block| (*b"EXIF", [exif_head, &block].concat())));
    join_webp(&chunks)
}

fn webp(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    const HAS_XMP: u8 = 4;
    const HAS_EXIF: u8 = 8;
    const HAS_ALPHA: u8 = 16;
    let mut chunks = riff(damaged(old.get(12..))?)?;
    let packet = chunks.iter().find(|(k, _)| k == b"XMP ").map(|(_, body)| body.as_slice());
    let packet = xmp(packet, edit)?;
    chunks.retain(|(k, _)| k != b"XMP ");
    for (_, body) in chunks.iter_mut().filter(|(k, _)| k == b"EXIF") {
        // Some programs write this head here too. Without it, readers would start to turn the picture.
        let head = if body.starts_with(EXIF_HEAD) { EXIF_HEAD } else { &b""[..] };
        *body = [head, &exif(&body[head.len()..], edit)?].concat();
    }
    let has_exif = chunks.iter().any(|(k, _)| k == b"EXIF");
    if chunks.first().is_some_and(|(k, _)| k != b"VP8X") && (packet.is_some() || has_exif) {
        // The short form has no room for metadata; its head is written out.
        let decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(old)).map_err(|_| DAMAGED)?;
        let (width, height) = decoder.dimensions();
        let mut head = vec![if decoder.color_type().has_alpha() { HAS_ALPHA } else { 0 }, 0, 0, 0];
        head.extend_from_slice(&(width - 1).to_le_bytes()[..3]);
        head.extend_from_slice(&(height - 1).to_le_bytes()[..3]);
        chunks.insert(0, (*b"VP8X", head));
    }
    if let Some((_, head)) = chunks.first_mut().filter(|(k, _)| k == b"VP8X") {
        let flags = damaged(head.first_mut())?;
        *flags &= !(HAS_XMP | HAS_EXIF);
        *flags |= if packet.is_some() { HAS_XMP } else { 0 } | if has_exif { HAS_EXIF } else { 0 };
    }
    chunks.extend(packet.map(|p| (*b"XMP ", p)));
    join_webp(&chunks)
}

/// `cozzle media info|set|remove <file> ...`, for files inside the workspace at `root`. `trash` gets the
/// folder it may work in and the file.
pub fn command(
    words: &[String],
    flags: &std::collections::HashMap<String, String>,
    root: &Path,
    trash: fn(&Path, &Path) -> Result<()>,
    allowed: Option<&[u8]>,
) -> Result<serde_json::Value> {
    const LONG: &str = "too long to be listed before it goes; remove it first; nothing was changed";
    const LIMIT: &str = "only the details of the file are cleaned, not what the content shows or says, nor data someone hid in the \
                         picture or stream itself";
    const NOTE: &str = "texts, the camera and details cozzle cannot read were removed too, as they may tell the location; check the \
                        values in also_removed and set the harmless ones again";
    const STILL_THERE: &str = "the file was not changed; any location in it is still there";
    const KEPT: &str = "the original in the Trash still has everything, also any location";
    const USAGE: &str = "media info <file> | set <file> name=value... | remove <file> <field>...|all [--drop-hdr]; \
                         [--replace-for-good] for set and remove";
    let [action, file, rest @ ..] = words else { return Err(USAGE.into()) };
    let path = dunce::canonicalize(file).map_err(|e| format!("{file}: {e}"))?;
    let root = dunce::canonicalize(root).map_err(text)?;
    if !path.starts_with(&root) {
        return Err(format!("{file} is outside this workspace"));
    }
    if !crate::media::is_media(&path) {
        return Err(format!("{file} is not an image or video file"));
    }
    let mut edit = match action.as_str() {
        "info" if rest.is_empty() => None,
        "set" => Some(Edit::set(rest)?),
        "remove" => Some(Edit::remove(rest)?),
        _ => return Err(USAGE.into()),
    };
    if let Some(edit) = &mut edit {
        edit.drops_hdr = flags.contains_key(DROP_HDR);
    }
    let is_kept = !flags.contains_key(FOR_GOOD);
    let read = || if crate::media::is_video(&path) { crate::media::load_video(&path).0 } else { crate::media::load(&path).details };
    let before = if edit.as_ref().is_some_and(|e| e.drops_place() && !e.is_all) { read() } else { Vec::new() };
    let is_asked = |name: &str| edit.as_ref().is_some_and(|e| e.get(name).is_some());
    if let Some((name, _)) = before.iter().find(|(name, value)| !is_asked(name) && value.ends_with('…') && value.chars().count() >= meta::MAX_FIELD) {
        return Err(format!("{name} is {LONG}"));
    }
    if let Some(edit) = &edit {
        let done = apply(&path, edit, is_kept.then_some(&|file| trash(&root, file)), allowed);
        done.map_err(|why| if edit.drops_place() { format!("{}; {STILL_THERE}", why.trim_end_matches("; nothing was changed")) } else { why })?;
    }
    let (details, problem) = if crate::media::is_video(&path) {
        let (details, read) = crate::media::load_video(&path);
        (details, read.err())
    } else {
        let loaded = crate::media::load(&path);
        (loaded.details, loaded.picture.err())
    };
    let is_gone = |name: &str| name != "location" && details.iter().all(|(n, _)| *n != name);
    let lost = before.into_iter().filter(|(name, _)| is_gone(name) && !is_asked(name));
    let lost: serde_json::Map<_, _> = lost.map(|(name, value)| (name.to_owned(), value.into())).collect();
    let mut out = serde_json::Map::new();
    out.insert("file".into(), path.to_string_lossy().into());
    out.extend(details.into_iter().map(|(name, value)| (name.to_owned(), value.into())));
    if let Some(problem) = problem {
        out.insert("problem".into(), problem.text().into());
    }
    out.insert("editable".into(), editable(&path).join(", ").into());
    if edit.is_some() {
        out.insert("original".into(), if is_kept { "trash" } else { "replaced" }.into());
    }
    if let Some(edit) = edit.filter(Edit::drops_place) {
        let notes = [(!edit.is_all).then_some(NOTE), Some(LIMIT), is_kept.then_some(KEPT)];
        out.insert("note".into(), notes.into_iter().flatten().collect::<Vec<_>>().join("; ").into());
        if !lost.is_empty() {
            out.insert("also_removed".into(), lost.into());
        }
    }
    Ok(out.into())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::media_meta::GPS_IFD;

    fn contains(data: &[u8], part: &[u8]) -> bool {
        data.windows(part.len()).any(|w| w == part)
    }

    use image::{ImageEncoder as _, RgbaImage};

    fn set(words: &[&str]) -> Edit {
        Edit::set(&words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>()).expect("a valid edit")
    }

    fn remove(words: &[&str]) -> Edit {
        Edit::remove(&words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>()).expect("a valid edit")
    }

    /// Nothing of a test goes to the user's Trash.
    fn apply(path: &Path, edit: &Edit) -> Result<()> {
        super::apply(path, edit, None, None)
    }

    /// A Trash in the folder of the workspace.
    fn own_trash(root: &Path, path: &Path) -> Result<()> {
        std::fs::rename(path, root.join("trash")).map_err(text)
    }

    fn command(words: &[String], root: &Path) -> Result<serde_json::Value> {
        super::command(words, &std::collections::HashMap::new(), root, own_trash, None)
    }

    struct Folder(std::path::PathBuf);

    impl Folder {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("cozzle-edit-{}", crate::ipc::token()));
            std::fs::create_dir(&dir).expect("temp dir is writable");
            Self(dunce::canonicalize(dir).expect("just made"))
        }

        fn put(&self, name: &str, bytes: &[u8]) -> std::path::PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, bytes).expect("temp dir is writable");
            path
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A noisy picture in each format that can be edited, with a camera, a date and a place where the
    /// encoder can write them.
    fn samples() -> Vec<(&'static str, Vec<u8>)> {
        let noise = |x: u32, y: u32| image::Rgba([(x * 7) as u8, (y * 13) as u8, (x * y) as u8, 255 - (x % 5) as u8 * 20]);
        let picture = RgbaImage::from_fn(40, 30, noise);
        let opaque = DynamicImage::from(picture.clone()).into_rgb8();
        let exif = meta::tests::sample_exif();
        let mut png = Vec::new();
        let mut encoder = image::codecs::png::PngEncoder::new(&mut png);
        encoder.set_exif_metadata(exif.clone()).expect("PNG holds EXIF");
        encoder.write_image(&picture, 40, 30, image::ExtendedColorType::Rgba8).expect("encodes");
        let mut jpeg = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut jpeg);
        encoder.set_exif_metadata(exif.clone()).expect("JPEG holds EXIF");
        encoder.write_image(&opaque, 40, 30, image::ExtendedColorType::Rgb8).expect("encodes");
        let mut webp = Vec::new();
        let encoder = image::codecs::webp::WebPEncoder::new_lossless(&mut webp);
        encoder.write_image(&picture, 40, 30, image::ExtendedColorType::Rgba8).expect("encodes");
        let mut tiff = Cursor::new(Vec::new());
        DynamicImage::from(picture).write_to(&mut tiff, ImageFormat::Tiff).expect("encodes");
        vec![("a.png", png), ("a.jpg", jpeg), ("a.webp", webp), ("a.tiff", tiff.into_inner())]
    }

    fn facts(path: &Path) -> std::collections::HashMap<&'static str, String> {
        let loaded = crate::media::load(path);
        assert!(loaded.picture.is_ok(), "{}", path.display());
        loaded.details.into_iter().collect()
    }

    fn decoded(bytes: &[u8]) -> DynamicImage {
        image::load_from_memory(bytes).expect("decodes")
    }

    #[test]
    fn every_field_is_written_changed_and_removed_in_every_format() {
        let dir = Folder::new();
        for (name, bytes) in samples() {
            let path = dir.put(name, &bytes);
            let first = [
                "title=A <b> & \"c\"", "description=하늘 아래", "author=Kim", "copyright=2026", "keywords=sky, hill",
                "date_taken=2025-01-02 03:04:05",
            ];
            apply(&path, &set(&first)).unwrap_or_else(|e| panic!("{name}: {e}"));
            let after = facts(&path);
            for word in first {
                let (field, value) = word.split_once('=').expect("a pair");
                assert_eq!(after.get(field).map(String::as_str), Some(value), "{name} {field}");
            }
            apply(&path, &set(&["title=Second", "author="])).expect("edits again");
            let after = facts(&path);
            assert_eq!(after["title"], "Second", "{name}");
            assert!(!after.contains_key("author") && after["copyright"] == "2026", "{name}");
            assert_eq!(after.contains_key("camera"), matches!(name, "a.png" | "a.jpg"), "{name}");
            apply(&path, &remove(&["all"])).expect("removes all");
            let after = facts(&path);
            let left: Vec<_> = FIELDS.iter().chain(&["camera", "exposure"]).filter(|f| after.contains_key(**f)).collect();
            assert!(left.is_empty(), "{name}: {left:?}");
            assert_eq!(decoded(&std::fs::read(&path).expect("reads")), decoded(&bytes), "{name}");
            assert_eq!(std::fs::read_dir(&dir.0).expect("lists").count(), 1, "{name} leaves no copy");
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn a_removed_place_is_gone_from_the_bytes_and_the_rest_stays() {
        let dir = Folder::new();
        // The minutes and seconds of the sample's place, as EXIF stores them.
        let secret = [5940u32.to_le_bytes(), 100u32.to_le_bytes()].concat();
        for (name, bytes) in samples().into_iter().take(2) {
            assert!(contains(&bytes, &secret));
            let path = dir.put(name, &bytes);
            apply(&path, &remove(&["location"])).expect("removes the place");
            let after = facts(&path);
            assert!(!after.contains_key("location"), "{name}");
            assert_eq!(after["exposure"], "1/250 s, f/2.8, ISO 100, 35 mm", "{name}");
            assert!(!contains(&std::fs::read(&path).expect("reads"), &secret), "{name}");
        }
    }

    #[test]
    fn other_blocks_survive_and_stale_copies_go() {
        let (_, jpeg) = samples().remove(1);
        let iptc = [&b"\x1c\x02\x05\0\x03Old"[..], b"\x1c\x02\x69\0\x04Head"].concat();
        let resource = [&b"8BIM\x04\x04\0\0"[..], &(iptc.len() as u32).to_be_bytes(), &iptc].concat();
        let body = [IRB_HEAD, &resource, &[0; 1][..iptc.len() % 2]].concat();
        let segment = |marker: u8, body: &[u8]| [&[0xff, marker], &(body.len() as u16 + 2).to_be_bytes()[..], body].concat();
        let packet = format!(
            "<x:xmpmeta xmlns:x='adobe:ns:meta/'><r:RDF xmlns:r='{RDF}'><r:Description r:about='' xmlns:d='{DC}' \
             xmlns:e='{XMP_EXIF}' e:GPSLatitude='37,33N' e:Flash='1'><d:title>Old</d:title><d:format>image/jpeg</d:format>\
             </r:Description></r:RDF></x:xmpmeta>"
        );
        let file = [
            &jpeg[..2], &segment(0xe1, &[XMP_HEAD, packet.as_bytes()].concat()), &segment(0xed, &body),
            &segment(0xee, b"Adobe\0\x64\0\0\0\0\x01"), &jpeg[2..],
        ]
        .concat();
        let new = image(&file, &set(&["title=New"])).expect("edits");
        assert!(!contains(&new, b"Old"));
        for kept in [&b"Head"[..], b"image/jpeg", b"Flash", b"Adobe\0\x64", b"New", b"GPSLatitude"] {
            assert!(contains(&new, kept), "{:?}", String::from_utf8_lossy(kept));
        }
        assert_eq!(new.windows(XMP_HEAD.len()).filter(|w| *w == XMP_HEAD).count(), 1);
    }

    /// Says where it is in every way a block of text can.
    const PLACES: &str = "GPSLatitude 37.5 longitude 126.9 City Seoul";

    fn crowded_packet() -> Vec<u8> {
        format!(
            "<x:xmpmeta xmlns:x='adobe:ns:meta/'><r:RDF xmlns:r='{RDF}'><r:Description xmlns:m='http://maker/' xmlns:d='{DC}' \
             m:GpsLatitude='37.5' m:City='Seoul'><d:title>Kept</d:title><d:description>{PLACES}</d:description>\
             <m:Where><r:Description m:Lat='37.5' m:Town='Seoul'/></m:Where></r:Description></r:RDF></x:xmpmeta>"
        )
        .into_bytes()
    }

    /// `file` with a place in every part the format has, and the parts that must be gone afterwards.
    fn crowded(name: &str, file: &[u8]) -> Vec<u8> {
        let segment = |marker: u8, body: &[u8]| [&[0xff, marker], &(body.len() as u16 + 2).to_be_bytes()[..], body].concat();
        let iptc = [&b"\x1c\x02\x5a\0\x05Seoul"[..], &b"8BIM"[..0]].concat();
        let resource = [IRB_HEAD, b"8BIM\x04\x04\0\0", &(iptc.len() as u32).to_be_bytes(), &iptc].concat();
        match name {
            "a.jpg" => [
                &file[..2],
                &segment(0xe1, &[XMP_HEAD, &crowded_packet()].concat()),
                &segment(0xe1, &[b"http://ns.adobe.com/xmp/extension/\0", PLACES.as_bytes()].concat()),
                &segment(0xe6, b"GoPro\0GPS5 Seoul"),
                &segment(0xe2, b"Maker\0Seoul"),
                &segment(0xed, &resource),
                &segment(0xfe, PLACES.as_bytes()),
                &segment(0xfe, &meta::tests::sample_exif()),
                &file[2..],
            ]
            .concat(),
            "a.png" => {
                let text = |keyword: &str| [keyword.as_bytes(), b"\0", PLACES.as_bytes()].concat();
                let parts = [
                    chunk(b"iTXt", &[PNG_XMP, &[0; 4], &crowded_packet()].concat()),
                    chunk(b"tEXt", &text("Comment")), chunk(b"tEXt", &text("GPSPosition")), chunk(b"tEXt", b"Where\0Seoul"),
                    chunk(b"iTXt", b"City\0\0\0\0\0Seoul"), chunk(b"zTXt", b"Where\0\0Seoul"),
                    chunk(b"tEXt", b"Raw profile type exif\0Seoul"), chunk(b"caBX", b"Seoul"),
                ];
                [&file[..33], &parts.concat(), &file[33..], b"Seoul"].concat()
            }
            "a.webp" => {
                let mut chunks = riff(&file[12..]).expect("chunks");
                chunks.push((*b"EXIF", meta::tests::sample_exif()));
                chunks.push((*b"XMP ", crowded_packet()));
                chunks.push((*b"MAKR", b"Seoul".to_vec()));
                webp(&join_webp(&chunks).expect("joins"), &set(&["author=Kim"])).expect("a whole file")
            }
            _ => {
                // The GPS directory, a map's corner and a maker's note behind tags of the first directory.
                let mut dirs = Dirs::new(file).expect("a TIFF file");
                let place = dirs.append(&meta::directory(0, &[(1, 2, b"N\0".to_vec())]).expect("a directory"));
                let place = dirs.long(place).expect("an offset").to_vec();
                let text = |tag, text: &[u8]| (tag, Some((BYTE, text.to_vec())));
                let tags = vec![
                    text(XMP_TAG, &crowded_packet()), text(0x830e, b"Seoul map"), text(IPTC_TAG, &iptc),
                    text(0x8482, b"Seoul tie"), (GPS_IFD, Some((4, place))), text(0x927c, b"Seoul note"), text(0xc4a5, b"Seoul print"),
                ];
                dirs.edit(4, tags).expect("edits");
                [dirs.data, b"Seoul".to_vec()].concat()
            }
        }
    }

    #[test]
    fn a_place_is_gone_from_every_part_of_every_format() {
        for (name, bytes) in samples() {
            let file = crowded(name, &bytes);
            assert!(contains(&file, b"Seoul") && holds_place(&file), "{name}");
            for (edit, is_all) in [(remove(&["location"]), false), (remove(&["all"]), true)] {
                let new = image(&file, &edit).unwrap_or_else(|e| panic!("{name}: {e}"));
                assert!(!contains(&new, b"Seoul") && !contains(&new, b"37.5") && !holds_place(&new), "{name}");
                assert!(!contains(&new, b"Kept"), "{name}: {is_all}: no old text stays");
                assert_eq!(decoded(&new), decoded(&bytes), "{name}");
            }
        }
    }

    /// Changes each byte of `file` in turn. One that makes no difference once the place is removed must
    /// make none once everything is removed.
    pub fn all_clears_more(file: &[u8], edited: impl Fn(&[u8], &Edit) -> Result<Vec<u8>>) {
        let (place, all) = (remove(&["location"]), remove(&["all"]));
        let (less, more) = (edited(file, &place).expect("edits"), edited(file, &all).expect("edits"));
        let mut cleared = 0;
        // Every fifth byte still meets each field that could hold a text.
        for at in (0..file.len()).step_by(5) {
            let mut other = file.to_vec();
            other[at] ^= 0x15;
            if edited(&other, &place).is_ok_and(|new| new == less) {
                cleared += 1;
                assert!(edited(&other, &all).is_ok_and(|new| new == more), "byte {at} of {} is left", file.len());
            }
        }
        assert!(cleared > 0);
    }

    #[test]
    fn removing_all_clears_what_removing_the_place_clears() {
        for (name, bytes) in samples() {
            all_clears_more(&crowded(name, &bytes), image);
        }
    }

    #[test]
    fn a_png_in_many_pieces_is_whole_and_a_huge_frame_is_refused() {
        // Packs well, so a few bytes at the end unpack to more than the room for one step.
        for (width, height) in [(300, 300), (700, 400), (1, 1)] {
            let mut bytes = Vec::new();
            let picture: Vec<u8> = (0..width * height * 3).map(|n| if n < 9000 { (n * n % 251) as u8 } else { 7 }).collect();
            let encoder = image::codecs::png::PngEncoder::new(&mut bytes);
            image::ImageEncoder::write_image(encoder, &picture, width, height, image::ExtendedColorType::Rgb8).expect("encodes");
            let list = chunks(&bytes).expect("chunks");
            let packed: Vec<u8> = list.iter().filter(|(kind, _)| *kind == b"IDAT").flat_map(|(_, body)| body.to_vec()).collect();
            let head = list[0].1;
            for at in (1..packed.len()).rev().take(40).chain([1, packed.len() / 2]) {
                let (one, two) = packed.split_at(at);
                assert!(is_whole_picture(head, (width, height), &[one, two]), "{width} {at}");
            }
            assert!(!is_whole_picture(head, (width, height), &[&packed, b"N"]));
            assert!(!is_whole_picture(head, (width, height), &[&packed[..packed.len() - 1]]));
            assert!(!is_whole_picture(head, (u32::MAX, u32::MAX), &[&packed]));

            let at = bytes.windows(4).position(|w| w == b"IEND").expect("an end") - 4;
            let frame = [&[0; 4][..], &[0xff; 8], &[0; 14]].concat();
            let moving = [&bytes[..at], &chunk(b"fcTL", &frame), &bytes[at..]].concat();
            assert!(bare_png(&moving, None, None).is_err());
        }
    }

    #[test]
    fn no_second_block_keeps_an_old_value() {
        let jpeg = &samples()[1].1;
        let packet = xmp(None, &set(&["title=Old"])).expect("writes").expect("a packet");
        let with = |heads: [&[u8]; 2]| {
            let part = |head: &[u8]| {
                let body = [head, &packet].concat();
                [&[0xff, APP1], &(body.len() as u16 + 2).to_be_bytes()[..], &body].concat()
            };
            [&jpeg[..2], &part(heads[0]), &part(heads[1]), &jpeg[2..]].concat()
        };
        for edit in [set(&["title=New"]), remove(&["title"]), remove(&["location"])] {
            assert!(!contains(&image(&with([XMP_HEAD, XMP_HEAD]), &edit).expect("edits"), b"Old"), "{edit:?}");
        }
        let long = with([XMP_HEAD, &[XMP_MORE_HEAD, &[b'0'; XMP_MORE_IDS]].concat()]);
        assert!(image(&long, &set(&["title=New"])).unwrap_err().contains("long XMP block"));
        assert!(image(&long, &set(&["author=Kim"])).is_ok());
        assert!(!contains(&image(&long, &remove(&["location"])).expect("edits"), b"Old"));
    }

    #[test]
    fn a_png_keeps_the_texts_written_behind_its_picture() {
        let png_file = &samples()[0].1;
        let late = xmp(None, &set(&["title=Old", "author=Kim"])).expect("writes").expect("a packet");
        let end = png_file.len() - 12;
        let with = |head: &[u8]| [&png_file[..end], &chunk(b"iTXt", &[PNG_XMP, head, &late].concat()), &png_file[end..]].concat();
        let new = image(&with(&[0; 4]), &set(&["title=New"])).expect("edits");
        assert!(contains(&new, b"New") && contains(&new, b"Kim") && !contains(&new, b"Old"));
        assert!(image(&with(&[1, 0, 0, 0]), &set(&["title=New"])).unwrap_err().contains("XMP block"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn removing_the_place_drops_what_macos_stores_beside_the_file() {
        let dir = Folder::new();
        let path = dir.put("a.png", &samples()[0].1);
        let attributes = |words: &[&str]| {
            let done = std::process::Command::new("/usr/bin/xattr").args(words).arg(&path).output().expect("runs");
            String::from_utf8_lossy(&done.stdout).into_owned()
        };
        attributes(&["-w", "com.apple.assetsd.customLocation", "Seoul"]);
        attributes(&["-w", "com.apple.metadata:kMDItemFinderComment", "Seoul"]);
        attributes(&["-w", "com.apple.quarantine", "0081;0;x;"]);
        apply(&path, &set(&["title=New"])).expect("edits");
        let kept = attributes(&[]);
        assert!(kept.contains("customLocation") && kept.contains("FinderComment"), "only a removal drops them: {kept}");
        apply(&path, &remove(&["location"])).expect("edits");
        let left = attributes(&[]);
        assert!(left.contains("quarantine") && !left.contains("customLocation") && !left.contains("FinderComment"), "{left}");
    }

    #[test]
    fn photos_of_phones_are_edited() {
        let [_, (_, jpeg), (_, webp_file), _] = &samples()[..] else { panic!("four samples") };
        let segment = |marker: u8, body: &[u8]| [&[0xff, marker], &(body.len() as u16 + 2).to_be_bytes()[..], body].concat();
        // A list of pictures, then IPTC with a checksum that goes, and the second picture behind the first.
        let item = |id: u8, body: &[u8]| [&b"8BIM\x04"[..], &[id, 0, 0], &(body.len() as u32).to_be_bytes(), body].concat();
        let notes = [IRB_HEAD, &item(4, b"\x1c\x02\x05\0\x03Old"), &item(0x25, &[7; 16])].concat();
        let extra = [&segment(0xe2, b"MPF\0list")[..], &segment(0xed, &notes)].concat();
        let photo = [&jpeg[..2], &extra, &jpeg[2..], jpeg, b"SEFH\0Seoul SEFT"].concat();
        let place_of_second = |file: &[u8]| {
            let list = file.windows(4).position(|w| w == b"MPF\0").expect("a list");
            file.windows(jpeg.len()).position(|w| w == *jpeg).expect("the second picture") - list
        };
        let mut new = photo.clone();
        for title in ["title=A new title", "title=b"] {
            new = image(&new, &set(&[title])).expect("edits");
            assert_eq!(place_of_second(&new), place_of_second(&photo));
            assert!(!contains(&new, b"Old"));
        }
        assert!(image(&photo, &remove(&["location"])).unwrap_err().contains(DROP_HDR));
        let new = image(&photo, &Edit { drops_hdr: true, ..remove(&["location"]) }).expect("edits");
        assert!(!contains(&new, b"MPF") && !contains(&new, b"Seoul"));
        assert_eq!(new.windows(3).filter(|w| *w == [0xff, 0xd8, 0xff]).count(), 1, "only the first picture");

        // EXIF that asks for a turn, with the head some programs write in front.
        let turned = meta::directory(8, &[(0x0112, 3, vec![6, 0])]).expect("a directory");
        let mut chunks = riff(&webp(webp_file, &set(&["title=a"])).expect("edits")[12..]).expect("chunks");
        chunks.push((*b"EXIF", [EXIF_HEAD, &meta::TIFF_HEAD[..], &turned].concat()));
        chunks[0].1[0] |= 8;
        let turned = join_webp(&chunks).expect("joins");
        for edit in [set(&["title=b"]), remove(&["location"]), remove(&["all"])] {
            assert!(image(&turned, &edit).is_ok(), "{edit:?}");
        }
    }

    #[test]
    fn a_color_profile_keeps_only_its_colors() {
        let picture = [9; 4 * 4 * 3];
        let encode = |format: ImageFormat, profile: &[u8]| {
            fn fill(mut encoder: impl image::ImageEncoder, profile: &[u8], picture: &[u8]) {
                encoder.set_icc_profile(profile.to_vec()).expect("holds a profile");
                encoder.write_image(picture, 4, 4, image::ExtendedColorType::Rgb8).expect("encodes");
            }
            let mut out = Vec::new();
            match format {
                ImageFormat::Png => fill(image::codecs::png::PngEncoder::new(&mut out), profile, &picture),
                ImageFormat::Jpeg => fill(image::codecs::jpeg::JpegEncoder::new(&mut out), profile, &picture),
                _ => fill(image::codecs::webp::WebPEncoder::new_lossless(&mut out), profile, &picture),
            }
            out
        };
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
            for is_new in [false, true] {
                let profile = crate::media_profile::tests::sample(is_new);
                let new = image(&encode(format, &profile), &remove(&["location"])).expect("edits");
                assert_eq!(pixels(&new, format).expect("decodes").1, crate::media_profile::bare(&profile), "{format:?}");
            }
            assert!(image(&encode(format, b"not a profile"), &remove(&["location"])).is_err(), "{format:?}");
        }
    }

    #[test]
    fn text_in_the_parts_of_the_picture_is_dropped_or_refused() {
        const TEXT: &[u8] = b"N2034 W1856";
        let place = remove(&["location"]);
        let is_safe = |file: &[u8]| image(file, &place).map_or(true, |new| !contains(&new, TEXT));
        let [(_, png), (_, jpeg), (_, webp), (_, tiff)] = &samples()[..] else { panic!("four samples") };

        let at = png.windows(4).position(|w| w == b"IDAT").expect("a picture") - 4;
        let length = damaged(long(png, at)).expect("a length") as usize;
        let (head, body, rest) = (&png[..at], &png[at + 8..at + 8 + length], &png[at + 12 + length..]);
        let whole = chunk(b"IDAT", body);
        assert!(image(&[head, &whole, rest].concat(), &place).is_ok());
        assert!(image(&[head, &chunk(b"IDAT", &body[..9]), &chunk(b"IDAT", &body[9..]), rest].concat(), &place).is_ok());
        let profile = chunk(b"iCCP", &[b"a\0\0", TEXT].concat());
        for (before, picture, after) in [
            (Vec::new(), chunk(b"IDAT", &[body, TEXT].concat()), Vec::new()), (Vec::new(), whole.clone(), chunk(b"IDAT", TEXT)),
            (chunk(b"gAMA", TEXT), whole.clone(), Vec::new()), (chunk(b"tRNS", TEXT), whole.clone(), Vec::new()),
            ([profile.clone(), profile.clone()].concat(), whole.clone(), Vec::new()), (Vec::new(), whole.clone(), profile),
            (Vec::new(), whole.clone(), chunk(b"pHYs", &TEXT[..9])), (Vec::new(), whole, chunk(b"fdAT", TEXT)),
        ] {
            assert!(is_safe(&[head, &before, &picture, &after, rest].concat()));
        }

        let segment = |marker: u8, body: &[u8]| [&[0xff, marker], &(body.len() as u16 + 2).to_be_bytes()[..], body].concat();
        let table = [&[0; 65][..], TEXT].concat();
        for part in [
            segment(0xe2, &[b"ICC_PROFILE\0\x09\x01", TEXT].concat()), segment(0xdb, &table), segment(0xc4, &table), segment(0xc0, TEXT),
            segment(0xdc, TEXT), segment(0xde, TEXT), segment(0xe0, &[b"JFIF\0", TEXT].concat()), segment(0xee, &[b"Adobe", TEXT].concat()),
        ] {
            assert!(is_safe(&[&jpeg[..2], &part, &jpeg[2..]].concat()), "{:x}", part[1]);
        }

        for part in [(*b"VP8 ", TEXT.to_vec()), (*b"VP8L", TEXT.to_vec()), (*b"ALPH", TEXT.to_vec()), (*b"ANIM", TEXT.to_vec()), (*b"ICCP", TEXT.to_vec())] {
            let mut chunks = riff(&webp[12..]).expect("chunks");
            chunks.push(part);
            assert!(is_safe(&join_webp(&chunks).expect("joins")));
        }

        // A mark that the picture has see-through parts, and none of them read.
        let hidden = [(*b"VP8X", vec![0; 10]), (*b"ALPH", TEXT.to_vec()), (*b"VP8 ", b"picture".to_vec())];
        let new = bare_webp(&join_webp(&hidden.to_vec()).expect("joins"), None, None).expect("edits");
        assert!(!contains(&new, TEXT) && contains(&new, b"picture"));

        // Tables no part of the picture uses.
        let spare = |id: u8| [&[id][..], &[b'N'; 64]].concat();
        let new = image(&[&jpeg[..2], &segment(0xdb, &spare(3)), &jpeg[2..]].concat(), &place).expect("edits");
        assert!(!contains(&new, &[b'N'; 64]));
        let letters = [&[0x13, 0, 0, 0, 0, 0, 0, 0, 11][..], &[0; 8], TEXT].concat();
        assert!(!contains(&image(&[&jpeg[..2], &segment(0xc4, &letters), &jpeg[2..]].concat(), &place).expect("edits"), TEXT));
        let end = jpeg.len() - 2;
        assert!(image(&[&jpeg[..end], &segment(0xc4, &letters), &jpeg[end..]].concat(), &place).is_err());

        let colors = [TEXT, b" "].concat();
        let new = image(&[head, &chunk(b"PLTE", &colors), &chunk(b"IDAT", body), rest].concat(), &place).expect("edits");
        assert!(!contains(&new, TEXT));

        let mut dirs = Dirs::new(tiff).expect("a TIFF file");
        dirs.edit(4, vec![(320, Some((3, [b'N'; 1536].to_vec()))), (347, Some((7, [&b"\xff\xd8\xff\xda\0\x02"[..], TEXT, b"\xff\xd9"].concat())))]).expect("edits");
        let new = image(&dirs.data, &place).expect("edits");
        assert!(!contains(&new, &[b'N'; 64]) && !contains(&new, TEXT));
        let twice = [&b"II*\0\x08\0\0\0\x02\0"[..], &[&b"\x0a\x01\x04\0\x01\0\0\0N203"[..]; 2].concat(), &[0; 4]].concat();
        assert!(bare_tiff(&twice, None).unwrap_err().contains("parts cozzle does not know"));

        let mut dirs = Dirs::new(tiff).expect("a TIFF file");
        dirs.edit(4, vec![(296, Some((3, TEXT[..10].to_vec())))]).expect("edits");
        assert!(image(&dirs.data, &place).unwrap_err().contains("parts cozzle does not know"));
    }

    #[test]
    fn what_stays_after_removing_a_place_stays_whole() {
        let (_, jpeg) = samples().remove(1);
        let written = |name, value: String| image(&jpeg, &Edit { changes: vec![(name, Some(value))], is_all: false, drops_hdr: false }).expect("edits");
        for (zoned, plain) in [("2026-12-16 09:30:07-05:00", "2026:12:16 09:30:07\0"), ("2026-12-16 09:30-05:00", "2026:12:16 09:30:00\0")] {
            assert!(contains(&written("date_taken", zoned.to_owned()), plain.as_bytes()), "{zoned}");
        }
        for text in ["N2034 W1856", "2034N 1856E", "51N 0W", "37.5665", "Seoul"] {
            for field in ["title", "description", "author", "copyright", "keywords"] {
                let new = image(&written(field, text.to_owned()), &set(&["location=", "title=A hill"])).expect("edits");
                assert!(!contains(&new, text.as_bytes()) && contains(&new, b"A hill"), "{field} {text}");
            }
        }
    }

    #[test]
    fn only_a_date_is_kept_as_a_date() {
        let kept = |text: &str| remove(&["location"]).after_strip(vec![("date_taken", text.to_owned())]).changes;
        let is = |text: &str, date: &str| assert_eq!(kept(text), [("date_taken", Some(date.to_owned()))], "{text}");
        is("2026-12-16 09:30:07.37566512697-05:00", "2026-12-16 09:30:07-05:00");
        is("2026-12-16T09:30Z", "2026-12-16 09:30:00Z");
        is("2026-12-16 09:30:00+37.5665+126.9780", "2026-12-16 09:30:00");
        for text in ["N37 33 E126 58", "37.56 126.97", "126.9780", "2026"] {
            assert_eq!(kept(text), [], "{text}");
        }
    }

    #[test]
    fn the_answer_names_every_field_that_went_with_the_place() {
        let dir = Folder::new();
        let path = dir.put("a.jpg", &samples()[1].1);
        apply(&path, &set(&["title=At 37.5665, 126.9780.", "author=Kim"])).expect("edits");
        let before = facts(&path);
        let words = ["remove".to_owned(), path.to_string_lossy().into_owned(), "location".to_owned()];
        let answer = command(&words, &dir.0).expect("removes the place");
        let lost = serde_json::json!({"title": "At 37.5665, 126.9780.", "author": "Kim", "camera": "Example Camera One"});
        assert_eq!(answer["also_removed"], lost);
        assert!(answer.get("title").is_none() && answer.get("date_taken").is_some() == before.contains_key("date_taken"));
        let words = [words[0].clone(), words[1].clone(), "all".to_owned()];
        let all = command(&words, &dir.0).expect("removes everything");
        assert!(all.get("also_removed").is_none());
        for answer in [answer, all] {
            assert!(answer["note"].as_str().is_some_and(|note| note.contains("hid in the picture")));
        }
    }

    #[test]
    fn the_original_goes_to_the_trash_or_nothing_changes() {
        let dir = Folder::new();
        let old = &samples()[0].1;
        let path = dir.put("a.png", old);
        let read = |name: &str| std::fs::read(dir.0.join(name)).expect("reads");
        let names = || {
            let mut names: Vec<_> = std::fs::read_dir(&dir.0).expect("lists").flatten().map(|f| f.file_name()).collect();
            names.sort();
            names
        };
        let words = ["remove".to_owned(), path.to_string_lossy().into_owned(), "location".to_owned()];
        // The two ways a Trash can be missing: it says so, or it deletes the file.
        let none = std::collections::HashMap::new();
        for trash in [(|_, _| Err("no Trash".into())) as fn(&Path, &Path) -> Result<()>, |_, path| std::fs::remove_file(path).map_err(text)] {
            assert!(super::command(&words, &none, &dir.0, trash, None).unwrap_err().contains(FOR_GOOD));
            assert_eq!((&read("a.png"), names()), (old, vec!["a.png".into()]));
        }
        // A file of the user's keeps its name, and the Trash gets the original with all its details.
        dir.put("a original.png", b"mine");
        let answer = command(&words, &dir.0).expect("edits");
        assert_eq!(answer["original"], "trash");
        assert!(answer["note"].as_str().is_some_and(|n| n.contains("in the Trash still has")));
        assert_eq!((&read("trash"), &read("a original.png")[..]), (old, &b"mine"[..]));
        assert!(&read("a.png") != old && names().len() == 3);

        let flags = [(FOR_GOOD.to_owned(), String::new())].into();
        let replace = |allowed: &[u8]| super::command(&words, &flags, &dir.0, |_, _| Err("not asked".into()), Some(allowed));
        let (seen, there) = (crate::file_ops::digest(&path, None).expect("reads"), read("a.png"));
        dir.put("a.png", old);
        assert!(replace(&seen).unwrap_err().starts_with(crate::file_ops::CHANGED));
        assert_eq!((&read("a.png"), names().len()), (old, 3), "nothing was allowed for this content");
        dir.put("a.png", &there);
        let answer = replace(&seen).expect("edits");
        assert_eq!(answer["original"], "replaced");
        assert!(!answer["note"].as_str().is_some_and(|n| n.contains("Trash")));
    }

    /// A program that can write in the folder puts a link in the place of the copy that is being changed.
    #[cfg(unix)]
    #[test]
    fn a_change_reaches_no_file_behind_a_link() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let (dir, outside) = (Folder::new(), Folder::new());
        // Reading it takes long enough for the other program.
        let path = dir.put("a.png", &vec![7; 8 << 20]);
        let old = &samples()[0].1;
        let (other, link) = (outside.put("b.png", old), outside.0.join("link"));
        let allowed = file_ops::digest(&path, None).expect("reads");
        // The edit can be faster than the other program.
        let swapped = (0..20).filter(|_| {
            std::fs::remove_file(&link).ok();
            std::os::unix::fs::symlink(&other, &link).expect("links");
            let is_done = AtomicBool::new(false);
            let swap = || {
                while !is_done.load(Ordering::Relaxed) {
                    let files = std::fs::read_dir(&dir.0).expect("lists").flatten();
                    for copy in files.filter(|f| f.file_name().to_string_lossy().starts_with(".cozzle-media-")) {
                        if std::fs::rename(&link, copy.path()).is_ok() {
                            return true;
                        }
                    }
                }
                false
            };
            let (is_swapped, done) = std::thread::scope(|scope| {
                let program = scope.spawn(swap);
                let done = super::apply(&path, &set(&["title=New"]), None, Some(&allowed));
                is_done.store(true, Ordering::Relaxed);
                (program.join().expect("runs"), done)
            });
            assert!(done.is_err(), "that is no picture");
            assert!(&std::fs::read(&other).expect("reads") == old, "the other file is as it was");
            assert_eq!(std::fs::read_dir(&dir.0).expect("lists").count(), 1, "nothing is left");
            is_swapped
        });
        assert!(swapped.count() > 0, "the link never came in time");
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_that_lost_its_name_to_a_link_does_not_become_the_file() {
        let (dir, outside) = (Folder::new(), Folder::new());
        let (path, other) = (dir.put("a.png", b"old"), outside.put("b.png", b"mine"));
        let files = || std::fs::read_dir(&dir.0).expect("lists").flatten().map(|file| file.path()).collect::<Vec<_>>();
        let done = replace(&path, None, None, |copy| {
            let temp = files().into_iter().find(|file| *file != path).expect("a copy");
            std::fs::remove_file(&temp).expect("removes");
            std::os::unix::fs::symlink(&other, &temp).expect("links");
            copy.write_all(b"new").map_err(text)
        });
        assert!(done.is_err());
        let read = |path| std::fs::read(path).expect("reads");
        assert!(read(&path) == b"old" && read(&other) == b"mine");
        assert_eq!(files(), [path], "nothing is left");
    }

    #[cfg(unix)]
    #[test]
    fn a_place_stays_out_of_reach_behind_another_name() {
        let dir = Folder::new();
        let path = dir.put("a.png", &samples()[0].1);
        std::fs::hard_link(&path, dir.0.join("b.png")).expect("links");
        assert!(apply(&path, &remove(&["location"])).unwrap_err().contains("other names"));
        assert!(apply(&path, &set(&["title=a"])).is_ok());
    }

    #[test]
    fn a_place_that_cannot_be_reached_is_refused() {
        let place = remove(&["location"]);
        let [_, (_, jpeg), _, (_, tiff)] = &samples()[..] else { panic!("four samples") };
        let clip = [&jpeg[..], b"\0\0\0\x10ftypmp42\0\0\0\0"].concat();
        // A block between the streams and the end mark.
        let inside = [&jpeg[..jpeg.len() - 2], b"\xff\xe1\0\x08Seoul!", b"\xff\xd9"].concat();
        // A second page: the first one again.
        let mut pages = Dirs::new(tiff).expect("a TIFF file");
        let first = pages.u32(4).expect("a directory");
        let length = 2 + pages.entries(first).expect("entries").len() * 12 + 4;
        let page = pages.data[first..first + length].to_vec();
        let second = pages.append(&page);
        let second = pages.long(second).expect("an offset");
        pages.put(first + length - 4, &second).expect("links");
        let mut nested = Dirs::new(tiff).expect("a TIFF file");
        nested.edit(4, vec![(0x014a, Some((4, vec![8, 0, 0, 0])))]).expect("edits");
        for file in [clip, inside, pages.data, nested.data] {
            assert!(image(&file, &place).unwrap_err().contains("nothing was changed"));
        }
    }

    #[test]
    fn the_turn_of_a_picture_survives_removing_everything() {
        let turned = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        let mut jpeg = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut jpeg);
        encoder.set_exif_metadata(turned).expect("JPEG holds EXIF");
        encoder.write_image(&[9; 40 * 20 * 3], 40, 20, image::ExtendedColorType::Rgb8).expect("encodes");
        let new = image(&jpeg, &remove(&["all"])).expect("edits");
        assert_eq!(pixels(&new, ImageFormat::Jpeg).expect("decodes").2, 6);
    }

    #[test]
    fn words_that_cannot_be_written_are_refused_clearly() {
        let refused = |words: &[&str]| Edit::set(&words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>()).unwrap_err();
        assert!(refused(&["width=9"]).contains("comes from the content"));
        assert!(refused(&["colour=9"]).contains("unknown field colour"));
        assert!(refused(&["title"]).contains("name=value"));
        assert!(refused(&["location=1,2"]).contains("only be removed"));
        assert!(refused(&["title=a", "title=b"]).contains("twice"));
        assert!(refused(&[]).contains("no field"));
        for bad in ["2026-02-30 10:00:00", "2026-13-01 10:00", "yesterday", "2026-12-16", "2026-12-16 24:00"] {
            assert!(refused(&[&format!("date_taken={bad}")]).contains("must look like"), "{bad}");
        }
        assert_eq!(date("2024-02-29T10:05").as_deref(), Some("2024-02-29 10:05:00"));
        for (name, hint) in [("a.gif", "GIF"), ("a.svg", "as text")] {
            assert!(apply(Path::new(name), &set(&["title=a"])).unwrap_err().contains(hint), "{name}");
        }
    }

    #[test]
    fn a_failed_change_leaves_the_file_alone() {
        let dir = Folder::new();
        for (name, bytes) in samples() {
            for at in (0..bytes.len()).step_by(7) {
                let mut bad = bytes.clone();
                bad[at] ^= 0xff;
                for broken in [&bytes[..at], &bad] {
                    let path = dir.put(name, broken);
                    if apply(&path, &set(&["title=a", "location="])).is_err() {
                        assert_eq!(std::fs::read(&path).expect("reads"), broken, "{name} {at}");
                    }
                    let _ = apply(&path, &remove(&["all"]));
                }
            }
        }
        assert_eq!(std::fs::read_dir(&dir.0).expect("lists").count(), 4, "no copy is left");
    }

    #[cfg(unix)]
    #[test]
    fn permissions_stay_and_read_only_files_are_refused() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = Folder::new();
        let path = dir.put("a.png", &samples()[0].1);
        let mode = |mode| std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).expect("sets");
        mode(0o640);
        apply(&path, &set(&["title=a"])).expect("edits");
        assert_eq!(std::fs::metadata(&path).expect("reads").permissions().mode() & 0o777, 0o640);
        mode(0o440);
        assert!(apply(&path, &set(&["title=b"])).unwrap_err().contains("read only"));
    }

    #[test]
    fn only_files_of_the_workspace_are_touched() {
        let (inside, outside) = (Folder::new(), Folder::new());
        let path = outside.put("a.png", &samples()[0].1);
        let words = |path: &Path| ["info".to_owned(), path.to_string_lossy().into_owned()];
        assert!(command(&words(&path), &inside.0).unwrap_err().contains("outside"));
        let answer = command(&words(&path), &outside.0).expect("reads");
        assert_eq!(answer["camera"], "Example Camera One");
        assert!(answer["editable"].as_str().is_some_and(|e| e.contains("title")));
    }
}
