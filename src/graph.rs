//! Git 그래프 탭: 커밋 목록과 줄기(lane) 배치.

use std::path::{Path, PathBuf};

use crate::i18n::{tr, tr_args};
use crate::workspace::{self as ws_git, Repo};

/// 한 번에 읽는 커밋 수.
const MAX_COMMITS: usize = 1000;
const SEP: char = '\u{1f}';

#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub hash: String,
    pub parents: Vec<String>,
    /// `HEAD -> main, origin/main, tag: v1` 를 나눈 것.
    pub refs: Vec<String>,
    /// 그래프에 붙일 이름표. 로컬·원격·태그를 가려 둔다.
    pub badges: Vec<Badge>,
    pub author: String,
    pub email: String,
    pub when: String,
    pub subject: String,
}

/// 한 줄의 그림. 선분은 (시작 줄기, 끝 줄기) 쌍이다.
/// `top`은 줄 위쪽 가장자리에서 점까지, `bottom`은 점에서 아래쪽 가장자리까지 잇는다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub lane: usize,
    pub top: Vec<(usize, usize)>,
    pub bottom: Vec<(usize, usize)>,
}

impl Row {
    /// 이 줄이 쓰는 줄기 수. 그림 폭을 정할 때 쓴다.
    pub fn width(&self) -> usize {
        self.top
            .iter()
            .chain(&self.bottom)
            .flat_map(|&(a, b)| [a, b])
            .chain([self.lane])
            .max()
            .map_or(1, |m| m + 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefKind {
    /// 로컬 브랜치.
    Local,
    /// 같은 이름의 로컬 브랜치가 이 커밋에 없는 원격 브랜치.
    Remote,
    Tag,
    /// 브랜치 없이 체크아웃한 HEAD.
    Detached,
    /// 치워 둔 변경(`stash@{n}`). 치울 때 HEAD였던 커밋에 붙는다.
    Stash,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub name: String,
    pub kind: RefKind,
    /// 지금 체크아웃한 것.
    pub head: bool,
    /// 로컬 브랜치인데 원격 브랜치도 같은 커밋에 있다.
    pub synced: bool,
    /// A stash's own commit. Its `stash@{n}` name moves when the list changes. Empty for refs.
    pub stash: String,
}

/// 그래프 탭이 보여 줄 것. 처음 보일 때 읽기 시작한다.
pub enum GraphState {
    Loading,
    Ready(gpui_kit::Entity<crate::app::graph_view::GraphView>),
    /// 폴더가 저장소가 아니고 하위 저장소가 여럿이라 하나를 고르게 한다.
    Pick(gpui_kit::Entity<crate::app::graph_view::RepoPicker>),
    /// 폴더 안팎 어디에도 저장소가 없다.
    NoRepo,
    Failed(String),
}

/// 그래프 탭을 열 때 뒤에서 알아낸 것.
pub enum Opened {
    /// `repos`는 하위에서 찾은 저장소들. 폴더가 저장소 안이면 비어 있다.
    Graph {
        repo: PathBuf,
        commits: Vec<Commit>,
        repos: Vec<Repo>,
    },
    Pick(Vec<Repo>),
    NoRepo,
    Failed(String),
}

/// `dir`(탭의 폴더)에서 열 저장소를 정해 커밋을 읽는다. `chosen`은 사용자가 전에 고른 저장소.
/// 폴더가 저장소 안이면 그 저장소, 아니면 하위 저장소가 하나일 때 그것, 여럿이면 고르게 한다.
pub fn open(dir: &Path, chosen: Option<PathBuf>) -> Opened {
    let inside = ws_git::repo_top(dir);
    let repos = if inside.is_some() {
        Vec::new()
    } else {
        ws_git::repos(dir)
    };
    let repo = match (chosen, inside) {
        (Some(c), _) if ws_git::repo_top(&c).is_some() => c,
        (Some(c), _) => {
            return Opened::Failed(tr_args("graph.error.not_repo", &[("path", &c.display())]));
        }
        (None, Some(top)) => top,
        (None, None) => match repos.len() {
            0 => return Opened::NoRepo,
            1 => repos[0].path.clone(),
            _ => return Opened::Pick(repos),
        },
    };
    match load(&repo) {
        Ok(commits) => Opened::Graph {
            repo,
            commits,
            repos,
        },
        Err(error) => Opened::Failed(error),
    }
}

pub struct Graph {
    pub commits: Vec<Commit>,
    pub rows: Vec<Row>,
    /// 커밋 점에 작성자 이미지를 넣을지(`avatar_nodes`).
    pub avatar_nodes: Vec<bool>,
    /// 가장 넓은 줄의 줄기 수.
    pub lanes: usize,
}

impl Graph {
    pub fn new(commits: Vec<Commit>) -> Self {
        let rows = layout(&commits);
        let lanes = rows.iter().map(Row::width).max().unwrap_or(1);
        let avatar_nodes = avatar_nodes(&commits, &rows);
        Self {
            commits,
            rows,
            avatar_nodes,
            lanes,
        }
    }
}

pub fn load(root: &Path) -> Result<Vec<Commit>, String> {
    load_max(root, MAX_COMMITS)
}

/// The newest `max` commits, so a short log does not read the whole history.
pub fn load_max(root: &Path, max: usize) -> Result<Vec<Commit>, String> {
    let output = ws_git::quiet_git(root)
        .args([
            "log",
            // 치워 둔 변경은 커밋 줄 대신 바탕 커밋의 이름표로 보인다.
            "--exclude=refs/stash",
            // Agent turn checkpoints are not the user's history.
            "--exclude=refs/cozzle/*",
            "--all",
            "--topo-order",
            "--decorate=full",
            &format!("--max-count={max}"),
            &format!("--format=%H{SEP}%P{SEP}%D{SEP}%an{SEP}%ae{SEP}%ar{SEP}%s"),
        ])
        .output()
        .map_err(|e| tr_args("graph.error.git_failed", &[("error", &e)]))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let mut commits = parse(&String::from_utf8_lossy(&output.stdout));
    let stashes = ws_git::quiet_git(root)
        .args(["stash", "list", &format!("--format=%gd{SEP}%P{SEP}%H")])
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    for (name, base, stash) in parse_stashes(&stashes) {
        // ponytail: 읽은 커밋 밖(오래된 바탕)의 stash는 보이지 않는다. 툴바 꺼내기는 그대로 된다.
        if let Some(commit) = commits.iter_mut().find(|c| c.hash == base) {
            commit.badges.push(Badge {
                name,
                kind: RefKind::Stash,
                head: false,
                synced: false,
                stash,
            });
        }
    }
    Ok(commits)
}

/// `stash list --format=%gd<SEP>%P<SEP>%H` → (`stash@{n}`, 바탕 커밋, stash 커밋).
fn parse_stashes(text: &str) -> Vec<(String, String, String)> {
    text.lines()
        .filter_map(|line| {
            let (name, rest) = line.split_once(SEP)?;
            let (parents, id) = rest.split_once(SEP)?;
            let base = parents.split_whitespace().next()?;
            name.starts_with("stash@{")
                .then(|| (name.to_owned(), base.to_owned(), id.to_owned()))
        })
        .collect()
}

fn parse(text: &str) -> Vec<Commit> {
    text.lines()
        .filter_map(|line| {
            let mut f = line.splitn(7, SEP);
            let hash = f.next()?.to_owned();
            let parents = f.next()?.split_whitespace().map(str::to_owned).collect();
            let full: Vec<&str> = f.next()?.split(", ").filter(|r| !r.is_empty()).collect();
            Some(Commit {
                hash,
                parents,
                refs: full.iter().map(|r| short_ref(r)).collect(),
                badges: badges(&full),
                author: f.next()?.to_owned(),
                email: f.next()?.to_owned(),
                when: f.next()?.to_owned(),
                subject: f.next()?.to_owned(),
            })
        })
        .collect()
}

/// `refs/heads/main` 같은 전체 이름을 `git log` 기본 모양(`main`, `origin/main`, `tag: v1`)으로 줄인다.
fn short_ref(full: &str) -> String {
    let (head, name) = match full.strip_prefix("HEAD -> ") {
        Some(rest) => ("HEAD -> ", rest),
        None => ("", full),
    };
    let (tag, name) = match name.strip_prefix("tag: ") {
        Some(rest) => ("tag: ", rest),
        None => ("", name),
    };
    let name = ["refs/heads/", "refs/remotes/", "refs/tags/"]
        .iter()
        .find_map(|p| name.strip_prefix(p))
        .unwrap_or(name);
    format!("{head}{tag}{name}")
}

/// `--decorate=full` 이름들로 이름표를 만든다.
/// 원격 브랜치는 같은 이름의 로컬 브랜치가 같은 커밋에 있으면 그 로컬 이름표에 합친다.
/// `<원격>/HEAD`와 stash 같은 그 밖의 참조는 뺀다.
fn badges(full: &[&str]) -> Vec<Badge> {
    let local = |r: &str| {
        r.strip_prefix("HEAD -> ")
            .unwrap_or(r)
            .strip_prefix("refs/heads/")
            .map(str::to_owned)
    };
    let locals: Vec<String> = full.iter().filter_map(|r| local(r)).collect();
    let remotes: Vec<&str> = full
        .iter()
        .filter_map(|r| r.strip_prefix("refs/remotes/"))
        .filter(|r| !r.ends_with("/HEAD"))
        .collect();
    let has_remote = |name: &str| {
        remotes
            .iter()
            .any(|r| r.split_once('/').is_some_and(|(_, n)| n == name))
    };
    let badge = |name: String, kind, head| Badge {
        synced: kind == RefKind::Local && has_remote(&name),
        name,
        kind,
        head,
        stash: String::new(),
    };
    full.iter()
        .filter_map(|r| {
            if *r == "HEAD" {
                return Some(badge("HEAD".into(), RefKind::Detached, true));
            }
            if let Some(name) = local(r) {
                return Some(badge(name, RefKind::Local, r.starts_with("HEAD -> ")));
            }
            if let Some(tag) = r.strip_prefix("tag: refs/tags/") {
                return Some(badge(tag.into(), RefKind::Tag, false));
            }
            let remote = r.strip_prefix("refs/remotes/")?;
            let (_, name) = remote.split_once('/')?;
            (name != "HEAD" && !locals.iter().any(|l| l == name))
                .then(|| badge(remote.into(), RefKind::Remote, false))
        })
        .collect()
}

/// 아바타에 넣을 글자. 낱말 두 개의 첫 글자, 한 낱말이면 첫 글자.
pub fn initials(author: &str) -> String {
    let letters: String = author
        .split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    if letters.is_empty() {
        "?".into()
    } else {
        letters
    }
}

/// 커밋 상세 패널에 보일 것. 커밋을 고를 때 읽는다.
#[derive(Clone, Debug, PartialEq)]
pub struct Detail {
    pub email: String,
    pub date: String,
    /// 제목을 포함한 전체 메시지.
    pub message: String,
    pub files: Vec<FileChange>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileChange {
    pub path: String,
    /// 바이너리 파일이면 None.
    pub added: Option<u32>,
    pub deleted: Option<u32>,
}

/// 이 커밋과 `to`(없으면 작업 트리)의 차이(파일마다 더하고 뺀 줄 수).
pub fn compare(root: &Path, hash: &str, to: Option<&str>) -> Result<Vec<FileChange>, String> {
    if let Some(bad) = [Some(hash), to]
        .into_iter()
        .flatten()
        .find(|r| r.starts_with('-'))
    {
        return Err(tr_args("graph.error.dash_arg", &[("name", &bad)]));
    }
    let output = ws_git::quiet_git(root)
        .args(["diff", "--no-ext-diff", "--no-textconv", "--ignore-submodules=dirty", "--numstat", "-z", hash])
        .args(to)
        .arg("--")
        .output()
        .map_err(|e| tr_args("graph.error.git_failed", &[("error", &e)]))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    // 상세와 같은 모양으로 읽는다: 앞 세 칸(이메일·날짜·메시지)을 비워 넘긴다.
    let text = format!("{SEP}{SEP}{SEP}{}", String::from_utf8_lossy(&output.stdout));
    Ok(parse_detail(&text).map(|d| d.files).unwrap_or_default())
}

/// 검색어가 제목·작성자·해시 앞부분·브랜치/태그 이름에 들어 있는지. `query`는 소문자로 준다.
pub fn matches(commit: &Commit, query: &str) -> bool {
    commit.hash.starts_with(query)
        || [&commit.subject, &commit.author, &commit.email]
            .iter()
            .any(|s| s.to_lowercase().contains(query))
        || commit
            .badges
            .iter()
            .any(|b| b.name.to_lowercase().contains(query))
}

/// 커밋 하나의 전체 메시지와 바뀐 파일. 머지 커밋은 첫 부모와 비교한다.
pub fn detail(root: &Path, hash: &str) -> Result<Detail, String> {
    let output = ws_git::quiet_git(root)
        .args([
            "show",
            "--no-ext-diff",
            "--no-textconv",
            "--numstat",
            "-z",
            "--diff-merges=first-parent",
            "--date=format-local:%Y-%m-%d %H:%M",
            &format!("--format=%ae{SEP}%ad{SEP}%B{SEP}"),
            hash,
        ])
        .output()
        .map_err(|e| tr_args("graph.error.git_failed", &[("error", &e)]))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    parse_detail(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| tr("graph.error.detail_failed").into())
}

fn parse_detail(text: &str) -> Option<Detail> {
    let mut f = text.splitn(4, SEP);
    let email = f.next()?.to_owned();
    let date = f.next()?.to_owned();
    let message = f.next()?.trim().to_owned();
    let files = parse_numstat(f.next().unwrap_or(""));
    Some(Detail {
        email,
        date,
        message,
        files,
    })
}

/// `--numstat -z` records: `added\tdeleted\tpath\0`, or for a rename `added\tdeleted\t\0old\0new\0`.
/// NUL separation keeps tabs, newlines, `=>` and non-ASCII in paths intact; a rename keeps the new path.
fn parse_numstat(text: &str) -> Vec<FileChange> {
    let mut files = Vec::new();
    let mut fields = text.split('\0');
    while let Some(record) = fields.next() {
        // The header before the first record ends with a newline.
        let mut cols = record.trim_start_matches('\n').splitn(3, '\t');
        let (Some(added), Some(deleted), Some(path)) = (cols.next(), cols.next(), cols.next())
        else {
            continue;
        };
        let path = if path.is_empty() {
            let _old = fields.next();
            match fields.next() {
                Some(new) => new,
                None => break,
            }
        } else {
            path
        };
        files.push(FileChange {
            path: path.to_owned(),
            added: added.parse().ok(),
            deleted: deleted.parse().ok(),
        });
    }
    files
}

/// 커밋마다 줄기를 정한다. 입력은 자식이 부모보다 먼저 오는 순서(`--topo-order`)여야 한다.
pub fn layout(commits: &[Commit]) -> Vec<Row> {
    // lanes[i] = 그 줄기가 다음에 만날 커밋.
    let mut lanes: Vec<Option<&str>> = Vec::new();
    commits
        .iter()
        .map(|commit| {
            let hash = commit.hash.as_str();
            let lane = lanes
                .iter()
                .position(|l| *l == Some(hash))
                .or_else(|| lanes.iter().position(Option::is_none))
                .unwrap_or_else(|| {
                    lanes.push(None);
                    lanes.len() - 1
                });

            let mut row = Row {
                lane,
                ..Row::default()
            };
            for (i, expected) in lanes.iter_mut().enumerate() {
                match *expected {
                    Some(h) if h == hash => {
                        row.top.push((i, lane));
                        *expected = None;
                    }
                    Some(_) => row.top.push((i, i)),
                    None => {}
                }
            }

            let passing: Vec<usize> = (0..lanes.len()).filter(|&i| lanes[i].is_some()).collect();
            row.bottom.extend(passing.iter().map(|&i| (i, i)));

            for (n, parent) in commit.parents.iter().enumerate() {
                let parent = parent.as_str();
                let target = if n == 0 && lanes[lane].is_none() {
                    lanes[lane] = Some(parent);
                    lane
                } else if let Some(i) = lanes.iter().position(|l| *l == Some(parent)) {
                    i
                } else {
                    let free = lanes.iter().position(Option::is_none).unwrap_or_else(|| {
                        lanes.push(None);
                        lanes.len() - 1
                    });
                    lanes[free] = Some(parent);
                    free
                };
                row.bottom.push((lane, target));
            }

            while lanes.last().is_some_and(Option::is_none) {
                lanes.pop();
            }
            row
        })
        .collect()
}

/// 커밋 점에 작성자 이미지를 넣을 줄. 같은 줄기를 같은 사람이 이어 쓰면 이미지를 되풀이하지 않는다.
/// - 머지 커밋은 늘 작은 점.
/// - 줄기가 시작하는 커밋(위에서 이어지는 선이 없다)과 브랜치·태그가 붙은 커밋은 이미지.
/// - 그 밖에는 같은 줄기에서 바로 위(머지 커밋은 건너뛴다) 커밋과 작성자가 다를 때만 이미지.
pub fn avatar_nodes(commits: &[Commit], rows: &[Row]) -> Vec<bool> {
    // 줄기마다 마지막으로 그린 (머지 아닌) 커밋의 작성자 이메일.
    let mut last: Vec<Option<String>> = Vec::new();
    commits
        .iter()
        .zip(rows)
        .map(|(commit, row)| {
            let lane = row.lane;
            if last.len() <= lane {
                last.resize(lane + 1, None);
            }
            let tip = !row.top.iter().any(|&(_, to)| to == lane);
            if tip {
                last[lane] = None;
            }
            if commit.parents.len() > 1 {
                return false;
            }
            let email = commit.email.trim().to_lowercase();
            let show = tip || !commit.badges.is_empty() || last[lane].as_deref() != Some(&email);
            last[lane] = Some(email);
            show
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 두 커밋 사이, 커밋과 작업 트리 사이의 바뀐 파일을 임시 저장소에서 읽는다.
    #[test]
    fn compares_two_commits_or_the_working_tree() {
        let dir = std::env::temp_dir().join(format!("cozzle-compare-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .output()
                .unwrap()
                .status
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        std::fs::write(dir.join("a.txt"), "1\n").unwrap();
        git(&["add", "a.txt"]);
        git(&["commit", "-q", "-m", "one"]);
        std::fs::write(dir.join("b.txt"), "2\n").unwrap();
        git(&["add", "b.txt"]);
        git(&["commit", "-q", "-m", "two"]);
        std::fs::write(dir.join("a.txt"), "1\n3\n").unwrap();
        let paths = |files: Vec<FileChange>| files.into_iter().map(|f| f.path).collect::<Vec<_>>();
        assert_eq!(
            paths(compare(&dir, "HEAD~1", Some("HEAD")).unwrap()),
            ["b.txt"]
        );
        assert_eq!(paths(compare(&dir, "HEAD", None).unwrap()), ["a.txt"]);
        assert!(compare(&dir, "HEAD", Some("--output=x")).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn commit(hash: &str, parents: &[&str]) -> Commit {
        Commit {
            hash: hash.into(),
            parents: parents.iter().map(|p| (*p).into()).collect(),
            refs: Vec::new(),
            badges: Vec::new(),
            author: String::new(),
            email: String::new(),
            when: String::new(),
            subject: String::new(),
        }
    }

    #[test]
    fn straight_history_stays_in_one_lane() {
        let rows = layout(&[commit("c", &["b"]), commit("b", &["a"]), commit("a", &[])]);
        assert!(rows.iter().all(|r| r.lane == 0));
        assert_eq!(rows[0].top, vec![]);
        assert_eq!(rows[1].top, vec![(0, 0)]);
        assert_eq!(rows[2].bottom, vec![]);
    }

    #[test]
    fn merge_opens_and_closes_a_lane() {
        // m = merge(b, x), x와 b는 a에서 갈라짐
        let rows = layout(&[
            commit("m", &["b", "x"]),
            commit("x", &["a"]),
            commit("b", &["a"]),
            commit("a", &[]),
        ]);
        assert_eq!(rows[0].bottom, vec![(0, 0), (0, 1)]);
        assert_eq!(rows[1].lane, 1);
        assert_eq!(rows[2].lane, 0);
        // a를 기다리던 두 줄기가 한 점으로 모인다.
        assert_eq!(rows[3].top, vec![(0, 0), (1, 0)]);
        assert_eq!(rows[3].width(), 2);
    }

    #[test]
    fn badges_merge_remote_twins() {
        let full = [
            "HEAD -> refs/heads/main",
            "refs/remotes/origin/main",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/feat/x",
            "refs/heads/feat/y",
            "tag: refs/tags/v1",
            "refs/stash",
        ];
        let got: Vec<(String, RefKind, bool, bool)> = badges(&full)
            .into_iter()
            .map(|b| (b.name, b.kind, b.head, b.synced))
            .collect();
        assert_eq!(
            got,
            vec![
                ("main".into(), RefKind::Local, true, true),
                ("origin/feat/x".into(), RefKind::Remote, false, false),
                ("feat/y".into(), RefKind::Local, false, false),
                ("v1".into(), RefKind::Tag, false, false),
            ]
        );
        assert_eq!(badges(&["HEAD"])[0].kind, RefKind::Detached);
    }

    #[test]
    fn stashes_sit_on_their_base_commit() {
        let text = format!("stash@{{0}}{SEP}aaa bbb{SEP}s0\nstash@{{1}}{SEP}ccc ddd eee{SEP}s1\nbad\n");
        assert_eq!(
            parse_stashes(&text),
            [
                ("stash@{0}".to_owned(), "aaa".to_owned(), "s0".to_owned()),
                ("stash@{1}".to_owned(), "ccc".to_owned(), "s1".to_owned())
            ]
        );
    }

    #[test]
    fn short_refs_match_git_default() {
        assert_eq!(short_ref("HEAD -> refs/heads/feat/x"), "HEAD -> feat/x");
        assert_eq!(short_ref("refs/remotes/origin/main"), "origin/main");
        assert_eq!(short_ref("tag: refs/tags/v1"), "tag: v1");
        assert_eq!(short_ref("refs/stash"), "refs/stash");
    }

    #[test]
    fn search_matches_fields() {
        let mut c = commit("abc123", &[]);
        c.subject = "Fix Tab drag".into();
        c.badges = badges(&["refs/heads/feat/graph"]);
        assert!(matches(&c, "abc"));
        assert!(matches(&c, "tab"));
        assert!(matches(&c, "graph"));
        assert!(!matches(&c, "123"));
    }

    #[test]
    fn initials_take_two_words() {
        assert_eq!(initials("jang seokhyeon"), "JS");
        assert_eq!(initials("장석현"), "장");
        assert_eq!(initials("  "), "?");
    }

    #[test]
    fn parses_detail() {
        let text = format!(
            "a@b.c{SEP}2026-11-28 10:00{SEP}feat: x\n\n본문\n{SEP}\0\n3\t1\tsrc/a.rs\0-\t-\timg.png\0"
        );
        let d = parse_detail(&text).unwrap();
        assert_eq!(d.message, "feat: x\n\n본문");
        assert_eq!(d.date, "2026-11-28 10:00");
        assert_eq!(
            d.files,
            vec![
                FileChange {
                    path: "src/a.rs".into(),
                    added: Some(3),
                    deleted: Some(1)
                },
                FileChange {
                    path: "img.png".into(),
                    added: None,
                    deleted: None
                },
            ]
        );
    }

    /// Renames and paths with `:`, `=>`, tabs or non-ASCII come through as the new path, in a temporary repository.
    // Uses a file name with `:`, which Windows does not allow.
    #[cfg(unix)]
    #[test]
    fn detail_and_compare_keep_odd_paths() {
        let root = std::env::temp_dir().join(format!("cozzle-numstat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(&root)
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "{args:?}");
        };
        git(&["init", "-q"]);
        std::fs::write(root.join("a:b.txt"), "1\n2\n3\n").unwrap();
        std::fs::write(root.join("tab\there.txt"), "x\n").unwrap();
        git(&["add", "."]);
        git(&["commit", "-qm", "one"]);
        std::fs::create_dir(root.join("dir")).unwrap();
        git(&["mv", "a:b.txt", "dir/c => d 한.txt"]);
        std::fs::write(root.join("tab\there.txt"), "y\n").unwrap();
        git(&["commit", "-qam", "two"]);
        let mut want = vec![
            "dir/c => d 한.txt".to_owned(),
            "tab\there.txt".to_owned(),
        ];
        want.sort();
        let paths = |files: Vec<FileChange>| {
            let mut p: Vec<String> = files.into_iter().map(|f| f.path).collect();
            p.sort();
            p
        };
        assert_eq!(paths(detail(&root, "HEAD").unwrap().files), want);
        assert_eq!(paths(compare(&root, "HEAD~1", Some("HEAD")).unwrap()), want);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_log_lines() {
        let line = format!(
            "h{SEP}p1 p2{SEP}HEAD -> refs/heads/main, tag: refs/tags/v1{SEP}Tester{SEP}t@x.io{SEP}2 hours ago{SEP}feat: x"
        );
        let commits = parse(&line);
        assert_eq!(commits[0].parents, vec!["p1", "p2"]);
        assert_eq!(commits[0].refs, vec!["HEAD -> main", "tag: v1"]);
        assert_eq!(commits[0].badges.len(), 2);
        assert_eq!(commits[0].email, "t@x.io");
        assert_eq!(commits[0].subject, "feat: x");
    }

    #[test]
    fn avatars_only_where_the_author_changes() {
        let by = |hash: &str, parents: &[&str], email: &str| Commit {
            email: email.into(),
            ..commit(hash, parents)
        };
        // m: 머지, a·b 줄기 0, c 줄기 1(곁가지), d·e 줄기 0.
        let commits = vec![
            by("m", &["a", "c"], "x@a"),
            by("a", &["b"], "x@a"),
            by("b", &["d"], "X@A "),
            by("c", &["d"], "y@a"),
            by("d", &["e"], "y@a"),
            by("e", &[], "y@a"),
        ];
        let rows = layout(&commits);
        assert_eq!(
            avatar_nodes(&commits, &rows),
            vec![false, true, false, true, true, false]
        );
        let mut tagged = commits.clone();
        tagged[5].badges.push(Badge {
            name: "v1".into(),
            kind: RefKind::Tag,
            head: false,
            synced: false,
            stash: String::new(),
        });
        assert!(avatar_nodes(&tagged, &rows)[5]);
    }
    #[test]
    fn a_second_parent_already_on_a_lane_joins_it() {
        let commits = [
            commit("m1", &["a", "x"]),
            commit("m2", &["b", "x"]),
            commit("a", &[]),
            commit("b", &[]),
            commit("x", &[]),
        ];
        let rows = layout(&commits);
        // m1 put x on lane 1; m2 (lane 2) joins that lane instead of opening a fourth.
        assert_eq!(rows[1].lane, 2);
        assert!(rows[1].bottom.contains(&(2, 1)), "{:?}", rows[1].bottom);
        assert_eq!(rows[4].lane, 1);
    }

    #[test]
    fn a_rename_record_cut_short_ends_the_list() {
        let files = parse_numstat("1\t1\ta.txt\0");
        assert_eq!(files.len(), 1);
        // A rename's old path came, its new path did not.
        let files = parse_numstat("1\t1\ta.txt\x003\t0\t\0old.txt");
        assert_eq!(files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    }

    /// Picks the repository to graph: the one the folder is in, the only one below it, or none.
    #[test]
    fn opens_the_repository_the_folder_holds() {
        let dir = std::env::temp_dir().join(format!("cozzle-graph-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("only")).unwrap();
        let dir = dunce::canonicalize(&dir).unwrap();
        if ws_git::repo_top(&dir).is_some() {
            return;
        }
        assert!(matches!(open(&dir, None), Opened::NoRepo));
        assert!(matches!(open(&dir, Some(dir.join("only"))), Opened::Failed(_)), "a chosen folder that is no repository");
        assert!(load(&dir).is_err());
        let repo = dir.join("only");
        let git = |args: &[&str]| {
            let ok = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
                .args(args)
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        };
        git(&["init", "-q"]);
        // A ref to a missing object: git cannot read the history.
        let broken = repo.join(".git/refs/heads/broken");
        std::fs::write(&broken, "1111111111111111111111111111111111111111\n").unwrap();
        assert!(matches!(open(&dir, None), Opened::Failed(_)));
        std::fs::remove_file(&broken).unwrap();
        git(&["commit", "-q", "--allow-empty", "-m", "one"]);
        match open(&dir, None) {
            Opened::Graph { repo: r, commits, repos } => {
                assert_eq!(r, repo);
                assert_eq!(commits.len(), 1);
                assert_eq!(repos.len(), 1);
            }
            _ => panic!("the only repository is graphed"),
        }
        assert!(matches!(open(&dir, Some(repo.clone())), Opened::Graph { .. }));
        assert!(detail(&repo, "0000000000000000000000000000000000000000").is_err());
        assert!(compare(&repo, "0000000000000000000000000000000000000000", None).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn log_parsers_never_panic(text in "[a-f0-9 가\u{1f}\0\t\n,:>HEADrefs/tag-]{0,80}") {
            parse(&text);
            parse_detail(&text);
            parse_stashes(&text);
        }
    }
}
