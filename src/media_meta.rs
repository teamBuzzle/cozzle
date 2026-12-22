//! Descriptive metadata inside image files: EXIF (a small TIFF structure), XMP (XML) and the name of
//! a color profile. Everything here parses outside input, so every offset is checked and a broken
//! block gives fewer fields, never an error.

use resvg::usvg::roxmltree as xml;

/// Details in the order people need them. The name is the CLI's field name and the key under
/// `media.field.` in the locale files.
pub type Fields = Vec<(&'static str, String)>;

/// An IFD with more entries than this is broken; real files stay far below.
const MAX_ENTRIES: usize = 4096;
/// Longer values are maker data, not something to read.
const MAX_TEXT: usize = 64 * 1024;
const MAX_XMP: usize = 4 * 1024 * 1024;
/// The XML parser's work grows with the square of the attributes and the cube of the namespaces, so a
/// small packet could keep it busy for hours. Real ones stay far below.
const MAX_NAMESPACES: usize = 256;
const MAX_ATTRIBUTES: usize = 10_000;
/// Characters of one field that are shown.
pub const MAX_FIELD: usize = 4000;

pub const EXIF_IFD: u16 = 0x8769;
pub const GPS_IFD: u16 = 0x8825;

struct Entry<'a> {
    tag: u16,
    kind: u16,
    count: usize,
    value: &'a [u8],
}

/// Bytes one value of a TIFF type takes.
pub fn kind_size(kind: u16) -> Option<usize> {
    Some(match kind {
        1 | 2 | 6 | 7 | 129 => 1,
        3 | 8 => 2,
        4 | 9 | 11 | 13 => 4,
        5 | 10 | 12 => 8,
        _ => return None,
    })
}

/// A TIFF structure: the body of an EXIF block, or a whole TIFF file.
#[derive(Clone, Copy)]
struct Tiff<'a> {
    data: &'a [u8],
    little: bool,
}

impl<'a> Tiff<'a> {
    fn new(data: &'a [u8]) -> Option<Self> {
        let little = match data.get(..4)? {
            b"II*\0" => true,
            b"MM\0*" => false,
            _ => return None,
        };
        Some(Self { data, little })
    }

    fn u16(&self, bytes: &[u8], at: usize) -> Option<u16> {
        let b = bytes.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(if self.little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }

    fn u32(&self, bytes: &[u8], at: usize) -> Option<u32> {
        let b = bytes.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if self.little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    }

    fn entries(&self, at: usize) -> Vec<Entry<'a>> {
        let Some(count) = self.u16(self.data, at).map(usize::from).filter(|n| *n <= MAX_ENTRIES) else {
            return Vec::new();
        };
        (0..count)
            .map_while(|n| self.data.get(at + 2 + n * 12..at + 14 + n * 12))
            .filter_map(|raw| self.entry(raw))
            .collect()
    }

    fn entry(&self, raw: &'a [u8]) -> Option<Entry<'a>> {
        let (tag, kind) = (self.u16(raw, 0)?, self.u16(raw, 2)?);
        let count = self.u32(raw, 4)? as usize;
        let length = count.checked_mul(kind_size(kind)?)?;
        let value = if length <= 4 {
            raw.get(8..8 + length)?
        } else {
            let at = self.u32(raw, 8)? as usize;
            self.data.get(at..at.checked_add(length)?)?
        };
        Some(Entry { tag, kind, count, value })
    }

    fn number(&self, entry: &Entry) -> Option<u32> {
        match entry.kind {
            3 => self.u16(entry.value, 0).map(u32::from),
            4 | 13 => self.u32(entry.value, 0),
            _ => None,
        }
    }

    fn real(&self, entry: &Entry, index: usize) -> Option<f64> {
        let at = index.checked_mul(8)?;
        let (top, bottom) = (self.u32(entry.value, at)?, self.u32(entry.value, at + 4)?);
        let is_ratio = entry.kind == 5 && index < entry.count && bottom != 0;
        is_ratio.then(|| f64::from(top) / f64::from(bottom))
    }
}

fn find<'b, 'a>(entries: &'b [Entry<'a>], tag: u16) -> Option<&'b Entry<'a>> {
    entries.iter().find(|e| e.tag == tag)
}

/// Text on one line without control characters, or None when nothing is left. Text that was cut ends
/// with `…`.
pub fn clean(text: &str) -> Option<String> {
    let plain = |c: char| if c.is_control() { ' ' } else { c };
    let text = text.trim_matches(|c: char| c.is_whitespace() || c.is_control());
    let is_long = text.chars().nth(MAX_FIELD).is_some();
    let mut out: String = text.chars().take(MAX_FIELD - usize::from(is_long)).map(plain).collect();
    if is_long {
        out.push('…');
    }
    (!out.is_empty()).then_some(out)
}

fn ascii(entry: &Entry) -> Option<String> {
    let bytes = entry.value.split(|b| *b == 0).next()?;
    clean(&String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_TEXT)]))
}

/// The `XP*` tags some systems write: UTF-16, little endian in either byte order.
fn utf16(entry: &Entry) -> Option<String> {
    let units: Vec<u16> = entry
        .value
        .as_chunks::<2>()
        .0
        .iter()
        .take(MAX_TEXT)
        .map(|b| u16::from_le_bytes(*b))
        .take_while(|u| *u != 0)
        .collect();
    clean(&String::from_utf16_lossy(&units))
}

/// `2026:12:16 09:30:00` as people write it.
fn date(text: String) -> String {
    let b = text.as_bytes();
    if b.len() >= 10 && b[4] == b':' && b[7] == b':' && text.is_char_boundary(10) {
        return format!("{}{}", text[..10].replace(':', "-"), &text[10..]);
    }
    text
}

/// A number without a trailing zero.
fn short(value: f64) -> String {
    let text = format!("{value:.1}");
    text.strip_suffix(".0").map(str::to_owned).unwrap_or(text)
}

fn exposure(tiff: &Tiff, shot: &[Entry]) -> Option<String> {
    let real = |tag| find(shot, tag).and_then(|e| tiff.real(e, 0));
    let mut parts = Vec::new();
    if let Some(time) = real(0x829a).filter(|t| *t > 0.) {
        parts.push(if time < 0.4 { format!("1/{} s", (1. / time).round()) } else { format!("{} s", short(time)) });
    }
    if let Some(stop) = real(0x829d) {
        parts.push(format!("f/{}", short(stop)));
    }
    if let Some(iso) = find(shot, 0x8827).and_then(|e| tiff.number(e)) {
        parts.push(format!("ISO {iso}"));
    }
    if let Some(length) = real(0x920a) {
        parts.push(format!("{} mm", short(length)));
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn location(tiff: &Tiff, gps: &[Entry]) -> Option<String> {
    let degrees = |value: u16, side: u16, negative: u8, max: f64| {
        let entry = find(gps, value)?;
        let part = |n| tiff.real(entry, n);
        let angle = part(0)? + part(1).unwrap_or(0.) / 60. + part(2).unwrap_or(0.) / 3600.;
        let sign = if *find(gps, side)?.value.first()? == negative { -1. } else { 1. };
        (angle <= max).then_some(angle * sign)
    };
    Some(format!("{:.5}, {:.5}", degrees(2, 1, b'S', 90.)?, degrees(4, 3, b'W', 180.)?))
}

fn present<const N: usize>(fields: [(&'static str, Option<String>); N]) -> Fields {
    // Again, as a list of short texts can be long.
    fields.into_iter().filter_map(|(name, value)| Some((name, clean(&value?)?))).collect()
}

/// What a tag of a TIFF file's first picture holds.
pub fn tiff_tag(data: &[u8], tag: u16) -> Option<&[u8]> {
    let tiff = Tiff::new(data)?;
    tiff.entries(tiff.u32(data, 4)? as usize).into_iter().find(|e| e.tag == tag).map(|e| e.value)
}

/// What the EXIF block (or TIFF file) says about the picture.
pub fn exif(data: &[u8]) -> Fields {
    // JPEG and some WebP files put this marker before the block.
    let data = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
    let Some(tiff) = Tiff::new(data) else { return Vec::new() };
    let Some(start) = tiff.u32(data, 4) else { return Vec::new() };
    let main = tiff.entries(start as usize);
    let sub = |tag| {
        let at = find(&main, tag).and_then(|e| tiff.number(e));
        at.map_or_else(Vec::new, |at| tiff.entries(at as usize))
    };
    let (shot, gps) = (sub(EXIF_IFD), sub(GPS_IFD));
    let text = |list: &[Entry], tag| find(list, tag).and_then(ascii);
    let wide = |tag| find(&main, tag).and_then(utf16);
    let camera = match (text(&main, 0x010f), text(&main, 0x0110)) {
        // Many models already start with the maker's name.
        (Some(maker), Some(model)) if !model.to_lowercase().starts_with(&maker.to_lowercase()) => {
            Some(format!("{maker} {model}"))
        }
        (maker, model) => model.or(maker),
    };
    present([
        ("title", wide(0x9c9b)),
        ("description", text(&main, 0x010e)),
        ("author", text(&main, 0x013b)),
        ("copyright", text(&main, 0x8298)),
        ("keywords", wide(0x9c9e).map(|k| k.split(';').map(str::trim).collect::<Vec<_>>().join(", "))),
        ("date_taken", text(&shot, 0x9003).map(date)),
        ("camera", camera),
        ("lens", text(&shot, 0xa434)),
        ("exposure", exposure(&tiff, &shot)),
        ("location", location(&tiff, &gps)),
    ])
}

/// Words that go with a place. The fourth is how some cameras write the third.
const PLACE_WORDS: [&[u8]; 8] =
    [b"gps", b"latitude", b"longitude", b"longtitude", b"location", b"iso6709", b"geotag", b"geoloc"];

/// Tags that hold a place: the GPS directory, where a map lies on the ground, and the notes of camera
/// makers, which often repeat the place in a form of their own.
const PLACE_TAGS: [u16; 9] = [GPS_IFD, 0x830e, 0x8482, 0x85d8, 0x87af, 0x87b0, 0x87b1, MAKER_NOTE, 0xa480];
const MAKER_NOTE: u16 = 0x927c;

/// A maker's note with only the two numbers that tell how much brighter an HDR photo may get. Without them,
/// it looks like any other photo.
fn brightness_note(old: &[u8]) -> Option<Vec<u8>> {
    const HEAD: &[u8] = b"Apple iOS\0\0\x01MM";
    const ENTRY: usize = 12;
    const RATIO: u16 = 10;
    /// Cameras write at most about 1 here.
    const MAX_RATIO: f64 = 16.0;
    const STEPS: u32 = 100_000_000;
    old.starts_with(HEAD).then_some(())?;
    // Its numbers are stored in the other byte order, and places count from its start.
    let note = Tiff { data: old, little: false };
    let list = note.entries(HEAD.len());
    let ratio = |tag: &u16| {
        let entry = find(&list, *tag).filter(|e| e.kind == RATIO && e.count == 1)?;
        let (top, bottom) = (note.u32(entry.value, 0)?, note.u32(entry.value, 4)?);
        // Signed numbers: one with the first bit set is below zero.
        let value = f64::from(i32::try_from(top).ok()?) / f64::from(i32::try_from(bottom).ok().filter(|n| *n > 0)?);
        (value <= MAX_RATIO).then(|| (*tag, (value * f64::from(STEPS)).round() as u32))
    };
    let found: Vec<_> = [0x21, 0x30].iter().filter_map(ratio).collect();
    let mut new = [HEAD, &(found.len() as u16).to_be_bytes()].concat();
    let values = new.len() + found.len() * ENTRY + 4;
    for (n, (tag, _)) in found.iter().enumerate() {
        new.extend([*tag, RATIO].iter().flat_map(|n| n.to_be_bytes()));
        new.extend([1, (values + n * 8) as u32].iter().flat_map(|n| n.to_be_bytes()));
    }
    new.extend([0; 4]);
    new.extend(found.iter().flat_map(|(_, value)| [*value, STEPS]).flat_map(|n| n.to_be_bytes()));
    (!found.is_empty()).then_some(new)
}

/// Whether `bytes` mention a place in words. They may be compressed data, where three letters in a row
/// mean nothing, so a short word counts only inside a longer stretch of text.
pub fn names_place(bytes: &[u8]) -> bool {
    names_place_in(bytes, false)
}

/// `is_stream`: in gigabytes of compressed data a short word turns up by chance.
pub fn names_place_in(bytes: &[u8], is_stream: bool) -> bool {
    const LONG: usize = 6;
    const STRETCH: usize = 16;
    let is_text = |b: &&u8| matches!(b, b' '..=b'~');
    let starts = |at: usize, word: &[u8]| bytes.get(at..at + word.len()).is_some_and(|b| b.eq_ignore_ascii_case(word));
    (0..bytes.len()).filter(|at| matches!(bytes[*at] | 0x20, b'g' | b'l' | b'i')).any(|at| {
        PLACE_WORDS.iter().filter(|word| starts(at, word)).any(|word| {
            let before = bytes[..at].iter().rev().take(STRETCH).take_while(is_text).count();
            let after = bytes[at..].iter().take(STRETCH).take_while(is_text).count();
            word.len() >= LONG || (!is_stream && before + after >= STRETCH.min(bytes.len()))
        })
    }) || has_coordinates(bytes)
}

/// Whether two numbers such as `+37.5665+126.9780` or `37.5665, 126.9780` follow each other.
fn has_coordinates(bytes: &[u8]) -> bool {
    const DECIMALS: usize = 3;
    let digits = |list: &mut dyn Iterator<Item = &u8>| list.take_while(|b| b.is_ascii_digit()).take(10).count();
    (1..bytes.len()).filter(|dot| bytes[*dot] == b'.' && bytes[dot - 1].is_ascii_digit()).any(|dot| {
        let end = dot + 1 + digits(&mut bytes[dot + 1..].iter());
        let next = end + bytes[end..].iter().take_while(|b| matches!(b, b' ' | b',' | b';' | b'/' | b'+' | b'-')).take(4).count();
        let second = next + digits(&mut bytes[next..].iter());
        let first = dot - digits(&mut bytes[..dot].iter().rev());
        let is_shaped = end > dot + DECIMALS
            && next > end
            && (1..=3).contains(&(dot - first))
            && (1..=3).contains(&(second - next))
            && bytes.get(second) == Some(&b'.')
            && digits(&mut bytes[second + 1..].iter()) >= DECIMALS;
        // Colors are pairs below one.
        is_shaped && (bytes[first..dot].iter().any(|b| *b != b'0') || bytes[next..second].iter().any(|b| *b != b'0'))
    })
}

/// Whether any directory of the TIFF structure at the start of `data` has a place.
pub fn has_place(data: &[u8]) -> bool {
    const MAX_DIRS: usize = 32;
    const SUB_IFDS: u16 = 0x014a;
    let Some(tiff) = Tiff::new(data) else { return false };
    let mut dirs: Vec<u32> = tiff.u32(data, 4).into_iter().collect();
    let mut at = 0;
    while let Some(dir) = dirs.get(at).copied().filter(|_| at < MAX_DIRS) {
        at += 1;
        let dir = dir as usize;
        for entry in tiff.entries(dir) {
            let is_brightness = || entry.tag == MAKER_NOTE && brightness_note(entry.value).as_deref() == Some(entry.value);
            if PLACE_TAGS.contains(&entry.tag) && !is_brightness() {
                return true;
            }
            if matches!(entry.tag, EXIF_IFD | SUB_IFDS) {
                dirs.extend((0..entry.count.min(MAX_DIRS)).filter_map(|n| tiff.u32(entry.value, n * 4)));
            }
        }
        let count = tiff.u16(data, dir).map_or(0, usize::from);
        dirs.extend(tiff.u32(data, dir.saturating_add(2 + count * 12)).filter(|next| *next != 0));
    }
    false
}

/// A directory of a little-endian TIFF structure and its values, to be put at `at`.
pub fn directory(at: usize, entries: &[(u16, u16, Vec<u8>)]) -> Option<Vec<u8>> {
    let mut out = u16::try_from(entries.len()).ok()?.to_le_bytes().to_vec();
    let mut values = Vec::new();
    let behind = at + 2 + entries.len() * 12 + 4;
    for (tag, kind, value) in entries {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(u32::try_from(value.len() / kind_size(*kind)?).ok()?.to_le_bytes());
        if value.len() <= 4 {
            out.extend(value.iter().chain(&[0; 4]).take(4));
        } else {
            out.extend(u32::try_from(behind + values.len()).ok()?.to_le_bytes());
            values.extend_from_slice(value);
            values.resize(values.len().next_multiple_of(2), 0);
        }
    }
    out.extend([0; 4]);
    out.extend(values);
    Some(out)
}

pub const TIFF_HEAD: &[u8; 8] = b"II*\0\x08\0\0\0";

/// A new EXIF block with what this code knows to be harmless in an old one: how the picture is turned
/// and how bright it gets, and, unless only that is wanted, the exposure. Names of cameras and lenses are
/// text, and text can tell a place.
pub fn harmless_exif(old: &[u8], is_turn_only: bool) -> Option<Vec<u8>> {
    let tiff = Tiff::new(old)?;
    let main = tiff.entries(tiff.u32(old, 4)? as usize);
    let shot = find(&main, EXIF_IFD).and_then(|e| tiff.number(e)).map_or_else(Vec::new, |at| tiff.entries(at as usize));
    let copy = |list: &[Entry], tags: &[u16]| -> Vec<(u16, u16, Vec<u8>)> {
        let value = |entry: &Entry| match entry.tag {
            0x0112 => tiff.number(entry).filter(|n| (2..=8).contains(n)).map(|n| (3, (n as u16).to_le_bytes().to_vec())),
            0x8827 => Some((3, u16::try_from(tiff.number(entry)?).ok()?.to_le_bytes().to_vec())),
            0x829a | 0x829d | 0x920a => {
                let parts = (tiff.u32(entry.value, 0)?, tiff.u32(entry.value, 4)?);
                (entry.kind == 5).then(|| (5, [parts.0.to_le_bytes(), parts.1.to_le_bytes()].concat()))
            }
            _ => None,
        };
        let found = tags.iter().filter_map(|tag| find(list, *tag));
        found.filter_map(|entry| value(entry).map(|(kind, value)| (entry.tag, kind, value))).collect()
    };
    let mut main = copy(&main, &[0x0112]);
    let note = find(&shot, MAKER_NOTE).and_then(|e| brightness_note(e.value));
    let mut shot = if is_turn_only { Vec::new() } else { copy(&shot, &[0x829a, 0x829d, 0x8827, 0x920a]) };
    shot.extend(note.map(|note| (MAKER_NOTE, 7, note)));
    let start = TIFF_HEAD.len();
    if !shot.is_empty() {
        main.push((EXIF_IFD, 4, vec![0; 4]));
        let at = start + directory(start, &main)?.len();
        main.last_mut()?.2 = u32::try_from(at).ok()?.to_le_bytes().to_vec();
        return Some([&TIFF_HEAD[..], &directory(start, &main)?[..], &directory(at, &shot)?].concat());
    }
    (!main.is_empty()).then(|| Some([&TIFF_HEAD[..], &directory(start, &main)?].concat()))?
}

pub const DC: &str = "http://purl.org/dc/elements/1.1/";
pub const XMP_EXIF: &str = "http://ns.adobe.com/exif/1.0/";
pub const PHOTOSHOP: &str = "http://ns.adobe.com/photoshop/1.0/";
pub const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";

/// An XMP packet, unless it is broken or too large.
pub fn xmp_document(text: &str) -> Option<xml::Document<'_>> {
    let options = xml::ParsingOptions { nodes_limit: 100_000, ..Default::default() };
    let text = Some(text).filter(|t| {
        t.len() <= MAX_XMP && t.matches("xmlns").count() <= MAX_NAMESPACES && t.matches('=').count() <= MAX_ATTRIBUTES
    })?;
    xml::Document::parse_with_options(text.trim_end_matches('\0'), options).ok()
}

/// The blocks that describe the file itself. Others, deeper down, describe files it was made from.
pub fn descriptions<'a, 'b>(doc: &'a xml::Document<'b>) -> impl Iterator<Item = xml::Node<'a, 'b>> {
    let root = doc.descendants().find(|n| n.has_tag_name((RDF, "RDF")));
    root.into_iter().flat_map(|root| root.children()).filter(|n| n.has_tag_name((RDF, "Description")))
}

/// The descriptive fields of an XMP packet.
pub fn xmp(packet: &[u8]) -> Fields {
    let Some(doc) = std::str::from_utf8(packet).ok().and_then(xmp_document) else { return Vec::new() };
    // A property is an element or, written short, an attribute of its description.
    let read = |space: &str, name: &str| -> Vec<String> {
        let mut properties = descriptions(&doc).flat_map(|block| block.children());
        let Some(node) = properties.find(|n| n.has_tag_name((space, name))) else {
            let short = descriptions(&doc).find_map(|block| block.attribute((space, name)));
            return short.and_then(clean).into_iter().collect();
        };
        let list: Vec<_> =
            node.descendants().filter(|n| n.has_tag_name((RDF, "li"))).filter_map(|n| clean(n.text()?)).collect();
        if list.is_empty() { node.text().and_then(clean).into_iter().collect() } else { list }
    };
    // Titles and the like hold one text per language; the first is the default.
    let first = |space, name| read(space, name).into_iter().next();
    let all = |name| Some(read(DC, name).join(", ")).filter(|t| !t.is_empty());
    present([
        ("title", first(DC, "title")),
        ("description", first(DC, "description")),
        ("author", all("creator")),
        ("copyright", first(DC, "rights")),
        ("keywords", all("subject")),
        ("date_taken", first(XMP_EXIF, "DateTimeOriginal").map(|d| d.replacen('T', " ", 1))),
    ])
}

/// Adds the fields of `more` that `fields` does not have yet.
pub fn merge(fields: &mut Fields, more: Fields) {
    for (name, value) in more {
        if fields.iter().all(|(n, _)| *n != name) {
            fields.push((name, value));
        }
    }
}

/// The name of an ICC color profile, such as "Display P3".
pub fn profile_name(icc: &[u8]) -> Option<String> {
    let word = |bytes: &[u8], at: usize| {
        let b = bytes.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(u32::from_be_bytes(b) as usize)
    };
    let count = word(icc, 128)?.min(MAX_ENTRIES);
    let entry = (0..count).map(|n| 132 + n * 12).find(|at| icc.get(*at..at + 4) == Some(b"desc".as_slice()))?;
    let start = word(icc, entry + 4)?;
    let tag = icc.get(start..start.checked_add(word(icc, entry + 8)?)?)?;
    match tag.get(..4)? {
        b"desc" => clean(std::str::from_utf8(tag.get(12..12usize.checked_add(word(tag, 8)?)?)?).ok()?),
        b"mluc" => {
            let (length, at) = (word(tag, 20)?, word(tag, 24)?);
            let text = tag.get(at..at.checked_add(length)?)?;
            let units: Vec<u16> = text.as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes(*b)).collect();
            clean(&String::from_utf16_lossy(&units))
        }
        _ => None,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn put(out: &mut Vec<u8>, tag: u16, kind: u16, count: u32, value: u32) {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend(value.to_le_bytes());
    }

    fn ratios(list: &[(u32, u32)]) -> Vec<u8> {
        list.iter().flat_map(|(a, b)| [a.to_le_bytes(), b.to_le_bytes()].concat()).collect()
    }

    /// An EXIF block with a camera, a date, an exposure and a place (Seoul).
    pub fn sample_exif() -> Vec<u8> {
        let mut data = Vec::new();
        let mut at = |bytes: &[u8]| {
            data.extend_from_slice(bytes);
            (300 + data.len() - bytes.len()) as u32
        };
        let (maker, model, taken) = (at(b"Example\0"), at(b"Camera One\0"), at(b"2026:12:16 09:30:00\0"));
        let (time, stop, length) = (at(&ratios(&[(1, 250)])), at(&ratios(&[(28, 10)])), at(&ratios(&[(35, 1)])));
        let north = at(&ratios(&[(37, 1), (33, 1), (5940, 100)]));
        let east = at(&ratios(&[(126, 1), (58, 1), (4080, 100)]));
        let mut out = b"II*\0\x08\0\0\0".to_vec();
        out.extend(4u16.to_le_bytes());
        put(&mut out, 0x010f, 2, 8, maker);
        put(&mut out, 0x0110, 2, 11, model);
        put(&mut out, EXIF_IFD, 4, 1, 100);
        put(&mut out, GPS_IFD, 4, 1, 200);
        out.resize(100, 0);
        out.extend(5u16.to_le_bytes());
        put(&mut out, 0x829a, 5, 1, time);
        put(&mut out, 0x829d, 5, 1, stop);
        put(&mut out, 0x8827, 3, 1, 100);
        put(&mut out, 0x9003, 2, 20, taken);
        put(&mut out, 0x920a, 5, 1, length);
        out.resize(200, 0);
        out.extend(4u16.to_le_bytes());
        put(&mut out, 1, 2, 2, u32::from(b'N'));
        put(&mut out, 2, 5, 3, north);
        put(&mut out, 3, 2, 2, u32::from(b'E'));
        put(&mut out, 4, 5, 3, east);
        out.resize(300, 0);
        out.extend(data);
        out
    }

    #[test]
    fn exif_reads_the_fields_people_look_for() {
        let expected = [
            ("date_taken", "2026-12-16 09:30:00"),
            ("camera", "Example Camera One"),
            ("exposure", "1/250 s, f/2.8, ISO 100, 35 mm"),
            ("location", "37.56650, 126.97800"),
        ];
        assert_eq!(exif(&sample_exif()), expected.map(|(n, v)| (n, v.to_owned())));
    }

    #[test]
    fn a_place_is_told_from_compressed_data() {
        for text in ["GPSLatitude", "[longtitude: 126.9]", "at GPS (126.9, 37.5) today", "com.apple.quicktime.location.ISO6709", "gps"] {
            assert!(names_place(text.as_bytes()), "{text}");
        }
        for text in ["\0+37.5665+126.9780/", "reel 37.5665, 126.9780", "photoshop:LocationShown", "GPSLOCATION", "GPSLocation", "userlocation"] {
            assert!(names_place_in(text.as_bytes(), true), "{text}");
        }
        assert!(!names_place_in(b"a stream with gps in it by chance", true));
        for bytes in [&b"A hill under a clear sky"[..], b"white 0.3127, 0.3290", b"18.0-55.0mm f/3.5-5.6", b"\x01\x02gPs\x90\x03 more bytes follow", b""] {
            assert!(!names_place(bytes), "{bytes:?}");
        }
    }

    #[test]
    fn a_harmless_block_keeps_the_exposure_and_drops_the_rest() {
        let new = harmless_exif(&sample_exif(), false).expect("a block");
        let expected = [("exposure", "1/250 s, f/2.8, ISO 100, 35 mm")];
        assert_eq!(exif(&new), expected.map(|(n, v)| (n, v.to_owned())));
        assert!(has_place(&sample_exif()) && !has_place(&new));
        assert_eq!(harmless_exif(&sample_exif(), true), None);
    }

    #[test]
    fn of_a_makers_note_only_the_brightness_stays() {
        let mut note = b"Apple iOS\0\0\x01MM\0\x03".to_vec();
        for (tag, kind, count, at) in [(0x11u16, 2u16, 6u32, 56u32), (0x21, 10, 1, 64), (0x30, 10, 1, 72)] {
            note.extend([tag.to_be_bytes(), kind.to_be_bytes()].concat());
            note.extend([count.to_be_bytes(), at.to_be_bytes()].concat());
        }
        note.extend(b"\0\0\0\0Seoul\0\0\0");
        note.extend([1_058_986u32, 1_048_501, 1349, 136_334].iter().flat_map(|n| n.to_be_bytes()));
        let shot = TIFF_HEAD.len() + 18;
        let main = directory(8, &[(EXIF_IFD, 4, (shot as u32).to_le_bytes().to_vec())]).expect("a directory");
        let old = [&TIFF_HEAD[..], &main, &directory(shot, &[(MAKER_NOTE, 7, note)]).expect("a directory")].concat();
        assert!(has_place(&old));
        for is_turn_only in [false, true] {
            let new = harmless_exif(&old, is_turn_only).expect("a block");
            let is_in = |part: &[u8]| new.windows(part.len()).any(|w| w == part);
            let numbers: Vec<u8> = [100_999_999u32, 100_000_000, 989_482, 100_000_000].iter().flat_map(|n| n.to_be_bytes()).collect();
            assert!(is_in(&numbers) && !is_in(b"Seoul") && !has_place(&new));
        }
        // Below zero, over the limit and divided by zero.
        for (top, bottom) in [(u32::MAX, 1), (17, 1), (1, 0)] {
            let mut note = b"Apple iOS\0\0\x01MM\0\x01\0\x21\0\x0a\0\0\0\x01\0\0\0\x1c".to_vec();
            note.extend([top, bottom].iter().flat_map(|n: &u32| n.to_be_bytes()));
            assert_eq!(brightness_note(&note), None, "{top}/{bottom}");
        }
    }

    #[test]
    fn broken_blocks_never_panic() {
        let whole = sample_exif();
        for at in 0..whole.len() {
            exif(&whole[..at]);
            harmless_exif(&whole[..at], false);
            let mut bad = whole.clone();
            bad[at] = 0xff;
            exif(&bad);
            harmless_exif(&bad, false);
        }
        assert!(xmp(b"<x:xmpmeta").is_empty());
        assert_eq!(profile_name(&[0xff; 200]), None);
    }

    #[test]
    fn a_small_packet_cannot_keep_the_parser_busy() {
        let started = std::time::Instant::now();
        let nested: String = (0..5000).map(|n| format!("<a xmlns:b{n}=''>")).collect();
        let flat: String = (0..100_000).map(|n| format!(" a{n}=''")).collect();
        for packet in [nested + &"</a>".repeat(5000), format!("<a{flat}/>")] {
            assert!(xmp(packet.as_bytes()).is_empty());
        }
        // As much as is still parsed.
        let nested: String = (0..MAX_NAMESPACES).map(|n| format!("<a xmlns:b{n}=''>")).collect();
        let flat: String = (0..MAX_ATTRIBUTES).map(|n| format!(" a{n}=''")).collect();
        xmp((nested + &"</a>".repeat(MAX_NAMESPACES)).as_bytes());
        xmp(format!("<a{flat}/>").as_bytes());
        // Far above what a busy machine needs: a run at the lowest priority took 20 s.
        assert!(started.elapsed() < std::time::Duration::from_secs(60), "{:?}", started.elapsed());
    }

    #[test]
    fn long_values_are_cut() {
        let packet = format!("<r:RDF xmlns:r='{RDF}' xmlns:d='{DC}'><r:Description><d:title>{}</d:title></r:Description></r:RDF>", "a".repeat(1_000_000));
        let title = &xmp(packet.as_bytes())[0].1;
        assert!(title.ends_with('…') && title.chars().count() == MAX_FIELD);
    }

    #[test]
    fn xmp_reads_elements_and_attributes() {
        let packet = format!(
            "<x:xmpmeta xmlns:x='adobe:ns:meta/'><r:RDF xmlns:r='{RDF}'><r:Description xmlns:dc='{DC}' \
             xmlns:e='{XMP_EXIF}' e:DateTimeOriginal='2026-12-16T09:30:00'><dc:title><r:Alt>\
             <r:li xml:lang='x-default'>Sky</r:li></r:Alt></dc:title><dc:subject><r:Bag><r:li>a</r:li>\
             <r:li>b</r:li></r:Bag></dc:subject></r:Description></r:RDF></x:xmpmeta>"
        );
        let expected = [("title", "Sky"), ("keywords", "a, b"), ("date_taken", "2026-12-16 09:30:00")];
        assert_eq!(xmp(packet.as_bytes()), expected.map(|(n, v)| (n, v.to_owned())));
    }

    proptest::proptest! {
        #[test]
        fn any_bytes_are_safe(bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..400)) {
            exif(&bytes);
            exif(&[b"II*\0\x08\0\0\0".as_slice(), &bytes].concat());
            xmp(&bytes);
            profile_name(&bytes);
        }
    }
}
