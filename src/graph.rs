//! Git 그래프 탭: 커밋 목록과 줄기(lane) 배치.

use std::path::Path;
use std::process::Command;

/// 한 번에 읽는 커밋 수.
const MAX_COMMITS: usize = 1000;
const SEP: char = '\u{1f}';

#[derive(Clone, Debug, PartialEq)]
pub struct Commit {
    pub hash: String,
    pub parents: Vec<String>,
    /// `HEAD -> main, origin/main, tag: v1` 를 나눈 것.
    pub refs: Vec<String>,
    pub author: String,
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

/// 그래프 탭이 보여 줄 것. 처음 보일 때 읽기 시작한다.
pub enum GraphState {
    Loading,
    Ready(std::rc::Rc<Graph>),
    Failed(String),
}

pub struct Graph {
    pub commits: Vec<Commit>,
    pub rows: Vec<Row>,
    /// 가장 넓은 줄의 줄기 수.
    pub lanes: usize,
}

impl Graph {
    pub fn new(commits: Vec<Commit>) -> Self {
        let rows = layout(&commits);
        let lanes = rows.iter().map(Row::width).max().unwrap_or(1);
        Self {
            commits,
            rows,
            lanes,
        }
    }
}

pub fn load(root: &Path) -> Result<Vec<Commit>, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "log",
            "--all",
            "--topo-order",
            &format!("--max-count={MAX_COMMITS}"),
            &format!("--format=%H{SEP}%P{SEP}%D{SEP}%an{SEP}%ar{SEP}%s"),
        ])
        .output()
        .map_err(|e| format!("git을 실행하지 못했습니다: {e}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    Ok(parse(&String::from_utf8_lossy(&output.stdout)))
}

fn parse(text: &str) -> Vec<Commit> {
    text.lines()
        .filter_map(|line| {
            let mut f = line.splitn(6, SEP);
            let hash = f.next()?.to_owned();
            let parents = f.next()?.split_whitespace().map(str::to_owned).collect();
            let refs = f
                .next()?
                .split(", ")
                .filter(|r| !r.is_empty())
                .map(str::to_owned)
                .collect();
            Some(Commit {
                hash,
                parents,
                refs,
                author: f.next()?.to_owned(),
                when: f.next()?.to_owned(),
                subject: f.next()?.to_owned(),
            })
        })
        .collect()
}

/// 커밋에 붙일 이름표와 그것이 지금 체크아웃한 브랜치인지.
/// 같은 이름의 로컬 브랜치가 있으면 `origin/이름`은 빼고, `origin/HEAD`도 뺀다.
pub fn badges(refs: &[String]) -> Vec<(String, bool)> {
    refs.iter()
        .filter(|r| r.as_str() != "origin/HEAD")
        .filter(|r| {
            r.strip_prefix("origin/").is_none_or(|local| {
                !refs
                    .iter()
                    .any(|o| o == local || o == &format!("HEAD -> {local}"))
            })
        })
        .map(|r| match r.strip_prefix("HEAD -> ") {
            Some(branch) => (branch.to_owned(), true),
            None => (r.clone(), r == "HEAD"),
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(hash: &str, parents: &[&str]) -> Commit {
        Commit {
            hash: hash.into(),
            parents: parents.iter().map(|p| (*p).into()).collect(),
            refs: Vec::new(),
            author: String::new(),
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
    fn badges_hide_remote_twins() {
        let refs: Vec<String> = [
            "HEAD -> main",
            "origin/main",
            "origin/HEAD",
            "origin/x",
            "tag: v1",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            badges(&refs),
            vec![
                ("main".into(), true),
                ("origin/x".into(), false),
                ("tag: v1".into(), false)
            ]
        );
    }

    #[test]
    fn parses_log_lines() {
        let line =
            format!("h{SEP}p1 p2{SEP}HEAD -> main, tag: v1{SEP}Tester{SEP}2 hours ago{SEP}feat: x");
        let commits = parse(&line);
        assert_eq!(commits[0].parents, vec!["p1", "p2"]);
        assert_eq!(commits[0].refs, vec!["HEAD -> main", "tag: v1"]);
        assert_eq!(commits[0].subject, "feat: x");
    }
}
