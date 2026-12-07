//! 언어 서버가 없거나 늦을 때의 기본 완성: 언어별 키워드·내장 함수와 열린 문서의 단어.

use std::collections::HashSet;

use lsp_types::CompletionItemKind as Kind;

/// (이름, 종류) 표. 종류는 키워드 또는 내장 함수·타입이다.
fn table(language: &str) -> (&'static [&'static str], &'static [&'static str]) {
    match language {
        "rust" => (
            &[
                "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else",
                "enum", "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match",
                "mod", "move", "mut", "pub", "ref", "return", "self", "Self", "static", "struct",
                "super", "trait", "true", "type", "unsafe", "use", "where", "while",
            ],
            &[
                "Option",
                "Some",
                "None",
                "Result",
                "Ok",
                "Err",
                "Vec",
                "String",
                "Box",
                "Rc",
                "Arc",
                "HashMap",
                "HashSet",
                "BTreeMap",
                "println!",
                "eprintln!",
                "format!",
                "vec!",
                "assert!",
                "assert_eq!",
                "panic!",
                "todo!",
                "dbg!",
                "write!",
                "unreachable!",
                "Default",
                "Clone",
                "Debug",
                "Iterator",
                "From",
                "Into",
            ],
        ),
        "typescript" | "typescriptreact" | "javascript" | "javascriptreact" => (
            &[
                "async",
                "await",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "default",
                "delete",
                "do",
                "else",
                "export",
                "extends",
                "false",
                "finally",
                "for",
                "from",
                "function",
                "if",
                "import",
                "in",
                "instanceof",
                "interface",
                "let",
                "new",
                "null",
                "of",
                "return",
                "static",
                "super",
                "switch",
                "this",
                "throw",
                "true",
                "try",
                "type",
                "typeof",
                "undefined",
                "var",
                "void",
                "while",
                "yield",
            ],
            &[
                "console",
                "log",
                "error",
                "warn",
                "Array",
                "Object",
                "String",
                "Number",
                "Boolean",
                "Promise",
                "Map",
                "Set",
                "JSON",
                "Math",
                "Date",
                "RegExp",
                "Error",
                "parseInt",
                "parseFloat",
                "setTimeout",
                "setInterval",
                "clearTimeout",
                "fetch",
                "document",
                "window",
                "length",
                "push",
                "map",
                "filter",
                "reduce",
                "forEach",
                "then",
                "includes",
                "keys",
                "values",
                "entries",
                "stringify",
                "parse",
            ],
        ),
        "python" => (
            &[
                "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class",
                "continue", "def", "del", "elif", "else", "except", "finally", "for", "from",
                "global", "if", "import", "in", "is", "lambda", "nonlocal", "not", "or", "pass",
                "raise", "return", "try", "while", "with", "yield", "self",
            ],
            &[
                "print",
                "len",
                "range",
                "enumerate",
                "zip",
                "map",
                "filter",
                "sorted",
                "list",
                "dict",
                "set",
                "tuple",
                "str",
                "int",
                "float",
                "bool",
                "open",
                "isinstance",
                "super",
                "min",
                "max",
                "sum",
                "abs",
                "any",
                "all",
                "input",
                "type",
                "getattr",
                "setattr",
                "hasattr",
                "append",
                "extend",
                "items",
                "keys",
                "values",
                "join",
                "split",
                "format",
                "strip",
            ],
        ),
        "go" => (
            &[
                "break",
                "case",
                "chan",
                "const",
                "continue",
                "default",
                "defer",
                "else",
                "fallthrough",
                "for",
                "func",
                "go",
                "goto",
                "if",
                "import",
                "interface",
                "map",
                "package",
                "range",
                "return",
                "select",
                "struct",
                "switch",
                "type",
                "var",
                "nil",
                "true",
                "false",
            ],
            &[
                "append", "cap", "close", "copy", "delete", "len", "make", "new", "panic", "print",
                "println", "recover", "string", "int", "int64", "float64", "bool", "byte", "rune",
                "error", "any", "fmt", "Println", "Printf", "Sprintf", "Errorf",
            ],
        ),
        "c" | "cpp" => (
            &[
                "auto",
                "break",
                "case",
                "char",
                "const",
                "continue",
                "default",
                "do",
                "double",
                "else",
                "enum",
                "extern",
                "float",
                "for",
                "goto",
                "if",
                "inline",
                "int",
                "long",
                "return",
                "short",
                "signed",
                "sizeof",
                "static",
                "struct",
                "switch",
                "typedef",
                "union",
                "unsigned",
                "void",
                "volatile",
                "while",
                "class",
                "namespace",
                "template",
                "typename",
                "public",
                "private",
                "protected",
                "virtual",
                "nullptr",
                "true",
                "false",
                "new",
                "delete",
                "this",
                "using",
                "#include",
                "#define",
                "#ifdef",
                "#ifndef",
                "#endif",
            ],
            &[
                "printf",
                "scanf",
                "malloc",
                "calloc",
                "realloc",
                "free",
                "memcpy",
                "memset",
                "strlen",
                "strcmp",
                "strcpy",
                "fopen",
                "fclose",
                "size_t",
                "NULL",
                "std",
                "cout",
                "endl",
                "string",
                "vector",
                "map",
                "unique_ptr",
                "shared_ptr",
                "make_unique",
                "make_shared",
                "move",
            ],
        ),
        "java" | "kotlin" => (
            &[
                "abstract",
                "break",
                "case",
                "catch",
                "class",
                "continue",
                "do",
                "else",
                "enum",
                "extends",
                "final",
                "finally",
                "for",
                "if",
                "implements",
                "import",
                "interface",
                "new",
                "null",
                "package",
                "private",
                "protected",
                "public",
                "return",
                "static",
                "super",
                "switch",
                "this",
                "throw",
                "try",
                "void",
                "while",
                "true",
                "false",
                "fun",
                "val",
                "var",
                "when",
                "object",
                "is",
                "in",
                "override",
            ],
            &[
                "String",
                "Integer",
                "List",
                "Map",
                "ArrayList",
                "HashMap",
                "System",
                "out",
                "println",
                "print",
                "Override",
                "listOf",
                "mapOf",
                "mutableListOf",
                "setOf",
            ],
        ),
        "php" => (
            &[
                "abstract",
                "array",
                "as",
                "break",
                "case",
                "catch",
                "class",
                "const",
                "continue",
                "default",
                "do",
                "echo",
                "else",
                "elseif",
                "extends",
                "false",
                "final",
                "foreach",
                "for",
                "function",
                "if",
                "implements",
                "interface",
                "namespace",
                "new",
                "null",
                "private",
                "protected",
                "public",
                "return",
                "static",
                "switch",
                "throw",
                "true",
                "try",
                "use",
                "while",
            ],
            &[
                "count",
                "isset",
                "unset",
                "empty",
                "strlen",
                "str_replace",
                "explode",
                "implode",
                "array_map",
                "array_filter",
                "array_keys",
                "in_array",
                "json_encode",
                "json_decode",
                "var_dump",
                "print_r",
                "sprintf",
            ],
        ),
        "shellscript" => (
            &[
                "if", "then", "else", "elif", "fi", "for", "while", "do", "done", "case", "esac",
                "function", "in", "return", "local", "export", "readonly",
            ],
            &[
                "echo", "printf", "cd", "ls", "grep", "sed", "awk", "cat", "test", "read", "exit",
                "source", "set", "shift", "trap",
            ],
        ),
        "css" | "scss" | "less" => (
            &["!important", "@media", "@import", "@keyframes", "@supports"],
            &[
                "display",
                "flex",
                "grid",
                "position",
                "absolute",
                "relative",
                "margin",
                "padding",
                "color",
                "background",
                "border",
                "width",
                "height",
                "font-size",
                "font-weight",
                "align-items",
                "justify-content",
                "gap",
                "none",
                "auto",
            ],
        ),
        "html" => (
            &[],
            &[
                "div", "span", "a", "p", "img", "ul", "li", "button", "input", "form", "label",
                "section", "header", "footer", "main", "nav", "script", "style", "link", "class",
                "href", "src", "id",
            ],
        ),
        "json" | "jsonc" => (&["true", "false", "null"], &[]),
        "yaml" => (&["true", "false", "null"], &[]),
        "toml" => (&["true", "false"], &[]),
        _ => (&[], &[]),
    }
}

/// 기본 완성 후보 하나. 고르기 규칙은 provider가 정한다.
#[derive(Debug, PartialEq)]
pub struct Candidate {
    pub label: String,
    pub kind: Kind,
}

fn matches(label: &str, query: &str) -> bool {
    super::provider::fuzzy_score(label, query).is_some()
}

/// The most text word completion scans in one document.
pub const WORD_SCAN_BYTES: usize = 256 * 1024;

/// At most `WORD_SCAN_BYTES` of `text` centered on `offset`.
pub fn around(text: &str, offset: usize) -> &str {
    let start = text.floor_char_boundary(offset.saturating_sub(WORD_SCAN_BYTES / 2));
    let end = text.ceil_char_boundary((start + WORD_SCAN_BYTES).min(text.len()));
    &text[start..end]
}

/// 키워드·내장 이름과 `docs`(지금 문서가 맨 앞)의 단어 중 `query`에 맞는 것.
/// 커서에서 치고 있는 단어 자체(`query`와 같은 단어)는 뺀다.
pub fn candidates<'a>(
    language: &str,
    query: &str,
    docs: impl IntoIterator<Item = &'a str>,
) -> Vec<Candidate> {
    let (keywords, builtins) = table(language);
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut add = |label: &str, kind| {
        if label != query && matches(label, query) && seen.insert(label.to_owned()) {
            out.push(Candidate {
                label: label.to_owned(),
                kind,
            });
        }
    };
    for k in keywords {
        add(k, Kind::KEYWORD);
    }
    for b in builtins {
        add(b, Kind::FUNCTION);
    }
    for doc in docs {
        for word in doc
            .split(|c: char| !super::convert::is_word_char(c))
            .filter(|w| w.chars().count() >= 3 && !w.starts_with(|c: char| c.is_ascii_digit()))
        {
            add(word, Kind::TEXT);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_only_around_the_cursor_in_big_text() {
        let text = "é".repeat(WORD_SCAN_BYTES);
        let near = around(&text, text.len() - 1);
        assert!(near.len() <= WORD_SCAN_BYTES + 1 && near.len() >= WORD_SCAN_BYTES / 2);
        assert_eq!(around("abc", 1), "abc");
    }

    #[test]
    fn every_language_id_gets_its_own_keywords() {
        let has = |language: &str, label: &str, kind: Kind| {
            candidates(language, &label[..2], [])
                .iter()
                .any(|c| c.label == label && c.kind == kind)
        };
        for (language, keyword, builtin) in [
            ("typescript", "function", "console"),
            ("typescriptreact", "interface", "Promise"),
            ("javascript", "const", "setTimeout"),
            ("javascriptreact", "yield", "forEach"),
            ("go", "func", "append"),
            ("c", "typedef", "malloc"),
            ("cpp", "nullptr", "unique_ptr"),
            ("java", "implements", "ArrayList"),
            ("kotlin", "fun", "listOf"),
            ("php", "foreach", "isset"),
            ("shellscript", "esac", "echo"),
            ("css", "@media", "display"),
            ("scss", "@import", "padding"),
            ("less", "@keyframes", "justify-content"),
        ] {
            assert!(has(language, keyword, Kind::KEYWORD), "{language}: {keyword}");
            assert!(has(language, builtin, Kind::FUNCTION), "{language}: {builtin}");
        }
        assert!(has("html", "button", Kind::FUNCTION));
        for language in ["json", "jsonc", "yaml", "toml"] {
            assert!(has(language, "true", Kind::KEYWORD), "{language}");
        }
        assert!(!has("toml", "null", Kind::KEYWORD));
        // A language with no table offers only words from open documents.
        let plain = candidates("plaintext", "ret", ["return retry"]);
        assert!(plain.iter().all(|c| c.kind == Kind::TEXT));
        assert_eq!(plain.len(), 2);
    }

    #[test]
    fn skips_short_words_numbers_and_duplicates() {
        let got = candidates("plaintext", "", ["ab abc 123abc abc abcd"]);
        let labels: Vec<&str> = got.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["abc", "abcd"]);
    }

    #[test]
    fn mixes_keywords_builtins_and_words() {
        let doc = "let counter = 1; fn compute_total() {} con";
        let got = candidates("rust", "con", [doc, "const_value other"]);
        let labels: Vec<&str> = got.iter().map(|c| c.label.as_str()).collect();
        assert!(labels.contains(&"const"));
        assert!(labels.contains(&"continue"));
        assert!(labels.contains(&"counter"));
        assert!(labels.contains(&"const_value"));
        // 치고 있는 단어와 맞지 않는 단어, 치는 중인 단어 자체는 없다.
        assert!(!labels.contains(&"con") && !labels.contains(&"other"));
        assert_eq!(got[0].kind, Kind::KEYWORD);
        let py = candidates("python", "pri", []);
        assert!(
            py.iter()
                .any(|c| c.label == "print" && c.kind == Kind::FUNCTION)
        );
    }
}
