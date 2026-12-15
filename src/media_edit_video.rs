//! Changes the descriptive metadata of MP4 and MOV files. Only the index (`moov`) is written again;
//! the streams are copied byte for byte. When the index grows in front of the streams, their places
//! in the index move along.

use std::fs::File;
use std::io::{Read as _, Seek as _, SeekFrom, Write as _};

use crate::media_edit::{DAMAGED, Edit, Result, damaged, text};
use crate::media_video::{self as video, Top, ITEMS, KEYS, KEY_PREFIX, boxes, child, key_names, meta_children, u32_at, u64_at};

/// The id of a top-level box that holds XMP.
const XMP_ID: [u8; 16] = [0xbe, 0x7a, 0xcf, 0xcb, 0x97, 0xa9, 0x42, 0xe8, 0x9c, 0x71, 0x99, 0x94, 0x91, 0xe3, 0xaf, 0xac];

fn boxed(kind: &[u8], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
}

/// Rewrites `copy`, a copy of `original`.
pub fn edit(original: &mut File, copy: &mut File, edit: &Edit) -> Result<()> {
    let length = original.metadata().map_err(text)?.len();
    let tops = damaged(video::top_boxes(original, length))?;
    let place = damaged(tops.iter().position(|t| &t.kind == b"moov"))?;
    let old = &tops[place];
    let body = damaged(video::body(original, old))?;
    if edit.drops_place() && (contains(&body, b"gpmd") || has_place_track(&body)) {
        return Err("a track of this video records the place over time; nothing was changed".into());
    }
    let mut index = index(&body, edit)?;

    // Room the new index may use before anything behind it has to move.
    let spare = tops.get(place + 1).filter(|t| &t.kind == b"free").map_or(0, |t| t.size);
    let room = old.size + spare;
    let size = index.len() as u64 + 8;
    let is_last = place + 1 + usize::from(spare > 0) == tops.len();
    let gap = if size == room || size + 8 <= room { room - size } else { 0 };
    let shift = (size + gap) as i64 - room as i64;
    if shift != 0 && !is_last {
        let is_movable = |t: &Top| matches!(&t.kind, b"mdat" | b"free" | b"skip" | b"wide" | b"uuid");
        if !tops[place + 1..].iter().all(is_movable) || contains(&body, b"saio") || contains(&body, b"mvex") {
            return Err("the streams of this file cannot be moved to make room; nothing was changed".into());
        }
        damaged(move_streams(&mut index, old.start, shift))?;
    }

    copy.seek(SeekFrom::Start(old.start)).map_err(text)?;
    let mut head = boxed(b"moov", &index);
    if gap > 0 {
        head.extend(boxed(b"free", &vec![0; gap as usize - 8]));
    }
    copy.write_all(&head).map_err(text)?;
    if shift != 0 {
        original.seek(SeekFrom::Start(old.start + room)).map_err(text)?;
        std::io::copy(original, copy).map_err(text)?;
        copy.set_len((length as i64 + shift) as u64).map_err(text)?;
    }
    if edit.drops_place() {
        blank_xmp(&tops, copy, old.start, shift)?;
    }
    let length = copy.metadata().map_err(text)?.len();
    let after = damaged(video::top_boxes(copy, length))?;
    let streams = |tops: &[Top]| tops.iter().filter(|t| &t.kind == b"mdat").map(|t| t.size).collect::<Vec<_>>();
    if streams(&tops) != streams(&after) || video::read(copy, length).is_none() {
        return Err(DAMAGED.into());
    }
    Ok(())
}

fn contains(data: &[u8], part: &[u8]) -> bool {
    data.windows(part.len()).any(|w| w == part)
}

/// Whether a metadata track names a place among what it records.
fn has_place_track(index: &[u8]) -> bool {
    let tracks = boxes(index).filter(|(kind, _)| *kind == b"trak").map(|(_, body)| body);
    tracks.filter_map(|t| child(t, &[b"mdia", b"minf", b"stbl", b"stsd"])).any(|d| contains(d, b"location"))
}

/// XMP in a box of its own becomes empty space of the same size.
fn blank_xmp(tops: &[Top], copy: &mut File, index: u64, shift: i64) -> Result<()> {
    for top in tops.iter().filter(|t| &t.kind == b"uuid") {
        let start = if top.start > index { (top.start as i64 + shift) as u64 } else { top.start };
        let mut id = [0; 16];
        copy.seek(SeekFrom::Start(start + top.header)).map_err(text)?;
        if copy.read_exact(&mut id).is_err() || id != XMP_ID {
            continue;
        }
        copy.seek(SeekFrom::Start(start + 4)).map_err(text)?;
        copy.write_all(b"free").map_err(text)?;
        copy.seek(SeekFrom::Start(start + top.header)).map_err(text)?;
        std::io::copy(&mut std::io::repeat(0).take(top.size - top.header), copy).map_err(text)?;
    }
    Ok(())
}

/// The boxes of `data`, or an error when they do not fill it. Zeros at the end are a habit of some writers.
fn all_boxes(data: &[u8]) -> Result<Vec<(&[u8], &[u8])>> {
    let list: Vec<_> = boxes(data).collect();
    let used: usize = list.iter().map(|(_, body)| body.len() + 8).sum();
    damaged(data[used..].iter().all(|b| *b == 0).then_some(list))
}

fn index(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    let mut new = Vec::new();
    let mut details = None;
    for (kind, body) in all_boxes(old)? {
        match kind {
            b"udta" => details = Some(body),
            b"meta" => new.extend(named_items(body, edit)?),
            b"trak" => new.extend(boxed(kind, &track(body, edit)?)),
            b"mvhd" if edit.is_all => new.extend(boxed(kind, &undated(body)?)),
            _ => new.extend(boxed(kind, body)),
        }
    }
    let details = user_data(details.unwrap_or_default(), edit, true)?;
    if !details.is_empty() {
        new.extend(boxed(b"udta", &details));
    }
    Ok(new)
}

fn track(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    let mut new = Vec::new();
    for (kind, body) in all_boxes(old)? {
        match kind {
            b"udta" => {
                let details = user_data(body, edit, false)?;
                if !details.is_empty() {
                    new.extend(boxed(kind, &details));
                }
            }
            b"meta" if edit.drops_place() => new.extend(named_items(body, edit)?),
            b"tkhd" if edit.is_all => new.extend(boxed(kind, &undated(body)?)),
            b"mdia" if edit.is_all => {
                let mut inner = Vec::new();
                for (kind, body) in all_boxes(body)? {
                    inner.extend(if kind == b"mdhd" { boxed(kind, &undated(body)?) } else { boxed(kind, body) });
                }
                new.extend(boxed(kind, &inner));
            }
            _ => new.extend(boxed(kind, body)),
        }
    }
    Ok(new)
}

/// A header without the times the file was made and changed.
fn undated(old: &[u8]) -> Result<Vec<u8>> {
    let mut new = old.to_vec();
    let length = if damaged(old.first())? == &1 { 16 } else { 8 };
    damaged(new.get_mut(4..4 + length))?.fill(0);
    Ok(new)
}

fn is_changed(code: &[u8], edit: &Edit) -> bool {
    let field = if code == b"loci" { Some("location") } else { ITEMS.iter().find(|(c, _)| *c == code).map(|(_, f)| *f) };
    field.is_some_and(|f| edit.get(f).is_some())
}

/// A `udta` body after `edit`. The film's own one gets the new values, a track's only loses old ones.
fn user_data(old: &[u8], edit: &Edit, is_film: bool) -> Result<Vec<u8>> {
    if edit.is_all {
        return Ok(Vec::new());
    }
    let mut items = if is_film { items(edit) } else { Vec::new() };
    let mut new = Vec::new();
    for (kind, body) in all_boxes(old)? {
        if kind == b"meta" {
            let is_prefixed = meta_children(body).len() != body.len();
            let mut inner = if is_prefixed { body[..4].to_vec() } else { Vec::new() };
            let mut has_list = false;
            for (kind, body) in all_boxes(meta_children(body))? {
                if kind != b"ilst" {
                    inner.extend(boxed(kind, body));
                    continue;
                }
                has_list = true;
                let kept = all_boxes(body)?.into_iter().filter(|(code, _)| !is_changed(code, edit));
                let mut list: Vec<u8> = kept.flat_map(|(code, body)| boxed(code, body)).collect();
                list.append(&mut items);
                inner.extend(boxed(kind, &list));
            }
            if !has_list && !items.is_empty() {
                inner.extend(boxed(b"ilst", &std::mem::take(&mut items)));
            }
            new.extend(boxed(kind, &inner));
        } else if !is_changed(kind, edit) {
            new.extend(boxed(kind, body));
        }
    }
    if !items.is_empty() {
        let handler = boxed(b"hdlr", &[&[0; 8][..], b"mdirappl", &[0; 9]].concat());
        new.extend(boxed(b"meta", &[&[0; 4][..], &handler, &boxed(b"ilst", &items)].concat()));
    }
    Ok(new)
}

/// The new values as entries of an item list.
fn items(edit: &Edit) -> Vec<u8> {
    let mut out = Vec::new();
    for (name, value) in &edit.changes {
        let code = ITEMS.iter().find(|(_, field)| field == name).map(|(code, _)| code);
        let (Some(value), Some(code)) = (value, code) else { continue };
        let value = if *name == "date_taken" { value.replacen(' ', "T", 1) } else { value.clone() };
        // Type 1 is UTF-8 text; the second number is a language.
        out.extend(boxed(*code, &boxed(b"data", &[&[0, 0, 0, 1, 0, 0, 0, 0], value.as_bytes()].concat())));
    }
    out
}

/// A `meta` box whose items have names, without the items of the changed fields.
fn named_items(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    if edit.is_all {
        return Ok(Vec::new());
    }
    let children = meta_children(old);
    let names = child(children, &[b"keys"]).map(key_names).unwrap_or_default();
    let is_dropped = |code: &[u8]| {
        let number = u32_at(code, 0).unwrap_or(0) as usize;
        let name = number.checked_sub(1).and_then(|n| names.get(n)).and_then(|n| n.strip_prefix(KEY_PREFIX));
        let Some(name) = name else { return false };
        let field = if name.starts_with("location") { Some("location") } else { KEYS.iter().find(|(k, _)| *k == name).map(|(_, f)| *f) };
        field.is_some_and(|f| edit.get(f).is_some())
    };
    let mut new = old[..old.len() - children.len()].to_vec();
    for (kind, body) in all_boxes(children)? {
        if kind == b"ilst" {
            let kept = all_boxes(body)?.into_iter().filter(|(code, _)| !is_dropped(code));
            new.extend(boxed(kind, &kept.flat_map(|(code, body)| boxed(code, body)).collect::<Vec<u8>>()));
        } else {
            new.extend(boxed(kind, body));
        }
    }
    Ok(boxed(b"meta", &new))
}

/// Adds `shift` to every place in the index that lies behind `from`.
fn move_streams(index: &mut [u8], from: u64, shift: i64) -> Option<()> {
    let mut at = 0;
    while at + 8 <= index.len() {
        let size = u32_at(index, at)? as usize;
        let kind: [u8; 4] = index.get(at + 4..at + 8)?.try_into().ok()?;
        let body = index.get_mut(at + 8..at.checked_add(size)?)?;
        match &kind {
            b"trak" | b"mdia" | b"minf" | b"stbl" => move_streams(body, from, shift)?,
            b"stco" | b"co64" => {
                let width = if &kind == b"stco" { 4 } else { 8 };
                let count = u32_at(body, 4)? as usize;
                let list = body.get_mut(8..8usize.checked_add(count.checked_mul(width)?)?)?;
                for place in list.chunks_exact_mut(width) {
                    let old = if width == 4 { u64::from(u32_at(place, 0)?) } else { u64_at(place, 0)? };
                    if old <= from {
                        continue;
                    }
                    let new = old.checked_add_signed(shift)?;
                    if width == 4 {
                        place.copy_from_slice(&u32::try_from(new).ok()?.to_be_bytes());
                    } else {
                        place.copy_from_slice(&new.to_be_bytes());
                    }
                }
            }
            _ => {}
        }
        at += size;
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::edit;
    use crate::media_edit::Edit;
    use crate::media_video::tests::{boxed, sample_index, words};
    use crate::media_video::{boxes, child, read, top_boxes, u32_at};
    use std::io::{Seek as _, Write as _};

    const STREAMS: &[u8] = b"first part of the stream, second part";

    /// A video whose index says where both parts of the streams start.
    fn video(is_index_first: bool, spare: usize) -> Vec<u8> {
        let kind = boxed(b"ftyp", b"isom\0\0\0\0");
        let index = |start: u32| {
            let places = boxed(b"stco", &words(&[0, 2, start, start + 26]));
            let track = boxed(b"trak", &boxed(b"mdia", &boxed(b"minf", &boxed(b"stbl", &places))));
            let free = if spare > 0 { boxed(b"free", &vec![0; spare]) } else { Vec::new() };
            [boxed(b"moov", &[sample_index(), track].concat()), free].concat()
        };
        let streams = boxed(b"mdat", STREAMS);
        if is_index_first {
            let start = kind.len() + index(0).len() + 8;
            [kind, index(start as u32), streams].concat()
        } else {
            let start = kind.len() + 8;
            [kind, streams, index(start as u32)].concat()
        }
    }

    fn file(bytes: &[u8]) -> std::fs::File {
        let path = std::env::temp_dir().join(format!("cozzle-video-{}", crate::ipc::token()));
        let mut file = std::fs::File::options().read(true).write(true).create_new(true).open(&path).expect("temp dir");
        file.write_all(bytes).expect("temp dir is writable");
        file.rewind().expect("a file");
        // The open file lives on where the system allows it; elsewhere the temp folder is cleaned.
        let _ = std::fs::remove_file(&path);
        file
    }

    fn edited(bytes: &[u8], change: &Edit) -> Result<Vec<u8>, String> {
        let mut copy = file(bytes);
        edit(&mut file(bytes), &mut copy, change)?;
        let mut out = Vec::new();
        copy.rewind().expect("a file");
        std::io::Read::read_to_end(&mut copy, &mut out).expect("reads");
        Ok(out)
    }

    fn fact(bytes: &[u8], name: &str) -> Option<String> {
        let fields = read(&mut std::io::Cursor::new(bytes), bytes.len() as u64).expect("a video");
        fields.into_iter().find(|(n, _)| *n == name).map(|(_, value)| value)
    }

    /// What the index points at.
    fn parts(bytes: &[u8]) -> Vec<Vec<u8>> {
        let (_, index) = boxes(bytes).find(|(kind, _)| *kind == b"moov").expect("an index");
        let tracks = boxes(index).filter(|(kind, _)| *kind == b"trak").map(|(_, body)| body);
        let path: [&[u8; 4]; 4] = [b"mdia", b"minf", b"stbl", b"stco"];
        let places = tracks.filter_map(|t| child(t, &path)).next_back().expect("places");
        let at = |n| u32_at(places, 8 + n * 4).expect("a place") as usize;
        vec![bytes[at(0)..at(0) + 26].to_vec(), bytes[at(1)..at(1) + 11].to_vec()]
    }

    fn change(words: &[&str]) -> Edit {
        Edit::set(&words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>()).expect("a valid edit")
    }

    #[test]
    fn fields_change_and_the_streams_stay_wherever_the_index_is() {
        for bytes in [video(true, 0), video(true, 40), video(true, 4000), video(false, 0)] {
            let words = ["title=A longer title than before", "author=Kim", "description=하늘", "copyright=2026", "keywords=a, b"];
            let new = edited(&bytes, &change(&words)).expect("edits");
            for word in words {
                let (name, value) = word.split_once('=').expect("a pair");
                assert_eq!(fact(&new, name).as_deref(), Some(value));
            }
            assert_eq!(parts(&new), [&STREAMS[..26], &STREAMS[26..]]);
            assert_eq!(fact(&new, "duration"), fact(&bytes, "duration"));
            let new = edited(&new, &change(&["title=", "location=", "date_taken=2026-01-02 03:04:05"])).expect("edits again");
            assert_eq!((fact(&new, "title"), fact(&new, "location")), (None, None));
            assert_eq!(fact(&new, "date_taken").as_deref(), Some("2026-01-02 03:04:05"));
            assert_eq!(fact(&new, "author").as_deref(), Some("Kim"));
            assert_eq!(parts(&new), [&STREAMS[..26], &STREAMS[26..]]);
            assert!(!new.windows(8).any(|w| w == b"+37.5665"), "the place is still in the file");
            let new = edited(&new, &Edit::remove(&["all".to_owned()]).expect("a valid edit")).expect("removes all");
            assert!(["title", "author", "date_taken", "keywords"].iter().all(|f| fact(&new, f).is_none()));
            assert_eq!(parts(&new), [&STREAMS[..26], &STREAMS[26..]]);
        }
    }

    #[test]
    fn broken_files_are_refused_or_stay_whole() {
        let bytes = video(true, 0);
        for at in 0..bytes.len() {
            let mut bad = bytes.clone();
            bad[at] ^= 0xff;
            for broken in [&bytes[..at], &bad] {
                if let Ok(new) = edited(broken, &change(&["title=a", "location="])) {
                    let length = new.len() as u64;
                    assert!(top_boxes(&mut std::io::Cursor::new(new), length).is_some());
                }
            }
        }
    }
}
