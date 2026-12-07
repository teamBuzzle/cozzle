//! 위치·주소·스니펫 글을 서버 형식과 편집기 형식 사이에서 바꾼다.
//!
//! 편집기 위치(`Position`)의 열은 문자 수다. 서버 열은 협상한 인코딩
//! (UTF-32 = 문자 수, 아니면 UTF-16 단위)이다.

use std::path::Path;

use lsp_types::Position;

/// 서버가 쓰는 열 단위.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Encoding {
    Utf16,
    Utf32,
}

impl Encoding {
    pub fn from_capabilities(caps: Option<&serde_json::Value>) -> Self {
        match caps.and_then(|c| c["positionEncoding"].as_str()) {
            Some("utf-32") => Encoding::Utf32,
            _ => Encoding::Utf16,
        }
    }
}

/// `file://` 주소. 경로의 특수 문자는 퍼센트 인코딩한다.
pub fn file_uri(path: &Path) -> String {
    let mut out = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

/// 줄 `line`이 시작하는 바이트 위치. 줄이 모자라면 글 끝.
fn line_start(text: &str, line: usize) -> usize {
    if line == 0 {
        return 0;
    }
    text.match_indices('\n')
        .nth(line - 1)
        .map_or(text.len(), |(i, _)| i + 1)
}

/// 서버 위치 → 바이트 위치. 줄 끝을 넘는 열은 줄 끝으로 자른다.
pub fn to_offset(text: &str, pos: &Position, encoding: Encoding) -> usize {
    let start = line_start(text, pos.line as usize);
    let line = text[start..].split('\n').next().unwrap_or_default();
    let mut units = 0;
    for (i, ch) in line.char_indices() {
        if units >= pos.character as usize {
            return start + i;
        }
        units += match encoding {
            Encoding::Utf16 => ch.len_utf16(),
            Encoding::Utf32 => 1,
        };
    }
    start + line.len()
}

/// 바이트 위치 → 서버 위치.
pub fn to_position(text: &str, offset: usize, encoding: Encoding) -> Position {
    let offset = text.floor_char_boundary(offset.min(text.len()));
    let before = &text[..offset];
    let line = before.matches('\n').count();
    let column = &before[before.rfind('\n').map_or(0, |i| i + 1)..];
    let character = match encoding {
        Encoding::Utf16 => column.encode_utf16().count(),
        Encoding::Utf32 => column.chars().count(),
    };
    Position::new(line as u32, character as u32)
}

/// 서버 위치 → 편집기 위치(열은 문자 수).
pub fn to_editor(text: &str, pos: &Position, encoding: Encoding) -> Position {
    match encoding {
        Encoding::Utf32 => *pos,
        Encoding::Utf16 => to_position(text, to_offset(text, pos, encoding), Encoding::Utf32),
    }
}

pub fn is_word_char(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

/// 커서 앞 식별자가 시작하는 바이트 위치.
pub fn word_start(text: &str, offset: usize) -> usize {
    let offset = text.floor_char_boundary(offset.min(text.len()));
    text[..offset]
        .char_indices()
        .rev()
        .take_while(|(_, ch)| is_word_char(*ch))
        .last()
        .map_or(offset, |(i, _)| i)
}

/// 스니펫 문법(`$1`, `${1:이름}`, `${1|a,b|}`, `$0`)을 걷어 평문으로 바꾼다.
/// 자리표시자는 기본 글만 남긴다.
pub fn strip_snippet(snippet: &str) -> String {
    let mut out = String::new();
    let mut chars = snippet.chars().peekable();
    // `}`를 만나면 닫을 자리표시자가 몇 겹인지.
    let mut depth = 0usize;
    while let Some(ch) = chars.next() {
        match ch {
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push(next);
                }
            }
            '$' if chars.peek().is_some_and(|c| c.is_ascii_digit()) => {
                while chars.peek().is_some_and(|c| c.is_ascii_digit()) {
                    chars.next();
                }
            }
            '$' if chars.peek() == Some(&'{') => {
                chars.next();
                // 번호나 변수 이름을 건너뛴다.
                while chars
                    .peek()
                    .is_some_and(|c| c.is_alphanumeric() || *c == '_')
                {
                    chars.next();
                }
                match chars.next() {
                    Some(':') => depth += 1,
                    // 고르기 `${1|a,b|}`는 첫 항목만 남긴다.
                    Some('|') => {
                        let mut first = true;
                        for c in chars.by_ref() {
                            match c {
                                '|' => break,
                                ',' => first = false,
                                _ if first => out.push(c),
                                _ => {}
                            }
                        }
                        chars.next();
                    }
                    _ => {}
                }
            }
            '}' if depth > 0 => depth -= 1,
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_round_trip_in_both_encodings() {
        let text = "fn a() {}\nlet 가😀b = 1;\n";
        // 😀은 UTF-16 두 단위, 문자 하나.
        let b = text.find('b').unwrap();
        assert_eq!(to_position(text, b, Encoding::Utf16), Position::new(1, 7));
        assert_eq!(to_position(text, b, Encoding::Utf32), Position::new(1, 6));
        assert_eq!(to_offset(text, &Position::new(1, 7), Encoding::Utf16), b);
        assert_eq!(to_offset(text, &Position::new(1, 6), Encoding::Utf32), b);
        assert_eq!(
            to_editor(text, &Position::new(1, 7), Encoding::Utf16),
            Position::new(1, 6)
        );
        // 줄 끝을 넘으면 줄 끝, 줄이 모자라면 글 끝.
        assert_eq!(to_offset(text, &Position::new(0, 99), Encoding::Utf16), 9);
        assert_eq!(
            to_offset(text, &Position::new(9, 0), Encoding::Utf16),
            text.len()
        );
    }

    #[test]
    fn finds_word_start() {
        assert_eq!(word_start("console.lo", 10), 8);
        assert_eq!(word_start("a::", 3), 3);
        assert_eq!(word_start("한글abc", 9), 0);
    }

    #[test]
    fn strips_snippets() {
        assert_eq!(strip_snippet("push(${1:value})$0"), "push(value)");
        assert_eq!(strip_snippet("log($1)"), "log()");
        assert_eq!(strip_snippet("${1:a${2:b}}c"), "abc");
        assert_eq!(strip_snippet("${1|let,const|} x"), "let x");
        assert_eq!(strip_snippet(r"cost \$5 {}"), "cost $5 {}");
        assert_eq!(
            file_uri(Path::new("/a b/한.rs")),
            "file:///a%20b/%ED%95%9C.rs"
        );
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Positions from a language server can point anywhere; the offsets stay on boundaries.
        #[test]
        fn offsets_stay_on_boundaries(
            text in "[a가😀\n\r]{0,30}",
            line in 0u32..8,
            character in 0u32..40,
            offset in 0usize..120,
            utf16 in any::<bool>(),
        ) {
            let encoding = if utf16 { Encoding::Utf16 } else { Encoding::Utf32 };
            let at = to_offset(&text, &Position::new(line, character), encoding);
            prop_assert!(text.is_char_boundary(at));
            // A position made from an offset leads back to the same offset.
            let back = to_offset(&text, &to_position(&text, at, encoding), encoding);
            prop_assert_eq!(back, at);
            to_editor(&text, &Position::new(line, character), encoding);
            prop_assert!(text.is_char_boundary(word_start(&text, offset)));
        }

        #[test]
        fn strip_snippet_never_panics(snippet in "[a$:{}\\\\|,0-9가]{0,30}") {
            strip_snippet(&snippet);
        }
    }
}
