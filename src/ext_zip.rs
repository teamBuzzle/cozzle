//! Unpacks the zip of a browser extension. Only what its central directory names is written, below one folder:
//! no links, no path that leaves it, no name twice, and not more than `MAX_BYTES`.

use std::io::{Read as _, Write as _};
use std::path::{Component, Path};

use crate::ext_consent::{MAX_BYTES, refused};
use crate::i18n::tr;

struct Entry<'a> {
    name: &'a str,
    /// Compressed with deflate; stored otherwise.
    deflated: bool,
    crc: u32,
    data: &'a [u8],
}

fn bytes(zip: &[u8], at: usize, n: usize) -> Option<&[u8]> {
    zip.get(at..at.checked_add(n)?)
}

fn short(zip: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(bytes(zip, at, 2)?.try_into().ok()?).into())
}

fn long(zip: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes(zip, at, 4)?.try_into().ok()?))
}

/// The entry at `at` of the central directory and where the next one begins.
fn entry(zip: &[u8], at: usize) -> Option<(Entry<'_>, u32, usize)> {
    const HEADER: usize = 46;
    let is_plain = bytes(zip, at, 4)? == b"PK\x01\x02" && short(zip, at + 8)? & 1 == 0;
    let method = short(zip, at + 10)?;
    if !is_plain || !matches!(method, 0 | 8) {
        return None;
    }
    let name_len = short(zip, at + 28)?;
    let name = std::str::from_utf8(bytes(zip, at + HEADER, name_len)?).ok()?;
    let own = long(zip, at + 42)? as usize;
    if bytes(zip, own, 4)? != b"PK\x03\x04" {
        return None;
    }
    let start = own.checked_add(30 + short(zip, own + 26)? + short(zip, own + 28)?)?;
    let data = bytes(zip, start, long(zip, at + 20)? as usize)?;
    let next = at + HEADER + name_len + short(zip, at + 30)? + short(zip, at + 32)?;
    let mode = long(zip, at + 38)? >> 16;
    Some((Entry { name, deflated: method == 8, crc: long(zip, at + 16)?, data }, mode, next))
}

pub fn unpack(zip: &[u8], to: &Path) -> Result<(), String> {
    let broken = || tr("ext.error.unzip").to_owned();
    // A comment of at most 64 KiB can follow the end record.
    let last = zip.len().checked_sub(22).ok_or_else(broken)?;
    let first = last.saturating_sub(usize::from(u16::MAX));
    let end = (first..=last).rev().find(|&i| zip[i..].starts_with(b"PK\x05\x06")).ok_or_else(broken)?;
    let mut at = long(zip, end + 16).ok_or_else(broken)? as usize;
    let mut left = MAX_BYTES;
    // Entries that share their data could make a small file take hours.
    let mut unread = zip.len();
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for _ in 0..short(zip, end + 10).ok_or_else(broken)? {
        let (entry, mode, next) = entry(zip, at).ok_or_else(broken)?;
        at = next;
        if !matches!(mode & 0o170_000, 0 | 0o040_000 | 0o100_000) {
            return Err(refused(entry.name));
        }
        let path = Path::new(entry.name);
        // Windows reads both as more than a letter of the name.
        let is_below = !entry.name.contains(['\\', ':']) && path.components().all(|c| matches!(c, Component::Normal(_)));
        if !is_below || entry.name.is_empty() {
            return Err(broken());
        }
        let target = to.join(path);
        if entry.name.ends_with('/') {
            std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(dir) = target.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        unread = unread.checked_sub(entry.data.len()).ok_or_else(broken)?;
        let mut content = Vec::new();
        let read = if entry.deflated {
            flate2::read::DeflateDecoder::new(entry.data).take(left + 1).read_to_end(&mut content)
        } else {
            entry.data.take(left + 1).read_to_end(&mut content)
        };
        read.map_err(|_| broken())?;
        left = left.checked_sub(content.len() as u64).ok_or(tr("ext.error.too_big"))?;
        let mut crc = flate2::Crc::new();
        crc.update(&content);
        if crc.sum() != entry.crc {
            return Err(broken());
        }
        // A second entry of that name, also in another case where the disk sees them as one, fails here.
        let mut file =
            std::fs::OpenOptions::new().write(true).create_new(true).open(&target).map_err(|e| e.to_string())?;
        file.write_all(&content).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A zip of these entries: name, mode and content. Names that end in `.z` are compressed.
    pub fn zip(entries: &[(&str, u32, &[u8])]) -> Vec<u8> {
        let (mut out, mut list) = (Vec::new(), Vec::new());
        for (name, mode, content) in entries {
            let deflated = name.ends_with(".z");
            let data = if deflated {
                let mut writer = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
                writer.write_all(content).unwrap();
                writer.finish().unwrap()
            } else {
                content.to_vec()
            };
            let mut crc = flate2::Crc::new();
            crc.update(content);
            let method = if deflated { 8u16 } else { 0 };
            // From the version needed to the length of the extra field: the same in both headers.
            let mut same = [20u16.to_le_bytes(), [0; 2], method.to_le_bytes(), [0; 2], [0; 2]].concat();
            for n in [crc.sum(), data.len() as u32, content.len() as u32] {
                same.extend(n.to_le_bytes());
            }
            same.extend((name.len() as u16).to_le_bytes());
            same.extend([0, 0]);
            list.extend(b"PK\x01\x02\x14\x03");
            list.extend(&same);
            list.extend([0; 6]);
            list.extend((mode << 16).to_le_bytes());
            list.extend((out.len() as u32).to_le_bytes());
            list.extend(name.as_bytes());
            out.extend(b"PK\x03\x04");
            out.extend(&same);
            out.extend(name.as_bytes());
            out.extend(data);
        }
        let at = out.len() as u32;
        let count = (entries.len() as u16).to_le_bytes();
        out.extend(&list);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend([count, count].concat());
        out.extend((list.len() as u32).to_le_bytes());
        out.extend(at.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn only_named_files_below_the_folder_are_written() {
        let dir = crate::settings::test_dir().join("zip");
        let good = zip(&[("manifest.json", 0, b"{}"), ("js/", 0o040_755, b""), ("js/a.z", 0o100_644, b"aaaaaaaaaaaa")]);
        unpack(&good, &dir.join("good")).unwrap();
        assert_eq!(std::fs::read(dir.join("good/manifest.json")).unwrap(), b"{}");
        assert_eq!(std::fs::read(dir.join("good/js/a.z")).unwrap(), b"aaaaaaaaaaaa");
        // An entry only a reader from the front would see is not written, and not refused either.
        let hidden = zip(&[("../hidden", 0, b"x")]);
        let mut front = hidden[..30 + "../hidden".len() + 1].to_vec();
        let shift = front.len() as u32;
        front.extend(&good);
        let end = front.len() - 22;
        let list = u32::from_le_bytes(front[end + 16..end + 20].try_into().unwrap()) + shift;
        front[end + 16..end + 20].copy_from_slice(&list.to_le_bytes());
        // The offsets in the list still point at the old places, so the archive is refused as broken.
        assert!(unpack(&front, &dir.join("front")).is_err() && !dir.join("hidden").exists());
        for (name, mode) in [("../x", 0), ("/x", 0), ("a/../../x", 0), ("a\\x", 0), ("C:x", 0), ("", 0), ("link", 0o120_777)] {
            assert!(unpack(&zip(&[(name, mode, b"x")]), &dir.join("bad")).is_err(), "{name:?}");
            assert!(!dir.join("x").exists(), "{name:?}");
        }
        assert!(unpack(&zip(&[("a", 0, b"1"), ("a", 0, b"2")]), &dir.join("twice")).is_err());
        // Many names for the same data: small on disk, long to read.
        let one = zip(&[("a", 0, &[b'x'; 4096])]);
        let list = one.len() - 22 - 47;
        let mut shared = one[..list].to_vec();
        for n in 0..4u8 {
            shared.extend(&one[list..list + 46]);
            shared.push(b'a' + n);
        }
        shared.extend(&one[list + 47..]);
        let end = shared.len() - 22;
        shared[end + 10] = 4;
        assert!(unpack(&shared, &dir.join("shared")).is_err());
        assert!(unpack(&one, &dir.join("one")).is_ok());
        let mut wrong = good.clone();
        wrong[30 + "manifest.json".len()] ^= 1;
        assert!(unpack(&wrong, &dir.join("wrong")).is_err(), "the checksum");
        for cut in [0, 10, good.len() / 2, good.len() - 1] {
            assert!(unpack(&good[..cut], &dir.join("cut")).is_err());
        }
    }
}
