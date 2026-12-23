//! 충돌 처리: 멈춘 합치기·리베이스·체리픽·되돌리기를 읽고, 이어 가기·건너뛰기·그만두기,
//! 파일·덩어리 단위로 한쪽 받기, 그리고 AI 없이 확실한 덩어리만 저절로 푸는 것.
//!
//! cozzle이 시작하는 합치기 동작에는 사용자 설정을 바꾸지 않고 `-c`로 세 가지를 붙인다.
//! `merge.conflictStyle=zdiff3`(표시에 공통 조상을 넣고 양쪽에 같은 줄은 밖으로 뺀다),
//! `rerere.enabled`·`rerere.autoUpdate`(한 번 푼 충돌을 다음에 저절로 다시 풀고 올린다),
//! `-X diff-algorithm=histogram`(ort의 기본값이지만 오래된 git에서도 같게 못 박는다).
//! 쓰기는 사용자가 누른 동작이라 보통 git(훅이 돈다), 읽기는 `quiet_git`이다.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use crate::git_ops::{self, Op, PullMode};
use crate::i18n::tr;
use crate::workspace as ws_git;

const MERGE_CONFIG: [&str; 6] = [
    "-c",
    "merge.conflictStyle=zdiff3",
    "-c",
    "rerere.enabled=true",
    "-c",
    "rerere.autoUpdate=true",
];

/// 덩어리를 나누는 표시 길이. git 기본값이다.
// ponytail: `conflict-marker-size` 속성으로 바꾼 저장소는 표시를 못 읽어 덩어리 단위 단추가 안 보인다.
const MARKER: usize = 7;

/// 이보다 큰 파일은 덩어리를 읽지 않는다(편집기로 연다).
const MAX_FILE: u64 = 4 << 20;

/// 멈춰 있는 동작.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Operation {
    Merge,
    Rebase,
    CherryPick,
    Revert,
    /// 진행 중인 동작 없이 충돌만 남은 경우. 보통 stash 꺼내기다.
    Stash,
}

impl Operation {
    pub fn label(self) -> &'static str {
        match self {
            Operation::Merge => tr("conflicts.op.merge"),
            Operation::Rebase => tr("conflicts.op.rebase"),
            Operation::CherryPick => tr("conflicts.op.cherry_pick"),
            Operation::Revert => tr("conflicts.op.revert"),
            Operation::Stash => tr("conflicts.op.stash"),
        }
    }

    fn command(self) -> Option<&'static str> {
        match self {
            Operation::Merge => Some("merge"),
            Operation::Rebase => Some("rebase"),
            Operation::CherryPick => Some("cherry-pick"),
            Operation::Revert => Some("revert"),
            Operation::Stash => None,
        }
    }

    pub fn can(self, step: Step) -> bool {
        match step {
            Step::Continue | Step::Abort => self != Operation::Stash,
            Step::Skip => matches!(
                self,
                Operation::Rebase | Operation::CherryPick | Operation::Revert
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Continue,
    Skip,
    Abort,
}

/// 충돌 난 파일의 꼴(`git status`의 XY).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    BothModified,
    BothAdded,
    BothDeleted,
    DeletedByUs,
    DeletedByThem,
    AddedByUs,
    AddedByThem,
}

impl Kind {
    fn parse(xy: &str) -> Option<Kind> {
        Some(match xy {
            "UU" => Kind::BothModified,
            "AA" => Kind::BothAdded,
            "DD" => Kind::BothDeleted,
            "DU" => Kind::DeletedByUs,
            "UD" => Kind::DeletedByThem,
            "AU" => Kind::AddedByUs,
            "UA" => Kind::AddedByThem,
            _ => return None,
        })
    }

    /// 양쪽 내용이 표시로 한 파일에 들어 있는 꼴.
    pub fn textual(self) -> bool {
        matches!(self, Kind::BothModified | Kind::BothAdded)
    }

    pub fn label(self) -> &'static str {
        match self {
            Kind::BothModified => tr("conflicts.kind.both_modified"),
            Kind::BothAdded => tr("conflicts.kind.both_added"),
            Kind::BothDeleted => tr("conflicts.kind.both_deleted"),
            Kind::DeletedByUs => tr("conflicts.kind.deleted_by_us"),
            Kind::DeletedByThem => tr("conflicts.kind.deleted_by_them"),
            Kind::AddedByUs => tr("conflicts.kind.added_by_us"),
            Kind::AddedByThem => tr("conflicts.kind.added_by_them"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct File {
    pub path: String,
    pub kind: Kind,
    /// 작업 트리 파일에 남은 충돌 덩어리 수. 못 읽으면 None.
    pub hunks: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub op: Option<Operation>,
    /// 리베이스의 지금 단계와 전체 단계.
    pub step: Option<(usize, usize)>,
    /// The commit being applied. It tells two steps apart that have no number.
    pub at: Option<String>,
    pub files: Vec<File>,
}

impl State {
    pub fn active(&self) -> bool {
        self.op.is_some() || !self.files.is_empty()
    }
}

/// 동작을 마친 뒤 알릴 것: 예전 해결로 푼 파일 수, 저절로 푼 파일별 덩어리 수.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct After {
    pub rerere: usize,
    pub auto: Vec<(String, usize)>,
}

/// 저장소의 충돌 상태를 읽는다.
pub fn load(root: &Path) -> State {
    let Some(dir) = git_dir(root) else {
        return State::default();
    };
    let read_n =
        |p: PathBuf| -> Option<usize> { std::fs::read_to_string(p).ok()?.trim().parse().ok() };
    let (op, step) = if dir.join("rebase-merge").is_dir() {
        let d = dir.join("rebase-merge");
        (
            Some(Operation::Rebase),
            read_n(d.join("msgnum")).zip(read_n(d.join("end"))),
        )
    } else if dir.join("rebase-apply").is_dir() {
        // `git am`도 이 폴더를 쓴다. 그때는 리베이스 단추가 맞지 않으므로 충돌만 보인다.
        let d = dir.join("rebase-apply");
        if d.join("applying").exists() {
            (None, None)
        } else {
            (
                Some(Operation::Rebase),
                read_n(d.join("next")).zip(read_n(d.join("last"))),
            )
        }
    } else if dir.join("MERGE_HEAD").is_file() {
        (Some(Operation::Merge), None)
    } else if dir.join("CHERRY_PICK_HEAD").is_file() {
        (Some(Operation::CherryPick), None)
    } else if dir.join("REVERT_HEAD").is_file() {
        (Some(Operation::Revert), None)
    } else {
        (None, None)
    };
    let at = match op {
        Some(Operation::Rebase) => Some("REBASE_HEAD"),
        Some(Operation::Merge) => Some("MERGE_HEAD"),
        Some(Operation::CherryPick) => Some("CHERRY_PICK_HEAD"),
        Some(Operation::Revert) => Some("REVERT_HEAD"),
        _ => None,
    }
    .and_then(|name| std::fs::read_to_string(dir.join(name)).ok());
    let status = ws_git::quiet_git(root)
        .args(["status", "--porcelain=v2", "-z", "--untracked-files=no", "--ignore-submodules=dirty"])
        .output()
        .map(|o| o.stdout)
        .unwrap_or_default();
    let files: Vec<File> = unmerged(&String::from_utf8_lossy(&status))
        .into_iter()
        .map(|(path, kind)| {
            let hunks = kind
                .textual()
                .then(|| read(root, &path).ok())
                .flatten()
                .and_then(|t| parse(&t).map(|d| d.hunks().count()));
            File { path, kind, hunks }
        })
        .collect();
    let op = op.or((!files.is_empty()).then_some(Operation::Stash));
    State { op, step, at, files }
}

fn git_dir(root: &Path) -> Option<PathBuf> {
    let o = ws_git::quiet_git(root)
        .args(["rev-parse", "--absolute-git-dir"])
        .output()
        .ok()?;
    o.status
        .success()
        .then(|| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
}

/// `git status --porcelain=v2 -z`의 충돌 줄(`u XY sub m1 m2 m3 mW h1 h2 h3 path`).
fn unmerged(status: &str) -> Vec<(String, Kind)> {
    let mut out = Vec::new();
    let mut entries = status.split('\0');
    while let Some(entry) = entries.next() {
        if entry.starts_with("2 ") {
            // 이름 바꾼 줄은 원래 경로가 다음 칸에 따로 온다.
            entries.next();
        } else if let Some(rest) = entry.strip_prefix("u ") {
            let mut parts = rest.splitn(10, ' ');
            let xy = parts.next().unwrap_or("");
            if let (Some(kind), Some(path)) = (Kind::parse(xy), parts.nth(8)) {
                out.push((path.to_owned(), kind));
            }
        }
    }
    out
}

/// cozzle이 시작하는 동작 가운데 합치기를 하는 것.
fn merges(op: &Op) -> bool {
    matches!(
        op,
        Op::Merge(_)
            | Op::MergeCommit { .. }
            | Op::Rebase(_)
            | Op::CherryPick { .. }
            | Op::Revert { .. }
            | Op::Pull(PullMode::Rebase | PullMode::Merge)
            | Op::Pop
    )
}

/// Refuses what merges in a repository on a server: a conflict is read and settled in files on this computer. Runs
/// nothing, so that it can be asked before anything starts.
pub fn check_place(root: &Path, op: &Op) -> Result<(), String> {
    if merges(op) { check_local(root) } else { Ok(()) }
}

/// The same for what goes on with a conflict or settles one.
pub fn check_local(root: &Path) -> Result<(), String> {
    if crate::remote::locate(root).is_some() { Err(tr("remote.unsupported").into()) } else { Ok(()) }
}

/// 그래프의 동작을 돌린다. 합치는 동작이면 위 설정을 붙이고, 멈추면 확실한 덩어리를 저절로 푼다.
pub fn run(root: &Path, op: &Op) -> (Result<String, String>, After) {
    if !merges(op) {
        return (git_ops::run(root, op), After::default());
    }
    if let Err(error) = check_place(root, op) {
        return (Err(error), After::default());
    }
    let mut args = match crate::git_guard::prepare(root, op) {
        Ok(args) => args,
        Err(error) => return (Err(error), After::default()),
    };
    // stash에는 전략 옵션이 없다.
    if *op != Op::Pop {
        args.splice(
            1..1,
            ["-X".to_owned(), "diff-algorithm=histogram".to_owned()],
        );
    }
    let (result, after) = finish_step(root, &args);
    let Op::MergeCommit { commit, name, .. } = op else {
        return (result, after);
    };
    name_theirs(root, commit, name);
    (result.map_err(|error| error.replace(commit.as_str(), name)), after)
}

/// `Op::StashApply`, set up like `Op::Pop`.
pub fn apply(root: &Path, stash: &str) -> (Result<String, String>, After) {
    if let Err(error) = check_place(root, &Op::Pop) {
        return (Err(error), After::default());
    }
    match crate::git_guard::prepare(root, &Op::StashApply(stash.to_owned())) {
        Ok(args) => finish_step(root, &args),
        Err(error) => (Err(error), After::default()),
    }
}

/// Git marks the other side of a conflict with what it was given to merge, which is `commit`. Puts `name` there.
fn name_theirs(root: &Path, commit: &str, name: &str) {
    for file in load(root).files.iter().filter(|file| file.kind.textual()) {
        let Ok(text) = read(root, &file.path) else { continue };
        let Some(doc) = parse(&text) else { continue };
        let named = doc.render(|_, h| with_name(h, commit, name));
        if named != text {
            // The conflict is the same without it.
            write(root, &file.path, &named).ok();
        }
    }
}

/// `h` with `name` for `commit` in the mark of the other side. In a renamed file Git puts `:` and the path after it.
fn with_name(h: &Hunk, commit: &str, name: &str) -> Option<String> {
    h.theirs_label.strip_prefix(commit).filter(|rest| rest.is_empty() || rest.starts_with(':'))?;
    let last = h.raw.trim_end_matches(['\n', '\r']).rfind('\n').map_or(0, |at| at + 1);
    let at = last + MARKER + 1;
    Some(format!("{}{name}{}", &h.raw[..at], &h.raw[at + commit.len()..]))
}

/// 멈춘 동작을 이어 가거나 건너뛰거나 그만둔다.
pub fn step(root: &Path, op: Operation, step: Step) -> (Result<String, String>, After) {
    let Some(command) = op.command().filter(|_| op.can(step)) else {
        return (Err(tr("conflicts.error.no_op").into()), After::default());
    };
    let flag = match step {
        Step::Continue => "--continue",
        Step::Skip => "--skip",
        Step::Abort => "--abort",
    };
    let args = [command.to_owned(), flag.to_owned()];
    git_ops::refresh_index(root);
    if let Err(error) = crate::git_guard::check_step(root, step) {
        return (Err(error), After::default());
    }
    if step == Step::Abort {
        return (user_git(root, &args).0, After::default());
    }
    finish_step(root, &args)
}

fn finish_step(root: &Path, args: &[String]) -> (Result<String, String>, After) {
    let (result, rerere) = user_git(root, args);
    let auto = if load(root).files.is_empty() {
        Vec::new()
    } else {
        auto_pass(root)
    };
    (result, After { rerere, auto })
}

/// 사용자의 git을 합치기 설정과 함께 돌린다. 예전 해결로 푼 파일 수를 함께 돌려준다.
/// 그 수는 git 안내 글에서 세므로 메시지를 영어로 고정한다.
// ponytail: 안내 글을 센다. git이 이 문구를 바꾸면 0으로 보인다(해결 자체는 그대로 된다).
fn user_git(root: &Path, args: &[String]) -> (Result<String, String>, usize) {
    let output = crate::background::command("git")
        .arg("-C")
        .arg(root)
        .args(MERGE_CONFIG)
        .args(crate::git_guard::NO_FOLDER_RENAMES)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        // 이어 가기의 커밋 메시지는 git이 준비한 것을 그대로 쓴다.
        .env("GIT_EDITOR", "true")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .output();
    let rerere = output.as_ref().map_or(0, |o| {
        String::from_utf8_lossy(&o.stderr)
            .lines()
            .chain(String::from_utf8_lossy(&o.stdout).lines())
            .filter(|l| l.contains("using previous resolution"))
            .count()
    });
    (git_ops::finish(output), rerere)
}

/// 경로를 받는 보통 git. 경로는 `--` 뒤에 글자 그대로 넘긴다.
fn path_git(root: &Path, args: &[&str], path: &str) -> Result<String, String> {
    let output = crate::background::command("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .arg("--")
        .arg(path)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .stdin(Stdio::null())
        .output();
    git_ops::finish(output)
}

// ---- 표시 읽기 ----

/// 충돌 덩어리 하나. `ours`·`base`·`theirs`는 줄 끝까지 원래대로 담는다.
#[derive(Clone, Debug, PartialEq)]
pub struct Hunk {
    /// `<<<<<<<` 줄 번호(1부터).
    pub line: usize,
    pub ours: String,
    /// zdiff3·diff3 표시일 때만 있다.
    pub base: Option<String>,
    pub theirs: String,
    pub ours_label: String,
    pub theirs_label: String,
    /// 표시를 포함한 원래 글.
    pub raw: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Text(String),
    Hunk(Hunk),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Doc {
    pub pieces: Vec<Piece>,
}

/// 덩어리를 무엇으로 바꿀지.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Ours,
    Theirs,
    OursThenTheirs,
    TheirsThenOurs,
}

impl Hunk {
    pub fn take(&self, choice: Choice) -> String {
        match choice {
            Choice::Ours => self.ours.clone(),
            Choice::Theirs => self.theirs.clone(),
            Choice::OursThenTheirs => format!("{}{}", self.ours, self.theirs),
            Choice::TheirsThenOurs => format!("{}{}", self.theirs, self.ours),
        }
    }
}

impl Doc {
    pub fn hunks(&self) -> impl Iterator<Item = &Hunk> {
        self.pieces.iter().filter_map(|p| match p {
            Piece::Hunk(h) => Some(h),
            Piece::Text(_) => None,
        })
    }

    /// 덩어리마다 `pick`이 준 글로 바꾼다. None이면 표시째 둔다.
    pub fn render(&self, mut pick: impl FnMut(usize, &Hunk) -> Option<String>) -> String {
        let mut out = String::new();
        let mut index = 0;
        for piece in &self.pieces {
            match piece {
                Piece::Text(t) => out.push_str(t),
                Piece::Hunk(h) => {
                    out.push_str(&pick(index, h).unwrap_or_else(|| h.raw.clone()));
                    index += 1;
                }
            }
        }
        out
    }
}

/// 이 줄이 `ch`로 된 충돌 표시인지. 표시 뒤는 줄 끝이나 공백(이름표)이어야 한다.
fn marker(line: &str, ch: char) -> Option<&str> {
    let body = line.trim_end_matches(['\n', '\r']);
    let rest = body.strip_prefix(&*ch.to_string().repeat(MARKER))?;
    if rest.is_empty() {
        Some("")
    } else {
        rest.strip_prefix(' ')
    }
}

/// 표시가 든 글을 나눈다. 표시가 어긋나면(닫히지 않음·겹침) None.
pub fn parse(text: &str) -> Option<Doc> {
    #[derive(PartialEq)]
    enum At {
        Out,
        Ours,
        Base,
        Theirs,
    }
    let mut pieces = Vec::new();
    let mut text_buf = String::new();
    let mut at = At::Out;
    let mut hunk = Hunk {
        line: 0,
        ours: String::new(),
        base: None,
        theirs: String::new(),
        ours_label: String::new(),
        theirs_label: String::new(),
        raw: String::new(),
    };
    for (n, line) in text.split_inclusive('\n').enumerate() {
        match at {
            At::Out => {
                if let Some(label) = marker(line, '<') {
                    if !text_buf.is_empty() {
                        pieces.push(Piece::Text(std::mem::take(&mut text_buf)));
                    }
                    hunk = Hunk {
                        line: n + 1,
                        ours: String::new(),
                        base: None,
                        theirs: String::new(),
                        ours_label: label.to_owned(),
                        theirs_label: String::new(),
                        raw: line.to_owned(),
                    };
                    at = At::Ours;
                    continue;
                }
                // 짝 없는 닫는 표시는 손으로 고치다 만 것일 수 있다.
                if marker(line, '>').is_some() {
                    return None;
                }
                text_buf.push_str(line);
                continue;
            }
            _ if marker(line, '<').is_some() => return None,
            At::Ours if marker(line, '|').is_some() => {
                hunk.base = Some(String::new());
                at = At::Base;
            }
            At::Ours | At::Base if marker(line, '=') == Some("") => at = At::Theirs,
            At::Theirs if marker(line, '>').is_some() => {
                hunk.theirs_label = marker(line, '>').unwrap_or("").to_owned();
                hunk.raw.push_str(line);
                pieces.push(Piece::Hunk(hunk.clone()));
                at = At::Out;
                continue;
            }
            At::Ours => hunk.ours.push_str(line),
            At::Base => hunk.base.get_or_insert_default().push_str(line),
            At::Theirs => hunk.theirs.push_str(line),
        }
        hunk.raw.push_str(line);
    }
    if at != At::Out {
        return None;
    }
    if !text_buf.is_empty() {
        pieces.push(Piece::Text(text_buf));
    }
    Some(Doc { pieces })
}

// ---- 저절로 풀기 ----

/// 덩어리 하나를 AI 없이 확실할 때만 푼다. 조금이라도 애매하면 None.
/// - 양쪽이 같으면 그것.
/// - 한쪽이 공통 조상과 같으면(줄 끝 공백·줄바꿈 차이만 있어도) 다른 쪽.
/// - 양쪽이 공통 조상의 서로 다른 줄만 고쳤으면 줄 단위로 합친다. 같은 자리에 넣은 줄은 순서를 알 수 없어 풀지 않는다.
pub fn auto_resolve(base: Option<&str>, ours: &str, theirs: &str) -> Option<String> {
    if ours == theirs {
        return Some(ours.to_owned());
    }
    let base = base?;
    if ours == base {
        return Some(theirs.to_owned());
    }
    if theirs == base {
        return Some(ours.to_owned());
    }
    let (b, o, t) = (norm(base), norm(ours), norm(theirs));
    match (o == b, t == b) {
        // 한쪽은 공백만 바꿨다. 내용을 바꾼 쪽을 받는다.
        (true, false) => return Some(theirs.to_owned()),
        (false, true) => return Some(ours.to_owned()),
        // 양쪽이 공백만 바꿨거나, 같은 내용을 다른 공백으로 바꿨다. 어느 공백인지 모른다.
        (true, true) => return None,
        _ if o == t => return None,
        _ => {}
    }
    merge_lines(base, ours, theirs)
}

/// 줄 끝 공백과 `\r`을 뗀 줄들.
fn norm(text: &str) -> Vec<&str> {
    text.lines()
        .map(|l| l.trim_end_matches([' ', '\t', '\r']))
        .collect()
}

/// 공통 조상 `[start, end)` 줄을 `lines`로 바꾸는 고침 하나. 넣기만 하면 start == end.
#[derive(Clone, Debug, PartialEq)]
struct Edit<'a> {
    start: usize,
    end: usize,
    lines: Vec<&'a str>,
}

/// 줄 단위 3-way 합치기. 두 쪽 고침이 서로 닿지 않을 때만.
fn merge_lines(base: &str, ours: &str, theirs: &str) -> Option<String> {
    let b: Vec<&str> = base.split_inclusive('\n').collect();
    let o: Vec<&str> = ours.split_inclusive('\n').collect();
    let t: Vec<&str> = theirs.split_inclusive('\n').collect();
    // 마지막 줄에 줄바꿈이 없으면 붙여 쓸 때 줄이 합쳐진다.
    if [base, ours, theirs]
        .iter()
        .any(|s| !s.is_empty() && !s.ends_with('\n'))
    {
        return None;
    }
    let mine = edits(&b, &o)?;
    let other = edits(&b, &t)?;
    let mut all: Vec<&Edit> = Vec::new();
    for e in &mine {
        for f in &other {
            if e != f && touches(e, f) {
                return None;
            }
        }
        all.push(e);
    }
    all.extend(other.iter().filter(|f| !mine.contains(f)));
    all.sort_by_key(|e| (e.start, e.end));
    let mut out = String::new();
    let mut at = 0;
    for e in all {
        out.extend(b[at..e.start].iter().copied());
        out.extend(e.lines.iter().copied());
        at = e.end;
    }
    out.extend(b[at..].iter().copied());
    Some(out)
}

/// 두 고침이 겹치거나, 넣기가 다른 고침의 끝에 붙어 순서가 애매한지.
fn touches(e: &Edit, f: &Edit) -> bool {
    let (ei, fi) = (e.start == e.end, f.start == f.end);
    match (ei, fi) {
        (true, true) => e.start == f.start,
        (true, false) => f.start <= e.start && e.start <= f.end,
        (false, true) => e.start <= f.start && f.start <= e.end,
        (false, false) => e.start < f.end && f.start < e.end,
    }
}

/// 공통 조상에서 한쪽으로 가는 줄 고침들(LCS). 너무 크면 None.
fn edits<'a>(base: &[&str], side: &[&'a str]) -> Option<Vec<Edit<'a>>> {
    let (n, m) = (base.len(), side.len());
    // ponytail: O(n·m) 표. 덩어리는 보통 작다. 크면 풀지 않는다.
    if n * m > 250_000 {
        return None;
    }
    let mut lcs = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if base[i] == side[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    let mut open: Option<(usize, usize)> = None;
    while i < n || j < m {
        if i < n && j < m && base[i] == side[j] {
            if let Some((bs, ss)) = open.take() {
                out.push(Edit {
                    start: bs,
                    end: i,
                    lines: side[ss..j].to_vec(),
                });
            }
            i += 1;
            j += 1;
            continue;
        }
        open.get_or_insert((i, j));
        if j < m && (i == n || lcs[i][j + 1] >= lcs[i + 1][j]) {
            j += 1;
        } else {
            i += 1;
        }
    }
    if let Some((bs, ss)) = open {
        out.push(Edit {
            start: bs,
            end: n,
            lines: side[ss..].to_vec(),
        });
    }
    Some(out)
}

/// 충돌 파일마다 확실한 덩어리를 푼다. 푼 덩어리가 있는 파일과 그 수.
pub fn auto_pass(root: &Path) -> Vec<(String, usize)> {
    let mut out = Vec::new();
    for file in load(root).files {
        if !file.kind.textual() {
            continue;
        }
        let Ok(text) = read(root, &file.path) else {
            continue;
        };
        let Some(doc) = parse(&text) else { continue };
        let mut solved = 0;
        let next = doc.render(|_, h| {
            let r = auto_resolve(h.base.as_deref(), &h.ours, &h.theirs);
            solved += r.is_some() as usize;
            r
        });
        if solved > 0 && write(root, &file.path, &next).is_ok() {
            out.push((file.path, solved));
        }
    }
    out
}

// ---- 파일 동작 ----

/// 저장소 안의 글 파일을 읽는다. 바이너리·너무 큰 파일은 오류.
pub fn read(root: &Path, rel: &str) -> Result<String, String> {
    let file = crate::search::inside(root, rel)?;
    if std::fs::metadata(&file).map_err(|e| e.to_string())?.len() > MAX_FILE {
        return Err(tr("conflicts.error.unreadable").into());
    }
    let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
    if bytes.contains(&0) {
        return Err(tr("conflicts.error.unreadable").into());
    }
    String::from_utf8(bytes).map_err(|_| tr("conflicts.error.unreadable").into())
}

fn write(root: &Path, rel: &str, text: &str) -> Result<(), String> {
    crate::search::write_atomic(&crate::search::inside(root, rel)?, text)
}

/// 덩어리 하나를 바꾼다. 화면이 본 덩어리(`raw`)와 지금 파일이 다르면 바꾸지 않는다.
pub fn apply_hunk(
    root: &Path,
    rel: &str,
    index: usize,
    raw: &str,
    choice: Choice,
) -> Result<(), String> {
    let text = read(root, rel)?;
    let doc = parse(&text).ok_or_else(|| tr("conflicts.error.changed").to_owned())?;
    if doc.hunks().nth(index).map(|h| h.raw.as_str()) != Some(raw) {
        return Err(tr("conflicts.error.changed").into());
    }
    write(
        root,
        rel,
        &doc.render(|i, h| (i == index).then(|| h.take(choice))),
    )
}

/// 파일 전체를 한쪽으로. 표시가 있으면 덩어리만 바꿔 저절로 합쳐진 부분을 남기고,
/// 없으면(바이너리 등) git이 그쪽 판으로 꺼낸다.
pub fn take_file(root: &Path, rel: &str, choice: Choice) -> Result<String, String> {
    if let Some(doc) = read(root, rel).ok().as_deref().and_then(parse)
        && doc.hunks().next().is_some()
    {
        write(root, rel, &doc.render(|_, h| Some(h.take(choice))))?;
        return Ok(String::new());
    }
    let side = match choice {
        Choice::Ours => "--ours",
        Choice::Theirs => "--theirs",
        _ => return Err(tr("conflicts.error.unreadable").into()),
    };
    path_git(root, &["checkout", side], rel)
}

/// 다 풀었다고 올린다. 표시가 남았으면 거절한다. 파일이 없으면 지운 것으로 올린다.
pub fn mark_resolved(root: &Path, rel: &str) -> Result<String, String> {
    if root.join(rel).exists() {
        if read(root, rel)
            .ok()
            .and_then(|t| parse(&t))
            .is_some_and(|d| d.hunks().next().is_some())
        {
            return Err(tr("conflicts.error.markers_left").into());
        }
        path_git(root, &["add"], rel)
    } else {
        path_git(root, &["rm", "--cached", "-q"], rel)
    }
}

/// 한쪽이 지운 파일을 남긴다(작업 트리의 내용으로).
pub fn keep(root: &Path, rel: &str) -> Result<String, String> {
    path_git(root, &["add"], rel)
}

/// 한쪽이 지운 파일을 지운다. 작업 트리 파일은 휴지통으로 보낸다.
pub fn delete(root: &Path, rel: &str) -> Result<String, String> {
    delete_with(root, rel, |path| crate::file_ops::trash(root, path))
}

fn delete_with(
    root: &Path,
    rel: &str,
    remove: impl Fn(&Path) -> Result<(), String>,
) -> Result<String, String> {
    let file = root.join(rel);
    if file.exists() {
        crate::search::inside(root, rel)?;
        remove(&file)?;
    }
    path_git(root, &["rm", "--cached", "-q", "--ignore-unmatch"], rel)
}

/// 저절로 푼 것을 되돌려 git이 만든 충돌 판(zdiff3)으로 다시 쓴다.
pub fn undo_auto(root: &Path, rel: &str) -> Result<String, String> {
    path_git(root, &["checkout", "--conflict=zdiff3"], rel)
}

/// 잠금 파일이면 받은 쪽을 받은 뒤 다시 만들 명령.
pub fn lockfile_command(rel: &str) -> Option<&'static str> {
    Some(match rel.rsplit('/').next()? {
        "package-lock.json" => "npm install",
        "pnpm-lock.yaml" => "pnpm install",
        "yarn.lock" => "yarn install",
        "Cargo.lock" => "cargo update --workspace",
        _ => return None,
    })
}

/// 잠금 파일은 덩어리를 합치지 않고 받은 쪽 판 전체를 받는다. 다시 만들기는 사용자가 한다.
pub fn take_lockfile(root: &Path, rel: &str) -> Result<String, String> {
    path_git(root, &["checkout", "--theirs"], rel)
}

// ---- 구조를 아는 합치기(설치돼 있을 때만) ----

/// PATH의 `mergiraf`. 함께 넣지 않는다.
pub fn mergiraf() -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(fake) = FAKE_MERGIRAF.with(|f| f.borrow().clone()) {
        return Some(fake);
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|d| d.join("mergiraf"))
        .find(|p| p.is_file())
}

#[cfg(test)]
thread_local! {
    /// A stand-in for `mergiraf` on this test thread (tests never run a real one).
    pub(crate) static FAKE_MERGIRAF: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// git이 든 세 판(공통 조상·우리·받은 쪽)을 임시 폴더에 꺼내 `mergiraf merge`로 합친다.
/// 표시 없이 깨끗하게 합쳐졌을 때만 그 글을 돌려준다(파일은 쓰지 않는다).
pub fn syntax_merge(root: &Path, rel: &str) -> Result<String, String> {
    let tool = mergiraf().ok_or_else(|| tr("conflicts.syntax.missing").to_owned())?;
    let stage = |n: u8| -> Option<Vec<u8>> {
        let o = ws_git::quiet_git(root)
            .args(["cat-file", "blob", &format!(":{n}:{rel}")])
            .output()
            .ok()?;
        o.status.success().then_some(o.stdout)
    };
    let (Some(ours), Some(theirs)) = (stage(2), stage(3)) else {
        return Err(tr("conflicts.syntax.failed").into());
    };
    let base = stage(1).unwrap_or_default();
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!("cozzle-merge-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    // 언어는 확장자로 고르므로 같은 확장자로 둔다.
    let ext = Path::new(rel)
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let path = |name: &str| dir.join(format!("{name}{ext}"));
    let result = (|| {
        for (name, bytes) in [("base", &base), ("ours", &ours), ("theirs", &theirs)] {
            std::fs::write(path(name), bytes).map_err(|e| e.to_string())?;
        }
        let status = crate::background::command(tool)
            .current_dir(&dir)
            .arg("merge")
            .args([path("base"), path("ours"), path("theirs")])
            .arg("-o")
            .arg(path("out"))
            .arg("-p")
            .arg(rel)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;
        let text = std::fs::read_to_string(path("out")).map_err(|e| e.to_string())?;
        let clean = parse(&text).is_some_and(|d| d.hunks().next().is_none());
        if status.success() && clean {
            Ok(text)
        } else {
            Err(tr("conflicts.syntax.failed").to_owned())
        }
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// 미리 본 구조 합치기 결과를 쓴다.
/// Only while the file still holds `seen`, the text the preview was made from.
pub fn write_merged(root: &Path, rel: &str, seen: &str, text: &str) -> Result<(), String> {
    if read(root, rel)? != seen {
        return Err(tr("conflicts.error.changed").into());
    }
    write(root, rel, text)
}

/// 편집기가 보일 충돌 덩어리 수(표시가 맞게 짝지어진 것만).
pub fn count_in(text: &str) -> usize {
    if !text.contains("<<<<<<<") {
        return 0;
    }
    parse(text).map_or(0, |d| d.hunks().count())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn res(base: &str, ours: &str, theirs: &str) -> Option<String> {
        auto_resolve(Some(base), ours, theirs)
    }

    #[test]
    fn resolves_only_when_sure() {
        // 같은 고침.
        assert_eq!(res("a\n", "b\n", "b\n").as_deref(), Some("b\n"));
        assert_eq!(auto_resolve(None, "b\n", "b\n").as_deref(), Some("b\n"));
        // 한쪽만 고침.
        assert_eq!(res("a\n", "a\n", "c\n").as_deref(), Some("c\n"));
        assert_eq!(res("a\n", "c\n", "a\n").as_deref(), Some("c\n"));
        // 공통 조상이 없으면 같을 때만.
        assert_eq!(auto_resolve(None, "a\n", "c\n"), None);
        // 한쪽은 줄 끝 공백·CRLF만 바꿨다 → 내용을 바꾼 쪽.
        assert_eq!(res("a\n", "a  \n", "c\n").as_deref(), Some("c\n"));
        assert_eq!(
            res("a\nb\n", "a\r\nb\r\n", "a\nB\n").as_deref(),
            Some("a\nB\n")
        );
        assert_eq!(res("a\n", "x\n", "a\t\n").as_deref(), Some("x\n"));
        // 양쪽 다 공백만 바꿨거나 같은 내용을 다른 공백으로: 애매.
        assert_eq!(res("a\n", "a \n", "a\t\n"), None);
        assert_eq!(res("a\n", "b \n", "b\n"), None);
        // 들여쓰기는 공백 차이로 보지 않는다.
        assert_eq!(res("a\n", "  a\n", "b\n"), None);
        // 서로 다른 줄(이웃한 줄 포함)을 고쳤다 → 합친다.
        assert_eq!(
            res("1\n2\n3\n", "1x\n2\n3\n", "1\n2\n3x\n").as_deref(),
            Some("1x\n2\n3x\n")
        );
        assert_eq!(
            res("1\n2\n", "1x\n2\n", "1\n2x\n").as_deref(),
            Some("1x\n2x\n")
        );
        // 한쪽은 지우고 다른 쪽은 떨어진 줄을 고쳤다.
        assert_eq!(
            res("1\n2\n3\n", "2\n3\n", "1\n2\n3x\n").as_deref(),
            Some("2\n3x\n")
        );
        // 같은 줄을 다르게 고쳤다.
        assert_eq!(res("1\n2\n", "1x\n2\n", "1y\n2\n"), None);
        // 같은 자리에 넣었다(순서가 다르거나 같은 줄들이어도).
        assert_eq!(res("", "a\nb\n", "b\na\n"), None);
        assert_eq!(res("x\n", "x\na\n", "x\nb\n"), None);
        // 넣기가 다른 쪽 고침에 붙어 있다.
        assert_eq!(res("1\n2\n", "1\nnew\n2\n", "1\n2x\n"), None);
        assert_eq!(res("1\n2\n", "1\nnew\n2\n", "1x\n2\n"), None);
        // 떨어진 넣기와 고침.
        assert_eq!(
            res("1\n2\n3\n", "0\n1\n2\n3\n", "1\n2\n3x\n").as_deref(),
            Some("0\n1\n2\n3x\n")
        );
        // 같은 고침이 양쪽에 있고 한쪽만 더 고쳤다.
        assert_eq!(
            res("1\n2\n3\n", "1x\n2\n3\n", "1x\n2\n3y\n").as_deref(),
            Some("1x\n2\n3y\n")
        );
        // 마지막 줄에 줄바꿈이 없으면 줄 단위로 합치지 않는다.
        assert_eq!(res("1\n2", "1x\n2", "1\n2x"), None);
        // CRLF 줄은 그대로 남는다.
        assert_eq!(
            res("1\r\n2\r\n3\r\n", "1x\r\n2\r\n3\r\n", "1\r\n2\r\n3x\r\n").as_deref(),
            Some("1x\r\n2\r\n3x\r\n")
        );
    }

    const ZDIFF3: &str = "top\r\n<<<<<<< HEAD\r\nours\r\n||||||| base\r\nold\r\n=======\r\ntheirs\r\n>>>>>>> side\r\nend\r\n";

    #[test]
    fn parses_and_writes_back_keeping_crlf() {
        let doc = parse(ZDIFF3).unwrap();
        let hunk = doc.hunks().next().unwrap();
        assert_eq!(hunk.line, 2);
        assert_eq!(hunk.ours, "ours\r\n");
        assert_eq!(hunk.base.as_deref(), Some("old\r\n"));
        assert_eq!(hunk.theirs, "theirs\r\n");
        assert_eq!(
            (hunk.ours_label.as_str(), hunk.theirs_label.as_str()),
            ("HEAD", "side")
        );
        assert_eq!(doc.render(|_, _| None), ZDIFF3);
        let take = |c| doc.render(|_, h| Some(h.take(c)));
        assert_eq!(take(Choice::Ours), "top\r\nours\r\nend\r\n");
        assert_eq!(take(Choice::Theirs), "top\r\ntheirs\r\nend\r\n");
        assert_eq!(
            take(Choice::OursThenTheirs),
            "top\r\nours\r\ntheirs\r\nend\r\n"
        );
        assert_eq!(
            take(Choice::TheirsThenOurs),
            "top\r\ntheirs\r\nours\r\nend\r\n"
        );
        // 표시 없는 merge 꼴, 비어 있는 쪽.
        let plain = parse("<<<<<<< a\n=======\nx\n>>>>>>> b\n").unwrap();
        let h = plain.hunks().next().unwrap();
        assert_eq!(
            (h.ours.as_str(), h.base.clone(), h.theirs.as_str()),
            ("", None, "x\n")
        );
        // 어긋난 표시.
        assert!(parse("<<<<<<< a\nx\n").is_none());
        assert!(parse("x\n>>>>>>> b\n").is_none());
        assert!(parse("<<<<<<< a\n<<<<<<< b\n=======\n>>>>>>> c\n").is_none());
        // 8개 이상이거나 글이 붙으면 표시가 아니다.
        assert_eq!(count_in("<<<<<<<< x\n<<<<<<<x\n"), 0);
        assert_eq!(count_in(ZDIFF3), 1);
    }

    #[test]
    fn reads_unmerged_status() {
        let status = "1 M. N... 100644 100644 100644 a b f\0\
            2 R. N... 100644 100644 100644 a b R100 new name\0old name\0\
            u UU N... 100644 100644 100644 100644 a b c dir/my file.txt\0\
            u DU N... 000000 100644 100644 100644 a b c gone\0\
            u AA N... 000000 100644 100644 100644 a b c added\0";
        assert_eq!(
            unmerged(status),
            [
                ("dir/my file.txt".to_owned(), Kind::BothModified),
                ("gone".to_owned(), Kind::DeletedByUs),
                ("added".to_owned(), Kind::BothAdded),
            ]
        );
    }

    #[test]
    fn knows_lockfiles() {
        assert_eq!(lockfile_command("web/pnpm-lock.yaml"), Some("pnpm install"));
        assert_eq!(
            lockfile_command("Cargo.lock"),
            Some("cargo update --workspace")
        );
        assert_eq!(lockfile_command("src/lock.rs"), None);
    }

    // ---- 임시 저장소와 로컬 bare 원격으로 실제 충돌을 만든다 ----

    fn git(dir: &Path, args: &[&str]) -> String {
        let o = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "init.defaultBranch=main"])
            .args(args)
            .env("GIT_EDITOR", "true")
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_owned()
    }

    /// `main`과 `side`가 같은 줄을 다르게 고친 저장소. 원격 `origin`(bare)에 main을 올려 둔다.
    fn repo(name: &str) -> (PathBuf, PathBuf) {
        let base =
            std::env::temp_dir().join(format!("cozzle-conflicts-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (bare, work) = (base.join("remote.git"), base.join("work"));
        std::fs::create_dir_all(&bare).unwrap();
        std::fs::create_dir_all(&work).unwrap();
        git(&bare, &["init", "-q", "--bare"]);
        git(&work, &["init", "-q"]);
        git(&work, &["config", "user.name", "t"]);
        git(&work, &["config", "user.email", "t@t"]);
        // 이 저장소만의 rerere 기록이 사용자 설정과 섞이지 않게 둔다.
        git(&work, &["config", "rerere.enabled", "false"]);
        std::fs::write(work.join("f.txt"), "a\r\nb\r\nc\r\n").unwrap();
        std::fs::write(work.join("g.txt"), "one\n").unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-q", "-m", "base"]);
        git(&work, &["remote", "add", "origin", bare.to_str().unwrap()]);
        git(&work, &["push", "-q", "origin", "main"]);
        git(&work, &["switch", "-q", "-c", "side"]);
        std::fs::write(work.join("f.txt"), "a\r\nB-side\r\nc\r\n").unwrap();
        git(&work, &["commit", "-q", "-am", "side 1"]);
        std::fs::write(work.join("g.txt"), "one\nside\n").unwrap();
        git(&work, &["commit", "-q", "-am", "side 2"]);
        git(&work, &["switch", "-q", "main"]);
        std::fs::write(work.join("f.txt"), "a\r\nB-main\r\nc\r\n").unwrap();
        git(&work, &["commit", "-q", "-am", "main"]);
        git(&work, &["push", "-q", "origin", "main"]);
        (base, work)
    }

    #[test]
    fn merge_conflict_round_trip_with_rerere_replay() {
        let (base, work) = repo("merge");
        let (result, after) = run(&work, &Op::Merge("side".into()));
        assert!(result.is_err());
        assert_eq!(after.rerere, 0);
        let state = load(&work);
        assert_eq!(state.op, Some(Operation::Merge));
        assert_eq!(state.files.len(), 1);
        assert_eq!(state.files[0].hunks, Some(1));
        // zdiff3라 공통 조상이 들어 있다.
        let text = read(&work, "f.txt").unwrap();
        let doc = parse(&text).unwrap();
        assert_eq!(doc.hunks().next().unwrap().base.as_deref(), Some("b\r\n"));
        // 표시가 남았으면 올리지 않는다.
        assert!(mark_resolved(&work, "f.txt").is_err());
        let raw = doc.hunks().next().unwrap().raw.clone();
        assert!(apply_hunk(&work, "f.txt", 0, "stale", Choice::Ours).is_err());
        apply_hunk(&work, "f.txt", 0, &raw, Choice::OursThenTheirs).unwrap();
        assert_eq!(
            read(&work, "f.txt").unwrap(),
            "a\r\nB-main\r\nB-side\r\nc\r\n"
        );
        mark_resolved(&work, "f.txt").unwrap();
        let (result, _) = step(&work, Operation::Merge, Step::Continue);
        result.unwrap();
        assert!(!load(&work).active());

        // 같은 합치기를 다시 하면 예전 해결로 저절로 풀린다.
        git(&work, &["reset", "-q", "--hard", "HEAD~1"]);
        let (result, after) = run(&work, &Op::Merge("side".into()));
        assert!(result.is_err(), "rerere는 고친 뒤 멈춘다");
        assert_eq!(after.rerere, 1);
        assert_eq!(
            read(&work, "f.txt").unwrap(),
            "a\r\nB-main\r\nB-side\r\nc\r\n"
        );
        assert!(load(&work).files.is_empty());
        // 되돌리면 충돌 판으로 돌아온다(올린 뒤에도).
        undo_auto(&work, "f.txt").unwrap();
        assert_eq!(load(&work).files.len(), 1);
        let (result, _) = step(&work, Operation::Merge, Step::Abort);
        result.unwrap();
        assert!(!load(&work).active());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn what_merges_is_refused_on_a_server_and_runs_nothing() {
        use crate::background::programs_of;
        let root = crate::remote::Target::parse("me@server.invalid:/srv/app").unwrap().root().expect("a runtime folder");
        let name = || "side".to_owned();
        let refused = || Err(tr("remote.unsupported").to_owned());
        for op in [
            Op::Merge(name()),
            Op::MergeCommit { commit: name(), name: name(), message: name() },
            Op::Rebase(name()),
            Op::CherryPick { hash: name(), merge: false },
            Op::Revert { hash: name(), merge: false },
            Op::Pull(PullMode::Merge),
            Op::Pull(PullMode::Rebase),
            Op::Pop,
        ] {
            assert_eq!(programs_of(|| run(&root, &op).0), (refused(), Vec::new()), "{op:?}");
            assert_eq!(check_place(Path::new("/srv/app"), &op), Ok(()), "{op:?} here");
        }
        assert_eq!(programs_of(|| apply(&root, "side").0), (refused(), Vec::new()));
        for op in [Op::Pull(PullMode::FfOnly), Op::Checkout(name()), Op::Stash, Op::StashApply(name()), Op::StashPop(name())] {
            assert_eq!(check_place(&root, &op), Ok(()), "{op:?} works there");
        }
    }

    #[test]
    fn a_merge_of_a_commit_stops_like_one_by_name() {
        let (base, work) = repo("named");
        let commit = git(&work, &["rev-parse", "side"]);
        let by_commit = crate::git_guard::merge_of_branch(&work, "side".into(), commit.clone()).unwrap();
        let [first, second] = [by_commit, Op::Merge("side".into())].map(|op| {
            assert!(!run(&work, &op).0.unwrap_err().contains(&commit));
            let message = std::fs::read_to_string(work.join(".git/MERGE_MSG")).unwrap();
            let text = read(&work, "f.txt").unwrap();
            step(&work, Operation::Merge, Step::Abort).0.unwrap();
            (message, text)
        });
        assert_eq!(first, second);
        assert!(first.1.contains(">>>>>>> side\r\n"), "{}", first.1);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_conflict_in_a_renamed_file_shows_the_name_too() {
        let (base, work) = repo("named-renamed");
        let lines = |fifth: &str| (1..=20).map(|n| if n == 5 { format!("{fifth}\n") } else { format!("line {n}\n") }).collect::<String>();
        std::fs::write(work.join("old.txt"), lines("base")).unwrap();
        git(&work, &["add", "."]);
        git(&work, &["commit", "-q", "-m", "long"]);
        git(&work, &["switch", "-q", "-c", "moved"]);
        git(&work, &["mv", "old.txt", "new.txt"]);
        std::fs::write(work.join("new.txt"), lines("theirs")).unwrap();
        git(&work, &["commit", "-q", "-am", "moved"]);
        let commit = git(&work, &["rev-parse", "HEAD"]);
        git(&work, &["switch", "-q", "main"]);
        std::fs::write(work.join("old.txt"), lines("ours")).unwrap();
        git(&work, &["commit", "-q", "-am", "ours"]);
        let op = crate::git_guard::merge_of_branch(&work, "moved".into(), commit).unwrap();
        assert!(run(&work, &op).0.is_err());
        let text = read(&work, "new.txt").unwrap();
        assert!(text.contains(">>>>>>> moved:new.txt\n"), "{text}");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn only_the_label_of_the_mark_gets_the_name() {
        let named = |label: &str| {
            let doc = parse(&format!("<<<<<<< HEAD\r\nabc\r\n=======\r\nabc:x\r\n>>>>>>> {label}\r\n")).unwrap();
            with_name(doc.hunks().next().unwrap(), "abc", "side")
        };
        let made = |label: &str| Some(format!("<<<<<<< HEAD\r\nabc\r\n=======\r\nabc:x\r\n>>>>>>> {label}\r\n"));
        assert_eq!(named("abc"), made("side"));
        assert_eq!(named("abc:dir/abc.txt"), made("side:dir/abc.txt"));
        assert_eq!((named("abcd"), named("other:abc")), (None, None));
    }

    /// 병합이 쓴 파일의 시각만 바뀌면 맨 `merge --abort`는 거절되고, 앱의 그만두기는 된다.
    #[test]
    fn abort_survives_touched_files() {
        let (base, work) = repo("touched");
        let (result, _) = run(&work, &Op::Merge("side".into()));
        assert!(result.is_err());
        // g.txt는 병합이 깨끗이 써서 올린 파일이다. 같은 내용으로 시각만 5초 옮긴다.
        let file = std::fs::File::options()
            .write(true)
            .open(work.join("g.txt"))
            .unwrap();
        file.set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5))
            .unwrap();
        let plain = Command::new("git")
            .arg("-C")
            .arg(&work)
            .args(["merge", "--abort"])
            .env("GIT_OPTIONAL_LOCKS", "0")
            .output()
            .unwrap();
        assert!(
            !plain.status.success(),
            "맨 abort는 not uptodate로 거절된다"
        );
        let (result, _) = step(&work, Operation::Merge, Step::Abort);
        result.unwrap();
        assert!(!load(&work).active());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rebase_shows_steps_and_skips() {
        let (base, work) = repo("rebase");
        git(&work, &["switch", "-q", "side"]);
        git(&work, &["fetch", "-q", "origin"]);
        let (result, _) = run(&work, &Op::Rebase("origin/main".into()));
        assert!(result.is_err());
        let state = load(&work);
        assert_eq!(state.op, Some(Operation::Rebase));
        assert_eq!(state.step, Some((1, 2)));
        // 리베이스에서 받는 쪽은 다시 얹는 커밋이다.
        take_file(&work, "f.txt", Choice::Theirs).unwrap();
        assert_eq!(read(&work, "f.txt").unwrap(), "a\r\nB-side\r\nc\r\n");
        mark_resolved(&work, "f.txt").unwrap();
        let (result, _) = step(&work, Operation::Rebase, Step::Continue);
        result.unwrap();
        assert!(!load(&work).active());
        assert_eq!(
            git(&work, &["log", "--format=%s", "-3"]),
            "side 2\nside 1\nmain"
        );

        // 건너뛰기와 그만두기.
        git(&work, &["reset", "-q", "--hard", "ORIG_HEAD"]);
        run(&work, &Op::Rebase("origin/main".into())).0.unwrap_err();
        step(&work, Operation::Rebase, Step::Skip).0.unwrap();
        assert!(!load(&work).active());
        assert_eq!(git(&work, &["log", "--format=%s", "-2"]), "side 2\nmain");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn cherry_pick_delete_modify_and_auto_pass() {
        let (base, work) = repo("pick");
        // main에서 g.txt를 지우면 side 2를 집을 때 지움/고침 충돌이 난다.
        git(&work, &["rm", "-q", "g.txt"]);
        git(&work, &["commit", "-q", "-m", "drop g"]);
        let (result, _) = run(
            &work,
            &Op::CherryPick {
                hash: "side".into(),
                merge: false,
            },
        );
        assert!(result.is_err());
        let state = load(&work);
        assert_eq!(state.op, Some(Operation::CherryPick));
        assert_eq!(state.files[0].kind, Kind::DeletedByUs);
        delete_with(&work, "g.txt", |p| {
            std::fs::remove_file(p).map_err(|e| e.to_string())
        })
        .unwrap();
        assert!(load(&work).files.is_empty());
        assert!(!work.join("g.txt").exists());
        step(&work, Operation::CherryPick, Step::Abort).0.unwrap();

        // 이웃한 줄을 서로 고친 충돌은 저절로 풀린다. 되돌리면 표시가 돌아온다.
        git(&work, &["switch", "-q", "-c", "adj", "main"]);
        std::fs::write(work.join("h.txt"), "1\n2\n3\n").unwrap();
        git(&work, &["add", "h.txt"]);
        git(&work, &["commit", "-q", "-m", "h"]);
        git(&work, &["switch", "-q", "-c", "adj2"]);
        std::fs::write(work.join("h.txt"), "1\n2\n3x\n").unwrap();
        git(&work, &["commit", "-q", "-am", "3x"]);
        git(&work, &["switch", "-q", "adj"]);
        std::fs::write(work.join("h.txt"), "1\n2x\n3\n").unwrap();
        git(&work, &["commit", "-q", "-am", "2x"]);
        let (result, after) = run(
            &work,
            &Op::CherryPick {
                hash: "adj2".into(),
                merge: false,
            },
        );
        assert!(result.is_err());
        assert_eq!(after.auto, [("h.txt".to_owned(), 1)]);
        assert_eq!(read(&work, "h.txt").unwrap(), "1\n2x\n3x\n");
        undo_auto(&work, "h.txt").unwrap();
        assert_eq!(load(&work).files[0].hunks, Some(1));
        step(&work, Operation::CherryPick, Step::Abort).0.unwrap();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn syntax_merge_needs_the_tool() {
        if mergiraf().is_none() {
            assert!(syntax_merge(Path::new("."), "x.rs").is_err());
        }
    }

    #[test]
    fn operations_and_kinds_have_their_own_labels() {
        use std::collections::HashSet;
        let ops = [Operation::Merge, Operation::Rebase, Operation::CherryPick, Operation::Revert, Operation::Stash];
        assert_eq!(ops.map(Operation::label).into_iter().collect::<HashSet<_>>().len(), 5);
        let kinds: Vec<Kind> = ["UU", "AA", "DD", "DU", "UD", "AU", "UA"].iter().filter_map(|xy| Kind::parse(xy)).collect();
        assert_eq!(kinds.len(), 7);
        assert_eq!(kinds.iter().map(|k| k.label()).collect::<HashSet<_>>().len(), 7);
        assert_eq!(Kind::parse("M."), None);
        // A rename record's second field is its old path, not a new entry.
        let status = "2 R. N... 100644 100644 100644 h1 h2 R100 new.txt\0old.txt\0u UU N... 100644 100644 100644 100644 h1 h2 h3 f.txt\0";
        assert_eq!(unmerged(status), [("f.txt".to_owned(), Kind::BothModified)]);
    }

    /// The stopped operation is read from the files git leaves in its folder.
    #[test]
    fn reads_the_stopped_operation_from_the_git_folder() {
        let dir = std::env::temp_dir().join(format!("cozzle-conflicts-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git(&dir, &["init", "-q"]);
        let dot = dir.join(".git");
        let state = || { let s = load(&dir); (s.op, s.step) };
        assert_eq!(state(), (None, None));
        std::fs::write(dot.join("REVERT_HEAD"), "x\n").unwrap();
        assert_eq!(state(), (Some(Operation::Revert), None));
        std::fs::write(dot.join("CHERRY_PICK_HEAD"), "x\n").unwrap();
        assert_eq!(state(), (Some(Operation::CherryPick), None));
        let apply = dot.join("rebase-apply");
        std::fs::create_dir_all(&apply).unwrap();
        std::fs::write(apply.join("next"), "2\n").unwrap();
        std::fs::write(apply.join("last"), "3\n").unwrap();
        assert_eq!(state(), (Some(Operation::Rebase), Some((2, 3))));
        // A mailbox apply uses the same folder but is no rebase.
        std::fs::write(apply.join("applying"), "").unwrap();
        assert_eq!(state(), (None, None));
        let _ = std::fs::remove_dir_all(&dir);
        // Outside any repository there is nothing stopped.
        let plain = std::env::temp_dir().join(format!("cozzle-conflicts-plain-{}", std::process::id()));
        std::fs::create_dir_all(&plain).unwrap();
        if ws_git::repo_top(&plain).is_none() {
            assert_eq!(load(&plain).op, None);
        }
        let _ = std::fs::remove_dir_all(&plain);
    }

    #[test]
    fn bad_requests_are_refused_before_git_runs() {
        let dir = Path::new(".");
        let (result, after) = run(dir, &Op::Merge("--abort".into()));
        assert!(result.is_err());
        assert!(after.auto.is_empty());
        assert_eq!(step(dir, Operation::Stash, Step::Continue).0, Err(tr("conflicts.error.no_op").into()));
    }

    #[test]
    fn edits_touch_when_they_overlap_or_meet() {
        let e = |start, end| Edit { start, end, lines: Vec::new() };
        assert!(touches(&e(2, 2), &e(2, 2)), "two inserts at one place");
        assert!(!touches(&e(1, 1), &e(2, 2)));
        assert!(touches(&e(3, 3), &e(2, 4)), "an insert inside a change");
        assert!(touches(&e(2, 4), &e(4, 4)), "an insert at a change's end");
        assert!(!touches(&e(2, 4), &e(5, 5)));
        assert!(touches(&e(1, 3), &e(2, 4)));
        assert!(!touches(&e(1, 2), &e(2, 3)));
        // Too big to compare line by line: left alone.
        let lines: Vec<&str> = (0..600).map(|_| "x\n").collect();
        assert!(edits(&lines, &lines).is_none());
    }

    #[test]
    fn files_that_are_not_text_are_unreadable() {
        let dir = std::env::temp_dir().join(format!("cozzle-conflicts-read-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        std::fs::write(dir.join("zero-byte.bin"), b"a\0b").unwrap();
        std::fs::write(dir.join("latin.txt"), [0xff, 0xfe, b'a']).unwrap();
        std::fs::write(dir.join("big.txt"), vec![b'a'; MAX_FILE as usize + 1]).unwrap();
        for name in ["zero-byte.bin", "latin.txt", "big.txt"] {
            assert_eq!(read(&dir, name), Err(tr("conflicts.error.unreadable").into()), "{name}");
        }
        assert!(read(&dir, "missing.txt").is_err());
        // Both sides only make sense inside conflict markers.
        assert!(take_file(&dir, "zero-byte.bin", Choice::OursThenTheirs).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_resolved_file_that_is_gone_is_staged_as_deleted() {
        let (base, work) = repo("resolved-gone");
        std::fs::remove_file(work.join("g.txt")).unwrap();
        mark_resolved(&work, "g.txt").unwrap();
        assert_eq!(git(&work, &["status", "--porcelain", "g.txt"]), "D  g.txt");
        let _ = std::fs::remove_dir_all(&base);
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    fn line() -> impl Strategy<Value = String> {
        prop_oneof![
            Just("<<<<<<< HEAD".to_owned()),
            Just("||||||| base".to_owned()),
            Just("=======".to_owned()),
            Just(">>>>>>> side".to_owned()),
            Just("<<<<<<<".to_owned()),
            "[a가 <=>|]{0,6}",
        ]
    }

    proptest! {
        /// A conflicted file is repository content. Parsing it and writing it back unchanged
        /// gives the same text.
        #[test]
        fn parse_round_trips(lines in proptest::collection::vec(line(), 0..12), crlf in any::<bool>()) {
            let end = if crlf { "\r\n" } else { "\n" };
            let text: String = lines.iter().map(|l| format!("{l}{end}")).collect();
            if let Some(doc) = parse(&text) {
                prop_assert_eq!(doc.render(|_, _| None), text);
            }
        }
    }
}
