//! Facts about a video file, read from its headers only: MP4 and MOV (a tree of boxes) and WebM
//! (EBML). The player decodes the streams; nothing here does. Files are outside input, so sizes are
//! checked before anything is read into memory.

use std::io::{Read, Seek, SeekFrom};

use crate::media_meta::{Fields, clean};

/// The index of a long recording is a few MB; a bigger claim is broken.
const MAX_INDEX: u64 = 64 * 1024 * 1024;
const MAX_BOXES: usize = 100_000;
/// WebM keeps its facts in front of the streams.
const WEBM_HEAD: u64 = 4 * 1024 * 1024;

/// None when the file is not a whole video.
pub fn read(file: &mut (impl Read + Seek), length: u64) -> Option<Fields> {
    let mut head = [0; 4];
    file.seek(SeekFrom::Start(0)).ok()?;
    file.read_exact(&mut head).ok()?;
    if head == [0x1a, 0x45, 0xdf, 0xa3] {
        return webm(file, length);
    }
    let index = find_box(file, length, b"moov")?;
    Some(mp4(&index, length))
}

/// The body of the first top-level box named `kind`.
fn find_box(file: &mut (impl Read + Seek), length: u64, kind: &[u8; 4]) -> Option<Vec<u8>> {
    let mut at = 0;
    for _ in 0..MAX_BOXES {
        let top = top_box(file, at, length)?;
        if &top.kind == kind {
            return body(file, &top);
        }
        at = top.start + top.size;
    }
    None
}

/// A box that is not inside another one.
pub struct Top {
    pub kind: [u8; 4],
    pub start: u64,
    /// Bytes in front of the body.
    pub header: u64,
    /// With the header.
    pub size: u64,
}

fn top_box(file: &mut (impl Read + Seek), at: u64, length: u64) -> Option<Top> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut head = [0; 16];
    file.read_exact(&mut head[..8]).ok()?;
    let (size, header) = match u64::from(u32_at(&head, 0)?) {
        0 => (length.checked_sub(at)?, 8),
        1 => {
            file.read_exact(&mut head[8..]).ok()?;
            (u64_at(&head, 8)?, 16)
        }
        size => (size, 8),
    };
    at.checked_add(size).filter(|end| size >= header && *end <= length)?;
    Some(Top { kind: head[4..8].try_into().ok()?, start: at, header, size })
}

/// Every top box, or None when they do not fill the file.
pub fn top_boxes(file: &mut (impl Read + Seek), length: u64) -> Option<Vec<Top>> {
    let mut list: Vec<Top> = Vec::new();
    let mut at = 0;
    while at < length {
        let top = top_box(file, at, length).filter(|_| list.len() < MAX_BOXES)?;
        at = top.start + top.size;
        list.push(top);
    }
    Some(list)
}

pub fn body(file: &mut (impl Read + Seek), top: &Top) -> Option<Vec<u8>> {
    if top.size > MAX_INDEX {
        return None;
    }
    file.seek(SeekFrom::Start(top.start + top.header)).ok()?;
    let mut body = vec![0; (top.size - top.header) as usize];
    file.read_exact(&mut body).ok()?;
    Some(body)
}

pub fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

pub fn u64_at(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(data.get(at..at.checked_add(8)?)?.try_into().ok()?))
}

/// The boxes inside a box's body. A broken size ends the list.
pub fn boxes(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let size = u32_at(data, 0)? as usize;
        let item = (data.get(4..8)?, data.get(8..size)?);
        data = &data[size..];
        Some(item)
    })
}

pub fn child<'a>(data: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    path.iter().try_fold(data, |data, kind| boxes(data).find(|(k, _)| k == kind).map(|(_, body)| body))
}

/// Ticks per second and the length in ticks, from an `mvhd` or `mdhd` box.
fn clock(data: &[u8]) -> Option<(u32, u64)> {
    let (scale, length) = match data.first()? {
        1 => (u32_at(data, 20)?, u64_at(data, 24)?),
        _ => (u32_at(data, 12)?, u64::from(u32_at(data, 16)?)),
    };
    // All ones means unknown.
    (scale > 0 && length > 0 && length != u64::from(u32::MAX) && length != u64::MAX).then_some((scale, length))
}

fn mp4(index: &[u8], length: u64) -> Fields {
    let mut fields = Vec::new();
    let seconds = child(index, &[b"mvhd"]).and_then(clock).map(|(scale, ticks)| ticks as f64 / f64::from(scale));
    let is_video = |track: &&[u8]| child(track, &[b"mdia", b"hdlr"]).and_then(|h| h.get(8..12)) == Some(b"vide");
    let track = boxes(index).filter(|(kind, _)| *kind == b"trak").map(|(_, body)| body).find(is_video);
    if let Some(track) = track {
        fields.extend(child(track, &[b"tkhd"]).and_then(frame_size).map(|size| ("dimensions", size)));
        let table = child(track, &[b"mdia", b"minf", b"stbl"]);
        let codec = table.and_then(|t| child(t, &[b"stsd"])).and_then(|d| codec_name(d.get(12..16)?));
        fields.extend(codec.map(|name| ("codec", name)));
        let times = child(track, &[b"mdia", b"mdhd"]).and_then(clock).zip(table.and_then(|t| child(t, &[b"stts"])));
        fields.extend(times.and_then(|(clock, stts)| frame_rate(clock, stts)).map(|rate| ("frame_rate", rate)));
    }
    push_time(&mut fields, seconds, length);
    fields.extend(described(index));
    fields
}

fn push_time(fields: &mut Fields, seconds: Option<f64>, length: u64) {
    let Some(seconds) = seconds.filter(|s| s.is_finite() && *s > 0.) else { return };
    fields.push(("duration", duration_text(seconds)));
    fields.push(("bit_rate", rate_text(length as f64 * 8. / seconds)));
}

/// `1:02:03`, or `0:03.5` for a clip under ten seconds.
fn duration_text(seconds: f64) -> String {
    if seconds < 9.95 {
        return format!("0:{seconds:04.1}");
    }
    let whole = seconds.round() as u64;
    let (hours, minutes, seconds) = (whole / 3600, whole / 60 % 60, whole % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}

fn rate_text(bits: f64) -> String {
    if bits >= 1e6 { format!("{:.1} Mbps", bits / 1e6) } else { format!("{:.0} kbps", bits / 1e3) }
}

/// The size a track is shown at, after its rotation.
fn frame_size(tkhd: &[u8]) -> Option<String> {
    let matrix = if *tkhd.first()? == 1 { 52 } else { 40 };
    let is_turned = u32_at(tkhd, matrix)? == 0 && u32_at(tkhd, matrix + 4)? != 0;
    let (width, height) = (u32_at(tkhd, matrix + 36)? >> 16, u32_at(tkhd, matrix + 40)? >> 16);
    let (width, height) = if is_turned { (height, width) } else { (width, height) };
    (width > 0 && height > 0).then(|| format!("{width} × {height}"))
}

fn codec_name(code: &[u8]) -> Option<String> {
    Some(match code {
        b"avc1" | b"avc3" => "H.264".into(),
        b"hvc1" | b"hev1" => "HEVC (H.265)".into(),
        b"av01" => "AV1".into(),
        b"vp08" => "VP8".into(),
        b"vp09" => "VP9".into(),
        b"mp4v" => "MPEG-4".into(),
        b"apcn" | b"apch" | b"apcs" | b"apco" | b"ap4h" | b"ap4x" => "ProRes".into(),
        b"jpeg" | b"mjpa" | b"mjpb" => "Motion JPEG".into(),
        other => clean(std::str::from_utf8(other).ok()?)?,
    })
}

fn frame_rate((scale, ticks): (u32, u64), stts: &[u8]) -> Option<String> {
    let runs = u32_at(stts, 4)? as usize;
    let frames: u64 = stts.get(8..)?.as_chunks::<8>().0.iter().take(runs).filter_map(|run| u32_at(run, 0)).map(u64::from).sum();
    rate(frames as f64 * f64::from(scale) / ticks as f64)
}

fn rate(per_second: f64) -> Option<String> {
    if !(per_second.is_finite() && 0.01 < per_second && per_second < 10_000.) {
        return None;
    }
    let text = format!("{per_second:.2}");
    Some(format!("{} fps", text.trim_end_matches('0').trim_end_matches('.')))
}

/// The item list some files carry in `udta/meta` and others, with named keys, in `meta`.
pub fn meta_children(meta: &[u8]) -> &[u8] {
    // MP4 puts four bytes in front of the children, MOV does not.
    if meta.get(4..8) == Some(b"hdlr") { meta } else { meta.get(4..).unwrap_or_default() }
}

/// Field names by the box names that hold them, in order of preference.
pub const ITEMS: [(&[u8; 4], &str); 12] = [
    (b"\xa9nam", "title"),
    (b"desc", "description"),
    (b"\xa9des", "description"),
    (b"\xa9cmt", "description"),
    (b"\xa9ART", "author"),
    (b"\xa9aut", "author"),
    (b"cprt", "copyright"),
    (b"\xa9cpy", "copyright"),
    (b"keyw", "keywords"),
    (b"\xa9key", "keywords"),
    (b"\xa9day", "date_taken"),
    (b"\xa9xyz", "location"),
];

/// Field names by the last part of a `com.apple.quicktime.*` key.
pub const KEYS: [(&str, &str); 7] = [
    ("title", "title"),
    ("description", "description"),
    ("author", "author"),
    ("copyright", "copyright"),
    ("keywords", "keywords"),
    ("creationdate", "date_taken"),
    ("location.ISO6709", "location"),
];
pub const KEY_PREFIX: &str = "com.apple.quicktime.";

/// The names in a `keys` box; an item's box name is its place in this list, from 1.
pub fn key_names(keys: &[u8]) -> Vec<String> {
    boxes(keys.get(8..).unwrap_or_default()).map(|(_, name)| String::from_utf8_lossy(name).into_owned()).collect()
}

pub fn described(index: &[u8]) -> Fields {
    let mut fields = Vec::new();
    let mut add = |name: &'static str, text: Option<String>| {
        if let Some(text) = text.filter(|_| fields.iter().all(|(n, _)| *n != name)) {
            let is_place = name == "location";
            let is_date = name == "date_taken";
            let text = if is_date { text.replacen('T', " ", 1) } else { text };
            fields.push((name, if is_place { place(&text) } else { text }));
        }
    };
    let udta = child(index, &[b"udta"]).unwrap_or_default();
    let list = child(udta, &[b"meta"]).and_then(|m| child(meta_children(m), &[b"ilst"])).unwrap_or_default();
    for (code, name) in ITEMS {
        let item = boxes(list).find(|(kind, _)| kind == code).and_then(|(_, body)| item_text(body));
        // MOV writes the text right in `udta`: a length, a language, then the text.
        let plain = || {
            let (_, body) = boxes(udta).find(|(kind, _)| kind == code && code[0] == 0xa9)?;
            let length = usize::from(u16::from_be_bytes([*body.first()?, *body.get(1)?]));
            plain_text(body.get(4..4 + length)?)
        };
        add(name, item.or_else(plain));
    }
    // Some programs put the named keys in `udta` too.
    for meta in [child(index, &[b"meta"]), child(udta, &[b"meta"])].into_iter().flatten().map(meta_children) {
        let names = child(meta, &[b"keys"]).map(key_names).unwrap_or_default();
        for (kind, body) in child(meta, &[b"ilst"]).map(boxes).into_iter().flatten() {
            let number = u32_at(kind, 0).unwrap_or(0) as usize;
            let key = number.checked_sub(1).and_then(|n| names.get(n)).and_then(|k| k.strip_prefix(KEY_PREFIX));
            if let Some((_, name)) = KEYS.iter().find(|(k, _)| Some(*k) == key) {
                add(name, item_text(body));
            }
        }
    }
    fields
}

fn item_text(item: &[u8]) -> Option<String> {
    const UTF_16: u32 = 2;
    let data = child(item, &[b"data"])?;
    let text = data.get(8..)?;
    if u32_at(data, 0)? == UTF_16 {
        let letters: Vec<u16> = text.as_chunks::<2>().0.iter().map(|b| u16::from_be_bytes(*b)).collect();
        return clean(&String::from_utf16(&letters).ok()?);
    }
    plain_text(text)
}

/// None for text in another encoding, which would come out as single letters.
fn plain_text(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?.trim_end_matches('\0');
    clean(text).filter(|_| !text.contains('\0'))
}

/// `+37.5665+126.9780/` as `37.5665, 126.9780`.
fn place(text: &str) -> String {
    let second = text.get(1..).and_then(|rest| rest.find(['+', '-'])).map(|at| at + 1);
    let Some((latitude, rest)) = second.map(|at| text.split_at(at)) else { return text.to_owned() };
    let end = rest.get(1..).and_then(|r| r.find(['+', '-', '/'])).map_or(rest.len(), |at| at + 1);
    format!("{}, {}", latitude.trim_start_matches('+'), rest[..end].trim_start_matches('+'))
}

/// One EBML element: its ID, its body, and where the next one starts. An unknown or cut size reaches
/// the end of `data`.
fn element(data: &[u8], at: usize) -> Option<(u32, &[u8], usize)> {
    let width = |first: u8| first.leading_zeros() as usize + 1;
    let first = *data.get(at)?;
    let id_width = Some(width(first)).filter(|w| *w <= 4)?;
    let id = data.get(at..at + id_width)?.iter().fold(0, |id, b| id << 8 | u32::from(*b));
    let start = at + id_width;
    let first = *data.get(start)?;
    let size_width = Some(width(first)).filter(|w| *w <= 8)?;
    let mask = if size_width == 8 { 0 } else { 0xff >> size_width };
    let rest = data.get(start + 1..start + size_width)?;
    let size = rest.iter().fold(u64::from(first & mask), |size, b| size << 8 | u64::from(*b));
    let body = start + size_width;
    let end = usize::try_from(size).ok().and_then(|s| body.checked_add(s)).map_or(data.len(), |e| e.min(data.len()));
    Some((id, &data[body..end], end))
}

fn elements(data: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let (id, body, next) = element(data, at)?;
        at = next;
        Some((id, body))
    })
}

fn webm(file: &mut (impl Read + Seek), length: u64) -> Option<Fields> {
    let mut head = Vec::new();
    file.seek(SeekFrom::Start(0)).ok()?;
    file.take(WEBM_HEAD).read_to_end(&mut head).ok()?;
    fn find(data: &[u8], id: u32) -> Option<&[u8]> {
        elements(data).find(|(i, _)| *i == id).map(|(_, body)| body)
    }
    let number = |body: &[u8]| body.iter().take(8).fold(0u64, |n, b| n << 8 | u64::from(*b));
    let real = |body: &[u8]| match body.len() {
        4 => u32_at(body, 0).map(|b| f64::from(f32::from_bits(b))),
        8 => u64_at(body, 0).map(f64::from_bits),
        _ => None,
    };
    let segment = find(&head, 0x1853_8067)?;
    let mut fields = Vec::new();
    let tracks = find(segment, 0x1654_ae6b)?;
    let is_video = |track: &&[u8]| find(track, 0x83).map(number) == Some(1);
    if let Some(track) = elements(tracks).filter(|(id, _)| *id == 0xae).map(|(_, body)| body).find(is_video) {
        let side = |id| find(track, 0xe0).and_then(|v| find(v, id)).map(number);
        fields.extend(side(0xb0).zip(side(0xba)).map(|(w, h)| ("dimensions", format!("{w} × {h}"))));
        let codec = find(track, 0x86).and_then(|c| clean(std::str::from_utf8(c).ok()?));
        fields.extend(codec.map(|c| ("codec", c.trim_start_matches("V_").replace("MPEG4/ISO/AVC", "H.264"))));
        let nanoseconds = find(track, 0x0023_e383).map(number).filter(|n| *n > 0);
        fields.extend(nanoseconds.and_then(|n| rate(1e9 / n as f64)).map(|rate| ("frame_rate", rate)));
    }
    if let Some(info) = find(segment, 0x1549_a966) {
        let scale = find(info, 0x002a_d7b1).map_or(1_000_000, number);
        let seconds = find(info, 0x4489).and_then(real).map(|ticks| ticks * scale as f64 / 1e9);
        push_time(&mut fields, seconds, length);
        fields.extend(find(info, 0x7ba9).and_then(|t| clean(std::str::from_utf8(t).ok()?)).map(|t| ("title", t)));
    }
    Some(fields)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::Cursor;

    pub fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
    }

    pub fn words(list: &[u32]) -> Vec<u8> {
        list.iter().flat_map(|n| n.to_be_bytes()).collect()
    }

    /// An MP4 index: 2.5 s of 1280 x 720 H.264 at 30 fps, with a title and a place.
    pub fn sample_index() -> Vec<u8> {
        let mvhd = boxed(b"mvhd", &[&words(&[0, 0, 0, 1000, 2500])[..], &[0; 80]].concat());
        let mut tkhd = vec![0; 40];
        tkhd.extend(words(&[0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000, 1280 << 16, 720 << 16]));
        let hdlr = boxed(b"hdlr", &[&[0; 8][..], b"vide", &[0; 13]].concat());
        let stsd = boxed(b"stsd", &[&words(&[0, 1, 86])[..], b"avc1", &[0; 78]].concat());
        let stts = boxed(b"stts", &words(&[0, 1, 75, 1000]));
        // No samples of its own.
        let empty = |kind, length| boxed(kind, &words(&vec![0; length]));
        let places = [empty(b"stco", 2), empty(b"stsc", 2), empty(b"stsz", 3)].concat();
        let minf = boxed(b"minf", &boxed(b"stbl", &[stsd, stts, places].concat()));
        let mdia = boxed(b"mdia", &[boxed(b"mdhd", &words(&[0, 0, 0, 30_000, 75_000, 0])), hdlr, minf].concat());
        let trak = boxed(b"trak", &[boxed(b"tkhd", &tkhd), mdia].concat());
        let item = boxed(b"\xa9nam", &boxed(b"data", &[&words(&[1, 0])[..], b"Clip"].concat()));
        let meta = boxed(b"meta", &[&[0; 4][..], &boxed(b"hdlr", &[0; 25]), &boxed(b"ilst", &item)].concat());
        let xyz = boxed(b"\xa9xyz", &[&[0, 18, 0x15, 0xc7][..], b"+37.5665+126.9780/"].concat());
        [mvhd, trak, boxed(b"udta", &[meta, xyz].concat())].concat()
    }

    fn facts(bytes: &[u8]) -> Option<Fields> {
        read(&mut Cursor::new(bytes), bytes.len() as u64)
    }

    #[test]
    fn an_mp4_tells_its_facts_wherever_the_index_is() {
        let index = boxed(b"moov", &sample_index());
        let (kind, streams) = (boxed(b"ftyp", b"isom\0\0\0\0"), boxed(b"mdat", &[7; 5000]));
        let expected = [
            ("dimensions", "1280 × 720"),
            ("codec", "H.264"),
            ("frame_rate", "30 fps"),
            ("duration", "0:02.5"),
            ("bit_rate", "18 kbps"),
            ("title", "Clip"),
            ("location", "37.5665, 126.9780"),
        ];
        for whole in [[&kind[..], &index, &streams].concat(), [&kind[..], &streams, &index].concat()] {
            assert_eq!(facts(&whole), Some(expected.map(|(n, v)| (n, v.to_owned())).to_vec()));
        }
    }

    #[test]
    fn a_webm_tells_its_facts() {
        let tag = |id: &[u8], body: &[u8]| [id, &[0x80 | body.len() as u8], body].concat();
        let video = tag(&[0xe0], &[tag(&[0xb0], &[2, 128]), tag(&[0xba], &[1, 104])].concat());
        let track = tag(&[0xae], &[tag(&[0x83], &[1]), tag(&[0x86], b"V_VP9"), video].concat());
        let info = tag(&[0x15, 0x49, 0xa9, 0x66], &tag(&[0x44, 0x89], &12_000f32.to_be_bytes()));
        let segment = [&[0x18, 0x53, 0x80, 0x67, 0xff][..], &info, &tag(&[0x16, 0x54, 0xae, 0x6b], &track)].concat();
        let fields = facts(&[tag(&[0x1a, 0x45, 0xdf, 0xa3], &[]), segment].concat()).expect("a video");
        assert_eq!(fields[..2], [("dimensions", "640 × 360".to_owned()), ("codec", "VP9".into())]);
        assert!(fields.contains(&("duration", "0:12".into())), "{fields:?}");
    }

    #[test]
    fn cut_files_and_wild_sizes_are_not_videos() {
        assert_eq!(facts(b""), None);
        assert_eq!(facts(&boxed(b"ftyp", b"isom")), None);
        assert_eq!(facts(&[&words(&[u32::MAX])[..], b"moov"].concat()), None);
        let huge = [&words(&[1])[..], b"moov", &u64::MAX.to_be_bytes()].concat();
        assert_eq!(facts(&huge), None);
        let whole = boxed(b"moov", &sample_index());
        for at in 0..whole.len() {
            let mut bad = whole.clone();
            bad[at] = 0xff;
            facts(&bad);
            facts(&whole[..at]);
        }
    }

    proptest::proptest! {
        #[test]
        fn any_bytes_are_safe(bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..300)) {
            facts(&bytes);
            facts(&boxed(b"moov", &bytes));
            facts(&[&[0x1a, 0x45, 0xdf, 0xa3, 0x80, 0x18, 0x53, 0x80, 0x67, 0xff][..], &bytes].concat());
        }
    }
}
