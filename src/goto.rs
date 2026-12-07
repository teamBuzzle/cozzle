//! Moving around without a language server: files by fuzzy name, and the places jumped from.

use std::path::{Path, PathBuf};

/// Score of `query` against `path` when every query character appears in order, higher is
/// better. Matches in the file name, right after a separator and in a row count more.
pub fn fuzzy_score(query: &str, path: &str) -> Option<i64> {
    let name_start = path.rfind('/').map_or(0, |i| i + 1);
    let lower = path.to_lowercase();
    let chars: Vec<(usize, char)> = lower.char_indices().collect();
    let mut score = 0i64;
    let mut at = 0usize;
    let mut last: Option<usize> = None;
    for q in query.to_lowercase().chars().filter(|c| !c.is_whitespace()) {
        let i = (at..chars.len()).find(|&i| chars[i].1 == q)?;
        let (byte, _) = chars[i];
        score += 1;
        if last == Some(i.wrapping_sub(1)) {
            score += 5;
        }
        if byte >= name_start {
            score += 3;
        }
        if i == 0 || matches!(chars[i - 1].1, '/' | '_' | '-' | '.' | ' ') {
            score += 4;
        }
        last = Some(i);
        at = i + 1;
    }
    // Shorter paths first among equals.
    Some(score * 1000 - path.len() as i64)
}

/// The best `limit` paths for `query`, best first. An empty query keeps the given order.
pub fn best<'a>(paths: &'a [String], query: &str, limit: usize) -> Vec<&'a String> {
    if query.trim().is_empty() {
        return paths.iter().take(limit).collect();
    }
    let mut scored: Vec<(i64, &String)> = paths
        .iter()
        .filter_map(|p| fuzzy_score(query, p).map(|s| (s, p)))
        .collect();
    scored.sort_by_key(|&(s, _)| std::cmp::Reverse(s));
    scored.into_iter().take(limit).map(|(_, p)| p).collect()
}

/// Files under `root` relative to it, following .gitignore like project search does.
// ponytail: walks the tree every time the finder opens; keep a watched index if large trees lag.
pub fn list_files(root: &Path, limit: usize) -> Vec<String> {
    let mut walk = ignore::WalkBuilder::new(root);
    walk.sort_by_file_name(|a, b| a.cmp(b))
        .require_git(false)
        .hidden(false)
        .filter_entry(|entry| entry.file_name() != ".git");
    walk.build()
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_some_and(|t| t.is_file()))
        .filter_map(|e| {
            let rel = e.path().strip_prefix(root).ok()?;
            Some(rel.to_string_lossy().replace('\\', "/"))
        })
        .take(limit)
        .collect()
}

/// A place in a file: path, 0-based line and column.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub path: PathBuf,
    pub line: u32,
    pub column: u32,
}

/// Places jumped from, for going back and forward.
#[derive(Default)]
pub struct History {
    back: Vec<Place>,
    forward: Vec<Place>,
}

impl History {
    const MAX: usize = 100;

    /// Records `from` before a jump. A new jump drops the forward list.
    pub fn jumped(&mut self, from: Place) {
        if self.back.last() != Some(&from) {
            self.back.push(from);
        }
        if self.back.len() > Self::MAX {
            self.back.remove(0);
        }
        self.forward.clear();
    }

    /// Where to go back to from `here`.
    pub fn back(&mut self, here: Option<Place>) -> Option<Place> {
        let to = self.back.pop()?;
        self.forward.extend(here);
        Some(to)
    }

    pub fn forward(&mut self, here: Option<Place>) -> Option<Place> {
        let to = self.forward.pop()?;
        self.back.extend(here);
        Some(to)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fuzzy_prefers_file_names_and_runs() {
        let paths: Vec<String> = ["src/app.rs", "src/app_view.rs", "docs/apple.md", "src/lsp/mod.rs"]
            .map(String::from)
            .to_vec();
        assert_eq!(best(&paths, "app", 1), [&paths[0]]);
        assert_eq!(best(&paths, "lspmod", 5), [&paths[3]]);
        assert!(fuzzy_score("xyz", "src/app.rs").is_none());
        assert!(fuzzy_score("APP", "src/app.rs").is_some());
        assert_eq!(best(&paths, "", 2).len(), 2);
    }

    #[test]
    fn files_follow_gitignore() {
        let dir = std::env::temp_dir().join(format!("cozzle-goto-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::create_dir_all(dir.join("target")).unwrap();
        std::fs::write(dir.join(".gitignore"), "target\n").unwrap();
        std::fs::write(dir.join("src/a.rs"), "").unwrap();
        std::fs::write(dir.join("target/b.rs"), "").unwrap();
        let files = list_files(&dir, 100);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(files, [".gitignore", "src/a.rs"]);
    }

    #[test]
    fn history_goes_back_and_forward() {
        let at = |line| Place { path: "a".into(), line, column: 0 };
        let mut h = History::default();
        h.jumped(at(1));
        h.jumped(at(2));
        assert_eq!(h.back(Some(at(3))), Some(at(2)));
        assert_eq!(h.back(Some(at(2))), Some(at(1)));
        assert_eq!(h.back(Some(at(1))), None);
        assert_eq!(h.forward(Some(at(1))), Some(at(2)));
        h.jumped(at(5));
        assert_eq!(h.forward(Some(at(5))), None);
    }
}
