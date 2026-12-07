//! Vim keys for the file editor, off unless the setting turns them on.
//!
//! The logic works on a plain text buffer (`Buf`) so it can be tested without a window: each key
//! is a token such as `"d"`, `"G"`, `"escape"` or `"ctrl-r"`. `attach`/`handle` at the end connect
//! it to an editor tab: an app-wide keystroke interceptor feeds keys to the focused editor before
//! any shortcut runs, and the changed text goes back to the editor as one undo step.

use std::ops::Range;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Visual,
    VisualLine,
}

/// The text and the cursor (byte offsets). `anchor` is the other end of a visual selection.
#[derive(Clone, Debug, Default)]
pub struct Buf {
    pub text: String,
    pub cursor: usize,
    pub anchor: usize,
}

/// What the editor around the buffer has to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Save,
    Quit,
    SaveQuit,
    Undo,
    Redo,
    /// Put this on the system clipboard (`"+`).
    Copy(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Register {
    pub text: String,
    pub linewise: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Exclusive,
    Inclusive,
    Linewise,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Motion {
    Left,
    Right,
    Down,
    Up,
    Word(bool),
    Back(bool),
    End(bool),
    LineStart,
    NonBlank,
    LineEnd,
    Top,
    Bottom,
    Find { c: char, fwd: bool, till: bool },
    /// `;` (false) and `,` (true).
    Repeat(bool),
    Match,
    ParaBack,
    ParaFwd,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Motion(Motion),
    /// `dd`, `cc`, `yy`, `>>`, `<<`.
    Line,
    Object { inner: bool, kind: char },
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Act {
    X,
    BigX,
    Paste { before: bool },
    Undo,
    Redo,
    Open { above: bool },
    Insert(char),
    Replace(char),
    Join,
    Tilde,
    Visual { line: bool },
    Ex,
    Repeat,
    Escape,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum What {
    Move(Motion),
    Op { op: char, target: Target },
    Act(Act),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cmd {
    reg: Option<char>,
    count: Option<usize>,
    what: What,
}

enum Parse {
    More,
    Bad,
    Cmd(Cmd),
}

#[derive(Default)]
pub struct Vim {
    pub mode: Mode,
    pending: Vec<String>,
    /// The `:` line being typed.
    ex: Option<String>,
    unnamed: Register,
    yanked: Register,
    last_find: Option<(char, bool, bool)>,
    /// Keys of the last change, for `.`.
    last_change: Vec<String>,
    /// Text typed in the insert that finished the last change.
    last_insert: String,
    /// The text when insert mode started, and whether that insert ends a change to repeat.
    insert_from: Option<(String, bool)>,
    replaying: bool,
    /// One indent level for `>` and `<`.
    pub indent: String,
}

// ---- Text helpers (byte offsets on char boundaries) ----

fn ch(t: &str, p: usize) -> Option<char> {
    t.get(p..)?.chars().next()
}

fn next(t: &str, p: usize) -> usize {
    ch(t, p).map_or(t.len(), |c| p + c.len_utf8())
}

fn prev(t: &str, p: usize) -> usize {
    t[..p].chars().next_back().map_or(0, |c| p - c.len_utf8())
}

fn bol(t: &str, p: usize) -> usize {
    t[..p].rfind('\n').map_or(0, |i| i + 1)
}

fn eol(t: &str, p: usize) -> usize {
    t[p..].find('\n').map_or(t.len(), |i| p + i)
}

/// The end of the line including its newline.
fn eol_incl(t: &str, p: usize) -> usize {
    let e = eol(t, p);
    if e < t.len() { e + 1 } else { e }
}

fn first_nonblank(t: &str, p: usize) -> usize {
    let s = bol(t, p);
    let e = eol(t, s);
    s + t[s..e].find(|c: char| c != ' ' && c != '\t').unwrap_or(e - s)
}

/// In normal mode the cursor sits on a character, not after the last one.
fn clamp(t: &str, p: usize) -> usize {
    let p = p.min(t.len());
    let (s, e) = (bol(t, p), eol(t, p));
    if p >= e && e > s { prev(t, e) } else { p }
}

fn col(t: &str, p: usize) -> usize {
    t[bol(t, p)..p].chars().count()
}

fn at_col(t: &str, s: usize, col: usize) -> usize {
    let e = eol(t, s);
    s + t[s..e].char_indices().nth(col).map_or(e - s, |(i, _)| i)
}

/// Start of the line `n` lines below (negative: above) the one holding `p`, or `None` past the
/// first or last line.
fn line_offset(t: &str, p: usize, n: isize) -> Option<usize> {
    let mut s = bol(t, p);
    if n >= 0 {
        for _ in 0..n {
            let e = eol(t, s);
            if e >= t.len() {
                return None;
            }
            s = e + 1;
        }
    } else {
        for _ in 0..(-n) {
            if s == 0 {
                return None;
            }
            s = bol(t, s - 1);
        }
    }
    Some(s)
}

/// Start of line `n` (1-based), the last line when there are fewer.
fn line_start(t: &str, n: usize) -> usize {
    if n <= 1 {
        return 0;
    }
    t.match_indices('\n')
        .nth(n - 2)
        .map_or_else(|| bol(t, t.len()), |(i, _)| (i + 1).min(t.len()))
}

fn class(c: char, big: bool) -> u8 {
    if c.is_whitespace() {
        0
    } else if big || c.is_alphanumeric() || c == '_' {
        1
    } else {
        2
    }
}

/// Whether `q` starts an empty line.
fn empty_line_at(t: &str, q: usize) -> bool {
    ch(t, q) == Some('\n') && (q == 0 || t[..q].ends_with('\n'))
}

fn word_fwd(t: &str, p: usize, big: bool) -> usize {
    let len = t.len();
    if p >= len {
        return len;
    }
    let mut q = p;
    let c0 = class(ch(t, p).unwrap_or(' '), big);
    if c0 != 0 {
        while q < len && class(ch(t, q).unwrap_or(' '), big) == c0 {
            q = next(t, q);
        }
    }
    while q < len && class(ch(t, q).unwrap_or(' '), big) == 0 {
        if q > p && empty_line_at(t, q) {
            break;
        }
        q = next(t, q);
    }
    q
}

fn word_back(t: &str, p: usize, big: bool) -> usize {
    if p == 0 {
        return 0;
    }
    let mut q = prev(t, p);
    while q > 0 && class(ch(t, q).unwrap_or(' '), big) == 0 {
        if empty_line_at(t, q) {
            return q;
        }
        q = prev(t, q);
    }
    let c0 = class(ch(t, q).unwrap_or(' '), big);
    if c0 == 0 {
        return q;
    }
    while q > 0 {
        let r = prev(t, q);
        if class(ch(t, r).unwrap_or(' '), big) != c0 {
            break;
        }
        q = r;
    }
    q
}

fn word_end(t: &str, p: usize, big: bool) -> usize {
    let len = t.len();
    let mut q = next(t, p);
    while q < len && class(ch(t, q).unwrap_or(' '), big) == 0 {
        q = next(t, q);
    }
    if q >= len {
        return if len == 0 { 0 } else { prev(t, len) };
    }
    let c0 = class(ch(t, q).unwrap_or(' '), big);
    loop {
        let n = next(t, q);
        if n >= len || class(ch(t, n).unwrap_or(' '), big) != c0 {
            return q;
        }
        q = n;
    }
}

/// `f`, `t`, `F`, `T` on the cursor line. `again` skips a `t` target right next to the cursor,
/// so `;` keeps moving.
fn find_char(t: &str, p: usize, c: char, fwd: bool, till: bool, count: usize, again: bool) -> Option<usize> {
    let (s, e) = (bol(t, p), eol(t, p));
    let mut q = p;
    for i in 0..count {
        if fwd {
            let mut from = next(t, q);
            if i == 0 && till && again {
                from = next(t, from).min(e);
            }
            q = from + t.get(from..e)?.find(c)?;
        } else {
            let mut to = q;
            if i == 0 && till && again {
                to = prev(t, to).max(s);
            }
            q = s + t.get(s..to)?.rfind(c)?;
        }
    }
    Some(match (till, fwd) {
        (true, true) => prev(t, q),
        (true, false) => next(t, q),
        _ => q,
    })
}

fn bracket_match(t: &str, p: usize) -> Option<usize> {
    let e = eol(t, p);
    let i = (p..e).find(|&i| t.is_char_boundary(i) && b"()[]{}".contains(&t.as_bytes()[i]))?;
    let (a, b) = crate::syntax::matching_bracket(t, i)?;
    Some(if a == i { b } else { a })
}

fn para_fwd(t: &str, p: usize) -> usize {
    let mut seen = bol(t, p) != eol(t, p);
    let mut e = eol(t, p);
    while e < t.len() {
        let s = e + 1;
        if s >= t.len() {
            break;
        }
        let empty = eol(t, s) == s;
        if empty && seen {
            return s;
        }
        seen |= !empty;
        e = eol(t, s);
    }
    t.len()
}

fn para_back(t: &str, p: usize) -> usize {
    let mut s = bol(t, p);
    let mut seen = eol(t, s) != s;
    while s > 0 {
        let ps = bol(t, s - 1);
        let empty = ps == s - 1;
        if empty && seen {
            return ps;
        }
        seen |= !empty;
        s = ps;
    }
    0
}

fn toggle_case(s: &str) -> String {
    s.chars()
        .flat_map(|c| -> Vec<char> {
            if c.is_lowercase() {
                c.to_uppercase().collect()
            } else {
                c.to_lowercase().collect()
            }
        })
        .collect()
}

/// `iw`/`aw`, `i"`/`a"` (and `'`, `` ` ``), `i(`/`a(` (`b`), `i{`/`a{` (`B`), `i[`/`a[`.
fn object(t: &str, p: usize, inner: bool, kind: char) -> Option<Range<usize>> {
    match kind {
        'w' | 'W' => {
            let big = kind == 'W';
            let c0 = class(ch(t, p)?, big);
            let same = |q: usize| ch(t, q).is_some_and(|c| c != '\n' && class(c, big) == c0);
            let mut s = p;
            while s > bol(t, p) && same(prev(t, s)) {
                s = prev(t, s);
            }
            let mut e = p;
            while e < eol(t, p) && same(e) {
                e = next(t, e);
            }
            if !inner {
                let blank = |q: usize| ch(t, q).is_some_and(|c| c == ' ' || c == '\t');
                let mut after = e;
                while after < eol(t, p) && blank(after) {
                    after = next(t, after);
                }
                if after > e {
                    e = after;
                } else {
                    while s > bol(t, p) && blank(prev(t, s)) {
                        s = prev(t, s);
                    }
                }
            }
            Some(s..e)
        }
        '"' | '\'' | '`' => {
            let (s, e) = (bol(t, p), eol(t, p));
            let quotes: Vec<usize> = t[s..e].match_indices(kind).map(|(i, _)| s + i).collect();
            let pair = quotes
                .chunks(2)
                .filter(|q| q.len() == 2)
                .find(|q| p <= q[1])?;
            let (a, b) = (pair[0], pair[1]);
            Some(if inner { a + 1..b } else { a..b + 1 })
        }
        '(' | ')' | 'b' | '{' | '}' | 'B' | '[' | ']' => {
            let (open, close) = match kind {
                '(' | ')' | 'b' => ('(', ')'),
                '[' | ']' => ('[', ']'),
                _ => ('{', '}'),
            };
            // The innermost open bracket around `p` (or on it).
            let mut depth = 0usize;
            let mut q = if ch(t, p) == Some(close) { p } else { next(t, p) };
            let a = loop {
                if q == 0 {
                    return None;
                }
                q = prev(t, q);
                match ch(t, q) {
                    Some(c) if c == close && q != p => depth += 1,
                    Some(c) if c == open => {
                        if depth == 0 {
                            break q;
                        }
                        depth -= 1;
                    }
                    _ => {}
                }
            };
            let mut depth = 0usize;
            let mut q = a;
            let b = loop {
                q = next(t, q);
                match ch(t, q)? {
                    c if c == open => depth += 1,
                    c if c == close => {
                        if depth == 0 {
                            break q;
                        }
                        depth -= 1;
                    }
                    _ => {}
                }
            };
            if !inner {
                return Some(a..b + 1);
            }
            let mut s = a + 1;
            let mut e = b;
            // A block over several lines: leave the bracket lines alone.
            if ch(t, s) == Some('\n') {
                s += 1;
                if t[bol(t, e)..e].trim().is_empty() && bol(t, e) >= s {
                    e = bol(t, e);
                }
            }
            Some(s..e.max(s))
        }
        _ => None,
    }
}

// ---- Parsing keys into commands ----

fn read_count(t: &[String], mut i: usize) -> (Option<usize>, usize) {
    let mut n: Option<usize> = None;
    while let Some(d) = t.get(i).and_then(|k| k.parse::<usize>().ok().filter(|_| k.len() == 1)) {
        if d == 0 && n.is_none() {
            break;
        }
        n = Some(n.unwrap_or(0).saturating_mul(10).saturating_add(d));
        i += 1;
    }
    (n, i)
}

/// A motion starting at token `i`: `Ok(Some(..))` when complete, `Ok(None)` when it needs more.
fn motion(t: &[String], i: usize) -> Result<Option<Motion>, ()> {
    let Some(k) = t.get(i) else { return Ok(None) };
    let one = |m| if t.len() == i + 1 { Ok(Some(m)) } else { Err(()) };
    let m = match k.as_str() {
        "h" | "left" | "backspace" => Motion::Left,
        "l" | "right" | " " => Motion::Right,
        "j" | "down" | "enter" => Motion::Down,
        "k" | "up" => Motion::Up,
        "w" => Motion::Word(false),
        "W" => Motion::Word(true),
        "b" => Motion::Back(false),
        "B" => Motion::Back(true),
        "e" => Motion::End(false),
        "E" => Motion::End(true),
        "0" => Motion::LineStart,
        "^" => Motion::NonBlank,
        "$" => Motion::LineEnd,
        "G" => Motion::Bottom,
        "%" => Motion::Match,
        "{" => Motion::ParaBack,
        "}" => Motion::ParaFwd,
        ";" => Motion::Repeat(false),
        "," => Motion::Repeat(true),
        "g" => {
            return match t.get(i + 1).map(String::as_str) {
                None => Ok(None),
                Some("g") if t.len() == i + 2 => Ok(Some(Motion::Top)),
                _ => Err(()),
            };
        }
        "f" | "t" | "F" | "T" => {
            let Some(c) = t.get(i + 1) else { return Ok(None) };
            let mut chars = c.chars();
            let (Some(c), None) = (chars.next(), chars.next()) else { return Err(()) };
            if t.len() != i + 2 {
                return Err(());
            }
            return Ok(Some(Motion::Find {
                c,
                fwd: k == "f" || k == "t",
                till: k == "t" || k == "T",
            }));
        }
        _ => return Err(()),
    };
    one(m)
}

fn parse(t: &[String], visual: bool) -> Parse {
    let mut i = 0;
    let mut reg = None;
    if t.first().map(String::as_str) == Some("\"") {
        match t.get(1) {
            None => return Parse::More,
            Some(r) => reg = r.chars().next(),
        }
        i = 2;
    }
    let (count, i) = read_count(t, i);
    let Some(head) = t.get(i) else { return Parse::More };
    let cmd = |what| Parse::Cmd(Cmd { reg, count, what });
    let last = t.len() == i + 1;
    let act = |a| if last { cmd(What::Act(a)) } else { Parse::Bad };
    let op = |op: char, target| cmd(What::Op { op, target });
    match head.as_str() {
        "escape" => act(Act::Escape),
        "u" if !visual => act(Act::Undo),
        "ctrl-r" => act(Act::Redo),
        "v" => act(Act::Visual { line: false }),
        "V" => act(Act::Visual { line: true }),
        ":" => act(Act::Ex),
        "." if !visual => act(Act::Repeat),
        "p" => act(Act::Paste { before: false }),
        "P" => act(Act::Paste { before: true }),
        "J" => act(Act::Join),
        "~" => act(Act::Tilde),
        "o" if visual => act(Act::Open { above: false }),
        "o" => act(Act::Open { above: false }),
        "O" if !visual => act(Act::Open { above: true }),
        "x" | "X" if visual => op('d', Target::Line),
        "x" => act(Act::X),
        "X" => act(Act::BigX),
        "a" | "A" | "i" | "I" if !visual => act(Act::Insert(head.chars().next().unwrap_or('i'))),
        "D" if !visual => op('d', Target::Motion(Motion::LineEnd)),
        "C" if !visual => op('c', Target::Motion(Motion::LineEnd)),
        "Y" if !visual => op('y', Target::Line),
        "S" if !visual => op('c', Target::Line),
        "s" if !visual => op('c', Target::Motion(Motion::Right)),
        "s" => op('c', Target::Line),
        "r" => match t.get(i + 1) {
            None => Parse::More,
            Some(c) if t.len() == i + 2 => match c.as_str() {
                "escape" => Parse::Bad,
                c => {
                    let mut chars = c.chars();
                    match (chars.next(), chars.next()) {
                        (Some(c), None) => cmd(What::Act(Act::Replace(c))),
                        _ => Parse::Bad,
                    }
                }
            },
            _ => Parse::Bad,
        },
        "d" | "c" | "y" | ">" | "<" if visual => {
            if last { op(head.chars().next().unwrap_or('d'), Target::Line) } else { Parse::Bad }
        }
        "i" | "a" if visual => match t.get(i + 1) {
            None => Parse::More,
            Some(k) if t.len() == i + 2 => {
                let kind = k.chars().next().unwrap_or(' ');
                op('v', Target::Object { inner: head == "i", kind })
            }
            _ => Parse::Bad,
        },
        "d" | "c" | "y" | ">" | "<" => {
            let o = head.chars().next().unwrap_or('d');
            let (count2, j) = read_count(t, i + 1);
            let count = match (count, count2) {
                (None, None) => None,
                (a, b) => Some(a.unwrap_or(1) * b.unwrap_or(1)),
            };
            let cmd = |target| Parse::Cmd(Cmd { reg, count, what: What::Op { op: o, target } });
            match t.get(j).map(String::as_str) {
                None => Parse::More,
                Some(k) if k == head => {
                    if t.len() == j + 1 { cmd(Target::Line) } else { Parse::Bad }
                }
                Some("i" | "a") => match t.get(j + 1) {
                    None => Parse::More,
                    Some(k) if t.len() == j + 2 => cmd(Target::Object {
                        inner: t[j] == "i",
                        kind: k.chars().next().unwrap_or(' '),
                    }),
                    _ => Parse::Bad,
                },
                Some(_) => match motion(t, j) {
                    Ok(Some(m)) => cmd(Target::Motion(m)),
                    Ok(None) => Parse::More,
                    Err(()) => Parse::Bad,
                },
            }
        }
        _ => match motion(t, i) {
            Ok(Some(m)) => cmd(What::Move(m)),
            Ok(None) => Parse::More,
            Err(()) => Parse::Bad,
        },
    }
}

/// The keys of `keys` with the count replaced by `count`, for `.` with a count.
fn with_count(keys: &[String], count: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    if keys.first().map(String::as_str) == Some("\"") {
        out.extend(keys.iter().take(2).cloned());
        i = 2;
    }
    let (_, j) = read_count(keys, i);
    out.extend(count.to_string().chars().map(String::from));
    out.extend(keys[j..].iter().cloned());
    out
}

impl Vim {
    pub fn new(indent: &str) -> Self {
        Self { indent: indent.to_owned(), ..Self::default() }
    }

    /// What the status bar shows next to the mode: the `:` line, or the keys typed so far.
    pub fn typed(&self) -> String {
        match &self.ex {
            Some(ex) => format!(":{ex}"),
            None => self.pending.concat(),
        }
    }

    /// Feeds one key. `None`: not for vim (the editor types it in insert mode).
    pub fn key(&mut self, key: &str, buf: &mut Buf, clip: &dyn Fn() -> Option<String>) -> Option<Vec<Effect>> {
        if self.ex.is_some() {
            return Some(self.ex_key(key, buf));
        }
        if self.mode == Mode::Insert {
            if key != "escape" {
                return None;
            }
            self.leave_insert(buf);
            return Some(Vec::new());
        }
        self.pending.push(key.to_owned());
        let keys = self.pending.clone();
        let visual = matches!(self.mode, Mode::Visual | Mode::VisualLine);
        match parse(&keys, visual) {
            Parse::More => Some(Vec::new()),
            Parse::Bad => {
                self.pending.clear();
                Some(Vec::new())
            }
            Parse::Cmd(cmd) => {
                self.pending.clear();
                Some(if visual { self.run_visual(cmd, buf, clip) } else { self.run(cmd, &keys, buf, clip) })
            }
        }
    }

    fn ex_key(&mut self, key: &str, buf: &mut Buf) -> Vec<Effect> {
        let Some(ex) = &mut self.ex else { return Vec::new() };
        match key {
            "escape" => self.ex = None,
            "backspace" => {
                if ex.pop().is_none() {
                    self.ex = None;
                }
            }
            "enter" => {
                let line = self.ex.take().unwrap_or_default();
                return self.run_ex(line.trim(), buf);
            }
            k if k.chars().count() == 1 => ex.push_str(k),
            _ => {}
        }
        Vec::new()
    }

    fn run_ex(&mut self, line: &str, buf: &mut Buf) -> Vec<Effect> {
        match line {
            "w" => vec![Effect::Save],
            "q" | "q!" => vec![Effect::Quit],
            "wq" | "x" => vec![Effect::SaveQuit],
            "$" => {
                buf.cursor = first_nonblank(&buf.text, bol(&buf.text, buf.text.len()));
                Vec::new()
            }
            n => {
                if let Ok(n) = n.parse::<usize>() {
                    buf.cursor = clamp(&buf.text, first_nonblank(&buf.text, line_start(&buf.text, n)));
                }
                Vec::new()
            }
        }
    }

    fn enter_insert(&mut self, buf: &Buf, repeatable: bool) {
        self.mode = Mode::Insert;
        self.insert_from = Some((buf.text.clone(), repeatable && !self.replaying));
    }

    fn leave_insert(&mut self, buf: &mut Buf) {
        if let Some((before, true)) = self.insert_from.take() {
            self.last_insert = changed(&before, &buf.text).map_or_else(String::new, |(_, new)| buf.text[new].to_owned());
        }
        self.mode = Mode::Normal;
        if buf.cursor > bol(&buf.text, buf.cursor) {
            buf.cursor = prev(&buf.text, buf.cursor);
        }
        buf.cursor = clamp(&buf.text, buf.cursor);
    }

    fn target(&mut self, t: &str, p: usize, m: Motion, count: Option<usize>) -> Option<(usize, Kind)> {
        let n = count.unwrap_or(1).max(1);
        let repeat = |f: &dyn Fn(usize) -> usize| (0..n).fold(p, |q, _| f(q));
        Some(match m {
            Motion::Left => {
                let s = bol(t, p);
                (repeat(&|q| if q > s { prev(t, q) } else { q }), Kind::Exclusive)
            }
            Motion::Right => {
                let e = eol(t, p);
                (repeat(&|q| if q < e { next(t, q) } else { q }), Kind::Exclusive)
            }
            Motion::Down | Motion::Up => {
                let s = line_offset(t, p, if m == Motion::Down { n as isize } else { -(n as isize) })?;
                (at_col(t, s, col(t, p)), Kind::Linewise)
            }
            Motion::Word(big) => (repeat(&|q| word_fwd(t, q, big)), Kind::Exclusive),
            Motion::Back(big) => (repeat(&|q| word_back(t, q, big)), Kind::Exclusive),
            Motion::End(big) => (repeat(&|q| word_end(t, q, big)), Kind::Inclusive),
            Motion::LineStart => (bol(t, p), Kind::Exclusive),
            Motion::NonBlank => (first_nonblank(t, p), Kind::Exclusive),
            Motion::LineEnd => {
                let s = line_offset(t, p, n as isize - 1).unwrap_or_else(|| bol(t, t.len()));
                (eol(t, s), Kind::Exclusive)
            }
            Motion::Top => (first_nonblank(t, line_start(t, n)), Kind::Linewise),
            Motion::Bottom => {
                let s = match count {
                    Some(n) => line_start(t, n),
                    None => bol(t, t.len()),
                };
                (first_nonblank(t, s), Kind::Linewise)
            }
            Motion::Find { c, fwd, till } => {
                self.last_find = Some((c, fwd, till));
                (find_char(t, p, c, fwd, till, n, false)?, Kind::Inclusive)
            }
            Motion::Repeat(reverse) => {
                let (c, fwd, till) = self.last_find?;
                (find_char(t, p, c, fwd != reverse, till, n, true)?, Kind::Inclusive)
            }
            Motion::Match => (bracket_match(t, p)?, Kind::Inclusive),
            Motion::ParaBack => (repeat(&|q| para_back(t, q)), Kind::Exclusive),
            Motion::ParaFwd => (repeat(&|q| para_fwd(t, q)), Kind::Exclusive),
        })
    }

    fn store(&mut self, name: Option<char>, text: String, linewise: bool, yank: bool) -> Vec<Effect> {
        let reg = Register { text, linewise };
        let mut effects = Vec::new();
        match name {
            Some('+') | Some('*') => effects.push(Effect::Copy(reg.text.clone())),
            Some('0') => self.yanked = reg.clone(),
            _ => {}
        }
        if yank {
            self.yanked = reg.clone();
        }
        self.unnamed = reg;
        effects
    }

    fn register(&self, name: Option<char>, clip: &dyn Fn() -> Option<String>) -> Register {
        match name {
            Some('+') | Some('*') => clip()
                .map(|text| Register { linewise: text.ends_with('\n'), text })
                .unwrap_or_default(),
            Some('0') => self.yanked.clone(),
            _ => self.unnamed.clone(),
        }
    }

    /// Runs operator `op` over `range` (`linewise`: whole lines).
    fn operate(&mut self, op: char, mut range: Range<usize>, linewise: bool, reg: Option<char>, buf: &mut Buf) -> Vec<Effect> {
        let t = &buf.text;
        if linewise {
            range = bol(t, range.start)..eol_incl(t, range.end);
        }
        let mut text = t[range.clone()].to_owned();
        if linewise && !text.ends_with('\n') {
            text.push('\n');
        }
        match op {
            'y' => {
                let effects = self.store(reg, text, linewise, true);
                if !linewise || range.start < bol(&buf.text, buf.cursor) {
                    buf.cursor = range.start;
                }
                buf.cursor = clamp(&buf.text, buf.cursor);
                effects
            }
            'd' => {
                let effects = self.store(reg, text, linewise, false);
                // The last line has no newline after it: take the one before it instead.
                if linewise && range.end == buf.text.len() && !buf.text[range.clone()].ends_with('\n') && range.start > 0 {
                    range.start -= 1;
                }
                buf.text.replace_range(range.clone(), "");
                buf.cursor = if linewise {
                    first_nonblank(&buf.text, range.start.min(buf.text.len()))
                } else {
                    clamp(&buf.text, range.start)
                };
                effects
            }
            'c' => {
                let effects = self.store(reg, text, linewise, false);
                if linewise {
                    let indent: String = buf.text[range.clone()]
                        .chars()
                        .take_while(|c| *c == ' ' || *c == '\t')
                        .collect();
                    let end = if buf.text[range.clone()].ends_with('\n') { range.end - 1 } else { range.end };
                    buf.text.replace_range(range.start..end, &indent);
                    buf.cursor = range.start + indent.len();
                } else {
                    buf.text.replace_range(range.clone(), "");
                    buf.cursor = range.start;
                }
                self.enter_insert(buf, true);
                effects
            }
            '>' | '<' => {
                let start = bol(&buf.text, range.start);
                // The last character, not `end - 1`: that is inside a multi-byte character.
                let last = if range.end > range.start { prev(&buf.text, range.end) } else { range.start };
                let end = eol(&buf.text, last.max(start));
                let lines: Vec<String> = buf.text[start..end]
                    .split('\n')
                    .map(|line| {
                        if op == '>' {
                            if line.is_empty() { String::new() } else { format!("{}{line}", self.indent) }
                        } else if let Some(rest) = line.strip_prefix('\t') {
                            rest.to_owned()
                        } else {
                            let n = line.len() - line.trim_start_matches(' ').len();
                            line[n.min(self.indent.len().max(1))..].to_owned()
                        }
                    })
                    .collect();
                buf.text.replace_range(start..end, &lines.join("\n"));
                buf.cursor = first_nonblank(&buf.text, start);
                Vec::new()
            }
            '~' => {
                buf.text.replace_range(range.clone(), &toggle_case(&text));
                buf.cursor = clamp(&buf.text, range.start);
                Vec::new()
            }
            _ => Vec::new(),
        }
    }

    fn paste(&mut self, reg: Register, before: bool, count: usize, buf: &mut Buf) {
        let t = &buf.text;
        let p = buf.cursor;
        let text = reg.text.repeat(count.max(1));
        if reg.linewise {
            let (at, insert) = if before {
                (bol(t, p), text)
            } else if eol(t, p) == t.len() {
                (t.len(), format!("\n{}", text.trim_end_matches('\n')))
            } else {
                (eol(t, p) + 1, text)
            };
            buf.text.insert_str(at, &insert);
            let line = if insert.starts_with('\n') { at + 1 } else { at };
            buf.cursor = first_nonblank(&buf.text, line);
        } else {
            let at = if before || eol(t, p) == p { p } else { next(t, p) };
            buf.text.insert_str(at, &text);
            buf.cursor = clamp(&buf.text, prev(&buf.text, at + text.len()).max(at));
        }
    }

    fn join(&mut self, lines: usize, buf: &mut Buf) {
        for _ in 0..lines.max(2) - 1 {
            let e = eol(&buf.text, buf.cursor);
            if e >= buf.text.len() {
                break;
            }
            let rest = &buf.text[e + 1..];
            let ws = rest.len() - rest.trim_start_matches([' ', '\t']).len();
            let next_empty = rest[ws..].starts_with('\n') || rest[ws..].is_empty();
            let sep = if next_empty || rest[ws..].starts_with(')') || buf.text[..e].ends_with(' ') { "" } else { " " };
            buf.text.replace_range(e..e + 1 + ws, sep);
            buf.cursor = clamp(&buf.text, e);
        }
    }

    fn run(&mut self, cmd: Cmd, keys: &[String], buf: &mut Buf, clip: &dyn Fn() -> Option<String>) -> Vec<Effect> {
        let p = clamp(&buf.text, buf.cursor);
        buf.cursor = p;
        let n = cmd.count.unwrap_or(1).max(1);
        let mut change = true;
        let effects = match cmd.what {
            What::Move(m) => {
                change = false;
                if let Some((q, _)) = self.target(&buf.text, p, m, cmd.count) {
                    buf.cursor = clamp(&buf.text, q);
                }
                Vec::new()
            }
            What::Op { op, target } => {
                change = op != 'y';
                let t = buf.text.clone();
                let range = match target {
                    Target::Line => {
                        let last = line_offset(&t, p, n as isize - 1).unwrap_or_else(|| bol(&t, t.len()));
                        Some((p..last, true))
                    }
                    Target::Object { inner, kind } => object(&t, p, inner, kind).map(|r| (r, false)),
                    Target::Motion(m) => {
                        // `cw` on a word changes to its end, like `ce`.
                        let m = match m {
                            Motion::Word(big) if op == 'c' && ch(&t, p).is_some_and(|c| !c.is_whitespace()) => Motion::End(big),
                            m => m,
                        };
                        self.target(&t, p, m, cmd.count).map(|(q, kind)| {
                            let (a, b) = (p.min(q), p.max(q));
                            match kind {
                                Kind::Linewise => (a..b, true),
                                Kind::Inclusive => (a..next(&t, b), false),
                                Kind::Exclusive => {
                                    // `dw` on the last word of a line stops at the line end.
                                    let b = if matches!(m, Motion::Word(_)) && b > a && t[..b].ends_with('\n') && bol(&t, b) == b {
                                        b - 1
                                    } else {
                                        b
                                    };
                                    (a..b, false)
                                }
                            }
                        })
                    }
                };
                match range {
                    Some((r, linewise)) => self.operate(op, r, linewise, cmd.reg, buf),
                    None => Vec::new(),
                }
            }
            What::Act(act) => match act {
                Act::Escape => {
                    change = false;
                    Vec::new()
                }
                Act::X | Act::BigX => {
                    let t = &buf.text;
                    let r = if act == Act::X {
                        let e = eol(t, p);
                        p..(0..n).fold(p, |q, _| if q < e { next(t, q) } else { q })
                    } else {
                        let s = bol(t, p);
                        (0..n).fold(p, |q, _| if q > s { prev(t, q) } else { q })..p
                    };
                    if r.is_empty() {
                        change = false;
                        Vec::new()
                    } else {
                        self.operate('d', r, false, cmd.reg, buf)
                    }
                }
                Act::Paste { before } => {
                    let reg = self.register(cmd.reg, clip);
                    self.paste(reg, before, n, buf);
                    Vec::new()
                }
                Act::Undo | Act::Redo => {
                    change = false;
                    vec![if act == Act::Undo { Effect::Undo } else { Effect::Redo }; n]
                }
                Act::Open { above } => {
                    let t = &buf.text;
                    let indent: String = t[bol(t, p)..].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                    if above {
                        let at = bol(t, p);
                        buf.text.insert_str(at, &format!("{indent}\n"));
                        buf.cursor = at + indent.len();
                    } else {
                        let at = eol(t, p);
                        buf.text.insert_str(at, &format!("\n{indent}"));
                        buf.cursor = at + 1 + indent.len();
                    }
                    self.enter_insert(buf, true);
                    Vec::new()
                }
                Act::Insert(c) => {
                    let t = &buf.text;
                    buf.cursor = match c {
                        'a' => {
                            if eol(t, p) == p { p } else { next(t, p) }
                        }
                        'A' => eol(t, p),
                        'I' => first_nonblank(t, p),
                        _ => p,
                    };
                    self.enter_insert(buf, true);
                    Vec::new()
                }
                Act::Replace(c) => {
                    let t = &buf.text;
                    let e = eol(t, p);
                    let chars = t[p..e].chars().count();
                    if chars < n {
                        change = false;
                    } else {
                        let end = t[p..e].char_indices().nth(n).map_or(e, |(i, _)| p + i);
                        let with: String = std::iter::repeat_n(c, n).collect();
                        buf.text.replace_range(p..end, &with);
                        buf.cursor = p + with.len() - c.len_utf8();
                    }
                    Vec::new()
                }
                Act::Join => {
                    self.join(n, buf);
                    Vec::new()
                }
                Act::Tilde => {
                    let t = &buf.text;
                    let e = eol(t, p);
                    let end = (0..n).fold(p, |q, _| if q < e { next(t, q) } else { q });
                    let flipped = toggle_case(&t[p..end]);
                    buf.text.replace_range(p..end, &flipped);
                    buf.cursor = clamp(&buf.text, p + flipped.len());
                    Vec::new()
                }
                Act::Visual { line } => {
                    change = false;
                    self.mode = if line { Mode::VisualLine } else { Mode::Visual };
                    buf.anchor = p;
                    Vec::new()
                }
                Act::Ex => {
                    change = false;
                    self.ex = Some(String::new());
                    Vec::new()
                }
                Act::Repeat => {
                    change = false;
                    self.repeat(cmd.count, buf, clip)
                }
            },
        };
        if change && !self.replaying {
            self.last_change = keys.to_vec();
            self.last_insert.clear();
        }
        effects
    }

    fn repeat(&mut self, count: Option<usize>, buf: &mut Buf, clip: &dyn Fn() -> Option<String>) -> Vec<Effect> {
        if self.last_change.is_empty() {
            return Vec::new();
        }
        let keys = match count {
            Some(n) => with_count(&self.last_change, n),
            None => self.last_change.clone(),
        };
        self.replaying = true;
        let mut effects = Vec::new();
        for k in &keys {
            effects.extend(self.key(k, buf, clip).unwrap_or_default());
        }
        if self.mode == Mode::Insert {
            let text = self.last_insert.clone();
            buf.text.insert_str(buf.cursor, &text);
            buf.cursor += text.len();
            self.leave_insert(buf);
        }
        self.replaying = false;
        effects
    }

    fn run_visual(&mut self, cmd: Cmd, buf: &mut Buf, clip: &dyn Fn() -> Option<String>) -> Vec<Effect> {
        let line = self.mode == Mode::VisualLine;
        let t = buf.text.clone();
        let (a, b) = (buf.anchor.min(buf.cursor), buf.anchor.max(buf.cursor));
        // Linewise operators take any position on the first and last line.
        let range = if line { a..b } else { a..next(&t, b).min(t.len()) };
        let shown = if line { bol(&t, a)..eol_incl(&t, b) } else { range.clone() };
        let done = |this: &mut Self| this.mode = Mode::Normal;
        match cmd.what {
            What::Move(m) => {
                if let Some((q, _)) = self.target(&t, buf.cursor, m, cmd.count) {
                    buf.cursor = clamp(&t, q);
                }
                Vec::new()
            }
            What::Act(Act::Escape) => {
                done(self);
                Vec::new()
            }
            What::Act(Act::Visual { line: want }) => {
                if want == line {
                    done(self);
                } else {
                    self.mode = if want { Mode::VisualLine } else { Mode::Visual };
                }
                Vec::new()
            }
            What::Act(Act::Open { .. }) => {
                std::mem::swap(&mut buf.anchor, &mut buf.cursor);
                Vec::new()
            }
            What::Op { op: 'v', target: Target::Object { inner, kind } } => {
                if let Some(r) = object(&t, buf.cursor, inner, kind)
                    && !r.is_empty()
                {
                    buf.anchor = r.start;
                    buf.cursor = prev(&t, r.end);
                }
                Vec::new()
            }
            What::Op { op, .. } => {
                done(self);
                let effects = self.operate(op, range.clone(), line, cmd.reg, buf);
                if op == 'y' {
                    buf.cursor = clamp(&buf.text, shown.start);
                }
                effects
            }
            What::Act(Act::Tilde) => {
                done(self);
                self.operate('~', shown, false, None, buf)
            }
            What::Act(Act::Join) => {
                done(self);
                buf.cursor = a;
                let lines = t[bol(&t, a)..eol(&t, b)].matches('\n').count() + 1;
                self.join(lines, buf);
                Vec::new()
            }
            What::Act(Act::Paste { .. }) => {
                done(self);
                let reg = self.register(cmd.reg, clip);
                let effects = self.operate('d', range, line, None, buf);
                let before = !line && buf.cursor < eol(&buf.text, buf.cursor) || buf.text.is_empty();
                let before = before || (line && buf.cursor < buf.text.len());
                self.paste(reg, before, 1, buf);
                effects
            }
            What::Act(Act::Replace(c)) => {
                done(self);
                let replaced: String = t[shown.clone()].chars().map(|x| if x == '\n' { x } else { c }).collect();
                buf.text.replace_range(shown.clone(), &replaced);
                buf.cursor = shown.start;
                Vec::new()
            }
            What::Act(Act::Ex) => {
                done(self);
                self.ex = Some(String::new());
                Vec::new()
            }
            What::Act(Act::Redo) => vec![Effect::Redo],
            _ => Vec::new(),
        }
    }

    /// The selection to show: the characters, or the whole lines, between anchor and cursor.
    pub fn selection(&self, buf: &Buf) -> Option<Range<usize>> {
        let t = &buf.text;
        let (a, b) = (buf.anchor.min(buf.cursor), buf.anchor.max(buf.cursor));
        match self.mode {
            Mode::Visual => Some(a..next(t, b).min(t.len())),
            Mode::VisualLine => Some(bol(t, a)..eol(t, b)),
            _ => None,
        }
    }
}

// ---- The editor side ----

use std::cell::RefCell;
use std::collections::HashMap;

use gpui_kit::component::input::{EditorState, Redo, Undo};
use gpui_kit::{App, ClipboardItem, Entity, EntityId, Keystroke, Window};

/// Vim state of one editor, with the visual-mode cursor the editor's selection cannot hold.
struct Slot {
    vim: Vim,
    anchor: usize,
    cursor: usize,
}

thread_local! {
    static STATES: RefCell<HashMap<EntityId, Slot>> = RefCell::new(HashMap::new());
}

/// The key as a vim token, or `None` for keys vim leaves to the app (shortcuts with ⌘, Ctrl
/// or Alt, function keys, Tab).
pub fn token(k: &Keystroke) -> Option<String> {
    let m = &k.modifiers;
    if m.platform || m.function || m.alt {
        return None;
    }
    if m.control {
        return match k.key.as_str() {
            "r" => Some("ctrl-r".into()),
            "[" | "c" => Some("escape".into()),
            _ => None,
        };
    }
    match k.key.as_str() {
        "escape" | "enter" | "backspace" | "left" | "right" | "up" | "down" => Some(k.key.clone()),
        "delete" => Some("x".into()),
        "space" => Some(" ".into()),
        key => k
            .key_char
            .clone()
            .or_else(|| (key.chars().count() == 1).then(|| key.to_owned()))
            .filter(|c| c.chars().count() == 1),
    }
}

/// The editor's vim mode for the status bar, with the keys typed so far.
pub fn status(editor: &Entity<EditorState>) -> Option<(Mode, String)> {
    STATES.with(|s| s.borrow().get(&editor.entity_id()).map(|s| (s.vim.mode, s.vim.typed())))
}

/// Whether vim takes this key: every key it knows outside insert mode, and Esc in insert mode.
pub fn takes(editor: &Entity<EditorState>, keystroke: &Keystroke) -> bool {
    let typing = STATES.with(|s| {
        s.borrow()
            .get(&editor.entity_id())
            .is_some_and(|s| s.vim.mode == Mode::Insert && s.vim.ex.is_none())
    });
    token(keystroke).is_some_and(|t| !typing || t == "escape")
}

/// Runs `keystroke` on the editor. Returns what the app must do (save, close).
pub fn handle(
    editor: &Entity<EditorState>,
    indent: &str,
    keystroke: &Keystroke,
    window: &mut Window,
    cx: &mut App,
) -> Vec<Effect> {
    let Some(token) = token(keystroke) else { return Vec::new() };
    let id = editor.entity_id();
    let mut slot = STATES
        .with(|s| s.borrow_mut().remove(&id))
        .unwrap_or_else(|| Slot { vim: Vim::new(indent), anchor: 0, cursor: 0 });
    let state = editor.read(cx);
    let text = state.text().to_string();
    let visual = matches!(slot.vim.mode, Mode::Visual | Mode::VisualLine);
    let shown = state.selected_range();
    // A click clears the selection; leave visual mode then instead of jumping back.
    if visual && shown.is_empty() {
        slot.vim.mode = Mode::Normal;
    }
    let cursor = if visual && !shown.is_empty() { slot.cursor } else { state.cursor() };
    // The text may have changed since the last key (an agent or a formatter): keep both ends on
    // character boundaries, or the next slice panics.
    let (cursor, anchor) = (text.floor_char_boundary(cursor), text.floor_char_boundary(slot.anchor));
    let mut buf = Buf { text: text.clone(), cursor, anchor };
    let clip = cx.read_from_clipboard().and_then(|c| c.text());
    let effects = slot.vim.key(&token, &mut buf, &|| clip.clone()).unwrap_or_default();
    slot.anchor = buf.anchor;
    slot.cursor = buf.cursor;
    let selection = slot.vim.selection(&buf);
    STATES.with(|s| s.borrow_mut().insert(id, slot));
    apply(editor, &text, &buf, selection, window, cx);
    let mut rest = Vec::new();
    for effect in effects {
        match effect {
            Effect::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Effect::Undo => window.dispatch_action(Box::new(Undo), cx),
            Effect::Redo => window.dispatch_action(Box::new(Redo), cx),
            other => rest.push(other),
        }
    }
    rest
}


/// The changed part of `before` → `after` as (old range, new text), trimmed of shared ends.
fn changed(before: &str, after: &str) -> Option<(Range<usize>, Range<usize>)> {
    if before == after {
        return None;
    }
    let (a, b) = (before.as_bytes(), after.as_bytes());
    let mut pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    while !before.is_char_boundary(pre) || !after.is_char_boundary(pre) {
        pre -= 1;
    }
    let max = a.len().min(b.len()) - pre;
    let mut suf = a.iter().rev().zip(b.iter().rev()).take(max).take_while(|(x, y)| x == y).count();
    while !before.is_char_boundary(a.len() - suf) || !after.is_char_boundary(b.len() - suf) {
        suf -= 1;
    }
    Some((pre..a.len() - suf, pre..b.len() - suf))
}

/// Puts the buffer back: the changed text as one undo step, then the cursor or selection.
fn apply(
    editor: &Entity<EditorState>,
    before: &str,
    buf: &Buf,
    selection: Option<Range<usize>>,
    window: &mut Window,
    cx: &mut App,
) {
    editor.update(cx, |state, cx| {
        // A read-only editor keeps its text; vim reads it back on the next key.
        if let Some((old, new)) = changed(before, &buf.text).filter(|_| state.is_editable()) {
            state.set_selected_range(old, cx);
            state.replace(buf.text[new].to_owned(), window, cx);
        }
        let range = selection.unwrap_or(buf.cursor..buf.cursor);
        state.set_selected_range(range, cx);
    });
}

#[cfg(test)]
mod tests {
    use super::{Buf, Effect, Mode, Vim};

    /// Splits `keys` into tokens: one per character, `<esc>`, `<cr>`, `<bs>` and `<c-r>`.
    fn tokens(keys: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut rest = keys;
        while let Some(c) = rest.chars().next() {
            let named = [("<esc>", "escape"), ("<cr>", "enter"), ("<bs>", "backspace"), ("<c-r>", "ctrl-r")]
                .iter()
                .find(|(k, _)| rest.starts_with(k));
            if let Some((k, t)) = named {
                out.push((*t).to_owned());
                rest = &rest[k.len()..];
            } else {
                out.push(c.to_string());
                rest = &rest[c.len_utf8()..];
            }
        }
        out
    }

    /// Runs `keys` on `text` with the cursor at `|`. Keys vim passes on are typed, like the
    /// editor would in insert mode. Returns the text with `|` at the cursor, and the effects.
    fn run_with(vim: &mut Vim, text: &str, keys: &str, clip: Option<&str>) -> (String, Vec<Effect>) {
        let cursor = text.find('|').unwrap();
        let mut buf = Buf { text: text.replacen('|', "", 1), cursor, anchor: cursor };
        let clip = clip.map(str::to_owned);
        let mut effects = Vec::new();
        for k in tokens(keys) {
            match vim.key(&k, &mut buf, &|| clip.clone()) {
                Some(e) => effects.extend(e),
                None if k == "backspace" => {
                    let p = super::prev(&buf.text, buf.cursor);
                    buf.text.replace_range(p..buf.cursor, "");
                    buf.cursor = p;
                }
                None => {
                    buf.text.insert_str(buf.cursor, &k);
                    buf.cursor += k.len();
                }
            }
        }
        let mut out = buf.text.clone();
        out.insert(buf.cursor, '|');
        (out, effects)
    }

    fn run(text: &str, keys: &str) -> String {
        run_with(&mut Vim::new("    "), text, keys, None).0
    }

    #[test]
    fn motions() {
        let t = "|foo.bar  baz\n\nqux quux";
        assert_eq!(run(t, "w"), "foo|.bar  baz\n\nqux quux");
        assert_eq!(run(t, "W"), "foo.bar  |baz\n\nqux quux");
        assert_eq!(run(t, "3w"), "foo.bar  |baz\n\nqux quux");
        assert_eq!(run(t, "4w"), "foo.bar  baz\n|\nqux quux");
        assert_eq!(run(t, "e"), "fo|o.bar  baz\n\nqux quux");
        assert_eq!(run(t, "E"), "foo.ba|r  baz\n\nqux quux");
        assert_eq!(run(t, "$b"), "foo.bar  |baz\n\nqux quux");
        assert_eq!(run(t, "$B"), "foo.bar  |baz\n\nqux quux");
        assert_eq!(run(t, "G"), "foo.bar  baz\n\n|qux quux");
        assert_eq!(run(t, "Ggg"), t);
        assert_eq!(run(t, "2G"), "foo.bar  baz\n|\nqux quux");
        assert_eq!(run(t, "jj$"), "foo.bar  baz\n\nqux quu|x");
        assert_eq!(run("  |  ab", "^"), "    |ab");
        assert_eq!(run("ab|c", "0"), "|abc");
        assert_eq!(run(t, "fb"), "foo.|bar  baz\n\nqux quux");
        assert_eq!(run(t, "fb;"), "foo.bar  |baz\n\nqux quux");
        assert_eq!(run(t, "fb;,"), "foo.|bar  baz\n\nqux quux");
        assert_eq!(run(t, "tb"), "foo|.bar  baz\n\nqux quux");
        assert_eq!(run(t, "tb;"), "foo.bar | baz\n\nqux quux");
        assert_eq!(run("a b |c", "Fa"), "|a b c");
        assert_eq!(run("a b |c", "Ta"), "a| b c");
        assert_eq!(run("|f(a, (b))", "%"), "f(a, (b)|)");
        assert_eq!(run("f(a, (b)|)", "%"), "f|(a, (b))");
        assert_eq!(run("|a\nb\n\nc\n\nd", "}"), "a\nb\n|\nc\n\nd");
        assert_eq!(run("|a\nb\n\nc\n\nd", "2}"), "a\nb\n\nc\n|\nd");
        assert_eq!(run("a\nb\n\nc\n\n|d", "{"), "a\nb\n\nc\n|\nd");
        assert_eq!(run("ab|c\nx", "j"), "abc\n|x");
        assert_eq!(run("abc\n|x", "k"), "|abc\nx");
        assert_eq!(run("a|bc", "l$h"), "a|bc");
        assert_eq!(run("한|글자", "l"), "한글|자");
    }

    #[test]
    fn operators_with_motions_and_counts() {
        assert_eq!(run("|one two three", "dw"), "|two three");
        assert_eq!(run("|one two three", "2dw"), "|three");
        assert_eq!(run("|one two three", "d2w"), "|three");
        assert_eq!(run("one |two\nnext", "dw"), "one| \nnext");
        assert_eq!(run("|one two", "cwONE<esc>"), "ON|E two");
        assert_eq!(run("|one two", "de"), "| two");
        assert_eq!(run("a|bc def", "d$"), "|a");
        assert_eq!(run("abc |def", "d0"), "|def");
        assert_eq!(run("abc |def", "D"), "abc| ");
        assert_eq!(run("abc |def", "C!<esc>"), "abc |!");
        assert_eq!(run("|a.b(c)", "dfb"), "|(c)");
        assert_eq!(run("|a.b(c)", "dtb"), "|b(c)");
        assert_eq!(run("1\n|2\n3\n4", "dj"), "1\n|4");
        assert_eq!(run("1\n|2\n3", "dG"), "|1");
        assert_eq!(run("1\n|2\n3", "dgg"), "|3");
        assert_eq!(run("|f(a, b) x", "d%"), "| x");
        assert_eq!(run("|a b\n\nc", "d}"), "|\nc");
        assert_eq!(run("|abc", "yl"), "|abc");
    }

    #[test]
    fn line_forms_and_registers() {
        assert_eq!(run("1\n|2\n3", "dd"), "1\n|3");
        assert_eq!(run("1\n|2\n3", "2dd"), "|1");
        assert_eq!(run("1\n2\n|3", "dd"), "1\n|2");
        assert_eq!(run("  |ab\ncd", "ccx<esc>"), "  |x\ncd");
        assert_eq!(run("|1\n2", "yyp"), "1\n|1\n2");
        assert_eq!(run("1\n|2", "yyP"), "1\n|2\n2");
        assert_eq!(run("|1\n2", "yyjp"), "1\n2\n|1");
        assert_eq!(run("|ab", "xp"), "b|a");
        assert_eq!(run("|ab", "x2p"), "ba|a");
        assert_eq!(run("a|bc", "X"), "|bc");
        assert_eq!(run("|abcd", "3x"), "|d");
        // "0 keeps the last yank after a delete.
        assert_eq!(run("|ab cd", "ywwdw\"0P"), "abab|  ");
        let mut vim = Vim::new("    ");
        let (_, effects) = run_with(&mut vim, "|line", "\"+yy", None);
        assert_eq!(effects, [Effect::Copy("line\n".into())]);
        let (out, _) = run_with(&mut vim, "|a", "\"+p", Some("XY"));
        assert_eq!(out, "aX|Y");
        let (out, _) = run_with(&mut vim, "|a\nb", "\"+p", Some("new\n"));
        assert_eq!(out, "a\n|new\nb");
    }

    #[test]
    fn text_objects() {
        assert_eq!(run("one t|wo three", "diw"), "one | three");
        assert_eq!(run("one t|wo three", "daw"), "one |three");
        assert_eq!(run("say \"h|i there\" now", "di\""), "say \"|\" now");
        assert_eq!(run("say \"h|i there\" now", "da\""), "say | now");
        assert_eq!(run("f(a, (|b), c)", "di("), "f(a, (|), c)");
        assert_eq!(run("f(a, |(b), c)", "di("), "f(a, (|), c)");
        assert_eq!(run("f(|a, (b), c)", "da("), "|f");
        assert_eq!(run("fn x() {\n    |a;\n}\n", "ci{y<esc>"), "fn x() {\n|y}\n");
        assert_eq!(run("x = {|a}", "di{"), "x = {|}");
        assert_eq!(run("x = [1, |2]", "ci[0<esc>"), "x = [|0]");
        assert_eq!(run("x = (|1)", "yi(P"), "x = (|11)");
    }

    #[test]
    fn actions() {
        assert_eq!(run("|ab", "ix<esc>"), "|xab");
        assert_eq!(run("|ab", "ax<esc>"), "a|xb");
        assert_eq!(run("a|b", "Ax<esc>"), "ab|x");
        assert_eq!(run("  a|b", "Ix<esc>"), "  |xab");
        assert_eq!(run("  |ab", "ox<esc>"), "  ab\n  |x");
        assert_eq!(run("  |ab", "Ox<esc>"), "  |x\n  ab");
        assert_eq!(run("|abc", "2rx"), "x|xc");
        assert_eq!(run("|abc", "5rx"), "|abc");
        assert_eq!(run("|a\n  b\nc", "J"), "a| b\nc");
        assert_eq!(run("|a\n  b\nc", "3J"), "a b| c");
        assert_eq!(run("|aBc", "~~"), "Ab|c");
        assert_eq!(run("|a\nb", ">>"), "    |a\nb");
        assert_eq!(run("|a\nb", "2>>"), "    |a\n    b");
        assert_eq!(run("      |a", "<<"), "  |a");
        assert_eq!(run("\t|a", "<<"), "|a");
        assert_eq!(run("|a\nb\nc", ">j"), "    |a\n    b\nc");
        // A visual selection ending in a multi-byte character.
        assert_eq!(run("  |가\nb", "v<"), "|가\nb");
        assert_eq!(run("|ab", "s<esc>"), "|b");
        let mut vim = Vim::new("    ");
        let (_, effects) = run_with(&mut vim, "|a", "2u<c-r>", None);
        assert_eq!(effects, [Effect::Undo, Effect::Undo, Effect::Redo]);
    }

    #[test]
    fn dot_repeats_the_last_change() {
        assert_eq!(run("|a b c d", "dw."), "|c d");
        assert_eq!(run("|a b c d e", "dw2."), "|d e");
        assert_eq!(run("|1\n2\n3\n4", "dd.."), "|4");
        assert_eq!(run("|ab ab", "cwxy<esc>w."), "xy x|y");
        assert_eq!(run("|a\nb", "A;<esc>j."), "a;\nb|;");
        assert_eq!(run("|abc", "x.."), "|");
        assert_eq!(run("|a b", "ix<esc>ll."), "xa|x b");
        // Moves and yanks are not changes.
        assert_eq!(run("|a b c", "dwyw."), "|c");
    }

    #[test]
    fn visual_modes() {
        assert_eq!(run("|abcd", "vld"), "|cd");
        assert_eq!(run("|abcd", "vlly$p"), "abcdab|c");
        assert_eq!(run("1\n|2\n3\n4", "Vjd"), "1\n|4");
        assert_eq!(run("1\n|2\n3", "Vy"), "1\n|2\n3");
        assert_eq!(run("|ab cd", "ve~"), "|AB cd");
        assert_eq!(run("|ab cd", "vecX<esc>"), "|X cd");
        assert_eq!(run("one t|wo", "viwd"), "one| ");
        assert_eq!(run("|a\nb\nc", "Vj>"), "    |a\n    b\nc");
        assert_eq!(run("|abc", "vlrx"), "|xxc");
        assert_eq!(run("|a\nb", "VJ"), "a| b");
        assert_eq!(run("|a\nb", "VjJ"), "a| b");
        assert_eq!(run("|ab", "vl<esc>"), "a|b");
        assert_eq!(run("|ab", "vlhohd"), "|b");
    }

    #[test]
    fn ex_commands() {
        let mut vim = Vim::new("    ");
        assert_eq!(run_with(&mut vim, "|a", ":w<cr>", None).1, [Effect::Save]);
        assert_eq!(run_with(&mut vim, "|a", ":q<cr>", None).1, [Effect::Quit]);
        assert_eq!(run_with(&mut vim, "|a", ":wq<cr>", None).1, [Effect::SaveQuit]);
        assert_eq!(run_with(&mut vim, "|a", ":x<cr>", None).1, [Effect::SaveQuit]);
        assert_eq!(run("|1\n2\n  3", ":3<cr>"), "1\n2\n  |3");
        assert_eq!(run("|1\n2", ":9<cr>"), "1\n|2");
        assert_eq!(run("|1\n2", ":wx<bs><bs><esc>j"), "1\n|2");
        assert_eq!(vim.mode, Mode::Normal);
    }

    #[test]
    fn shortcuts_pass_through() {
        let token = |k: &'static str| super::token(&gpui_kit::Keystroke::parse(k).unwrap());
        for k in ["cmd-p", "cmd-shift-p", "ctrl-p", "alt-left", "f9", "cmd-s", "ctrl-shift--"] {
            assert_eq!(token(k), None, "{k}");
        }
        assert_eq!(token("ctrl-r").as_deref(), Some("ctrl-r"));
        assert_eq!(token("escape").as_deref(), Some("escape"));
        assert_eq!(token("j").as_deref(), Some("j"));
    }

    #[test]
    fn insert_mode_passes_keys_and_escape_steps_back() {
        let mut vim = Vim::new("    ");
        let mut buf = Buf { text: "ab".into(), cursor: 2, anchor: 0 };
        assert!(vim.key("A", &mut buf, &|| None).is_some());
        assert_eq!(vim.mode, Mode::Insert);
        assert!(vim.key("x", &mut buf, &|| None).is_none());
        assert!(vim.key("escape", &mut buf, &|| None).is_some());
        assert_eq!((vim.mode, buf.cursor), (Mode::Normal, 1));
        // Unknown keys in normal mode are swallowed, not typed.
        assert!(vim.key("Q", &mut buf, &|| None).is_some());
        assert_eq!(buf.text, "ab");
    }
}

#[cfg(test)]
mod prop_tests {
    use super::{Buf, Vim};
    use proptest::prelude::*;

    const KEYS: &[&str] = &[
        "h", "j", "k", "l", "w", "b", "e", "W", "B", "E", "0", "$", "^", "G", "g", "x", "X", "d", "c", "y", "p",
        "P", "r", "R", "u", "i", "a", "o", "O", "A", "I", "v", "V", ".", ";", ",", "f", "F", "t", "T", "%", "{",
        "}", "(", ")", "<", ">", "~", "J", "s", "S", "D", "C", "Y", "1", "2", "3", "\"", "'", ":", "한", "é",
        "escape", "enter", "backspace", "ctrl-r", "ctrl-p",
    ];

    proptest! {
        /// Any keys on any text (multi-byte characters included) keep the cursor and selection on
        /// character boundaries and never panic.
        #[test]
        fn keys_never_split_characters(
            text in "[a-c 가한é😀\n\t(){}\"'`]{0,24}",
            at in 0usize..64,
            keys in proptest::collection::vec(proptest::sample::select(KEYS), 0..24),
        ) {
            let cursor = text.floor_char_boundary(at.min(text.len()));
            let mut buf = Buf { text, cursor, anchor: cursor };
            let mut vim = Vim::new("  ");
            for k in keys {
                // The editor types what vim passes on.
                if vim.key(k, &mut buf, &|| Some("붙여".to_owned())).is_none() && k.chars().count() == 1 {
                    buf.text.insert_str(buf.cursor, k);
                    buf.cursor += k.len();
                }
                prop_assert!(buf.text.is_char_boundary(buf.cursor), "cursor {} in {:?}", buf.cursor, buf.text);
                if matches!(vim.mode, super::Mode::Visual | super::Mode::VisualLine) {
                    prop_assert!(buf.text.is_char_boundary(buf.anchor), "anchor {} in {:?}", buf.anchor, buf.text);
                }
                if let Some(r) = vim.selection(&buf) {
                    prop_assert!(buf.text.get(r.clone()).is_some(), "selection {r:?} in {:?}", buf.text);
                }
            }
        }
    }
}

#[cfg(test)]
mod editor_tests {
    use gpui_kit::component::input::EditorState;
    use gpui_kit::{AppContext as _, Entity, Keystroke, TestAppContext};

    use super::{Effect, Mode, handle, status, takes};
    use crate::app::test_ui;

    struct Host(Entity<EditorState>);

    impl gpui_kit::Render for Host {
        fn render(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Self>) -> impl gpui_kit::IntoElement {
            gpui_kit::div()
        }
    }

    fn key(text: &'static str) -> Keystroke {
        Keystroke::parse(text).unwrap_or_else(|_| panic!("not a key name: {text}"))
    }

    /// Types `keys` (space-separated) into the editor through vim and returns the effects left to the app.
    fn typed(cx: &mut TestAppContext, window: gpui_kit::AnyWindowHandle, host: &Entity<Host>, keys: &'static str) -> Vec<Effect> {
        let keys: Vec<Keystroke> = keys.split(' ').map(key).collect();
        test_ui::act(cx, window, host, move |h, window, cx| {
            let editor = h.0.clone();
            keys.iter().flat_map(|k| handle(&editor, "    ", k, window, cx)).collect()
        })
    }

    fn text(cx: &mut TestAppContext, host: &Entity<Host>) -> String {
        cx.read(|cx| host.read(cx).0.read(cx).text().to_string())
    }

    #[gpui_kit::test]
    fn keys_edit_the_editor_and_leave_saving_to_the_app(cx: &mut TestAppContext) {
        let (window, host) = test_ui::open(cx, |window, cx| {
            Host(cx.new(|cx| EditorState::new(window, cx).default_value("one\ntwo\nthree")))
        });
        let editor = cx.read(|cx| host.read(cx).0.clone());
        // Before any key the editor is in normal mode: vim takes plain keys, not shortcuts.
        assert!(takes(&editor, &key("d")));
        assert!(!takes(&editor, &key("cmd-s")));
        assert!(typed(cx, window, &host, "cmd-s").is_empty());
        assert!(typed(cx, window, &host, "d d").is_empty());
        assert_eq!(text(cx, &host), "two\nthree");
        assert_eq!(status(&editor), Some((Mode::Normal, String::new())));
        // Insert mode leaves typing to the editor, except Esc.
        typed(cx, window, &host, "i");
        assert_eq!(status(&editor).map(|s| s.0), Some(Mode::Insert));
        assert!(!takes(&editor, &key("x")));
        assert!(takes(&editor, &key("escape")));
        typed(cx, window, &host, "escape");
        // `"+yy` copies the line to the system clipboard; `:w` asks the app to save.
        typed(cx, window, &host, "shift-\" + y y");
        assert_eq!(cx.read_from_clipboard().and_then(|c| c.text()).as_deref(), Some("two\n"));
        assert_eq!(typed(cx, window, &host, ": w enter"), [Effect::Save]);
        // Undo and redo go to the editor itself.
        assert!(typed(cx, window, &host, "u ctrl-r").is_empty());
        // Visual mode selects in the editor; a click that clears the selection ends it.
        typed(cx, window, &host, "v l");
        assert_eq!(status(&editor).map(|s| s.0), Some(Mode::Visual));
        let selected = cx.read(|cx| editor.read(cx).selected_range());
        assert!(!selected.is_empty(), "{selected:?}");
        test_ui::act(cx, window, &host, |h, _, cx| h.0.update(cx, |e, cx| e.set_selected_range(1..1, cx)));
        typed(cx, window, &host, "l");
        assert_eq!(status(&editor).map(|s| s.0), Some(Mode::Normal));
    }
}
