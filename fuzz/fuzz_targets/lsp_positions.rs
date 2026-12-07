//! Positions a language server sends against the editor's text. The input is
//! `line(1) character(1) offset(1) text...`.
#![no_main]

#[allow(dead_code)]
#[path = "../../src/lsp/convert.rs"]
mod convert;

use convert::Encoding;
use libfuzzer_sys::fuzz_target;
use lsp_types::Position;

fuzz_target!(|data: &[u8]| {
    let [line, character, offset, rest @ ..] = data else {
        return;
    };
    let Ok(text) = std::str::from_utf8(rest) else {
        return;
    };
    let pos = Position::new(u32::from(*line % 16), u32::from(*character));
    for encoding in [Encoding::Utf16, Encoding::Utf32] {
        let at = convert::to_offset(text, &pos, encoding);
        assert!(text.is_char_boundary(at));
        let back = convert::to_offset(text, &convert::to_position(text, at, encoding), encoding);
        assert_eq!(back, at);
        convert::to_editor(text, &pos, encoding);
    }
    let start = convert::word_start(text, usize::from(*offset));
    assert!(text.is_char_boundary(start));
    convert::strip_snippet(text);
});
