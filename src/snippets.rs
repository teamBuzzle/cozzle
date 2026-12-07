//! 편집 탭의 스니펫. 흔히 쓰는 스니펫 JSON 형식(`{"이름": {"prefix", "body", "description"}}`)을 읽는다.
//!
//! 내장 스니펫은 `src/snippets/<언어>.json`, 사용자 스니펫은 `~/.config/cozzle/snippets/<언어>.json`,
//! 프로젝트 스니펫은 `<워크스페이스>/.cozzle/snippets/<언어>.json`. 같은 접두어는 나중 것이 이긴다.

use std::ops::Range;
use std::path::Path;

use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub struct Snippet {
    pub prefix: String,
    pub body: String,
    pub description: String,
}

/// 펼친 글과 자리표시자. `stops`는 Tab으로 옮겨 갈 순서의 자리 묶음이고 마지막은 끝 자리($0)다.
/// 한 묶음은 같은 번호 자리들(첫째가 주 자리, 나머지는 함께 바뀌는 거울 자리)이다.
#[derive(Clone, Debug, PartialEq)]
pub struct Expansion {
    pub text: String,
    pub stops: Vec<Vec<Range<usize>>>,
}

fn builtin(name: &str) -> &'static str {
    match name {
        "c" => include_str!("snippets/c.json"),
        "cpp" => include_str!("snippets/cpp.json"),
        "csharp" => include_str!("snippets/csharp.json"),
        "css" => include_str!("snippets/css.json"),
        "go" => include_str!("snippets/go.json"),
        "html" => include_str!("snippets/html.json"),
        "java" => include_str!("snippets/java.json"),
        "javascript" => include_str!("snippets/javascript.json"),
        "json" => include_str!("snippets/json.json"),
        "kotlin" => include_str!("snippets/kotlin.json"),
        "markdown" => include_str!("snippets/markdown.json"),
        "php" => include_str!("snippets/php.json"),
        "python" => include_str!("snippets/python.json"),
        "react" => include_str!("snippets/react.json"),
        "ruby" => include_str!("snippets/ruby.json"),
        "rust" => include_str!("snippets/rust.json"),
        "scss" => include_str!("snippets/scss.json"),
        "shellscript" => include_str!("snippets/shellscript.json"),
        "sql" => include_str!("snippets/sql.json"),
        "swift" => include_str!("snippets/swift.json"),
        "typescript" => include_str!("snippets/typescript.json"),
        "yaml" => include_str!("snippets/yaml.json"),
        _ => "{}",
    }
}

/// 한 언어에 쓰는 스니펫. `names`는 내장·사용자 파일 이름(예: tsx는 javascript·typescript·react).
pub fn load(names: &[&str], project: Option<&Path>) -> Vec<Snippet> {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    let user = home.map(|h| h.join(".config/cozzle/snippets"));
    let project = project.map(|p| p.join(".cozzle/snippets"));
    let mut out: Vec<Snippet> = Vec::new();
    for name in names {
        let mut sources = vec![builtin(name).to_owned()];
        for dir in [&user, &project].into_iter().flatten() {
            if let Ok(text) = std::fs::read_to_string(dir.join(format!("{name}.json"))) {
                sources.push(text);
            }
        }
        for source in sources {
            for snippet in parse(&source) {
                out.retain(|s| s.prefix != snippet.prefix);
                out.push(snippet);
            }
        }
    }
    out
}

/// 스니펫 파일 하나를 읽는다. 줄 주석(`//`)과 끝 쉼표가 있는 파일도 받는다. 틀린 항목은 건너뛴다.
pub fn parse(source: &str) -> Vec<Snippet> {
    let cleaned: String = source
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let cleaned = cleaned.replace(",\n}", "\n}").replace(",\n  }", "\n  }");
    let Ok(Value::Object(map)) = serde_json::from_str::<Value>(&cleaned) else {
        return Vec::new();
    };
    let text = |v: &Value| match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(lines) => Some(
            lines
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        _ => None,
    };
    let mut out = Vec::new();
    for (name, entry) in map {
        let Some(body) = text(&entry["body"]) else {
            continue;
        };
        let description = entry["description"].as_str().unwrap_or(&name).to_owned();
        let prefixes: Vec<String> = match &entry["prefix"] {
            Value::String(p) => vec![p.clone()],
            Value::Array(ps) => ps
                .iter()
                .filter_map(|p| p.as_str().map(str::to_owned))
                .collect(),
            _ => Vec::new(),
        };
        for prefix in prefixes {
            out.push(Snippet {
                prefix,
                body: body.clone(),
                description: description.clone(),
            });
        }
    }
    out.sort_by(|a, b| a.prefix.cmp(&b.prefix));
    out
}

/// 스니펫 본문을 펼친다. `indent`는 지금 줄의 들여쓰기로 둘째 줄부터 붙이고,
/// 본문의 `\t`는 `tab`(들여쓰기 한 단계)으로 바꾼다. `file`은 `$TM_FILENAME` 같은 변수에 쓴다.
pub fn expand(body: &str, indent: &str, tab: &str, file: &Path) -> Expansion {
    let mut out = Parser {
        chars: body.chars().collect(),
        at: 0,
        text: String::new(),
        stops: Vec::new(),
        indent,
        tab,
        file,
        depth: 0,
        defaults: std::collections::HashMap::new(),
    };
    out.run(None);
    // 번호 순서로 묶고 $0은 맨 뒤. 묶음 안은 글 순서.
    let mut stops = out.stops;
    let has_final = stops.iter().any(|(n, _)| *n == 0);
    stops.sort_by_key(|(n, r)| (if *n == 0 { usize::MAX } else { *n }, r.start));
    let mut groups: Vec<Vec<Range<usize>>> = Vec::new();
    let mut last = None;
    for (n, range) in stops {
        if last == Some(n) {
            if let Some(group) = groups.last_mut() {
                group.push(range);
            }
        } else {
            groups.push(vec![range]);
            last = Some(n);
        }
    }
    if !has_final {
        let end = out.text.len();
        groups.push(std::iter::once(end..end).collect());
    }
    Expansion {
        text: out.text,
        stops: groups,
    }
}

struct Parser<'a> {
    chars: Vec<char>,
    at: usize,
    text: String,
    stops: Vec<(usize, Range<usize>)>,
    indent: &'a str,
    tab: &'a str,
    file: &'a Path,
    /// 자리표시자 중첩 깊이. 저장소에서 온 스니펫이 스택을 넘치게 하지 못하게 막는다.
    depth: usize,
    /// 번호별 기본값. 같은 번호가 다시 나오면(`$1`) 같은 글을 넣어 거울 자리로 쓴다.
    defaults: std::collections::HashMap<usize, String>,
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    /// `until`이 나오면 멈춘다(자리표시자 기본값 안).
    fn run(&mut self, until: Option<char>) {
        while let Some(c) = self.peek() {
            if Some(c) == until {
                return;
            }
            self.at += 1;
            match c {
                '\\' => {
                    if let Some(next) = self.peek() {
                        self.at += 1;
                        if !matches!(next, '$' | '}' | '\\' | ',' | '|') {
                            self.text.push('\\');
                        }
                        self.text.push(next);
                    }
                }
                '$' => self.dollar(),
                '\n' => {
                    self.text.push('\n');
                    self.text.push_str(self.indent);
                }
                '\t' => self.text.push_str(self.tab),
                c => self.text.push(c),
            }
        }
    }

    /// 자리표시자 기본값 안을 읽는다. 너무 깊으면 `}`까지 버린다.
    fn nested(&mut self) {
        if self.depth >= 32 {
            while self.peek().is_some_and(|c| c != '}') {
                self.at += 1;
            }
            return;
        }
        self.depth += 1;
        self.run(Some('}'));
        self.depth -= 1;
    }

    /// `$n` 자리. 같은 번호의 기본값이 있으면 그 글을 넣는다.
    fn mirror(&mut self, n: usize) {
        let start = self.text.len();
        if let Some(text) = self.defaults.get(&n) {
            self.text.push_str(&text.clone());
        }
        self.stops.push((n, start..self.text.len()));
    }

    fn number(&mut self) -> Option<usize> {
        let start = self.at;
        while self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.at += 1;
        }
        (self.at > start).then(|| {
            self.chars[start..self.at]
                .iter()
                .collect::<String>()
                .parse()
                .unwrap_or(0)
        })
    }

    fn name(&mut self) -> String {
        let start = self.at;
        while self
            .peek()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
        {
            self.at += 1;
        }
        self.chars[start..self.at].iter().collect()
    }

    fn dollar(&mut self) {
        if let Some(n) = self.number() {
            self.mirror(n);
            return;
        }
        if self.peek() != Some('{') {
            let name = self.name();
            if name.is_empty() {
                self.text.push('$');
            } else {
                let value = self.variable(&name).unwrap_or_default();
                self.text.push_str(&value);
            }
            return;
        }
        self.at += 1; // '{'
        let start = self.text.len();
        if let Some(n) = self.number() {
            match self.peek() {
                Some(':') => {
                    self.at += 1;
                    self.nested();
                }
                Some('|') => {
                    // 선택지는 첫째 것을 넣는다.
                    self.at += 1;
                    let mut first = String::new();
                    let mut done = false;
                    while let Some(c) = self.peek() {
                        self.at += 1;
                        match c {
                            '|' if self.peek() == Some('}') => break,
                            ',' => done = true,
                            '\\' => {
                                if let Some(next) = self.peek() {
                                    self.at += 1;
                                    if !done {
                                        first.push(next);
                                    }
                                }
                            }
                            c if !done => first.push(c),
                            _ => {}
                        }
                    }
                    self.text.push_str(&first);
                }
                _ => {}
            }
            if self.peek() == Some('}') {
                self.at += 1;
            }
            if start == self.text.len() && self.defaults.contains_key(&n) {
                // `${1}`처럼 비어 있으면 앞서 나온 같은 번호의 글을 넣는다.
                self.mirror(n);
            } else {
                let value = self.text[start..].to_owned();
                self.defaults.entry(n).or_insert(value);
                self.stops.push((n, start..self.text.len()));
            }
            return;
        }
        let name = self.name();
        match self.peek() {
            Some(':') => {
                self.at += 1;
                match self.variable(&name) {
                    Some(value) => {
                        // 값이 있으면 기본값은 버린다.
                        let mark = self.text.len();
                        self.nested();
                        self.text.truncate(mark);
                        self.stops.retain(|(_, r)| r.start < mark);
                        self.text.push_str(&value);
                    }
                    None => self.nested(),
                }
            }
            _ => {
                // 모르는 변환(`/…/…/`)은 건너뛴다.
                while self.peek().is_some_and(|c| c != '}') {
                    self.at += 1;
                }
                let value = self.variable(&name).unwrap_or_default();
                self.text.push_str(&value);
            }
        }
        if self.peek() == Some('}') {
            self.at += 1;
        }
    }

    /// 아는 변수의 값. 모르는 변수와 값이 비는 변수(선택한 글, 클립보드)는 None.
    fn variable(&self, name: &str) -> Option<String> {
        let file_name = || self.file.file_name()?.to_str().map(str::to_owned);
        match name {
            "TM_FILENAME" => file_name(),
            "TM_FILENAME_BASE" => {
                let name = file_name()?;
                Some(name.split('.').next().unwrap_or(&name).to_owned())
            }
            "TM_DIRECTORY" => self.file.parent()?.to_str().map(str::to_owned),
            "TM_FILEPATH" => self.file.to_str().map(str::to_owned),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exp(body: &str) -> Expansion {
        expand(body, "    ", "    ", Path::new("/a/hello.rs"))
    }

    #[test]
    fn expands_placeholders_in_order() {
        let e = exp("fn ${1:name}(${2}) {\n\t$0\n}");
        assert_eq!(e.text, "fn name() {\n        \n    }");
        assert_eq!(e.stops, vec![vec![3..7], vec![8..8], vec![20..20]]);
    }

    #[test]
    fn final_stop_defaults_to_end() {
        let e = exp("console.log($1);");
        assert_eq!(e.text, "console.log();");
        assert_eq!(e.stops, vec![vec![12..12], vec![14..14]]);
    }

    #[test]
    fn choices_variables_and_escapes() {
        let e = exp("${1|a,b|} \\$x $TM_FILENAME_BASE ${2:${TM_FILENAME}}");
        assert_eq!(e.text, "a $x hello hello.rs");
        assert_eq!(e.stops[0], vec![0..1]);
        assert_eq!(e.stops[1], vec![11..19]);
    }

    #[test]
    fn nested_placeholder_keeps_outer_text() {
        let e = exp("${1:foo ${2:bar}}");
        assert_eq!(e.text, "foo bar");
        assert_eq!(e.stops, vec![vec![0..7], vec![4..7], vec![7..7]]);
    }

    #[test]
    fn same_number_mirrors_the_first_default() {
        let e = exp("for (let ${1:i} = 0; $1 < n; ${1}++) {}");
        assert_eq!(e.text, "for (let i = 0; i < n; i++) {}");
        assert_eq!(e.stops[0], vec![9..10, 16..17, 23..24]);
    }

    #[test]
    fn deep_nesting_does_not_overflow() {
        let body = format!("{}x{}", "${1:".repeat(10_000), "}".repeat(10_000));
        assert!(exp(&body).text.len() < body.len());
    }

    #[test]
    fn parses_prefix_lists_and_comments() {
        let s = parse(
            "{\n// 주석\n\"Log\": {\"prefix\": [\"log\", \"cl\"], \"body\": [\"a\", \"b\"], \"description\": \"d\"},\n}",
        );
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].prefix, "cl");
        assert_eq!(s[1].body, "a\nb");
    }

    #[test]
    fn every_builtin_file_parses() {
        for name in [
            "c",
            "cpp",
            "csharp",
            "css",
            "go",
            "html",
            "java",
            "javascript",
            "json",
            "kotlin",
            "markdown",
            "php",
            "python",
            "react",
            "ruby",
            "rust",
            "scss",
            "shellscript",
            "sql",
            "swift",
            "typescript",
            "yaml",
        ] {
            let source = builtin(name);
            let count = serde_json::from_str::<Value>(source)
                .unwrap_or_else(|e| panic!("{name}: {e}"))
                .as_object()
                .map_or(0, |m| m.len());
            assert!(count > 0, "{name}");
            assert!(!parse(source).is_empty(), "{name}");
        }
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        /// Project snippets come from the repository: any body expands into stops inside the text.
        #[test]
        fn expansion_stops_stay_in_the_text(body in "[a가$:{}|,\\\\\n\t0-9A-Z_/]{0,40}") {
            let e = expand(&body, "  ", "\t", Path::new("/w/x.rs"));
            for range in e.stops.iter().flatten() {
                prop_assert!(e.text.get(range.clone()).is_some(), "{range:?} in {:?}", e.text);
            }
        }

        #[test]
        fn parse_never_panics(source in "[{}\\[\\]\":,a가/\n ]{0,60}") {
            parse(&source);
        }
    }
}
