//! Changes the descriptive metadata of HEIC and AVIF pictures. The file is put together anew from its
//! items: those that make up the picture are copied byte for byte, and the list that says where each one
//! is (`iloc`) is written for their new places.
//!
//! Copied as they are when the place goes, because the picture needs them, so data hidden there on purpose
//! stays: the packed pictures, the setup of their decoder, and numbers on size, color, depth and brightness.

use std::collections::{HashMap, HashSet};
use std::io::Cursor;

use resvg::usvg::roxmltree::NodeType;

use crate::media_edit::{DAMAGED, EXIF_HEAD, Edit, MOTION, PLACE_LEFT, Result, bare_jpeg, damaged, exif, holds_place, iptc, packet, xmp};
use crate::media_edit_video::{all_boxes, boxed, contains, format_part};
use crate::media_meta::{self as meta, RDF, names_place_in, xmp_document};
use crate::media_video::{Top, top_boxes};

const UNKNOWN: &str = "this picture has parts cozzle does not know, which may hold the location or decide how it looks; nothing was changed";
const UNREADABLE: &str = "this HEIC or AVIF file is damaged or of a kind cozzle cannot change; nothing was changed";
const BROKEN_IDS: &str = "the parts of this picture would not fit together after the change; nothing was changed";
const XMP_TYPE: &[u8] = b"application/rdf+xml";
/// Boxes that hold the places of items, or nothing.
const STORES: [&[u8]; 3] = [b"mdat", b"free", b"skip"];

/// Cameras stay far below: a large photo has a few hundred tiles.
const MAX_ITEMS: usize = 4096;
const MAX_LINKS: usize = 4096;
const MAX_TARGETS: usize = 16_384;

/// Big-endian numbers, one after the other.
struct Numbers<'a>(&'a [u8]);

impl<'a> Numbers<'a> {
    fn bytes(&mut self, length: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(head)
    }

    fn next(&mut self, length: usize) -> Option<u64> {
        self.bytes(length).map(|b| b.iter().fold(0, |n, b| n << 8 | u64::from(*b)))
    }

    fn id(&mut self, is_wide: bool) -> Option<u32> {
        self.next(if is_wide { 4 } else { 2 }).map(|n| n as u32)
    }
}

struct Item {
    id: u32,
    kind: [u8; 4],
    is_hidden: bool,
    /// Its name, and for some kinds what it contains, each with a zero behind it.
    words: Vec<u8>,
    /// Whether the data is in the index itself. None when it has no data at all.
    is_inside: Option<bool>,
    data: Vec<u8>,
}

impl Item {
    fn is_xmp(&self) -> bool {
        &self.kind == b"mime" && self.words.split(|b| *b == 0).nth(1) == Some(XMP_TYPE)
    }

    /// Behind the type, an encoding may follow. Packed text cannot be read here.
    fn is_packed(&self) -> bool {
        &self.kind == b"mime" && self.words.split(|b| *b == 0).skip(2).any(|word| !word.is_empty())
    }

    fn fields(&self) -> meta::Fields {
        match &self.kind {
            b"mime" if self.is_xmp() => meta::xmp(&self.data),
            b"Exif" => exif_start(&self.data).map_or_else(Vec::new, |at| meta::exif(&self.data[at..])),
            _ => Vec::new(),
        }
    }

    fn is_picture(&self) -> bool {
        !matches!(&self.kind, b"Exif" | b"mime" | b"uri " | b"iptc")
    }
}

struct Link {
    kind: [u8; 4],
    from: u32,
    to: Vec<u32>,
}

type Boxes<'a> = Vec<(&'a [u8], &'a [u8])>;

struct Heif<'a> {
    head: &'a [u8],
    /// Boxes around the index and the data.
    others: Boxes<'a>,
    /// The boxes of the index.
    parts: Boxes<'a>,
    primary: u32,
    items: Vec<Item>,
    links: Vec<Link>,
}

impl<'a> Heif<'a> {
    fn parse(old: &'a [u8]) -> Option<Self> {
        let tops = top_boxes(&mut Cursor::new(old), old.len() as u64)?;
        let body = |top: &Top| {
            let start = top.start as usize;
            let end = start + top.size as usize;
            // The kind is read from the file again, because the list does not outlive this function.
            Some((old.get(start + 4..start + 8)?, old.get(start + top.header as usize..end)?))
        };
        let tops: Boxes = tops.iter().map(body).collect::<Option<_>>()?;
        let only = |list: &Boxes<'a>, kind: &[u8]| {
            let mut found = list.iter().filter(|(k, _)| *k == kind).map(|(_, body)| *body);
            let first = found.next();
            if found.next().is_some() { None } else { Some(first) }
        };
        let (head, index) = (only(&tops, b"ftyp")??, only(&tops, b"meta")??);
        let parts = all_boxes(index.get(4..)?).ok()?;
        let mut main = Numbers(only(&parts, b"pitm")??);
        let version = main.next(4)? >> 24;
        let primary = main.id(version > 0)?;
        let mut items = item_list(only(&parts, b"iinf")??)?;
        place_items(&mut items, only(&parts, b"iloc")??, only(&parts, b"idat")?.unwrap_or_default(), old)?;
        let links = only(&parts, b"iref")?.map_or_else(|| Some(Vec::new()), link_list)?;
        let ids: HashSet<u32> = items.iter().map(|item| item.id).collect();
        let has = |id: &u32| ids.contains(id);
        if !main.0.is_empty() || !has(&primary) || !links.iter().all(|l| has(&l.from) && l.to.iter().all(has)) {
            return None;
        }
        let others = tops.into_iter().filter(|(kind, _)| *kind != b"ftyp" && *kind != b"meta" && !STORES.contains(kind)).collect();
        Some(Self { head, others, parts, primary, items, links })
    }

    /// The id of each group of pictures, and the ids of its members.
    fn groups(&self) -> Result<Vec<(u32, Vec<u32>)>> {
        let lists = self.parts.iter().filter(|(kind, _)| *kind == b"grpl").map(|(_, body)| all_boxes(body));
        let read = |body: &[u8]| {
            let ids: Vec<u32> = body.get(4..)?.as_chunks::<4>().0.iter().map(|id| u32::from_be_bytes(*id)).collect();
            let (id, [count, members @ ..]) = ids.split_first()? else { return None };
            Some((*id, members.get(..*count as usize)?.to_vec()))
        };
        let groups = lists.collect::<Result<Vec<_>>>()?.concat();
        groups.into_iter().map(|(_, body)| read(body).ok_or_else(|| UNKNOWN.to_owned())).collect()
    }

    /// Whether every id stands for one thing, and every member of a group is there. `parse` checks the links.
    fn has_sound_ids(&self) -> bool {
        let Ok(groups) = self.groups() else { return false };
        let items: HashSet<u32> = self.items.iter().map(|item| item.id).collect();
        let mut ids = items.clone();
        items.len() == self.items.len()
            && groups.iter().all(|(id, members)| ids.insert(*id) && members.iter().all(|member| items.contains(member)))
    }

    /// The items that describe the picture that is shown, or do not say which one.
    fn about_primary(&self) -> HashSet<u32> {
        let mut about: HashSet<u32> = self.items.iter().filter(|item| !item.is_picture()).map(|item| item.id).collect();
        let links = || self.links.iter().filter(|link| &link.kind == b"cdsc");
        for link in links() {
            about.remove(&link.from);
        }
        about.extend(links().filter(|link| link.to.contains(&self.primary)).map(|link| link.from));
        about
    }

    fn fields(&self) -> meta::Fields {
        let mut fields = meta::Fields::new();
        let ids = self.about_primary();
        let mut about = self.items.iter().filter(|item| ids.contains(&item.id)).collect::<Vec<_>>();
        about.sort_by_key(|item| !item.is_xmp());
        for item in about {
            meta::merge(&mut fields, item.fields());
        }
        fields
    }

    fn join(&self) -> Result<Vec<u8>> {
        let start = 8 + self.head.len();
        // The length of the index does not depend on the places in it.
        let index = start + self.index(0)?.len();
        let mut new = [boxed(b"ftyp", self.head), self.index(index + 8)?].concat();
        let data: Vec<&[u8]> = self.items.iter().filter(|i| i.is_inside == Some(false)).map(|i| &i.data[..]).collect();
        new.extend(boxed(b"mdat", &data.concat()));
        for (kind, body) in &self.others {
            new.extend(boxed(kind, body));
        }
        Ok(new)
    }

    /// The `meta` box for a file whose item data starts at `start`.
    fn index(&self, start: usize) -> Result<Vec<u8>> {
        let mut new = vec![0; 4];
        for (kind, body) in &self.parts {
            if !matches!(*kind, b"iinf" | b"iloc" | b"iref" | b"idat") {
                new.extend(boxed(kind, body));
            }
        }
        let count = u16::try_from(self.items.len()).map_err(|_| UNKNOWN)?.to_be_bytes();
        let is_wide = self.items.iter().any(|item| item.id > u32::from(u16::MAX));
        let id = |id: u32| id.to_be_bytes()[if is_wide { 0 } else { 2 }..].to_vec();

        let mut list = [&[0; 4][..], &count].concat();
        for item in &self.items {
            let head = [if is_wide { 3 } else { 2 }, 0, 0, u8::from(item.is_hidden)];
            list.extend(boxed(b"infe", &[&head[..], &id(item.id), &[0; 2], &item.kind, &item.words].concat()));
        }
        new.extend(boxed(b"iinf", &list));

        if !self.links.is_empty() {
            let mut list = vec![u8::from(is_wide), 0, 0, 0];
            for link in &self.links {
                let to: Vec<u8> = link.to.iter().flat_map(|to| id(*to)).collect();
                let count = u16::try_from(link.to.len()).map_err(|_| UNKNOWN)?.to_be_bytes();
                list.extend(boxed(&link.kind, &[&id(link.from)[..], &count, &to].concat()));
            }
            new.extend(boxed(b"iref", &list));
        }

        // Version, then four bytes for a place and a length each, and none for what stands around them.
        let mut list = vec![if is_wide { 2 } else { 1 }, 0, 0, 0, 0x44, 0];
        let stored = self.items.iter().filter_map(|item| Some((item, item.is_inside?)));
        let count = stored.clone().count() as u32;
        list.extend(id(count));
        let (mut inside, mut at) = (Vec::new(), start);
        for (item, is_inside) in stored {
            let place = if is_inside { inside.len() } else { at };
            if is_inside { inside.extend_from_slice(&item.data) } else { at += item.data.len() }
            list.extend(id(item.id));
            list.extend([0, u8::from(is_inside), 0, 0, 0, 1]);
            for number in [place, item.data.len()] {
                list.extend(u32::try_from(number).map_err(|_| DAMAGED)?.to_be_bytes());
            }
        }
        if !inside.is_empty() {
            new.extend(boxed(b"idat", &inside));
        }
        new.extend(boxed(b"iloc", &list));
        Ok(boxed(b"meta", &new))
    }
}

/// The items without their data. None for a protected one, or a version no camera writes.
fn item_list(list: &[u8]) -> Option<Vec<Item>> {
    let head = if *list.first()? == 0 { 6 } else { 8 };
    let count = Numbers(list.get(4..head)?).next(head - 4)?;
    let mut items: Vec<Item> = Vec::new();
    let mut ids = HashSet::new();
    if count > MAX_ITEMS as u64 {
        return None;
    }
    for (kind, body) in all_boxes(&list[head..]).ok()? {
        let mut entry = Numbers(body);
        let flags = entry.next(4)?;
        let version = flags >> 24;
        let id = entry.id(version == 3)?;
        let is_open = entry.next(2)? == 0;
        let item = Item {
            id,
            kind: entry.bytes(4)?.try_into().ok()?,
            is_hidden: flags & 1 == 1,
            words: entry.0.to_vec(),
            is_inside: None,
            data: Vec::new(),
        };
        if kind != b"infe" || !matches!(version, 2 | 3) || !is_open || !ids.insert(id) || items.len() == MAX_ITEMS {
            return None;
        }
        items.push(item);
    }
    (items.len() as u64 == count).then_some(items)
}

/// Gets the data of each item from the file or from the index itself (`inside`).
fn place_items(items: &mut [Item], list: &[u8], inside: &[u8], file: &[u8]) -> Option<()> {
    let mut list = Numbers(list);
    let version = list.next(4)? >> 24;
    let sizes = [list.next(1)?, list.next(1)?];
    let [place, length, base, other] = [sizes[0] >> 4, sizes[0] & 15, sizes[1] >> 4, sizes[1] & 15].map(|n| n as usize);
    if version > 2 || (version > 0 && other > 0) || [place, length, base].iter().any(|n| *n > 8) {
        return None;
    }
    // Items may share their data, so a small file could ask for a lot.
    let mut room = file.len().checked_mul(2)?;
    let places: HashMap<u32, usize> = items.iter().enumerate().map(|(n, item)| (item.id, n)).collect();
    let mut seen = HashSet::new();
    for _ in 0..list.id(version == 2)? {
        let id = list.id(version == 2)?;
        let is_inside = version > 0 && match list.next(2)? & 15 {
            0 => false,
            1 => true,
            _ => return None,
        };
        // Zero: the data is in this file.
        let is_here = list.next(2)? == 0;
        let base = list.next(base)?;
        let source = if is_inside { inside } else { file };
        let mut data = Vec::new();
        for _ in 0..list.next(2)? {
            let from = usize::try_from(base.checked_add(list.next(place)?)?).ok()?;
            let length = usize::try_from(list.next(length)?).ok().filter(|n| *n > 0)?;
            room = room.checked_sub(length)?;
            data.extend_from_slice(source.get(from..from.checked_add(length)?)?);
        }
        let item = items.get_mut(*places.get(&id)?).filter(|_| is_here && seen.insert(id))?;
        if !data.is_empty() {
            (item.is_inside, item.data) = (Some(is_inside), data);
        }
    }
    list.0.is_empty().then_some(())
}

fn link_list(list: &[u8]) -> Option<Vec<Link>> {
    let is_wide = match list.first()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let list = all_boxes(list.get(4..)?).ok().filter(|list| list.len() <= MAX_LINKS)?;
    let mut room = MAX_TARGETS;
    let links = list.into_iter().map(|(kind, body)| {
        let mut body = Numbers(body);
        let from = body.id(is_wide)?;
        let count = body.next(2)?;
        room = room.checked_sub(count as usize)?;
        let to = (0..count).map(|_| body.id(is_wide)).collect::<Option<_>>()?;
        body.0.is_empty().then_some(Link { kind: kind.try_into().ok()?, from, to })
    });
    links.collect()
}

/// Where the TIFF structure in an `Exif` item starts. The item tells what lies in front of it.
fn exif_start(data: &[u8]) -> Option<usize> {
    let at = usize::try_from(Numbers(data).next(4)?).ok()?.checked_add(4)?;
    // Some writers do not count the head that may stand there.
    data.get(at..).map(|rest| if rest.starts_with(EXIF_HEAD) { at + EXIF_HEAD.len() } else { at })
}

/// Title, place and the like of a HEIC or AVIF file.
pub fn fields(file: &[u8]) -> meta::Fields {
    Heif::parse(file).map(|heif| heif.fields()).unwrap_or_default()
}

/// Changes the details of the picture that is shown, or with the place, of every picture in the file.
pub fn edit(old: &[u8], edit: &Edit) -> Result<Vec<u8>> {
    let mut heif = Heif::parse(old).ok_or(UNREADABLE)?;
    if heif.others.iter().any(|(kind, _)| matches!(*kind, b"moov" | b"moof")) {
        return Err("this file holds a sequence of pictures, which cozzle cannot change; nothing was changed".into());
    }
    if heif.items.iter().any(|item| item.is_xmp() && item.is_packed()) {
        return Err("this picture has packed details, which cozzle cannot change; nothing was changed".into());
    }
    if !edit.drops_place() {
        describe_again(&mut heif, edit)?;
        write_xmp(&mut heif, edit)?;
        let new = heif.join()?;
        check(old, &new, edit, false)?;
        return Ok(new);
    }
    if heif.others.iter().any(|(_, body)| contains(body, b"ftyp")) {
        return Err(MOTION.into());
    }
    let is_all = edit.is_all;
    let edit = &edit.after_strip(heif.fields());
    let (head, parts) = (bare_head(heif.head)?, bare_parts(&heif.parts)?);
    strip_items(&mut heif, is_all)?;
    let parts = parts.iter().map(|(kind, body)| (*kind, &body[..])).collect();
    let mut heif = Heif { head: &head, others: Vec::new(), parts, ..heif };
    write_xmp(&mut heif, edit)?;
    let new = heif.join()?;
    check(old, &new, edit, true)?;
    Ok(new)
}

/// Writes the changed fields into the blocks about the picture that is shown, except XMP.
fn describe_again(heif: &mut Heif, edit: &Edit) -> Result<()> {
    let about = heif.about_primary();
    for item in heif.items.iter_mut().filter(|item| about.contains(&item.id)) {
        match &item.kind {
            b"Exif" => {
                let at = damaged(exif_start(&item.data))?;
                item.data = [&item.data[..at], &exif(&item.data[at..], edit)?].concat();
            }
            b"iptc" => item.data = iptc(&item.data, edit)?,
            _ => {}
        }
    }
    drop_items(heif, |item| item.is_inside.is_some() && item.data.is_empty());
    Ok(())
}

/// Writes the new values into the first packet, and takes the old ones out of every other.
fn write_xmp(heif: &mut Heif, edit: &Edit) -> Result<()> {
    let about = heif.about_primary();
    let removals = edit.removals();
    let mut packets = heif.items.iter_mut().filter(|item| item.is_xmp() && about.contains(&item.id)).peekable();
    let has_packet = packets.peek().is_some();
    for (n, item) in packets.enumerate() {
        if let Some(new) = xmp(Some(&item.data), if n == 0 { edit } else { &removals })? {
            item.data = new;
        }
    }
    if has_packet {
        return Ok(());
    }
    let Some(data) = xmp(None, edit)? else { return Ok(()) };
    // Groups of pictures take their ids from the same numbers, and a file with one id twice is not shown.
    let groups = heif.groups()?.into_iter().map(|(id, _)| id);
    let id = damaged(heif.items.iter().map(|item| item.id).chain(groups).max().and_then(|id| id.checked_add(1)))?;
    let words = [b"\0", XMP_TYPE, b"\0"].concat();
    heif.items.push(Item { id, kind: *b"mime", is_hidden: true, words, is_inside: Some(false), data });
    heif.links.push(Link { kind: *b"cdsc", from: id, to: vec![heif.primary] });
    Ok(())
}

fn drop_items(heif: &mut Heif, is_dropped: impl Fn(&Item) -> bool) {
    heif.items.retain(|item| !is_dropped(item));
    let ids: HashSet<u32> = heif.items.iter().map(|item| item.id).collect();
    let has = |id: &u32| ids.contains(id);
    for link in &mut heif.links {
        link.to.retain(has);
    }
    heif.links.retain(|link| has(&link.from) && !link.to.is_empty());
}

/// Leaves the pictures and the harmless part of what describes them. An item of another kind may be a
/// picture too, so it makes this refuse.
fn strip_items(heif: &mut Heif, is_all: bool) -> Result<()> {
    /// How two pictures make one that is brighter: up to three colors, each with a few numbers.
    const MAX_TONES: usize = 200;
    let about = heif.about_primary();
    let mut pieces: HashMap<u32, usize> = HashMap::new();
    for link in heif.links.iter().filter(|link| &link.kind == b"dimg") {
        *pieces.entry(link.from).or_default() += link.to.len();
    }
    for item in &mut heif.items {
        let length = item.data.len();
        let is_wide = usize::from(item.data.get(1).is_some_and(|flags| flags & 1 == 1));
        let is_known = match &item.kind {
            b"hvc1" | b"av01" => length > 0,
            b"grid" => length == 8 + 4 * is_wide,
            b"iovl" => length == 10 + (pieces.get(&item.id).copied().unwrap_or_default() + 1) * (4 + 4 * is_wide),
            b"iden" => length == 0,
            b"tmap" => length <= MAX_TONES,
            b"jpeg" if item.id != heif.primary => {
                item.data = bare_jpeg(&item.data, None, None, false)?;
                true
            }
            b"Exif" => {
                let new = exif_start(&item.data).and_then(|at| meta::harmless_exif(&item.data[at..], is_all));
                item.data = new.map_or_else(Vec::new, |new| [&[0, 0, 0, 6], EXIF_HEAD, &new].concat());
                true
            }
            b"mime" | b"uri " | b"iptc" => {
                let is_numbers = item.is_xmp() && !about.contains(&item.id);
                item.data = if is_numbers { picture_numbers(&item.data).unwrap_or_default() } else { Vec::new() };
                true
            }
            _ => false,
        };
        if !is_known {
            return Err(UNKNOWN.into());
        }
        // Its name goes.
        item.words = if item.is_xmp() { [b"\0", XMP_TYPE, b"\0"].concat() } else { vec![0] };
    }
    drop_items(heif, |item| item.data.is_empty() && &item.kind != b"iden");
    Ok(())
}

/// A packet with only the numbers about a brightness or depth picture in an old one.
fn picture_numbers(old: &[u8]) -> Option<Vec<u8>> {
    const SPACES: [&str; 6] = [
        "http://ns.apple.com/HDRGainMap/1.0/",
        "http://ns.apple.com/pixeldatainfo/1.0/",
        "http://ns.apple.com/depthData/1.0/",
        "http://ns.apple.com/depthBlurEffect/1.0/",
        "http://ns.apple.com/portraitLightingEffect/2.0/",
        "http://ns.adobe.com/hdr-gain-map/1.0/",
    ];
    const MAX_WORD: usize = 16;
    let is_known = |space: Option<&str>| space.is_some_and(|s| SPACES.contains(&s));
    let is_number = |text: &str| {
        let text = text.trim();
        text.parse::<f64>().is_ok() || (text.len() <= MAX_WORD && text.bytes().all(|b| b.is_ascii_alphabetic()))
    };
    let text = std::str::from_utf8(old).ok()?.trim_end_matches('\0');
    let doc = xmp_document(text)?;
    let mut blocks = String::new();
    for block in meta::descriptions(&doc) {
        let mut body = String::new();
        for value in block.attributes().filter(|a| is_known(a.namespace()) && is_number(a.value())) {
            let prefix = block.lookup_prefix(value.namespace()?)?;
            body += &format!("<{prefix}:{name}>{}</{prefix}:{name}>", value.value(), name = value.name());
        }
        for node in block.children().filter(|n| n.is_element() && is_known(n.tag_name().namespace())) {
            let is_plain = node.descendants().all(|n| match n.node_type() {
                NodeType::Text => is_number(n.text().unwrap_or_default()),
                NodeType::Element => {
                    let space = n.tag_name().namespace();
                    n.attributes().len() == 0 && (space == Some(RDF) || is_known(space))
                }
                _ => false,
            });
            if is_plain {
                body += &text[node.range()];
            }
        }
        if !body.is_empty() {
            let spaces = block.namespaces().filter(|n| n.uri() == RDF || SPACES.contains(&n.uri()));
            let names: String = spaces.filter_map(|n| Some(format!(" xmlns:{}=\"{}\"", n.name()?, n.uri()))).collect();
            blocks += &format!("<rdf:Description rdf:about=\"\"{names}>{body}</rdf:Description>");
        }
    }
    let new = (!blocks.is_empty()).then(|| packet(&blocks))?;
    xmp_document(std::str::from_utf8(&new).ok()?).map(|_| ())?;
    Some(new)
}

/// The kinds the file says it is, without its version and unknown ones.
fn bare_head(old: &[u8]) -> Result<Vec<u8>> {
    const BRANDS: [&[u8]; 24] = [
        b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"mif1", b"mif2", b"mif3", b"miaf", b"MiHB", b"MiHE", b"MiHA", b"MiPr",
        b"MiAB", b"MiAC", b"MA1A", b"MA1B", b"avif", b"avio", b"tmap", b"jpeg", b"SHIF", b"1pic",
    ];
    let (brands, rest) = old.as_chunks::<4>();
    let [main, _version, others @ ..] = brands else { return Err(DAMAGED.into()) };
    if !rest.is_empty() || !BRANDS.contains(&&main[..]) {
        return Err(UNKNOWN.into());
    }
    let others = others.iter().filter(|brand| BRANDS.contains(&&brand[..]));
    Ok([*main, [0; 4]].iter().chain(others).flatten().copied().collect())
}

/// The parts of the index a picture needs, beside the list of items. The rest goes with the place.
fn bare_parts(old: &Boxes) -> Result<Vec<(&'static [u8], Vec<u8>)>> {
    let mut new: Vec<(&[u8], Vec<u8>)> = Vec::new();
    for (kind, body) in old {
        new.push(match *kind {
            b"hdlr" if body.get(8..12) == Some(b"pict") => (b"hdlr", [&[0; 8][..], b"pict", &[0; 13]].concat()),
            // It only says that the data is in this file.
            b"dinf" => {
                let here = [0, 0, 0, 1];
                (b"dinf", boxed(b"dref", &[&[0, 0, 0, 0, 0, 0, 0, 1], &boxed(b"url ", &here)[..]].concat()))
            }
            b"pitm" => (b"pitm", body.to_vec()),
            b"iprp" => (b"iprp", bare_properties(body)?),
            b"grpl" => {
                for (_, group) in all_boxes(body)? {
                    let mut group = Numbers(group);
                    let count = group.bytes(8).and_then(|_| group.next(4)).ok_or(UNKNOWN)?;
                    if group.0.len() as u64 != count * 4 {
                        return Err(UNKNOWN.into());
                    }
                }
                (b"grpl", body.to_vec())
            }
            b"hdlr" | b"ipro" => return Err(UNKNOWN.into()),
            _ => continue,
        });
    }
    Ok(new)
}

/// What decides how the pictures look, and which picture has which of it.
fn bare_properties(old: &[u8]) -> Result<Vec<u8>> {
    let boxes = all_boxes(old)?;
    let Some(((b"ipco", list), uses)) = boxes.split_first() else { return Err(UNKNOWN.into()) };
    let (mut new, mut is_kept) = (Vec::new(), Vec::new());
    for (kind, body) in all_boxes(list)? {
        let body = bare_property(kind, body)?;
        is_kept.push(body.is_some());
        // Pictures name a property by its place in the list, so an empty box stays.
        new.extend(body.map_or_else(|| boxed(b"free", b""), |body| boxed(kind, &body)));
    }
    let mut new = boxed(b"ipco", &new);
    for (kind, body) in uses {
        if *kind != b"ipma" {
            return Err(UNKNOWN.into());
        }
        new.extend(boxed(b"ipma", &bare_uses(body, &is_kept).ok_or(UNKNOWN)?));
    }
    Ok(new)
}

/// None for a property that is only a detail or unknown.
fn bare_property(kind: &[u8], body: &[u8]) -> Result<Option<Vec<u8>>> {
    /// Where the two lenses of a spatial photo were, next to each other.
    const LENSES: [[u8; 16]; 3] = [
        [0x43, 0x63, 0xe9, 0x14, 0x5b, 0x7d, 0x4a, 0xab, 0x97, 0xae, 0xbe, 0xa6, 0x98, 0x03, 0xb4, 0x34],
        [0x22, 0xcc, 0x04, 0xc7, 0xd6, 0xd9, 0x4e, 0x07, 0x9d, 0x90, 0x4e, 0xb6, 0xec, 0xba, 0xf3, 0xa3],
        [0xde, 0x22, 0x50, 0x85, 0x36, 0xcb, 0x43, 0x65, 0x87, 0x43, 0x2f, 0x87, 0x05, 0xe7, 0xc7, 0x8a],
    ];
    const MAX_LENS: usize = 64;
    const MAX_NAME: usize = 200;
    const AUX: [&[u8]; 2] = [b"urn:", b"tag:apple.com,"];
    let is_known = match kind {
        b"colr" | b"hvcC" | b"av1C" | b"pasp" | b"clap" | b"clli" | b"mdcv" | b"amve" => return format_part(kind, body).map(Some).map_err(|_| UNKNOWN.to_owned()),
        b"irot" | b"imir" | b"a1op" => body.len() == 1,
        b"lsel" => body.len() == 2,
        // How bright white is.
        b"ndwt" => body.len() == 8,
        b"ispe" | b"rloc" | b"iscl" => body.len() == 12,
        b"a1lx" => matches!(body.len(), 7 | 13),
        b"pixi" => body.get(4).is_some_and(|parts| body.len() == 5 + usize::from(*parts)),
        // What a further picture is for, and for depth the units.
        b"auxC" => body.len() <= MAX_NAME && body.get(4..).is_some_and(|name| AUX.iter().any(|start| name.starts_with(start))),
        b"cmin" | b"cmex" => body.len() <= MAX_LENS,
        b"uuid" if body.get(..16).is_some_and(|id| LENSES.iter().any(|lens| lens == id)) => body.len() <= MAX_LENS,
        _ => return Ok(None),
    };
    if is_known { Ok(Some(body.to_vec())) } else { Err(UNKNOWN.into()) }
}

/// The list of properties each picture uses, without those that went. None when a picture cannot be shown
/// without one of them.
fn bare_uses(old: &[u8], is_kept: &[bool]) -> Option<Vec<u8>> {
    let mut list = Numbers(old);
    let head = list.next(4)?;
    let (has_wide_ids, is_wide) = (head >> 24 > 0, head & 1 == 1);
    let count = list.next(4)?;
    let mut new = old[..8].to_vec();
    for _ in 0..count {
        new.extend(list.bytes(if has_wide_ids { 4 } else { 2 })?);
        let mut uses = Vec::new();
        for _ in 0..list.next(1)? {
            let raw = list.bytes(if is_wide { 2 } else { 1 })?;
            let is_needed = raw[0] & 0x80 != 0;
            let index = (Numbers(raw).next(raw.len())? & if is_wide { 0x7fff } else { 0x7f }) as usize;
            // Zero stands for none.
            if index > 0 && *is_kept.get(index - 1)? {
                uses.push(raw);
            } else if is_needed {
                return None;
            }
        }
        new.push(uses.len() as u8);
        new.extend(uses.concat());
    }
    list.0.is_empty().then_some(new)
}

/// Reads the new file and compares it with the old one: each picture has the same data, and no block has a
/// field that went, or a second value for a changed one.
fn check(old: &[u8], new: &[u8], edit: &Edit, is_bare: bool) -> Result<()> {
    const ALTERED: &str = "the change would alter the picture; nothing was changed";
    let (old, new) = (damaged(Heif::parse(old))?, Heif::parse(new).ok_or(ALTERED)?);
    if !new.has_sound_ids() {
        return Err(BROKEN_IDS.into());
    }
    let pictures: HashMap<u32, &Item> = new.items.iter().filter(|item| item.is_picture()).map(|item| (item.id, item)).collect();
    let is_same = |item: &Item| {
        let other = pictures.get(&item.id).filter(|other| other.kind == item.kind);
        other.is_some_and(|other| other.data == item.data || (is_bare && &item.kind == b"jpeg"))
    };
    if old.primary != new.primary || !old.items.iter().filter(|item| item.is_picture()).all(is_same) {
        return Err(ALTERED.into());
    }
    let about = new.about_primary();
    let mut packets = 0;
    for item in new.items.iter().filter(|item| about.contains(&item.id)) {
        packets += usize::from(item.is_xmp());
        let is_first_packet = item.is_xmp() && packets == 1;
        let is_old = |name: &str| edit.get(name).is_some_and(|value| value.is_none() || (item.is_xmp() && !is_first_packet));
        if item.fields().iter().any(|(name, _)| is_old(name)) {
            return Err("an old value would stay in this file; nothing was changed".into());
        }
    }
    let is_clean = || {
        let is_item_clean = |item: &Item| {
            if item.is_picture() { !names_place_in(&item.data, true) } else { !holds_place(&item.data) }
        };
        let has_field = new.fields().iter().any(|(name, _)| *name == "location");
        !has_field && new.others.is_empty() && new.parts.iter().all(|(_, body)| !holds_place(body)) && new.items.iter().all(is_item_clean)
    };
    if is_bare && !is_clean() { Err(PLACE_LEFT.into()) } else { Ok(()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|w| (*w).to_owned()).collect()
    }

    fn set(list: &[&str]) -> Edit {
        Edit::set(&words(list)).expect("a valid edit")
    }

    fn remove(list: &[&str]) -> Edit {
        Edit::remove(&words(list)).expect("a valid edit")
    }

    fn field(file: &[u8], name: &str) -> Option<String> {
        fields(file).into_iter().find(|(n, _)| *n == name).map(|(_, value)| value)
    }

    fn item(id: u32, kind: &[u8; 4], words: &[u8], data: &[u8]) -> Item {
        Item { id, kind: *kind, is_hidden: id > 3, words: words.to_vec(), is_inside: Some(kind == b"grid"), data: data.to_vec() }
    }

    const NUMBERS: &str = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
        <rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:a="http://ns.apple.com/HDRGainMap/1.0/"
        xmlns:d="http://ns.apple.com/depthData/1.0/" a:HDRGainMapHeadroom="2.5" d:Note="Cafe at 37.5665, 126.9780">
        <a:HDRGainMapVersion>65536</a:HDRGainMapVersion><dc:title>Seoul</dc:title><d:Quality>high</d:Quality>
        <d:Matrix><rdf:Seq><rdf:li>1.5</rdf:li><rdf:li>Seoul, at the long river</rdf:li></rdf:Seq></d:Matrix>
        </rdf:Description></rdf:RDF></x:xmpmeta>"#;

    /// Two tiles in a grid, a brightness picture, and a place in every part that can hold one.
    fn sample() -> Vec<u8> {
        let exif = [&[0, 0, 0, 6], EXIF_HEAD, &meta::tests::sample_exif()].concat();
        let title = xmp(None, &set(&["title=Seoul"])).expect("writes").expect("a packet");
        let xmp_words = b"Seoul\0application/rdf+xml\0\0";
        let property = |kind: &[u8], body: &[u8]| boxed(kind, body);
        let properties = [
            property(b"ispe", &[0, 0, 0, 0, 0, 0, 0, 64, 0, 0, 0, 48]),
            property(b"udes", b"\0\0\0\0ko\0Seoul\0\0\0"),
            property(b"irot", &[1]),
            property(b"auxC", b"\0\0\0\0urn:com:apple:photo:2020:aux:hdrgainmap\0"),
            property(b"auxC", b"\0\0\0\0tag:apple.com,2023:photo:aux:linearthumbnail\0"),
        ];
        let uses = [&[0, 0, 0, 0, 0, 0, 0, 2, 0, 3, 3, 0x81, 2, 0x83][..], &[0, 4, 2, 0x81, 4]].concat();
        let iprp = [boxed(b"ipco", &properties.concat()), boxed(b"ipma", &uses)].concat();
        let link = |kind: &[u8; 4], from, to: &[u32]| Link { kind: *kind, from, to: to.to_vec() };
        let heif = Heif {
            head: b"heic\0\0\0\x07mif1heicSeou",
            others: vec![(b"uuid", b"0123456789abcdefSeoul"), (b"sefd", b"Seoul GPS")],
            parts: vec![
                (b"hdlr", b"\0\0\0\0\0\0\0\0pict\0\0\0\0\0\0\0\0\0\0\0\0Seoul\0"),
                (b"pitm", &[0, 0, 0, 0, 0, 3]),
                (b"iprp", &iprp),
                (b"xml ", b"\0\0\0\0<a>Seoul</a>"),
            ],
            primary: 3,
            items: vec![
                item(1, b"hvc1", b"Seoul\0", &[1; 300]),
                item(2, b"hvc1", b"\0", &[2; 200]),
                item(3, b"grid", b"\0", &[0, 0, 0, 1, 0, 64, 0, 48]),
                item(4, b"hvc1", b"\0", &[4; 100]),
                item(5, b"Exif", b"\0", &exif),
                item(6, b"mime", xmp_words, &title),
                item(7, b"mime", xmp_words, NUMBERS.as_bytes()),
                item(8, b"iptc", b"\0", b"\x1c\x02\x5a\0\x05Seoul"),
                item(9, b"uri ", b"\0https://example.com/Seoul\0", b"Seoul"),
                item(10, b"mime", b"\0text/plain\0", b"Seoul"),
            ],
            links: vec![
                link(b"dimg", 3, &[1, 2]),
                link(b"auxl", 4, &[3]),
                link(b"cdsc", 5, &[3]),
                link(b"cdsc", 6, &[3]),
                link(b"cdsc", 7, &[4]),
                link(b"cdsc", 8, &[3]),
            ],
        };
        heif.join().expect("joins")
    }

    fn pictures(file: &[u8]) -> Vec<(u32, Vec<u8>)> {
        let heif = Heif::parse(file).expect("parses");
        heif.items.into_iter().filter(|i| matches!(&i.kind, b"hvc1" | b"grid")).map(|i| (i.id, i.data)).collect()
    }

    #[test]
    fn a_place_goes_from_every_part_and_the_pictures_stay() {
        let old = sample();
        assert!(field(&old, "location").is_some() && field(&old, "title").as_deref() == Some("Seoul"));
        for is_all in [false, true] {
            let new = edit(&old, &remove(&[if is_all { "all" } else { "location" }])).expect("edits");
            assert!(!contains(&new, b"Seou") && !contains(&new, b"GPS") && !contains(&new, b"37.5"));
            assert_eq!(pictures(&new), pictures(&old));
            assert!(field(&new, "location").is_none() && field(&new, "camera").is_none());
            assert_eq!(field(&new, "exposure").is_some(), !is_all);
            let heif = Heif::parse(&new).expect("parses");
            // What makes it brighter stays, as numbers only.
            let numbers = heif.items.iter().find(|i| i.id == 7).map(|i| String::from_utf8_lossy(&i.data).into_owned()).expect("kept");
            for kept in [">2.5<", ">65536<", ">high<"] {
                assert!(numbers.contains(kept), "{numbers}");
            }
            let names: Vec<_> = heif.links.iter().map(|l| (&l.kind, l.from)).collect();
            assert!(names.contains(&(b"dimg", 3)) && names.contains(&(b"auxl", 4)) && names.contains(&(b"cdsc", 7)));
            // The turn keeps its number in the list, and the description is an empty box.
            let iprp = heif.parts.iter().find(|(kind, _)| *kind == b"iprp").expect("kept").1;
            let list: Vec<_> = all_boxes(all_boxes(iprp).expect("boxes")[0].1).expect("boxes").iter().map(|(kind, _)| *kind).collect();
            assert_eq!(list, [b"ispe", b"free", b"irot", b"auxC", b"auxC"]);
            assert!(contains(iprp, &[0, 3, 2, 0x81, 0x83]));
            assert_eq!(edit(&new, &remove(&["location"])).map(|again| pictures(&again)), Ok(pictures(&old)));
        }
    }

    #[test]
    fn a_new_block_takes_no_id_of_a_group() {
        let old = sample();
        let group = boxed(b"altr", &[0, 0, 0, 0, 0, 0, 0, 11, 0, 0, 0, 1, 0, 0, 0, 3]);
        let mut heif = Heif::parse(&old).expect("parses");
        drop_items(&mut heif, |item| &item.kind == b"mime");
        heif.parts.push((b"grpl", &group));
        let new = edit(&heif.join().expect("joins"), &set(&["title=Hill"])).expect("edits");
        let ids: Vec<u32> = Heif::parse(&new).expect("parses").items.iter().map(|item| item.id).collect();
        assert!(ids.contains(&12) && !ids.contains(&11), "{ids:?}");
        assert_eq!(check(&new, &new, &set(&["title=Hill"]), false), Ok(()));

        // One id for two things, a member that is not there, and a link to nothing: no reader shows these.
        let written = |change: &dyn Fn(&mut Heif)| {
            let mut heif = Heif::parse(&new).expect("parses");
            change(&mut heif);
            check(&new, &heif.join().expect("joins"), &set(&["title=Hill"]), false)
        };
        let renamed = |heif: &mut Heif| {
            heif.items.iter_mut().filter(|item| item.id == 12).for_each(|item| item.id = 11);
            heif.links.iter_mut().filter(|link| link.from == 12).for_each(|link| link.from = 11);
        };
        assert_eq!(written(&renamed), Err(BROKEN_IDS.into()));
        const LOST: &[u8] = b"\0\0\0\x18altr\0\0\0\0\0\0\0\x0b\0\0\0\x01\0\0\0\x63";
        let lose = |heif: &mut Heif| heif.parts.iter_mut().filter(|(kind, _)| *kind == b"grpl").for_each(|(_, body)| *body = LOST);
        assert_eq!(written(&lose), Err(BROKEN_IDS.into()));
        assert!(written(&|heif| heif.links.push(Link { kind: *b"cdsc", from: 12, to: vec![98] })).is_err());
    }

    #[test]
    fn the_content_decides_under_any_name() {
        let path = std::env::temp_dir().join(format!("cozzle-{}.jpg", crate::ipc::token()));
        std::fs::write(&path, sample()).expect("temp dir is writable");
        let root = path.parent().expect("a folder");
        let flags = [(crate::media_edit::FOR_GOOD.to_owned(), String::new())].into();
        let words = words(&["remove", path.to_str().expect("utf-8"), "location"]);
        let done = crate::media_edit::command(&words, &flags, root, |_, _| Err("not asked".into()), None);
        let new = std::fs::read(&path).expect("reads");
        std::fs::remove_file(&path).expect("own file");
        assert!(done.is_ok() && !contains(&new, b"Seou"), "{done:?}");
    }

    #[test]
    fn details_are_written_with_and_without_a_packet() {
        let old = sample();
        let mut heif = Heif::parse(&old).expect("parses");
        drop_items(&mut heif, |item| &item.kind == b"mime");
        for old in [heif.join().expect("joins"), old.clone()] {
            let long = "A title that is longer than the old one. ".repeat(20);
            let new = edit(&old, &set(&[&format!("title={long}"), "author=Kim", "date_taken=2026-01-02 03:04:05"])).expect("edits");
            assert_eq!(field(&new, "title").as_deref(), Some(long.trim()));
            assert_eq!((field(&new, "author"), field(&new, "date_taken")), (Some("Kim".into()), Some("2026-01-02 03:04:05".into())));
            assert_eq!((field(&new, "location"), pictures(&new)), (field(&old, "location"), pictures(&old)));
            assert!(contains(&new, b"Seoul GPS"), "parts of the maker stay");
            let new = edit(&new, &set(&["title="])).expect("edits again");
            assert!(field(&new, "title").is_none() && field(&new, "author").is_some());
        }
    }

    #[test]
    fn no_second_block_keeps_an_old_value() {
        let old = sample();
        let mut heif = Heif::parse(&old).expect("parses");
        let copy = |from: usize, id| Item { id, words: heif.items[from].words.clone(), data: heif.items[from].data.clone(), ..item(id, &heif.items[from].kind, b"", b"") };
        let more = [copy(4, 20), copy(5, 21), copy(5, 22)];
        heif.items.extend(more);
        heif.links.push(Link { kind: *b"cdsc", from: 21, to: vec![3] });
        let old = heif.join().expect("joins");
        assert!(!contains(&edit(&old, &remove(&["location"])).expect("edits"), b"Seou"));
        let new = edit(&old, &set(&["title=Hill", "date_taken="])).expect("edits");
        let found: Vec<_> = Heif::parse(&new).expect("parses").items.iter().flat_map(Item::fields).filter(|(n, _)| matches!(*n, "title" | "date_taken")).collect();
        // The other title belongs to the brightness picture.
        assert_eq!(found, [("title", "Hill".to_owned()), ("title", "Seoul".to_owned())]);

        heif.items.iter_mut().filter(|i| i.id == 22).for_each(|i| i.words = b"\0application/rdf+xml\0deflate\0".to_vec());
        for change in [set(&["title=Hill"]), remove(&["location"])] {
            assert!(edit(&heif.join().expect("joins"), &change).unwrap_err().contains("packed"));
        }
    }

    #[test]
    fn files_with_too_many_parts_are_refused_at_once() {
        let build = |items: u32, links: usize, targets: usize| {
            let tiles = (1..=items).map(|id| item(id, b"hvc1", b"\0", b"tile"));
            let link = |n: usize| Link { kind: *b"dimg", from: 1, to: vec![2; if n == 0 { targets - (links - 1) } else { 1 }] };
            let parts: Boxes = vec![(b"hdlr", b"\0\0\0\0\0\0\0\0pict"), (b"pitm", &[0, 0, 0, 0, 0, 1])];
            let heif = Heif { head: b"heic\0\0\0\0", others: Vec::new(), parts, primary: 1, items: tiles.collect(), links: (0..links).map(link).collect() };
            heif.join().expect("joins")
        };
        let started = std::time::Instant::now();
        let most = build(MAX_ITEMS as u32, MAX_LINKS, MAX_TARGETS);
        assert!(edit(&most, &remove(&["location"])).is_ok());
        for (items, links, targets) in [(1, 0, 0), (0, 1, 1), (0, 0, 1)] {
            let over = build(MAX_ITEMS as u32 + items, MAX_LINKS + links, MAX_TARGETS + targets);
            assert_eq!(edit(&over, &remove(&["location"])), Err(UNREADABLE.into()));
        }
        assert!(started.elapsed().as_secs() < 30, "{:?}", started.elapsed());
    }

    #[test]
    fn data_in_several_pieces_is_found() {
        let file = b"..abc..def..";
        // Version 0, four bytes a place and length, and four for a start that both count from.
        let head = [0, 0, 0, 0, 0x44, 0x40, 0, 1, 0, 1, 0, 0, 0, 0, 0, 2, 0, 2];
        let list = |second: [u8; 8]| [&head[..], &[0, 0, 0, 0, 0, 0, 0, 3], &second].concat();
        let mut items = [item(1, b"hvc1", b"\0", b"")];
        assert!(place_items(&mut items, &list([0, 0, 0, 5, 0, 0, 0, 3]), b"", file).is_some());
        assert_eq!(items[0].data, b"abcdef");
        for bad in [[0, 0, 0, 5, 0, 0, 0, 9], [0xff; 8], [0; 8]] {
            assert!(place_items(&mut items, &list(bad), b"", file).is_none());
        }
    }

    #[test]
    fn files_that_are_not_understood_are_refused() {
        let old = sample();
        let changed = |change: &dyn Fn(&mut Heif)| {
            let mut heif = Heif::parse(&old).expect("parses");
            change(&mut heif);
            edit(&heif.join().expect("joins"), &remove(&["location"]))
        };
        assert!(changed(&|_| {}).is_ok());
        assert_eq!(changed(&|h| h.items[0].kind = *b"abcd"), Err(UNKNOWN.into()));
        assert_eq!(changed(&|h| h.items[2].data.push(7)), Err(UNKNOWN.into()));
        assert_eq!(changed(&|h| h.parts.push((b"ipro", b""))), Err(UNKNOWN.into()));
        assert_eq!(changed(&|h| h.others.push((b"mpvd", b"\0\0\0\x18ftypisom"))), Err(MOTION.into()));
        assert!(changed(&|h| h.others.push((b"moov", b""))).unwrap_err().contains("sequence"));
        // A picture that cannot be shown without an unknown property.
        let needed = [boxed(b"ipco", &boxed(b"abcd", b"x")), boxed(b"ipma", &[0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 0x81])].concat();
        let mut heif = Heif::parse(&old).expect("parses");
        heif.parts.iter_mut().filter(|(kind, _)| *kind == b"iprp").for_each(|(_, body)| *body = &needed);
        assert_eq!(edit(&heif.join().expect("joins"), &remove(&["location"])), Err(UNKNOWN.into()));
    }

    #[test]
    fn broken_files_end_in_an_error_or_keep_their_pictures() {
        let old = sample();
        for at in 0..old.len() {
            let mut bad = old.clone();
            bad[at] ^= 0xff;
            for broken in [&old[..at], &bad] {
                for change in [set(&["title=a"]), remove(&["location"])] {
                    if let Ok(new) = edit(broken, &change) {
                        assert_eq!(pictures(&new), pictures(broken), "{at}");
                    }
                }
            }
        }
    }

    /// A file from the system's own encoder, read again by its own decoder.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_shows_the_same_picture_after_a_change() {
        let dir = crate::media::PrivateDir::new().expect("temp dir is writable");
        let (from, to) = (dir.0.join("a.jpg"), dir.0.join("a.heic"));
        let picture = image::RgbImage::from_fn(96, 64, |x, y| image::Rgb([(x * 2) as u8, (y * 3) as u8, 90]));
        let mut jpeg = Vec::new();
        let mut encoder = image::codecs::jpeg::JpegEncoder::new(&mut jpeg);
        image::ImageEncoder::set_exif_metadata(&mut encoder, meta::tests::sample_exif()).expect("JPEG holds EXIF");
        encoder.encode_image(&picture).expect("encodes");
        std::fs::write(&from, jpeg).expect("temp dir is writable");
        let made = std::process::Command::new("/usr/bin/sips").args(["-s", "format", "heic"]).arg(&from).arg("--out").arg(&to).output();
        assert!(made.expect("runs").status.success());
        let old = std::fs::read(&to).expect("reads");
        let shown = |bytes: &[u8]| {
            std::fs::write(&to, bytes).expect("temp dir is writable");
            let loaded = crate::media::load(&to);
            let picture = loaded.picture.expect("decodes");
            (picture.image.as_bytes(0).map(<[u8]>::to_vec), picture.width, loaded.details)
        };
        assert!(crate::media::is_shown_alike(&to, &old, &old));
        assert!(!crate::media::is_shown_alike(&to, &old, &old[..old.len() / 2]));
        let before = shown(&old);
        for change in [set(&["title=Hill"]), remove(&["location"]), remove(&["all"])] {
            let after = shown(&edit(&old, &change).expect("edits"));
            assert_eq!((&after.0, after.1), (&before.0, before.1));
            let has = |name: &str| after.2.iter().any(|(n, _)| *n == name);
            assert_eq!(has("location"), !change.drops_place());
            assert_eq!(has("title"), !change.drops_place());
        }
    }
}
