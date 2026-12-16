//! Color profiles without anything but color: some carry texts, notes and dates of who made them.

use crate::media_meta::profile_name;

const HEAD: usize = 128;

/// Names that say nothing about anyone.
const NAMES: [&str; 8] = [
    "sRGB IEC61966-2.1", "sRGB", "sRGB built-in", "Display P3", "Adobe RGB (1998)", "ProPhoto RGB", "Generic RGB Profile",
    "Generic Gray Gamma 2.2 Profile",
];

fn number(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}

/// A new profile with the points and curves of `old`. None when its colors are in tables, which could
/// hold anything, or when it is broken.
pub fn bare(old: &[u8]) -> Option<Vec<u8>> {
    const POINTS: [&[u8; 4]; 6] = [b"wtpt", b"bkpt", b"rXYZ", b"gXYZ", b"bXYZ", b"lumi"];
    const CURVES: [&[u8; 4]; 4] = [b"rTRC", b"gTRC", b"bTRC", b"kTRC"];
    const MAX_TAGS: usize = 100;
    let is_known = old.get(12..24).is_some_and(|kinds| {
        matches!(&kinds[..4], b"mntr" | b"scnr" | b"prtr" | b"spac") && matches!(&kinds[4..8], b"RGB " | b"GRAY") && &kinds[8..] == b"XYZ "
    });
    if !is_known || old.get(36..40)? != b"acsp" {
        return None;
    }
    let count = number(old, HEAD).filter(|n| *n <= MAX_TAGS)?;
    let table = old.get(HEAD + 4..HEAD + 4 + count * 12)?.as_chunks::<12>().0;
    if table.iter().any(|tag| matches!(&tag[..3], b"A2B" | b"B2A" | b"D2B" | b"B2D")) {
        return None;
    }
    let value = |name: &[u8; 4]| {
        let tag = table.iter().find(|tag| tag[..4] == name[..])?;
        let (at, length) = (number(tag, 4)?, number(tag, 8)?);
        old.get(at..at.checked_add(length)?)
    };
    let mut tags: Vec<(&[u8; 4], Vec<u8>)> = Vec::new();
    let exact = |value: &[u8], kind: &[u8], length: usize| -> Option<Vec<u8>> {
        // Four bytes without a meaning follow the kind.
        (value.get(..4)? == kind).then(|| Some([kind, &[0; 4], value.get(8..length)?].concat()))?
    };
    for name in POINTS {
        if let Some(value) = value(name) {
            tags.push((name, exact(value, b"XYZ ", 20)?));
        }
    }
    for name in CURVES {
        let Some(value) = value(name) else { continue };
        let curve = if value.starts_with(b"curv") {
            exact(value, b"curv", number(value, 8)?.checked_mul(2)?.checked_add(12)?)?
        } else {
            let numbers = *[1, 3, 4, 5, 7].get(usize::from(u16::from_be_bytes([*value.get(8)?, *value.get(9)?])))?;
            let mut curve = exact(value, b"para", 12 + numbers * 4)?;
            curve[10..12].fill(0);
            curve
        };
        tags.push((name, curve));
    }
    if let Some(value) = value(b"chad") {
        tags.push((b"chad", exact(value, b"sf32", 44)?));
    }
    if let Some(value) = value(b"cicp") {
        tags.push((b"cicp", exact(value, b"cicp", 12)?));
    }
    let has = |names: &[&[u8; 4]]| names.iter().all(|name| tags.iter().any(|(n, _)| n == name));
    if !has(&[b"rXYZ", b"gXYZ", b"bXYZ", b"rTRC", b"gTRC", b"bTRC"]) && !has(&[b"wtpt", b"kTRC"]) {
        return None;
    }
    let name = profile_name(old).filter(|name| NAMES.contains(&name.as_str())).unwrap_or_else(|| "ICC profile".to_owned());
    let is_new = old[8] >= 4;
    tags.push((b"desc", if is_new { wide_text(&name) } else { old_name(&name) }));
    tags.push((b"cprt", if is_new { wide_text("None") } else { b"text\0\0\0\0None\0".to_vec() }));

    let mut values = Vec::new();
    let mut list = (tags.len() as u32).to_be_bytes().to_vec();
    let start = HEAD + 4 + tags.len() * 12;
    for (n, (name, value)) in tags.iter().enumerate() {
        // Curves are often the same for all colors, and stand there once.
        let same = tags[..n].iter().position(|(_, other)| other == value);
        let at = same.map_or(start + values.len(), |n| number(&list, 4 + n * 12 + 4).unwrap_or_default());
        list.extend([&name[..], &(at as u32).to_be_bytes(), &(value.len() as u32).to_be_bytes()].concat());
        if same.is_none() {
            values.extend_from_slice(value);
            values.resize(values.len().next_multiple_of(4), 0);
        }
    }
    let mut head = vec![0; HEAD];
    head[..4].copy_from_slice(&((start + values.len()) as u32).to_be_bytes());
    head[8..10].copy_from_slice(&old[8..10]);
    head[12..24].copy_from_slice(&old[12..24]);
    // The first day of 2000, which is no one's.
    head[24..30].copy_from_slice(&[7, 0xd0, 0, 1, 0, 1]);
    head[36..40].copy_from_slice(b"acsp");
    head[67] = old[67] & 3;
    // The white all profiles refer to.
    head[68..80].copy_from_slice(&[0, 0, 0xf6, 0xd6, 0, 1, 0, 0, 0, 0, 0xd3, 0x2d]);
    Some([head, list, values].concat())
}

fn wide_text(text: &str) -> Vec<u8> {
    let letters: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let length = (letters.len() as u32).to_be_bytes();
    [b"mluc\0\0\0\0\0\0\0\x01\0\0\0\x0cenUS", &length[..], &[0, 0, 0, 28], &letters].concat()
}

fn old_name(text: &str) -> Vec<u8> {
    // Two empty copies in other alphabets follow.
    const OTHERS: usize = 4 + 4 + 2 + 1 + 67;
    [b"desc\0\0\0\0", &(text.len() as u32 + 1).to_be_bytes()[..], text.as_bytes(), &[0; 1 + OTHERS]].concat()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A profile with the colors of sRGB and a text in every free part.
    pub fn sample(is_new: bool) -> Vec<u8> {
        let point = |n: u8| [&b"XYZ \0\0\0\0"[..], &[0, 0, n, 1, 0, 0, n, 2, 0, 0, n, 3], b"Seoul"].concat();
        let curve = b"curv\0\0\0\0\0\0\0\x01\x02\x33Seoul".to_vec();
        let mut tags = vec![
            (b"wtpt", point(1)), (b"rXYZ", point(2)), (b"gXYZ", point(3)), (b"bXYZ", point(4)), (b"rTRC", curve.clone()),
            (b"gTRC", curve.clone()), (b"bTRC", curve), (b"desc", old_name("Seoul")), (b"cprt", b"text\0\0\0\0Seoul\0".to_vec()),
            (b"dmnd", old_name("Seoul")), (b"note", b"Seoul".to_vec()),
        ];
        if is_new {
            tags[7].1 = wide_text("Display P3");
        }
        let mut head = [[0; 4], [0; 4], [if is_new { 4 } else { 2 }, 0, 0, 0]].concat();
        head.extend(b"mntrRGB XYZ Seoul, 12.60acspSeoul");
        head.resize(HEAD, b'S');
        let mut list = (tags.len() as u32).to_be_bytes().to_vec();
        let mut values = Vec::new();
        for (name, value) in &tags {
            let at = HEAD + 4 + tags.len() * 12 + values.len();
            list.extend([&name[..], &(at as u32).to_be_bytes(), &(value.len() as u32).to_be_bytes()].concat());
            values.extend_from_slice(value);
        }
        [head, list, values].concat()
    }

    #[test]
    fn only_the_colors_of_a_profile_stay() {
        for is_new in [false, true] {
            let new = bare(&sample(is_new)).expect("a profile");
            assert!(!new.windows(5).any(|w| w == b"Seoul") && !new.windows(2).any(|w| w == b"SS"));
            assert_eq!(number(&new, 0), Some(new.len()));
            assert_eq!(profile_name(&new).as_deref(), Some(if is_new { "Display P3" } else { "ICC profile" }));
            assert_eq!(bare(&new).as_ref(), Some(&new), "nothing more to remove");
        }
    }

    #[test]
    fn a_profile_with_tables_or_damage_is_refused() {
        let old = sample(false);
        let mut tables = old.clone();
        tables[HEAD + 4 + 9 * 12..][..4].copy_from_slice(b"A2B0");
        assert_eq!(bare(&tables), None);
        for at in 0..old.len() {
            bare(&old[..at]);
            let mut bad = old.clone();
            bad[at] = 0xff;
            bare(&bad);
        }
    }
}
