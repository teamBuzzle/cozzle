//! Changes the descriptive metadata of MP4 and MOV files. Only the index (`moov`) is written again;
//! the streams are copied byte for byte. When the index grows in front of the streams, their places
//! in the index move along.

use std::fs::File;
use std::io::{BufRead as _, Read as _, Seek as _, SeekFrom, Write as _};

use crate::media_edit::{DAMAGED, Edit, PLACE_LEFT, Result, damaged, text, xmp};
use crate::media_meta::{names_place, names_place_in};
use crate::media_video::{self as video, Top, ITEMS, KEYS, KEY_PREFIX, boxes, child, key_names, meta_children, u32_at, u64_at};

/// The id of a top-level box that holds XMP.
const XMP_ID: [u8; 16] = [0xbe, 0x7a, 0xcf, 0xcb, 0x97, 0xa9, 0x42, 0xe8, 0x9c, 0x71, 0x99, 0x94, 0x91, 0xe3, 0xaf, 0xac];

/// A larger `free` box stays where it is, because the space kept is written from memory.
const MAX_SPARE: u64 = 1024 * 1024;

pub fn boxed(kind: &[u8], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
}

/// Rewrites `copy`, a copy of `original`.
pub fn edit(original: &mut File, copy: &mut File, edit: &Edit) -> Result<()> {
    let length = original.metadata().map_err(text)?.len();
    let tops = damaged(video::top_boxes(original, length))?;
    let place = damaged(tops.iter().position(|t| &t.kind == b"moov"))?;
    if tops[place + 1..].iter().any(|t| &t.kind == b"moov") {
        return Err("this video has more than one index; nothing was changed".into());
    }
    let old = &tops[place];
    let body = damaged(video::body(original, old))?;
    let mut index = if edit.drops_place() {
        if tops.iter().any(|t| matches!(&t.kind, b"moof" | b"mfra")) {
            return Err("this video is stored in pieces, and each may hold the location; nothing was changed".into());
        }
        check_tracks(&body)?;
        check_streams(original, &tops, &body)?;
        index(&bare(&body, b"moov", b"", edit.is_all)?, &edit.after_strip(video::described(&body)))?
    } else {
        index(&body, edit)?
    };

    // Room the new index may use before anything behind it has to move.
    let spare = tops.get(place + 1).filter(|t| &t.kind == b"free" && t.size <= MAX_SPARE).map_or(0, |t| t.size);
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
        damaged(move_streams(&mut index, &[b"trak", b"mdia", b"minf", b"stbl"], old.start, shift))?;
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
    let length = copy.metadata().map_err(text)?.len();
    let after = damaged(video::top_boxes(copy, length))?;
    for top in &after {
        clean_top(copy, top, edit)?;
    }
    let after = damaged(video::top_boxes(copy, length))?;
    if edit.drops_place() && holds_place(copy, &after)? {
        return Err(PLACE_LEFT.into());
    }
    let streams = |tops: &[Top]| tops.iter().filter(|t| &t.kind == b"mdat").map(|t| t.size).collect::<Vec<_>>();
    if streams(&tops) != streams(&after) || video::read(copy, length).is_none() {
        return Err(DAMAGED.into());
    }
    Ok(())
}

pub fn contains(data: &[u8], part: &[u8]) -> bool {
    data.windows(part.len()).any(|w| w == part)
}

/// Other kinds of tracks are data or text, and cameras write the place of every second there in many
/// forms.
fn check_tracks(index: &[u8]) -> Result<()> {
    const KNOWN: [&[u8]; 3] = [b"vide", b"soun", b"tmcd"];
    const LINKS: [&[u8]; 8] = [b"tmcd", b"sync", b"cdsc", b"auxl", b"vdep", b"vplx", b"fall", b"folw"];
    let id = |head: &[u8]| u32_at(head, if head.first() == Some(&1) { 20 } else { 12 });
    let tracks = || boxes(index).filter(|(kind, _)| *kind == b"trak").map(|(_, track)| track);
    let ids: Vec<_> = tracks().filter_map(|track| child(track, &[b"tkhd"]).and_then(id)).collect();
    for links in tracks().filter_map(|track| child(track, &[b"tref"])) {
        let mut seen = Vec::new();
        for (kind, list) in all_boxes(links)? {
            for link in list.chunks(4) {
                let name = (kind, link);
                if !LINKS.contains(&kind) || seen.contains(&name) || !u32_at(link, 0).is_some_and(|link| ids.contains(&link)) {
                    return Err(UNKNOWN_PART.into());
                }
                seen.push(name);
            }
        }
    }
    for (_, track) in boxes(index).filter(|(kind, _)| *kind == b"trak") {
        let kind = child(track, &[b"mdia", b"hdlr"]).and_then(|h| h.get(8..12)).unwrap_or(b"none");
        if !KNOWN.contains(&kind) {
            let kind = String::from_utf8_lossy(kind);
            return Err(format!("this video has a data track ({kind}) that may record the location; nothing was changed"));
        }
        if boxes(track).any(|(kind, _)| kind == b"uuid") {
            return Err(UNKNOWN_PART.into());
        }
    }
    Ok(())
}

const UNKNOWN_PART: &str = "this video has parts cozzle does not know, which may hold the location or decide how it plays; nothing was changed";

const HIDDEN_DATA: &str = "this video has hidden data between its streams that may hold the location; nothing was changed";

/// Refuses a video with data among its streams that no track owns: some cameras hide the place of every
/// second there.
fn check_streams(file: &mut File, tops: &[Top], index: &[u8]) -> Result<()> {
    let mut parts = Vec::new();
    for (_, track) in boxes(index).filter(|(kind, _)| *kind == b"trak") {
        parts.extend(stream_parts(track).ok_or(UNKNOWN_PART)?);
    }
    parts.retain(|(from, to)| from < to);
    parts.sort_unstable();
    let mut parts = parts.into_iter().peekable();
    for top in tops.iter().filter(|t| &t.kind == b"mdat") {
        let end = top.start + top.size;
        let mut at = top.start + top.header;
        while let Some((from, to)) = parts.next_if(|(from, _)| *from < end) {
            // Outside these boxes the edit empties or moves what it finds.
            if from < top.start + top.header || to > end {
                return Err(UNKNOWN_PART.into());
            }
            if from > at && !is_zero(file, at, from)? {
                return Err(HIDDEN_DATA.into());
            }
            at = at.max(to);
        }
        if !is_zero(file, at, end)? {
            return Err(HIDDEN_DATA.into());
        }
    }
    if parts.next().is_some() { Err(UNKNOWN_PART.into()) } else { Ok(()) }
}

fn is_zero(file: &mut File, from: u64, to: u64) -> Result<bool> {
    file.seek(SeekFrom::Start(from)).map_err(text)?;
    let mut rest = std::io::BufReader::new(file.take(to - from));
    loop {
        let part = rest.fill_buf().map_err(text)?;
        if part.is_empty() {
            return Ok(true);
        }
        if part.iter().any(|b| *b != 0) {
            return Ok(false);
        }
        let read = part.len();
        rest.consume(read);
    }
}

/// Where in the file the samples of a track are. None when its tables do not say it in a known way.
fn stream_parts(track: &[u8]) -> Option<Vec<(u64, u64)>> {
    let table = child(track, &[b"mdia", b"minf", b"stbl"])?;
    // The entries a table says it has; more may hide behind them.
    let entries = |list: &'_ [u8], width: usize| list.get(8..8_usize.checked_add((u32_at(list, 4)? as usize).checked_mul(width)?)?).map(<[u8]>::to_vec);
    let places: Vec<u64> = match child(table, &[b"stco"]) {
        Some(list) => entries(list, 4)?.as_chunks::<4>().0.iter().map(|b| u64::from(u32::from_be_bytes(*b))).collect(),
        None => entries(child(table, &[b"co64"])?, 8)?.as_chunks::<8>().0.iter().map(|b| u64::from_be_bytes(*b)).collect(),
    };
    let sizes = child(table, &[b"stsz"])?;
    let (one_size, count) = (u64::from(u32_at(sizes, 4)?), u32_at(sizes, 8)? as usize);
    let (bytes, moments) = (one_size == 1).then(|| sound_packet(track)).flatten().unwrap_or((one_size, 1));
    let runs = entries(child(table, &[b"stsc"])?, 12)?;
    let runs = runs.as_chunks::<12>().0;
    let mut run = 0;
    let mut sample = 0_usize;
    let mut parts = Vec::with_capacity(places.len());
    for (chunk, start) in places.into_iter().enumerate() {
        while runs.get(run + 1).and_then(|r| u32_at(r, 0)).is_some_and(|first| first as usize <= chunk + 1) {
            run += 1;
        }
        let next = sample.saturating_add(u32_at(runs.get(run)?, 4)? as usize).min(count);
        let size = if one_size > 0 {
            bytes.checked_mul((next - sample) as u64)? / moments
        } else {
            let list = sizes.get(12 + sample * 4..12 + next * 4)?;
            list.as_chunks::<4>().0.iter().map(|b| u64::from(u32::from_be_bytes(*b))).sum()
        };
        parts.push((start, start.checked_add(size)?));
        sample = next;
    }
    Some(parts)
}

/// The bytes of one packet of sound and how many moments are in it. MOV files may count moments and give
/// each the size one.
fn sound_packet(track: &[u8]) -> Option<(u64, u64)> {
    if child(track, &[b"mdia", b"hdlr"])?.get(8..12)? != b"soun" {
        return None;
    }
    let (kind, format) = boxes(child(track, &[b"mdia", b"minf", b"stbl", b"stsd"])?.get(8..)?).next()?;
    let half = |at: usize| format.get(at..at + 2).map(|b| u64::from(u16::from_be_bytes([b[0], b[1]])));
    let whole = |at: usize| u32_at(format, at).map(u64::from).filter(|n| *n > 0);
    let bytes = |bits: u64| if matches!(kind, b"ulaw" | b"alaw" | b"raw ") { 1 } else { bits / 8 };
    Some(match half(8)? {
        1 => (whole(36)?, whole(28)?),
        2 => whole(56).zip(whole(60)).unwrap_or((whole(40)?.checked_mul(whole(48)? / 8)?, 1)),
        _ if kind == b"ima4" => (half(16)? * 34, 64),
        _ => (half(16)? * bytes(half(18)?), 1),
    })
}

/// What a video needs to play, by the box it is in. Everything else goes with the place.
///
/// Copied as they are, so data hidden there on purpose stays: the streams, the setup of decoders, the
/// grid of a round picture, the layout of speakers, tables of times, sizes and places, and flags.
const HARMLESS: [(&[u8], &[&[u8]]); 8] = [
    (b"moov", &[b"mvhd", b"trak"]),
    (b"trak", &[b"tkhd", b"mdia", b"edts", b"tref", b"tapt", b"load"]),
    (b"edts", &[b"elst"]),
    (b"tapt", &[b"clef", b"prof", b"enof"]),
    (b"mdia", &[b"mdhd", b"hdlr", b"elng", b"minf"]),
    (b"minf", &[b"vmhd", b"smhd", b"nmhd", b"sthd", b"gmhd", b"hdlr", b"dinf", b"stbl"]),
    (b"dinf", &[b"dref"]),
    (
        b"stbl",
        &[
            b"stsd", b"stts", b"ctts", b"cslg", b"stco", b"co64", b"stsc", b"stsz", b"stss", b"stps",
            b"sbgp", b"sgpd",
        ],
    ),
];

/// The body of a box called `parent` with only its harmless boxes. `handler` is the kind of its track.
fn bare(old: &[u8], parent: &[u8], handler: &[u8], is_all: bool) -> Result<Vec<u8>> {
    /// The head of a list with one entry.
    const ONE: [u8; 8] = [0, 0, 0, 0, 0, 0, 0, 1];
    let known = |name: &[u8]| HARMLESS.iter().find(|(kind, _)| *kind == name).map(|(_, children)| *children);
    let handler = child(old, &[b"hdlr"]).filter(|_| parent == b"mdia").and_then(|h| h.get(8..12)).unwrap_or(handler);
    let mut new = Vec::new();
    let mut seen = Vec::new();
    for (kind, body) in all_boxes(old)? {
        if !known(parent).unwrap_or_default().contains(&kind) {
            continue;
        }
        let Some(body) = exact(kind, body)? else { continue };
        let mut body = match kind {
            b"stsd" => match handler {
                b"vide" => bare_samples(body)?,
                b"soun" => bare_sounds(body)?,
                b"tmcd" => bare_times(body)?,
                _ => return Err(UNKNOWN_PART.into()),
            },
            // The kind of the track, without the name some program gave it.
            b"hdlr" => {
                let (part, kind) = (damaged(body.get(4..8))?, damaged(body.get(8..12))?);
                if !matches!(part, b"\0\0\0\0" | b"mhlr" | b"dhlr") || !matches!(kind, b"vide" | b"soun" | b"tmcd" | b"url " | b"alis") {
                    return Err(UNKNOWN_PART.into());
                }
                [&[0; 4], part, kind, &[0; 13]].concat()
            }
            b"mvhd" => blank(body, if body[0] == 1 { &[(38, 48), (84, 108)] } else { &[(26, 36), (72, 96)] }),
            b"tkhd" => blank(body, if body[0] == 1 { &[(24, 28), (36, 44), (50, 52)] } else { &[(16, 20), (24, 32), (38, 40)] }),
            b"mdhd" => blank(body, if body[0] == 1 { &[(34, 36)] } else { &[(22, 24)] }),
            b"dref" => {
                // One, and it means "in this file"; more bytes are the name of another one.
                match all_boxes(damaged(body.get(8..))?)?[..] {
                    [(kind @ (b"url " | b"alis"), [0, 0, 0, 1])] => [&ONE[..], &boxed(kind, &[0, 0, 0, 1])].concat(),
                    _ => return Err(UNKNOWN_PART.into()),
                }
            }
            b"sbgp" => {
                let names = |(kind, other): &(&[u8], &[u8])| *kind == b"sgpd" && other.get(4..8) == body.get(4..8);
                let groups = all_boxes(old)?.into_iter().find(names).and_then(|(kind, other)| exact(kind, other).ok().flatten());
                let samples = child(old, &[b"stsz"]).and_then(|sizes| u32_at(sizes, 8)).unwrap_or_default();
                // Runs of samples, each with the number of its group.
                let runs = body[12..].as_chunks::<8>().0.iter().map(|run| (u32_at(run, 0), u32_at(run, 4)));
                let most = groups.and_then(|groups| u32_at(groups, 12));
                if most.is_none() || runs.clone().any(|(_, group)| group > most) || runs.map(|(n, _)| u64::from(n.unwrap_or_default())).sum::<u64>() > u64::from(samples) {
                    continue;
                }
                body.to_vec()
            }
            b"gmhd" => bare_general(body)?,
            _ if known(kind).is_some() => bare(body, kind, handler, is_all)?,
            _ => body.to_vec(),
        };
        // After the cleaning above, never instead of it.
        if is_all && matches!(kind, b"mvhd" | b"tkhd" | b"mdhd") {
            body = undated(&body)?;
        }
        // A reader takes the first or the last of two; the other would go unchecked.
        let name = if matches!(kind, b"sbgp" | b"sgpd") { &body[4..8] } else { kind };
        if kind != b"trak" && seen.contains(&(kind.to_vec(), name.to_vec())) {
            return Err(UNKNOWN_PART.into());
        }
        seen.push((kind.to_vec(), name.to_vec()));
        new.extend(boxed(kind, &body));
    }
    Ok(new)
}

fn is_language(text: &[u8]) -> bool {
    let is_place = |rest: &[u8]| rest.is_empty() || (rest[0] == b'-' && rest[1..].iter().all(u8::is_ascii_uppercase));
    text.last() == Some(&0) && text[..2].iter().all(u8::is_ascii_lowercase) && is_place(&text[2..text.len() - 1])
}

/// The box with zeros in the parts that have no meaning.
fn blank(old: &[u8], parts: &[(usize, usize)]) -> Vec<u8> {
    let mut new = old.to_vec();
    for (from, to) in parts {
        new[*from..*to].fill(0);
    }
    new
}

/// A part of a picture or sound format, checked for the size its kind has. An error for other kinds:
/// without them the video may not play, or play in another way.
pub fn format_part(kind: &[u8], body: &[u8]) -> Result<Vec<u8>> {
    /// Setup of a decoder, which no one but the decoder reads.
    const MAX_SETUP: usize = 64 * 1024;
    let length = match kind {
        b"fiel" | b"enda" | b"chrm" => 2,
        b"dac3" => 3,
        b"gama" | b"clli" | b"hfov" | b"frma" => 4,
        b"st3d" => 5,
        b"pasp" | b"amve" | b"srat" => 8,
        b"damr" => 9,
        b"vpcC" | b"cbmp" => 12,
        b"prhd" => 16,
        b"equi" => 20,
        b"mdcv" | b"dvcC" | b"dvvC" | b"dvwC" => 24,
        b"clap" => 32,
        b"chan" => 12 + 4 + damaged(u32_at(body, 12))? as usize * 20,
        b"colr" => {
            return match body.get(..4) {
                Some(b"nclx") if body.len() == 11 => Ok(body.to_vec()),
                Some(b"nclc") if body.len() == 10 => Ok(body.to_vec()),
                Some(b"prof" | b"rICC") => {
                    let profile = crate::media_profile::bare(&body[4..]).ok_or(UNKNOWN_PART)?;
                    Ok([&body[..4], &profile].concat())
                }
                _ => Err(UNKNOWN_PART.into()),
            };
        }
        b"sv3d" | b"proj" => {
            let mut new = Vec::new();
            let mut seen = Vec::new();
            for (part, body) in all_boxes(body)? {
                let body = match (kind, part) {
                    // The program that made it is named here.
                    (b"sv3d", b"svhd") => vec![0; 5],
                    (b"sv3d", b"proj") | (b"proj", b"prhd" | b"equi" | b"cbmp" | b"mshp") => format_part(part, body)?,
                    _ => return Err(UNKNOWN_PART.into()),
                };
                if seen.contains(&part) {
                    return Err(UNKNOWN_PART.into());
                }
                seen.push(part);
                new.extend(boxed(part, &body));
            }
            return Ok(new);
        }
        b"avcC" | b"hvcC" | b"av1C" | b"vvcC" | b"hvcE" | b"lhvC" | b"esds" | b"d263" | b"chnl" | b"dec3" | b"dac4" | b"dmlp"
        | b"ddts" | b"dfLa" | b"dOps" | b"alac" | b"pcmC" | b"mhaC" | b"SA3D"
            if body.len() <= MAX_SETUP =>
        {
            body.len()
        }
        // A grid for the round picture, as long as its maker likes.
        b"mshp" => body.len(),
        _ => return Err(UNKNOWN_PART.into()),
    };
    if body.len() == length { Ok(body.to_vec()) } else { Err(UNKNOWN_PART.into()) }
}

/// The parts of a format, each once. The bit rate and the mark for old players are only hints and go.
fn format_parts(old: &[u8], part: impl Fn(&[u8], &[u8]) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    const OLD_PLAYER: [u8; 16] = [0x6b, 0x68, 0x40, 0xf2, 0x5f, 0x24, 0x4f, 0xc5, 0xba, 0x39, 0xa5, 0x1b, 0xcf, 0x03, 0x23, 0xf3];
    let mut new = Vec::new();
    let mut seen = Vec::new();
    for (kind, body) in all_boxes(old)?.into_iter().filter(|(kind, body)| *kind != b"btrt" && !(*kind == b"uuid" && body.starts_with(&OLD_PLAYER))) {
        // Colors may be there as a number and as a profile.
        let name = if kind == b"colr" { body.get(..4) } else { Some(kind) };
        if seen.contains(&name) {
            return Err(UNKNOWN_PART.into());
        }
        seen.push(name);
        new.extend(boxed(kind, &part(kind, body)?));
    }
    Ok(new)
}

/// A box without what stands behind its fields and entries. None leaves it out.
fn exact<'a>(kind: &[u8], body: &'a [u8]) -> Result<Option<&'a [u8]>> {
    let is_wide = body.first() == Some(&1);
    let number = |at: usize| damaged(u32_at(body, at)).map(|n| n as usize);
    let list = |width: usize| Ok::<_, String>(8 + number(4)? * width);
    let length = match kind {
        b"mvhd" => if is_wide { 112 } else { 100 },
        b"tkhd" => if is_wide { 96 } else { 84 },
        b"mdhd" => if is_wide { 36 } else { 24 },
        b"elst" => list(if is_wide { 20 } else { 12 })?,
        b"clef" | b"prof" | b"enof" | b"vmhd" => 12,
        b"load" => 16,
        b"smhd" => 8,
        b"nmhd" | b"sthd" => 4,
        b"cslg" => if is_wide { 44 } else { 24 },
        b"stts" | b"ctts" | b"co64" => list(8)?,
        b"stco" | b"stss" | b"stps" => list(4)?,
        b"stsc" => list(12)?,
        b"stsz" => 12 + if number(4)? == 0 { number(8)? * 4 } else { 0 },
        b"sbgp" if !is_wide => 12 + number(8)? * 8,
        // Entries of one or two bytes, which say how sound starts and where pictures stand alone.
        b"sgpd" if is_wide && matches!(body.get(4..8), Some(b"roll" | b"prol" | b"rap ")) && matches!(number(8)?, 1 | 2) && number(12)? <= 4 => 16 + number(12)? * number(8)?,
        // `ko` or `en-US`.
        b"elng" if matches!(body.len(), 7 | 10) && is_language(&body[4..]) => body.len(),
        b"sbgp" | b"sgpd" | b"elng" => return Ok(None),
        _ => body.len(),
    };
    damaged(body.get(..length)).map(Some)
}

/// The list of a picture track's formats, where each may have boxes of its maker.
fn bare_samples(old: &[u8]) -> Result<Vec<u8>> {
    const HEAD: usize = 8;
    /// Size, sharpness, color depth and the name of the encoder.
    const FORMAT_HEAD: usize = 78;
    /// 72 dots an inch, across and down, and one picture a sample.
    const USUAL: [u8; 14] = [0, 72, 0, 0, 0, 72, 0, 0, 0, 0, 0, 0, 0, 1];
    let mut new = damaged(old.get(..HEAD))?.to_vec();
    for (format, body) in all_boxes(&old[HEAD..])? {
        let mut kept = blank(damaged(body.get(..FORMAT_HEAD))?, &[(0, 6), (8, 24), (42, 74)]);
        kept[28..42].copy_from_slice(&USUAL);
        kept.extend(format_parts(&body[FORMAT_HEAD..], format_part)?);
        new.extend(boxed(format, &kept));
    }
    Ok(new)
}

/// Whether `body` is the head that sound from other systems has, with nothing behind its numbers. `sound`
/// is the head around it, with the same channels and rate.
fn is_wave_head(format: &[u8], sound: &[u8], body: &[u8]) -> bool {
    /// Samples a block, then the factors every file of that kind has.
    const FACTORS: [u8; 30] = [
        7, 0, 0, 1, 0, 0, 0, 2, 0, 255, 0, 0, 0, 0, 192, 0, 64, 0, 240, 0, 0, 0, 204, 1, 48, 255, 136, 1, 24, 255,
    ];
    let Some((head, more)) = body.split_at_checked(18) else { return false };
    let is_same = head[2..4].iter().rev().eq(&sound[16..18]) && head[4..6].iter().rev().eq(&sound[24..26]) && head[6..8] == [0; 2];
    if !is_same || head[..2] != [format[3], format[2]] || usize::from(head[16]) != more.len() || head[17] != 0 {
        return false;
    }
    match &format[2..] {
        [0, 2] => more.get(2..) == Some(&FACTORS[..]),
        [0, 0x11] => more.len() == 2,
        _ => more.is_empty(),
    }
}

/// The same for a sound track, whose heads differ in length.
fn bare_sounds(old: &[u8]) -> Result<Vec<u8>> {
    const HEAD: usize = 8;
    const FREE: [(usize, usize); 2] = [(0, 6), (10, 16)];
    let mut new = damaged(old.get(..HEAD))?.to_vec();
    for (format, sound) in all_boxes(&old[HEAD..])? {
        let part = |kind: &[u8], body: &[u8]| {
            // MOV puts the setup in a box of its own, with the format once more and an empty box at the end.
            let inner = |kind: &[u8], body: &[u8]| {
                let is_again = kind == format && if format.starts_with(b"ms") { sound.len() >= 28 && is_wave_head(format, sound, body) } else { body.len() <= 4 };
                if is_again || (kind == [0; 4] && body.is_empty()) { Ok(body.to_vec()) } else { format_part(kind, body) }
            };
            if kind == b"wave" { format_parts(body, inner) } else { format_part(kind, body) }
        };
        let heads: &[usize] = match sound.get(8..10) {
            Some([0, 0]) => &[28],
            Some([0, 1]) => &[44, 28],
            Some([0, 2]) => &[64],
            _ => &[],
        };
        let kept = heads.iter().find_map(|head| {
            let parts = format_parts(sound.get(*head..)?, part).ok()?;
            Some([blank(&sound[..*head], &FREE), parts].concat())
        });
        new.extend(boxed(format, &kept.ok_or(UNKNOWN_PART)?));
    }
    Ok(new)
}

/// The head of a track that is neither pictures nor sound, without the name of its font.
fn bare_general(old: &[u8]) -> Result<Vec<u8>> {
    const GENERAL: usize = 16;
    const TIMES: usize = 24;
    let mut new = Vec::new();
    for (kind, body) in all_boxes(old)? {
        match kind {
            b"gmin" => new.extend(boxed(kind, damaged(body.get(..GENERAL))?)),
            b"tmcd" => {
                if let Some(look) = child(body, &[b"tcmi"]) {
                    new.extend(boxed(kind, &boxed(b"tcmi", &[damaged(look.get(..TIMES))?, &[0]].concat())));
                }
            }
            _ => {}
        }
    }
    Ok(new)
}

/// The formats of a time code track without the name of the reel.
fn bare_times(old: &[u8]) -> Result<Vec<u8>> {
    const HEAD: usize = 8;
    const FORMAT: usize = 26;
    let mut new = damaged(old.get(..HEAD))?.to_vec();
    for (format, body) in all_boxes(&old[HEAD..])? {
        new.extend(boxed(format, damaged(body.get(..FORMAT))?));
    }
    Ok(new)
}

const BRANDS: [&[u8]; 42] = [
    b"isom", b"iso2", b"iso3", b"iso4", b"iso5", b"iso6", b"iso7", b"iso8", b"iso9", b"avc1", b"hvc1", b"av01", b"vp09", b"mp41",
    b"mp42", b"mp71", b"qt  ", b"M4V ", b"M4A ", b"M4VH", b"M4VP", b"3gp4", b"3gp5", b"3gp6", b"3gp7", b"3g2a", b"mmp4", b"MSNV",
    b"dash", b"cmfc", b"cmf2", b"dby1", b"XAVC", b"caqv", b"niko", b"pana", b"CAEP", b"f4v ", b"MSNX", b"NDSC", b"mp4v", b"iphE",
];

/// Empties what may hold an old value in the boxes around the index and the streams. Sizes stay.
fn clean_top(file: &mut File, top: &Top, edit: &Edit) -> Result<()> {
    if &top.kind == b"ftyp" && edit.drops_place() {
        let mut body = damaged(video::body(file, top))?;
        // The kind of the file, its version, which goes, and the kinds it goes with.
        for (n, brand) in body.chunks_mut(4).enumerate() {
            if n == 1 || !BRANDS.contains(&&*brand) {
                if n == 0 {
                    return Err(UNKNOWN_PART.into());
                }
                brand.fill(0);
            }
        }
        file.seek(SeekFrom::Start(top.start + top.header)).map_err(text)?;
        return file.write_all(&body).map_err(text);
    }
    if matches!(&top.kind, b"ftyp" | b"moov" | b"mdat") || (&top.kind == b"wide" && top.size == top.header) {
        return Ok(());
    }
    let start = top.start + top.header;
    let mut id = [0; 16];
    file.seek(SeekFrom::Start(start)).map_err(text)?;
    let is_xmp = &top.kind == b"uuid" && top.size - top.header >= 16 && file.read_exact(&mut id).is_ok() && id == XMP_ID;
    if !edit.drops_place() {
        if is_xmp {
            let body = damaged(video::body(file, top))?;
            let mut packet = xmp(Some(&body[id.len()..]), &edit.removals())?.unwrap_or_default();
            packet.resize(body.len() - id.len(), b' ');
            file.seek(SeekFrom::Start(start + id.len() as u64)).map_err(text)?;
            file.write_all(&packet).map_err(text)?;
        }
        return Ok(());
    }
    file.seek(SeekFrom::Start(top.start + 4)).map_err(text)?;
    file.write_all(b"free").map_err(text)?;
    file.seek(SeekFrom::Start(start)).map_err(text)?;
    std::io::copy(&mut std::io::repeat(0).take(top.size - top.header), file).map_err(text)?;
    Ok(())
}

/// Reads the edited file again and looks for a place by other means than the editing above.
fn holds_place(file: &mut File, tops: &[Top]) -> Result<bool> {
    const NAMES: [&[u8]; 7] = [b"\xa9xyz", b"loci", b"gps ", b"GPMF", b"XMP_", b"uuid", b"meta"];
    const PART: usize = 4 * 1024 * 1024;
    /// Longer than any text looked at for one word.
    const OVERLAP: usize = 64;
    /// What dashcams put in front of each place they hide among the streams.
    const MARKS: [&[u8]; 2] = [b"freeGPS ", b"LIGOGPSINFO"];
    let is_known = |t: &Top| matches!(&t.kind, b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free");
    let index = damaged(tops.iter().find(|t| &t.kind == b"moov").and_then(|t| video::body(file, t)))?;
    // The fields themselves are in a `meta` box of the film.
    let fields = child(&index, &[b"udta"]).unwrap_or_default();
    let has_field = video::described(&index).iter().any(|(name, _)| *name == "location");
    let head = damaged(tops.iter().find(|t| &t.kind == b"ftyp").map_or(Some(Vec::new()), |t| video::body(file, t)))?;
    if tops.iter().filter(|t| &t.kind == b"ftyp").count() > 1 || names_place(&head) || names_place(&index) {
        return Ok(true);
    }
    if has_field || !tops.iter().all(is_known) || NAMES.iter().any(|name| contains(&index[..index.len() - fields.len()], name)) {
        return Ok(true);
    }
    file.seek(SeekFrom::Start(0)).map_err(text)?;
    let mut part = Vec::new();
    loop {
        let read = (&*file).take(PART as u64).read_to_end(&mut part).map_err(text)?;
        if names_place_in(&part, true) || MARKS.iter().any(|mark| contains(&part, mark)) {
            return Ok(true);
        }
        if read == 0 {
            return Ok(false);
        }
        part.drain(..part.len().saturating_sub(OVERLAP));
    }
}

/// The boxes of `data`, or an error when they do not fill it. Zeros at the end are a habit of some writers.
pub fn all_boxes(data: &[u8]) -> Result<Vec<(&[u8], &[u8])>> {
    let list: Vec<_> = boxes(data).collect();
    let used: usize = list.iter().map(|(_, body)| body.len() + 8).sum();
    damaged(data[used..].iter().all(|b| *b == 0).then_some(list))
}

fn index(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    damaged(child(old, &[b"mvhd"]))?;
    let mut new = Vec::new();
    let mut details = None;
    for (kind, body) in all_boxes(old)? {
        match kind {
            b"udta" if details.is_some() => return Err(DAMAGED.into()),
            b"udta" => details = Some(body),
            b"meta" => new.extend(named_items(body, edit)?),
            b"trak" => new.extend(boxed(kind, &track(body, edit)?)),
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
            b"meta" => new.extend(named_items(body, edit)?),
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
    ITEMS.iter().find(|(c, _)| *c == code).is_some_and(|(_, field)| edit.get(field).is_some())
}

/// A `udta` body after `edit`. The film's own one gets the new values, a track's only loses old ones.
fn user_data(old: &[u8], edit: &Edit, is_film: bool) -> Result<Vec<u8>> {
    let mut items = if is_film { items(edit) } else { Vec::new() };
    let mut new = Vec::new();
    for (kind, body) in all_boxes(old)? {
        if kind == b"meta" {
            let mut inner = body[..body.len() - meta_children(body).len()].to_vec();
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
        } else if kind == b"XMP_" {
            let packet = xmp(Some(body), &edit.removals())?.unwrap_or_default();
            new.extend(boxed(kind, &packet));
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
    let children = meta_children(old);
    let names = child(children, &[b"keys"]).map(key_names).unwrap_or_default();
    let is_dropped = |code: &[u8]| {
        let number = u32_at(code, 0).unwrap_or(0) as usize;
        let name = number.checked_sub(1).and_then(|n| names.get(n)).and_then(|n| n.strip_prefix(KEY_PREFIX));
        name.and_then(|name| KEYS.iter().find(|(k, _)| *k == name)).is_some_and(|(_, field)| edit.get(field).is_some())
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

/// Adds `shift` to every place behind `from` in the tables that `path` leads to.
fn move_streams(index: &mut [u8], path: &[&[u8; 4]], from: u64, shift: i64) -> Option<()> {
    let mut at = 0;
    while at + 8 <= index.len() {
        let size = u32_at(index, at)? as usize;
        let kind: [u8; 4] = index.get(at + 4..at + 8)?.try_into().ok()?;
        let body = index.get_mut(at + 8..at.checked_add(size)?)?;
        match &kind {
            kind if path.first() == Some(&kind) => move_streams(body, &path[1..], from, shift)?,
            b"stco" | b"co64" if path.is_empty() => {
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
            let runs = boxed(b"stsc", &words(&[0, 1, 1, 1, 1]));
            let sizes = boxed(b"stsz", &words(&[0, 0, 2, 26, 11]));
            let sound = boxed(b"hdlr", &[&[0; 8][..], b"soun", &[0; 13]].concat());
            let table = boxed(b"minf", &boxed(b"stbl", &[places, runs, sizes].concat()));
            let track = boxed(b"trak", &boxed(b"mdia", &[sound, table].concat()));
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
        let mut tracks = boxes(index).filter(|(kind, _)| *kind == b"trak").map(|(_, body)| body);
        let places = tracks.find_map(|t| child(t, &[b"mdia", b"minf", b"stbl", b"stco"]).filter(|p| p.len() > 8)).expect("places");
        let at = |n: usize| u32_at(places, 8 + n * 4).expect("a place") as usize;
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
            assert_eq!(fact(&new, "author"), None, "old texts may name the place");
            assert_eq!(parts(&new), [&STREAMS[..26], &STREAMS[26..]]);
            assert!(!new.windows(8).any(|w| w == b"+37.5665"), "the place is still in the file");
            let new = edited(&new, &Edit::remove(&["all".to_owned()]).expect("a valid edit")).expect("removes all");
            assert!(["title", "author", "date_taken", "keywords"].iter().all(|f| fact(&new, f).is_none()));
            assert_eq!(parts(&new), [&STREAMS[..26], &STREAMS[26..]]);
        }
    }

    /// `bytes` with more boxes at the end of its index. Only for files whose index is last.
    fn with_boxes(more: &[u8]) -> Vec<u8> {
        let bytes = video(false, 0);
        let at = bytes.windows(4).position(|w| w == b"moov").expect("an index") - 4;
        [&bytes[..at], &boxed(b"moov", &[&bytes[at + 8..], more].concat())].concat()
    }

    #[test]
    fn a_place_in_any_other_part_is_removed_or_refused() {
        let packet = |inside: &str| {
            format!(
                "<x:xmpmeta xmlns:x='adobe:ns:meta/'><r:RDF xmlns:r='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>\
                 <r:Description xmlns:e='http://ns.adobe.com/exif/1.0/' xmlns:d='http://purl.org/dc/elements/1.1/' \
                 e:GPSLatitude='37,33N' e:Flash='1'><d:title>Old</d:title>{inside}</r:Description></r:RDF></x:xmpmeta>"
            )
            .into_bytes()
        };
        let has = |bytes: &[u8], part: &[u8]| super::contains(bytes, part);
        let place = change(&["location="]);
        let in_index = with_boxes(&boxed(b"udta", &boxed(b"XMP_", &packet(""))));
        let in_file = [video(false, 0), boxed(b"uuid", &[&super::XMP_ID[..], &packet("")].concat())].concat();
        for bytes in [&in_index, &in_file] {
            assert!(has(bytes, b"37,33N"));
            for edit in [&place, &Edit::remove(&["all".to_owned()]).expect("a valid edit")] {
                let new = edited(bytes, edit).expect("edits");
                assert!(!has(&new, b"37,33N") && !has(&new, b"GPS"));
                assert_eq!(parts(&new), [&STREAMS[..26], &STREAMS[26..]]);
            }
        }
        // Another field changes in that block too, and the rest of it stays.
        let new = edited(&in_file, &change(&["title=New"])).expect("edits");
        assert!(!has(&new, b"Old") && has(&new, b"Flash"));

        let key = boxed(b"mdta", b"com.apple.quicktime.location.ISO6709");
        let keys = boxed(b"keys", &[&words(&[0, 1])[..], &key].concat());
        let list = boxed(b"ilst", &boxed(&[0, 0, 0, 1], &boxed(b"data", b"\0\0\0\x01\0\0\0\x00126.9")));
        let named = boxed(b"meta", &[&[0; 4][..], &keys, &list].concat());
        let own = boxed(b"meta", &[&[0; 4][..], &boxed(b"ilst", &boxed(b"----", b"126.9"))].concat());
        let track = boxed(b"trak", &[boxed(b"udta", &named), boxed(b"meta", &[keys, list].concat())].concat());
        for part in [boxed(b"udta", &named), named.clone(), boxed(b"udta", &own), boxed(b"udta", &boxed(b"loci", b"126.9"))] {
            let new = edited(&with_boxes(&part), &place).expect("edits");
            assert!(!has(&new, b"126.9") && !has(&new, b"location"));
        }
        assert!(edited(&with_boxes(&track), &place).unwrap_err().contains("data track"), "a track of no known kind");
        let twice = boxed(b"trak", &[boxed(b"mdia", b""), boxed(b"mdia", b"")].concat());
        assert_eq!(super::bare(&twice, b"moov", b"", false).unwrap_err(), super::UNKNOWN_PART);
        let behind = boxed(b"stco", &[&words(&[0, 1, 48])[..], b"N37 33 59"].concat());
        assert!(!has(&super::bare(&behind, b"stbl", b"", false).expect("edits"), b"N37"));
        let wide: Vec<u8> = "37.5665 126.9780".encode_utf16().flat_map(u16::to_be_bytes).collect();
        let item = boxed(b"\xa9cmt", &boxed(b"data", &[&[0; 8][..], &wide].concat()));
        let list_of_one = boxed(b"meta", &[&[0; 4][..], &boxed(b"ilst", &item)].concat());
        assert!(crate::media_video::described(&boxed(b"udta", &list_of_one)).is_empty());
        let fields = crate::media_video::described(&boxed(b"udta", &named));
        assert!(fields.iter().any(|(name, value)| *name == "location" && value == "126.9"), "{fields:?}");

        let picture = |more: &[u8]| boxed(b"avc1", &[&[0; 78][..], &boxed(b"avcC", b"setup"), more, &[0; 4]].concat());
        let list = |entry: &[u8]| [&words(&[0, 1])[..], entry].concat();
        let round = super::bare_samples(&list(&picture(&boxed(b"sv3d", &[boxed(b"svhd", b"\x00\x00\x00\x00126.9"), boxed(b"proj", &boxed(b"equi", b"round picture, 20 b."))].concat())))).expect("edits");
        assert!(has(&round, b"setup") && has(&round, b"round") && !has(&round, b"126.9"));
        let error = super::bare_samples(&list(&picture(&boxed(b"uuid", b"126.9")))).unwrap_err();
        assert_eq!(error, super::UNKNOWN_PART);

        let sound = |more: &[u8]| list(&boxed(b"mp4a", &[&[0; 28][..], &boxed(b"esds", b"setup"), more].concat()));
        assert!(super::bare_sounds(&sound(b"")).is_ok());
        assert_eq!(super::bare_sounds(&sound(&boxed(b"name", b"126.9"))).unwrap_err(), super::UNKNOWN_PART);
        let sides = |part: &[u8]| super::bare_samples(&list(&picture(part)));
        assert!(sides(&boxed(b"st3d", &[0, 0, 0, 0, 1])).is_ok());
        for part in [
            boxed(b"sv3d", &boxed(b"name", b"126.9")), boxed(b"sv3d", &boxed(b"proj", &boxed(b"name", b"126.9"))),
            boxed(b"st3d", b"\0\0\0\0\x01126.9"), [boxed(b"pasp", &[0; 8]), boxed(b"pasp", &[0; 8])].concat(),
            boxed(b"colr", b"nclx 126.9, 37.5"),
        ] {
            assert_eq!(sides(&part).unwrap_err(), super::UNKNOWN_PART);
        }
        assert!(!has(&super::bare_sounds(&sound(&boxed(b"btrt", b"Seoul, 126.9"))).expect("edits"), b"Seoul"));
        assert!(super::bare_sounds(&sound(&boxed(b"srat", b"Seoul, 126.9"))).is_err());
        let spoken = |text: &[u8]| super::bare(&boxed(b"elng", &[&[0; 4], text].concat()), b"mdia", b"", false).expect("edits");
        assert!(has(&spoken(b"en-US\0"), b"en-US") && spoken(b"Seoul\0").is_empty() && spoken(b"N37 33\0").is_empty());
        let maker = boxed(b"hdlr", &[&[0; 8][..], b"vide", b"N2034W1856..", b"\0"].concat());
        assert!(!has(&super::bare(&maker, b"mdia", b"", false).expect("edits"), b"2034"));

        let times = super::bare_times(&list(&boxed(b"tmcd", &[&[0; 26][..], &boxed(b"name", b"126.9")].concat()))).expect("edits");
        assert!(!has(&times, b"126.9"));
        let named = boxed(b"hdlr", &[&[0; 8][..], b"soun", &[0; 12], b"Seoul"].concat());
        assert!(!has(&super::bare(&named, b"mdia", b"", false).expect("edits"), b"Seoul"));
        for (path, is_fine) in [(&b""[..], true), (b"http://a/126.9", false)] {
            let links = [&words(&[0, 1])[..], &boxed(b"url ", &[&[0, 0, 0, 1], path].concat())].concat();
            assert_eq!(super::bare(&boxed(b"dref", &links), b"dinf", b"", false).is_ok(), is_fine);
        }

        let twice = [in_index.clone(), boxed(b"moov", b"")].concat();
        assert!(edited(&twice, &place).unwrap_err().contains("more than one index"));
        let pieces = [in_index.clone(), boxed(b"moof", b"")].concat();
        assert!(edited(&pieces, &place).unwrap_err().contains("in pieces"));

        let maker = [boxed(b"gps ", b"126.9"), boxed(b"uuid", b"maker's own id..126.9"), boxed(b"free", b"126.9")].concat();
        let around = [with_boxes(&maker), boxed(b"free", b"126.9"), boxed(b"skip", b"126.9"), boxed(b"meta", b"126.9")].concat();
        assert!(!has(&edited(&around, &place).expect("edits"), b"126.9"));

        for kind in [b"meta", b"camm", b"rtmd", b"djmd", b"text", b"sbtl", b"subt"] {
            let handler = boxed(b"hdlr", &[&[0; 8][..], kind, &[0; 13]].concat());
            let bytes = with_boxes(&boxed(b"trak", &boxed(b"mdia", &handler)));
            let error = edited(&bytes, &place).unwrap_err();
            assert!(error.contains("data track") && error.contains("nothing was changed"), "{error}");
            assert!(edited(&bytes, &change(&["title=a"])).is_ok(), "other fields can still change");
        }
        // What no track owns. Zeros are room some cameras leave.
        for hidden in [&b"\0\0@\0freeGPS L\0\0\0\x12\x34"[..], b"\x01"] {
            let bytes = [video(false, 0), boxed(b"mdat", hidden)].concat();
            assert!(edited(&bytes, &place).unwrap_err().contains("hidden data"));
            assert!(edited(&bytes, &change(&["title=a"])).is_ok());
        }
        assert!(edited(&[video(false, 0), boxed(b"mdat", &[0; 9])].concat(), &place).is_ok());
    }

    /// A track with one chunk at `start` that says it has one sample of `size` bytes.
    fn claim(start: u32, size: u32) -> Vec<u8> {
        let tables = [
            boxed(b"stco", &words(&[0, 1, start])), boxed(b"stsc", &words(&[0, 1, 1, 1, 1])), boxed(b"stsz", &words(&[0, size, 1])),
        ];
        let kind = boxed(b"hdlr", &[&[0; 8][..], b"soun", &[0; 13]].concat());
        boxed(b"trak", &boxed(b"mdia", &[kind, boxed(b"minf", &boxed(b"stbl", &tables.concat()))].concat()))
    }

    #[test]
    fn free_bytes_of_the_heads_are_emptied_with_and_without_the_dates() {
        let free: [(&[u8; 4], u8, usize, &[(usize, usize)]); 6] = [
            (b"mvhd", 0, 100, &[(26, 36), (72, 96)]), (b"mvhd", 1, 112, &[(38, 48), (84, 108)]),
            (b"tkhd", 0, 84, &[(16, 20), (24, 32), (38, 40)]), (b"tkhd", 1, 96, &[(24, 28), (36, 44), (50, 52)]),
            (b"mdhd", 0, 24, &[(22, 24)]), (b"mdhd", 1, 36, &[(34, 36)]),
        ];
        for (kind, version, length, parts) in free {
            let parent: &[u8] = match kind {
                b"mvhd" => b"moov",
                b"tkhd" => b"trak",
                _ => b"mdia",
            };
            let mut body = vec![1; length];
            body[0] = version;
            for (from, to) in parts {
                body[*from..*to].fill(b'N');
            }
            for is_all in [false, true] {
                let new = super::bare(&boxed(kind, &body), parent, b"", is_all).expect("edits");
                assert!(new.len() == length + 8 && !new[8..].contains(&b'N'), "{kind:?} {version} {is_all}");
                let dates = 12..12 + if version == 1 { 16 } else { 8 };
                assert_eq!(new[dates].iter().all(|b| *b == 0), is_all, "{kind:?} {version}");
            }
        }
        let text: &[u8] = b"N2034 W1856 ";
        let has = |bytes: &[u8]| super::contains(bytes, &text[..11]) || super::contains(bytes, b"W185");
        let mut picture = vec![0; 78];
        picture[28..40].copy_from_slice(text);
        let formats = [&words(&[0, 1])[..], &boxed(b"avc1", &picture)].concat();
        assert!(!has(&super::bare_samples(&formats).expect("edits")));
        let wave = |inner: &[u8]| {
            let again = boxed(b"wave", &boxed(b"ms\0U", inner));
            [&words(&[0, 1])[..], &boxed(b"ms\0U", &[&[0; 28][..], &again].concat())].concat()
        };
        let plain = [&[0x55, 0][..], &[0; 16]].concat();
        assert!(super::bare_sounds(&wave(&plain)).is_ok());
        assert!(super::bare_sounds(&wave(&[&plain[..16], &[12, 0], text].concat())).is_err());
        assert!(super::bare_sounds(&wave(&[&[0x55, 0][..], text, &[0; 4]].concat())).is_err());
        let links = |part: &[u8]| boxed(b"dref", &[&words(&[0, 2])[..], part].concat());
        assert!(super::bare(&links(&boxed(b"url ", b"N203")), b"dinf", b"", true).is_err());
        let group = |kind: &[u8]| boxed(b"sbgp", &[&[0; 4], kind, &words(&[1]), &text[..8]].concat());
        assert!(super::bare(&group(b"N203"), b"stbl", b"", true).expect("edits").is_empty());
        let known = boxed(b"sgpd", &[&[1, 0, 0, 0][..], b"roll", &words(&[2, 1]), &[0xff, 0xff]].concat());
        let sizes = boxed(b"stsz", &words(&[0, 9, 4]));
        let kept = |group: &[u8]| super::bare(&[&known[..], &sizes, group].concat(), b"stbl", b"", true).expect("edits");
        assert!(super::contains(&kept(&boxed(b"sbgp", &[&[0; 4][..], b"roll", &words(&[1, 4, 1])].concat())), b"sbgp"));
        assert!(!super::contains(&kept(&group(b"roll")), b"sbgp"));
        for (kind, list, is_fine) in [(b"tmcd", words(&[7]), true), (b"tmcd", text.to_vec(), false), (b"N203", words(&[7]), false)] {
            let head = boxed(b"tkhd", &[&[0; 12][..], &words(&[7]), &[0; 68]].concat());
            let kind = [head, boxed(b"tref", &boxed(kind, &list)), boxed(b"mdia", &boxed(b"hdlr", &[&[0; 8][..], b"vide", &[0; 13]].concat()))];
            assert_eq!(super::check_tracks(&boxed(b"trak", &kind.concat())).is_ok(), is_fine);
        }
        let formats = boxed(b"stsd", b"Seoul, 126.9");
        assert_eq!(super::bare(&formats, b"stbl", b"none", true).unwrap_err(), super::UNKNOWN_PART);
    }

    #[test]
    fn removing_all_clears_what_removing_the_place_clears() {
        for version in [0, 1] {
            let head = |kind: &[u8; 4], length: usize| boxed(kind, &[&[version][..], &vec![1; length - 1]].concat());
            let (track, media) = if version == 1 { (96, 36) } else { (84, 24) };
            let claim = claim(24, STREAMS.len() as u32);
            let media = boxed(b"mdia", &[&head(b"mdhd", media)[..], &claim[16..]].concat());
            let details = boxed(b"udta", &boxed(b"loci", b"126.9"));
            let track = boxed(b"trak", &[head(b"tkhd", track), media, details.clone()].concat());
            let bytes = [with_boxes(&[track, details].concat()), boxed(b"uuid", b"maker's own id..126.9")].concat();
            crate::media_edit::tests::all_clears_more(&bytes, edited);
        }
    }

    #[test]
    fn a_track_cannot_claim_what_is_not_a_stream() {
        let start = 24; // of the streams in a file whose index is last
        let length = STREAMS.len() as u32;
        assert!(edited(&with_boxes(&claim(start, length)), &change(&["location="])).is_ok());
        for (start, size) in [(start, length + 1), (start, 0x1000_0000), (0, 9), (start + length + 20, 4), (u32::MAX, u32::MAX)] {
            assert_eq!(edited(&with_boxes(&claim(start, size)), &change(&["location="])).unwrap_err(), super::UNKNOWN_PART);
        }
    }

    #[test]
    fn plain_sound_counts_moments_not_bytes() {
        let sound = |version: u16, frame: u32| {
            let head = [&[0; 8][..], &version.to_be_bytes(), &[0; 6], &[0, 2, 0, 16], &[0; 8], &words(&[1, 2, frame, 2])].concat();
            let format = boxed(b"stsd", &[&words(&[0, 1])[..], &boxed(b"sowt", &head)].concat());
            let kind = boxed(b"hdlr", &[&[0; 8][..], b"soun", &[0; 13]].concat());
            boxed(b"mdia", &[kind, boxed(b"minf", &boxed(b"stbl", &format))].concat())
        };
        assert_eq!((super::sound_packet(&sound(0, 9)), super::sound_packet(&sound(1, 8))), (Some((4, 1)), Some((8, 1))));
    }

    #[test]
    fn a_place_inside_a_stream_is_refused() {
        for mark in [&b"latitude: 37.5"[..], b"\0freeGPS L\0\0\0", b"\0LIGOGPSINFO\0"] {
            let mut bytes = video(true, 0);
            let at = bytes.windows(STREAMS.len()).position(|w| w == STREAMS).expect("streams");
            bytes[at..at + mark.len()].copy_from_slice(mark);
            assert_eq!(edited(&bytes, &change(&["location="])).unwrap_err(), crate::media_edit::PLACE_LEFT);
        }
    }

    #[test]
    fn hostile_boxes_neither_panic_nor_overflow_the_stack() {
        let mut nested = Vec::new();
        for _ in 0..20_000 {
            nested = boxed(b"trak", &nested);
        }
        let kind = boxed(b"ftyp", b"isom\0\0\0\0");
        let index = boxed(b"moov", &[sample_index(), nested].concat());
        let _ = edited(&[kind, index, boxed(b"mdat", STREAMS)].concat(), &change(&["title=a longer title"]));
        for length in 0..17 {
            let meta = boxed(b"udta", &boxed(b"meta", &vec![0; length]));
            let _ = edited(&with_boxes(&meta), &change(&["title=a"]));
            let _ = edited(&with_boxes(&boxed(b"trak", &meta)), &change(&["title=a"]));
            let short = boxed(b"uuid", &super::XMP_ID[..length.min(16)]);
            let _ = edited(&[video(false, 0), short].concat(), &change(&["title=a"]));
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
