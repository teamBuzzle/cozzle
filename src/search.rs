//! 우측 검색 패널의 파일 찾기·바꾸기. 화면과 떨어진 부분만 둔다:
//! 검색식 만들기, 포함·제외 glob, .gitignore를 따르는 파일 걷기, 줄 단위 찾기, 안전한 바꾸기.
//! git 저장소가 아니거나 저장소 여럿이 든 워크스페이스에서도 똑같이 돌도록 직접 걷는다.

use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use ignore::overrides::{Override, OverrideBuilder};
use regex::{Regex, RegexBuilder};

use crate::file_ops;

/// 찾은 곳을 이만큼만 모은다. 넘으면 "처음 N개" 표시를 한다.
pub const MAX_MATCHES: usize = 20_000;
/// 이보다 큰 파일은 건너뛴다. 대개 만들어진 묶음이나 자료 파일이다.
const MAX_FILE: u64 = 16 << 20;
/// 앞쪽 이만큼에 NUL이 있으면 바이너리로 본다.
const BINARY_PROBE: usize = 8 << 10;
/// 결과 줄에 보이는 맞은 곳 앞뒤 글자 수.
const BEFORE: usize = 40;
const AFTER: usize = 160;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub text: String,
    /// 대소문자 구분.
    pub case: bool,
    /// 낱말 단위.
    pub word: bool,
    /// 정규식.
    pub regex: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub query: Query,
    /// 쉼표로 가른 포함 glob. `!`로 시작하면 제외.
    pub include: String,
    /// 쉼표로 가른 제외 glob.
    pub exclude: String,
    /// .gitignore로 무시된 파일과 숨은 파일도 찾는다.
    pub ignored: bool,
}

/// 한 줄 안의 맞은 곳 하나.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// 1부터 센 줄 번호.
    pub line: usize,
    /// 줄 안의 바이트 위치(줄 끝 `\r`은 뺀 줄 기준).
    pub start: usize,
    pub end: usize,
    /// 화면에 보일 앞·맞은·뒤 글.
    pub before: String,
    pub matched: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileHits {
    /// 워크스페이스 기준 `/` 경로.
    pub path: String,
    pub hits: Vec<Hit>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub files: Vec<FileHits>,
    pub total: usize,
    /// `MAX_MATCHES`에서 멈췄다.
    pub capped: bool,
}

/// 검색어와 단추 상태로 정규식을 만든다. 글자 그대로 찾기도 같은 엔진을 써서
/// 결과 강조·바꾸기가 찾은 곳과 어긋나지 않게 한다.
pub fn build_regex(query: &Query) -> Result<Regex, String> {
    let body = if query.regex {
        query.text.clone()
    } else {
        regex::escape(&query.text)
    };
    let body = if query.word {
        format!(r"\b(?:{body})\b")
    } else {
        body
    };
    RegexBuilder::new(&body)
        .case_insensitive(!query.case)
        .build()
        .map_err(|e| {
            // 정규식 오류는 여러 줄(식·캐럿·설명)이라 마지막 설명 줄만 보인다.
            let text = e.to_string();
            let last = text.lines().rev().find(|l| !l.trim().is_empty());
            last.unwrap_or(&text)
                .trim()
                .trim_start_matches("error: ")
                .to_owned()
        })
}

/// 포함·제외 칸을 .gitignore 형식 줄로 바꾼다. 포함은 그대로, 제외는 `!`를 붙인다.
/// 폴더 이름만 적어도 그 안의 파일이 걸리도록 `이름/**`도 함께 넣는다.
pub fn glob_lines(include: &str, exclude: &str) -> Vec<String> {
    fn entries(field: &str) -> impl Iterator<Item = &str> {
        field.split(',').map(str::trim).filter(|e| !e.is_empty())
    }
    fn clean(entry: &str) -> &str {
        let entry = entry.strip_prefix("./").unwrap_or(entry);
        entry.trim_end_matches('/')
    }
    let mut lines = Vec::new();
    let mut push = |entry: &str, exclude: bool| {
        let entry = clean(entry);
        if entry.is_empty() {
            return;
        }
        let bang = if exclude { "!" } else { "" };
        lines.push(format!("{bang}{entry}"));
        if !entry.ends_with("**") {
            lines.push(format!("{bang}{entry}/**"));
        }
    };
    for entry in entries(include) {
        match entry.strip_prefix('!') {
            Some(rest) => push(rest, true),
            None => push(entry, false),
        }
    }
    for entry in entries(exclude) {
        push(entry.trim_start_matches('!'), true);
    }
    lines
}

fn overrides(root: &Path, include: &str, exclude: &str) -> Result<Override, String> {
    let mut builder = OverrideBuilder::new(root);
    for line in glob_lines(include, exclude) {
        builder.add(&line).map_err(|e| e.to_string())?;
    }
    builder.build().map_err(|e| e.to_string())
}

/// 워크스페이스 기준 `/` 경로.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

/// 워크스페이스를 걸으며 찾는다. 추적하지 않는 새 파일도 찾고, 무시된 파일은
/// `ignored`일 때만 본다. `cancelled`가 참이 되면 그 자리에서 멈춘다.
pub fn search(
    root: &Path,
    options: &Options,
    cancelled: impl Fn() -> bool,
) -> Result<Found, String> {
    let regex = build_regex(&options.query)?;
    let globs = overrides(root, &options.include, &options.exclude)?;
    if let Some(target) = crate::remote::locate(root) {
        let output = crate::remote_fs::run(&target, &remote_script(&target.path, options), None)?;
        if output.status.code() == Some(3) {
            return Err(crate::i18n::tr("ws.io.not_found").into());
        }
        return Ok(remote_found(&output.stdout, &regex, &globs));
    }
    let mut walk = WalkBuilder::new(root);
    walk.overrides(globs)
        .sort_by_file_name(|a, b| a.cmp(b))
        // git 저장소가 아니어도 .gitignore를 따른다.
        .require_git(false)
        // .github 같은 숨은 파일도 찾는다. .git 폴더만 뺀다.
        .hidden(false)
        .filter_entry(|entry| entry.file_name() != ".git");
    if options.ignored {
        walk.git_ignore(false)
            .git_global(false)
            .git_exclude(false)
            .ignore(false)
            .parents(false);
    }
    let mut found = Found::default();
    for entry in walk.build() {
        if cancelled() {
            break;
        }
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Some(path) = relative(root, entry.path()) else {
            continue;
        };
        let Some(text) = read_searchable(entry.path()) else {
            continue;
        };
        let room = MAX_MATCHES - found.total;
        let hits = find_in_text(&text, &regex, room);
        if hits.is_empty() {
            continue;
        }
        found.total += hits.len();
        found.files.push(FileHits { path, hits });
        if found.total >= MAX_MATCHES {
            found.capped = true;
            break;
        }
    }
    Ok(found)
}

/// The search on a server: `rg` when it is there (same regex syntax and ignore rules as here), else
/// `grep -r`. It only finds the lines; `remote_found` matches them again here so highlights and
/// replacements agree with a local search.
fn remote_script(dir: &str, options: &Options) -> String {
    use crate::sessions::shell_quote as q;
    let query = &options.query;
    let mut rg = String::from(
        "rg --no-config --null --line-number --no-heading --with-filename --color never \
         --no-messages --sort path --hidden --max-filesize 16M -g '!.git'",
    );
    let mut grep = String::from("grep -rnI --null --exclude-dir=.git");
    if options.ignored {
        rg.push_str(" --no-ignore");
    }
    let case = if query.case { " -s" } else { " -i" };
    rg.push_str(case);
    if !query.case {
        grep.push_str(" -i");
    }
    let kind = if query.regex { " -E" } else { " -F" };
    if !query.regex {
        rg.push_str(" -F");
    }
    grep.push_str(kind);
    if query.word {
        rg.push_str(" -w");
        grep.push_str(" -w");
    }
    for line in glob_lines(&options.include, &options.exclude) {
        rg.push_str(" -g ");
        rg.push_str(&q(&line));
    }
    let pattern = format!(" -e {} -- .", q(&query.text));
    format!(
        "cd -- {} || exit 3; if command -v rg >/dev/null 2>&1; then {rg}{pattern}; else {grep}{pattern}; fi \
         2>/dev/null | head -n {MAX_MATCHES}",
        crate::remote::sh_path(dir)
    )
}

/// Turns `path\0line:text\n` records into hits. Paths that are not plain relative paths inside the
/// folder are dropped, and the include and exclude globs apply here too (`grep` has none).
fn remote_found(out: &[u8], regex: &Regex, globs: &Override) -> Found {
    let text = String::from_utf8_lossy(out);
    let mut found = Found::default();
    let mut rest: &str = &text;
    while let Some((path, after)) = rest.split_once('\0') {
        let (record, next) = after.split_once('\n').unwrap_or((after, ""));
        rest = next;
        let path = path.strip_prefix("./").unwrap_or(path);
        let plain = !path.is_empty()
            && Path::new(path)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)));
        let Some((line, body)) = record.split_once(':') else {
            continue;
        };
        let Ok(line) = line.parse::<usize>() else {
            continue;
        };
        if !plain || globs.matched(path, false).is_ignore() {
            continue;
        }
        let room = MAX_MATCHES - found.total;
        let mut hits = find_in_text(body.trim_end_matches('\r'), regex, room);
        if hits.is_empty() {
            continue;
        }
        for hit in &mut hits {
            hit.line = line;
        }
        found.total += hits.len();
        match found.files.last_mut() {
            Some(last) if last.path == path => last.hits.extend(hits),
            _ => found.files.push(FileHits {
                path: path.to_owned(),
                hits,
            }),
        }
        if found.total >= MAX_MATCHES {
            found.capped = true;
            break;
        }
    }
    found
}

/// 찾을 만한 글 파일이면 그 글. 너무 크거나 바이너리면 `None`.
fn read_searchable(path: &Path) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > MAX_FILE {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if is_binary(&bytes) {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn is_binary(bytes: &[u8]) -> bool {
    bytes[..bytes.len().min(BINARY_PROBE)].contains(&0)
}

/// 줄 끝(`\r\n`·`\n`)을 떼어 본문과 나눈다.
fn split_ending(piece: &str) -> (&str, &str) {
    if let Some(body) = piece.strip_suffix("\r\n") {
        (body, "\r\n")
    } else if let Some(body) = piece.strip_suffix('\n') {
        (body, "\n")
    } else {
        (piece, "")
    }
}

/// 줄마다 찾는다. 빈 맞음(`a*` 같은 식)은 셀 수 없어 뺀다.
pub fn find_in_text(text: &str, regex: &Regex, limit: usize) -> Vec<Hit> {
    let mut hits = Vec::new();
    for (index, piece) in text.split_inclusive('\n').enumerate() {
        let (body, _) = split_ending(piece);
        for m in regex.find_iter(body) {
            if m.is_empty() {
                continue;
            }
            if hits.len() >= limit {
                return hits;
            }
            hits.push(preview(body, index + 1, m.start(), m.end()));
        }
    }
    hits
}

fn preview(body: &str, line: usize, start: usize, end: usize) -> Hit {
    let head = &body[..start];
    let skip = head.chars().count().saturating_sub(BEFORE);
    let before: String = head.chars().skip(skip).collect();
    let before = if skip > 0 {
        format!("…{before}")
    } else {
        before.trim_start().to_owned()
    };
    Hit {
        line,
        start,
        end,
        before,
        matched: body[start..end].chars().take(AFTER).collect(),
        after: body[end..].chars().take(AFTER).collect(),
    }
}

/// 바꿀 자리.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// 파일 안의 모든 맞은 곳.
    All,
    /// 줄과 그 줄 안 시작 바이트로 고른 하나.
    One { line: usize, start: usize },
}

/// 줄마다 바꾼다. 줄 끝은 손대지 않아 `\r\n`·`\n`이 그대로 남는다.
/// 정규식이면 `$1` 같은 묶음을 채우고, 아니면 바꿀 글을 그대로 넣는다.
pub fn replace_text(
    text: &str,
    regex: &Regex,
    with: &str,
    expand: bool,
    target: Target,
) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut count = 0;
    for (index, piece) in text.split_inclusive('\n').enumerate() {
        let only = match target {
            Target::All => None,
            Target::One { line, start } if line == index + 1 => Some(start),
            Target::One { .. } => {
                out.push_str(piece);
                continue;
            }
        };
        let (body, ending) = split_ending(piece);
        let mut last = 0;
        for caps in regex.captures_iter(body) {
            let Some(m) = caps.get(0) else { continue };
            if m.is_empty() || only.is_some_and(|s| s != m.start()) {
                continue;
            }
            out.push_str(&body[last..m.start()]);
            if expand {
                caps.expand(with, &mut out);
            } else {
                out.push_str(with);
            }
            last = m.end();
            count += 1;
        }
        out.push_str(&body[last..]);
        out.push_str(ending);
    }
    (out, count)
}

/// Replaces in one file of the workspace and gives the number of matches. Never writes outside the root, also not
/// through a link, nor a binary file or one that is not UTF-8. It writes a temporary file in the same folder and
/// swaps it in, so a failure leaves the original. `allowed`: only while the file holds what has this `content_id`.
/// It is read once, for that and for the new text.
pub fn replace_file(
    root: &Path,
    rel: &str,
    regex: &Regex,
    with: &str,
    expand: bool,
    target: Target,
    allowed: Option<&str>,
) -> Result<usize, String> {
    let check = |bytes: &[u8]| {
        use sha2::Digest as _;
        let id = || file_ops::hex(&file_ops::file_digest(&sha2::Sha256::digest(bytes)));
        if allowed.is_none_or(|allowed| allowed == id()) { Ok(()) } else { Err(file_ops::CHANGED.to_owned()) }
    };
    if crate::remote::locate(root).is_some() {
        // `locate` refuses `..`; the write resolves links on the server and refuses one that leaves the root.
        let file = root.join(rel);
        let (text, _) = crate::remote_fs::read_text(&file)?;
        check(text.as_bytes())?;
        let (next, count) = replace_text(&text, regex, with, expand, target);
        if count > 0 {
            crate::remote_fs::write(root, &file, next.as_bytes()).map_err(|(reason, _)| reason)?;
        }
        return Ok(count);
    }
    let file = inside(root, rel)?;
    let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
    check(&bytes)?;
    if is_binary(&bytes) {
        return Err(crate::i18n::tr("app.search.binary").into());
    }
    let text = String::from_utf8(bytes).map_err(|_| crate::i18n::tr("app.search.binary"))?;
    let (next, count) = replace_text(&text, regex, with, expand, target);
    if count == 0 {
        return Ok(0);
    }
    write_atomic(&file, &next)?;
    Ok(count)
}

/// 파일을 통째로 바꿔 쓴다. 같은 폴더의 새 임시 파일에 쓰고 권한을 옮긴 뒤 이름을 바꿔, 중간에 끊겨도 반쯤 쓴 파일이 남지 않는다.
pub fn write_atomic(file: &Path, text: &str) -> Result<(), String> {
    let name = file
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    // 미리 놓인 같은 이름(링크 포함)을 따라 쓰지 않게 새 파일로만 만든다(create_new = O_EXCL).
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let temp = file.with_file_name(format!(
        ".{name}.{}-{nonce}.cozzle-replace",
        std::process::id()
    ));
    let written = std::fs::metadata(file).and_then(|meta| {
        let mut out = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        std::io::Write::write_all(&mut out, text.as_bytes())?;
        out.set_permissions(meta.permissions())?;
        out.sync_all()?;
        std::fs::rename(&temp, file)
    });
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(error.to_string());
    }
    Ok(())
}

/// 루트 안의 실제 파일 경로. 밖으로 나가면 오류.
pub fn inside(root: &Path, rel: &str) -> Result<PathBuf, String> {
    let outside = || crate::i18n::tr("app.files.outside").to_owned();
    let root = dunce::canonicalize(root).map_err(|e| e.to_string())?;
    let file = dunce::canonicalize(root.join(rel)).map_err(|e| e.to_string())?;
    if file.starts_with(&root) && file != root && file.is_file() {
        Ok(file)
    } else {
        Err(outside())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(text: &str, case: bool, word: bool, regex: bool) -> Query {
        Query {
            text: text.into(),
            case,
            word,
            regex,
        }
    }

    fn matches(q: &Query, text: &str) -> Vec<String> {
        let re = build_regex(q).unwrap();
        find_in_text(text, &re, usize::MAX)
            .into_iter()
            .map(|h| h.matched)
            .collect()
    }

    #[test]
    fn query_follows_case_word_and_regex_buttons() {
        let text = "Foo foo food a.b axb";
        assert_eq!(matches(&query("foo", false, false, false), text).len(), 3);
        assert_eq!(
            matches(&query("foo", true, false, false), text),
            ["foo", "foo"]
        );
        assert_eq!(
            matches(&query("foo", false, true, false), text),
            ["Foo", "foo"]
        );
        // 글자 그대로면 `.`은 점 하나다.
        assert_eq!(matches(&query("a.b", false, false, false), text), ["a.b"]);
        assert_eq!(
            matches(&query("a.b", false, false, true), text),
            ["a.b", "axb"]
        );
        assert_eq!(
            matches(&query("fo+d?", true, true, true), text),
            ["foo", "food"]
        );
    }

    #[test]
    fn invalid_regex_gives_one_line_error() {
        let error = build_regex(&query("a(b", false, false, true)).unwrap_err();
        assert!(!error.is_empty() && !error.contains('\n'), "{error}");
        // 글자 그대로 찾기는 어떤 글자도 오류가 아니다.
        assert!(build_regex(&query("a(b", false, false, false)).is_ok());
    }

    #[test]
    fn hits_carry_line_column_and_context() {
        let re = build_regex(&query("bar", false, false, false)).unwrap();
        let hits = find_in_text("x\r\n    foo bar baz\nbar", &re, usize::MAX);
        assert_eq!(hits.len(), 2);
        assert_eq!((hits[0].line, hits[0].start, hits[0].end), (2, 8, 11));
        assert_eq!(
            (hits[0].before.as_str(), hits[0].after.as_str()),
            ("foo ", " baz")
        );
        assert_eq!(hits[1].line, 3);
        assert_eq!(find_in_text("bar bar bar", &re, 2).len(), 2);
    }

    #[test]
    fn globs_parse_include_and_exclude() {
        assert_eq!(
            glob_lines(" src/**/*.rs, !*.min.js ,", "target/, ./docs"),
            [
                "src/**/*.rs",
                "src/**/*.rs/**",
                "!*.min.js",
                "!*.min.js/**",
                "!target",
                "!target/**",
                "!docs",
                "!docs/**",
            ]
        );
        assert!(glob_lines("", " , ").is_empty());
        let root = Path::new("/w");
        let o = overrides(root, "src/**/*.rs, !*.min.js", "gen").unwrap();
        assert!(o.matched("/w/src/a/b.rs", false).is_whitelist());
        assert!(o.matched("/w/src/x.min.js", false).is_ignore());
        assert!(o.matched("/w/README.md", false).is_ignore());
        // 제외한 폴더는 걷기에서 통째로 빠진다.
        assert!(o.matched("/w/src/gen", true).is_ignore());
        // 폴더 이름만 적어도 그 안의 파일이 걸린다.
        let o = overrides(root, "docs", "").unwrap();
        assert!(o.matched("/w/docs/a/b.md", false).is_whitelist());
    }

    #[test]
    fn replace_keeps_line_endings_and_expands_groups() {
        let re = build_regex(&query("foo", false, false, false)).unwrap();
        let (out, n) = replace_text("foo a\r\nb foo\nfoo", &re, "$x", false, Target::All);
        assert_eq!((out.as_str(), n), ("$x a\r\nb $x\n$x", 3));
        let (out, n) = replace_text(
            "foo foo\r\nfoo\r\n",
            &re,
            "z",
            false,
            Target::One { line: 1, start: 4 },
        );
        assert_eq!((out.as_str(), n), ("foo z\r\nfoo\r\n", 1));
        let re = build_regex(&query(r"(\w+)=(\w+)", true, false, true)).unwrap();
        let (out, _) = replace_text("a=b\r\n", &re, "$2=$1", true, Target::All);
        assert_eq!(out, "b=a\r\n");
        // `\s`가 줄 끝을 먹지 않는다.
        let re = build_regex(&query(r"\s+", true, false, true)).unwrap();
        let (out, _) = replace_text("a b\r\nc\n", &re, "", true, Target::All);
        assert_eq!(out, "ab\r\nc\n");
    }

    #[test]
    fn replace_file_starts_from_what_was_allowed() {
        let root = std::env::temp_dir().join(format!("cozzle-search-allowed-{}", std::process::id()));
        std::fs::create_dir_all(&root).expect("makes");
        let file = root.join("a.txt");
        let write = |text: &str| std::fs::write(&file, text).expect("writes");
        let text = || std::fs::read_to_string(&file).expect("reads");
        write("one\n");
        let id = file_ops::hex(&file_ops::digest(&file, None).expect("reads"));
        let re = build_regex(&query("one", true, false, false)).expect("a word");
        let run = || replace_file(&root, "a.txt", &re, "two", false, Target::All, Some(&id));
        write("one more\n");
        assert_eq!((run(), text().as_str()), (Err(file_ops::CHANGED.to_owned()), "one more\n"));
        write("one\n");
        assert_eq!((run(), text().as_str()), (Ok(1), "two\n"));
        std::fs::remove_dir_all(root).expect("removes");
    }

    #[test]
    fn replace_file_writes_inside_root_only() {
        let base = std::env::temp_dir().join(format!("cozzle-search-{}", std::process::id()));
        let root = base.join("ws");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.txt"), "one\r\ntwo one\r\n").unwrap();
        std::fs::write(root.join("bin.dat"), b"one\0one").unwrap();
        std::fs::write(base.join("out.txt"), "one").unwrap();
        let re = build_regex(&query("one", true, false, false)).unwrap();
        let n = replace_file(&root, "src/a.txt", &re, "1", false, Target::All, None).unwrap();
        assert_eq!(n, 2);
        assert_eq!(
            std::fs::read_to_string(root.join("src/a.txt")).unwrap(),
            "1\r\ntwo 1\r\n"
        );
        assert!(replace_file(&root, "bin.dat", &re, "1", false, Target::All, None).is_err());
        assert!(replace_file(&root, "../out.txt", &re, "1", false, Target::All, None).is_err());
        assert_eq!(
            std::fs::read_to_string(base.join("out.txt")).unwrap(),
            "one"
        );

        // 걷기: .gitignore를 따르고, 무시 파일 단추를 켜면 함께 찾는다. 바이너리는 뺀다.
        std::fs::write(root.join(".gitignore"), "skip/\n").unwrap();
        std::fs::create_dir_all(root.join("skip")).unwrap();
        std::fs::write(root.join("skip/b.txt"), "two").unwrap();
        let mut options = Options {
            query: query("two", true, false, false),
            ..Options::default()
        };
        let found = search(&root, &options, || false).unwrap();
        let paths: Vec<&str> = found.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["src/a.txt"]);
        options.ignored = true;
        let found = search(&root, &options, || false).unwrap();
        assert_eq!(found.files.len(), 2);
        options.include = "skip".into();
        let found = search(&root, &options, || false).unwrap();
        assert_eq!(found.files[0].path, "skip/b.txt");
        assert_eq!(found.files.len(), 1);
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn remote_search_with_rg_or_grep_finds_hostile_names() {
        let root = std::env::temp_dir().join(format!("cozzle-rsearch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a dir")).unwrap();
        std::fs::write(root.join("a dir/it's $(x).txt"), "one\nTwo one\n").unwrap();
        std::fs::write(root.join("-n.md"), "one: colon\n").unwrap();
        std::fs::write(root.join("bin.dat"), b"one\0one").unwrap();
        let options = Options {
            query: query("one", false, false, false),
            include: String::new(),
            exclude: "*.md".into(),
            ignored: false,
        };
        let regex = build_regex(&options.query).unwrap();
        let globs = overrides(&root, &options.include, &options.exclude).unwrap();
        let script = remote_script(root.to_str().unwrap(), &options);
        // The second PATH has no `rg`, so the script falls back to `grep`.
        for path in [std::env::var("PATH").unwrap(), "/usr/bin:/bin".to_owned()] {
            let out = std::process::Command::new("sh")
                .args(["-c", &script])
                .env("PATH", &path)
                .output()
                .unwrap();
            let found = remote_found(&out.stdout, &regex, &globs);
            assert_eq!(found.files.len(), 1, "{path}");
            assert_eq!(found.files[0].path, "a dir/it's $(x).txt");
            let lines: Vec<usize> = found.files[0].hits.iter().map(|h| h.line).collect();
            assert_eq!(lines, [1, 2]);
            assert_eq!(found.files[0].hits[1].matched, "one");
            assert_eq!(found.total, 2);
        }
        assert!(!root.join("a dir/x").exists());
        // Records that point outside the folder are dropped.
        let forged = b"../etc/passwd\x001:one\n/etc/x\x001:one\n./ok\x002:one\n";
        let found = remote_found(forged, &regex, &globs);
        assert_eq!(found.files.len(), 1);
        assert_eq!((found.files[0].path.as_str(), found.files[0].hits[0].line), ("ok", 2));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
