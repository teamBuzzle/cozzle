//! Both Windows programs carry the app icon and the version info that `build.rs` embeds.
#![cfg(windows)]
#![allow(clippy::disallowed_methods)] // see clippy.toml

/// The largest picture in the icon file. A linked icon keeps its bytes unchanged.
fn largest_icon_picture() -> Vec<u8> {
    let ico = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/icon/cozzle.ico")).expect("the icon is in the repository");
    let number = |at: usize, len: usize| ico[at..at + len].iter().rev().fold(0, |n, b| n << 8 | *b as usize);
    let entries = (0..number(4, 2)).map(|i| 6 + 16 * i);
    let largest = entries.max_by_key(|&entry| number(entry + 8, 4)).expect("the icon has pictures");
    let (len, at) = (number(largest + 8, 4), number(largest + 12, 4));
    ico[at..at + len].to_vec()
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

#[test]
fn both_programs_carry_the_icon_and_the_version() {
    let picture = largest_icon_picture();
    let product = utf16("ProductName");
    // nextest sets the variables at run time to where it unpacked an archive built on another machine.
    let programs = [
        std::env::var_os("CARGO_BIN_EXE_cozzle").unwrap_or_else(|| env!("CARGO_BIN_EXE_cozzle").into()),
        std::env::var_os("CARGO_BIN_EXE_cozzle-cli").unwrap_or_else(|| env!("CARGO_BIN_EXE_cozzle-cli").into()),
    ];
    for program in programs {
        let bytes = std::fs::read(&program).expect("the program was built");
        let has = |part: &[u8]| bytes.windows(part.len()).any(|window| window == part);
        assert!(has(&picture), "no icon in {program:?}");
        assert!(has(&product), "no version info in {program:?}");
    }
}
