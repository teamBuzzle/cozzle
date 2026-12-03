//! Line breakpoints per file, kept while the app runs and sent to every session.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Breakpoint {
    /// Stops only when this expression is true. Empty means always.
    pub condition: String,
    /// The adapter could not place it (no code on that line, file not loaded).
    pub unverified: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Breakpoints {
    /// File → 0-based line → breakpoint.
    // ponytail: lines do not follow edits above them; move them with the text if that bites.
    files: BTreeMap<PathBuf, BTreeMap<u32, Breakpoint>>,
}

impl Breakpoints {
    /// Adds a breakpoint, or removes the one already there. Returns whether one is there now.
    pub fn toggle(&mut self, file: &Path, line: u32) -> bool {
        let lines = self.files.entry(file.to_path_buf()).or_default();
        let added = lines.remove(&line).is_none();
        if added {
            lines.insert(line, Breakpoint::default());
        }
        if lines.is_empty() {
            self.files.remove(file);
        }
        added
    }

    /// Sets the condition of the breakpoint on `line`, adding one if needed.
    pub fn set_condition(&mut self, file: &Path, line: u32, condition: &str) {
        let lines = self.files.entry(file.to_path_buf()).or_default();
        lines.entry(line).or_default().condition = condition.trim().to_owned();
    }

    pub fn get(&self, file: &Path, line: u32) -> Option<&Breakpoint> {
        self.files.get(file)?.get(&line)
    }

    pub fn lines(&self, file: &Path) -> impl Iterator<Item = (u32, &Breakpoint)> {
        self.files.get(file).into_iter().flatten().map(|(l, b)| (*l, b))
    }

    pub fn files(&self) -> impl Iterator<Item = &Path> {
        self.files.keys().map(PathBuf::as_path)
    }

    pub fn all(&self) -> impl Iterator<Item = (&Path, u32, &Breakpoint)> {
        self.files
            .iter()
            .flat_map(|(f, lines)| lines.iter().map(move |(l, b)| (f.as_path(), *l, b)))
    }

    pub fn clear(&mut self) {
        self.files.clear();
    }

    /// `setBreakpoints` arguments for `file`, lines 1-based. An empty list clears the file.
    pub fn request(&self, file: &Path) -> Value {
        let breakpoints: Vec<Value> = self
            .lines(file)
            .map(|(line, b)| {
                let mut bp = json!({ "line": line + 1 });
                if !b.condition.is_empty() {
                    bp["condition"] = json!(b.condition);
                }
                bp
            })
            .collect();
        json!({
            "source": { "path": file, "name": file.file_name().map(|n| n.to_string_lossy()) },
            "breakpoints": breakpoints,
            "lines": breakpoints.iter().map(|b| b["line"].clone()).collect::<Vec<_>>(),
        })
    }

    /// Records which breakpoints the adapter placed, from a `setBreakpoints` reply in request order.
    pub fn verified(&mut self, file: &Path, reply: &Value) {
        let Some(placed) = reply["breakpoints"].as_array() else { return };
        if let Some(lines) = self.files.get_mut(file) {
            for ((_, b), p) in lines.iter_mut().zip(placed) {
                b.unverified = p["verified"].as_bool() == Some(false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_conditions_and_requests() {
        let (a, b) = (Path::new("/w/a.py"), Path::new("/w/b.py"));
        let mut bps = Breakpoints::default();
        assert!(bps.toggle(a, 4));
        assert!(bps.toggle(a, 1));
        assert!(bps.toggle(b, 0));
        assert!(!bps.toggle(b, 0));
        assert_eq!(bps.files().collect::<Vec<_>>(), [a]);
        bps.set_condition(a, 4, "  x > 2 ");
        assert_eq!(bps.get(a, 4).unwrap().condition, "x > 2");
        let request = bps.request(a);
        assert_eq!(request["source"]["path"], "/w/a.py");
        assert_eq!(request["breakpoints"], json!([{"line": 2}, {"line": 5, "condition": "x > 2"}]));
        assert_eq!(request["lines"], json!([2, 5]));
        assert_eq!(bps.request(b)["breakpoints"], json!([]));
        bps.verified(a, &json!({"breakpoints": [{"verified": true}, {"verified": false}]}));
        assert!(!bps.get(a, 1).unwrap().unverified);
        assert!(bps.get(a, 4).unwrap().unverified);
        // A condition set on an empty line adds a breakpoint there.
        bps.set_condition(b, 3, "y");
        assert_eq!(bps.all().count(), 3);
        bps.clear();
        assert_eq!(bps.all().count(), 0);
    }
}
