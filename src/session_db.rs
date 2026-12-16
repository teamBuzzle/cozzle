//! Bounded, read-only queries on the SQLite files some agents keep their sessions in, through the
//! computer's `sqlite3` program. Without one, there are no rows.
//!
//! The files are untrusted. A table name can be a view that recurses forever, a value can be huge, and
//! the file can be a link to something else. So one query runs at a time, only on a real
//! table, with a deadline and a byte limit, in a process that is always killed and reaped.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, PoisonError, mpsc};
use std::time::Duration;

use serde_json::Value;

const DEADLINE: Duration = Duration::from_secs(2);
const MAX_OUTPUT: u64 = 2 << 20;
pub const MAX_ROWS: usize = 500;

/// Rows of `select <columns> from <table> <rest>` on the file `rel` inside `dir`, at most `MAX_ROWS`.
/// Reads wait for each other, so one file never has two queries running.
// ponytail: one lock for all files. A hostile file delays the others by at most two deadlines; use a
// lock per file if that shows.
pub fn rows(dir: &Path, rel: &str, table: &str, columns: &str, rest: &str) -> Vec<Value> {
    static ONE: Mutex<()> = Mutex::new(());
    let Some(path) = inside(dir, rel) else {
        return Vec::new();
    };
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    query(&path, table, columns, rest, DEADLINE, MAX_OUTPUT).unwrap_or_default()
}

/// The real path of `rel` in `dir`, when it is a file there and not a link out of it. Absolute, so it
/// cannot be read as an option or a `file:` address.
pub fn inside(dir: &Path, rel: &str) -> Option<PathBuf> {
    let dir = dunce::canonicalize(dir).ok()?;
    let path = dunce::canonicalize(dir.join(rel)).ok()?;
    (path.is_absolute() && path.starts_with(&dir) && path.is_file()).then_some(path)
}

fn query(
    path: &Path,
    table: &str,
    columns: &str,
    rest: &str,
    deadline: Duration,
    max_output: u64,
) -> Option<Vec<Value>> {
    // A view runs its own query, and a virtual table its own code, so only a plain table is read.
    let plain = format!(
        "select 1 from sqlite_master where name = '{table}' and type = 'table' \
         and sql not like 'create virtual%'"
    );
    if run(path, &plain, deadline, max_output)?.is_empty() {
        return None;
    }
    let sql = format!("select {columns} from {table} {rest} limit {MAX_ROWS}");
    run(path, &sql, deadline, max_output)
}

fn run(path: &Path, sql: &str, deadline: Duration, max_output: u64) -> Option<Vec<Value>> {
    let mut child = crate::background::command(program(path)?)
        .args(["-safe", "-readonly", "-init", if cfg!(windows) { "NUL" } else { "/dev/null" }])
        .args(["-json", "-cmd", ".timeout 500", "-cmd", ".limit length 16000000"])
        .args(["-cmd", "pragma trusted_schema=off"])
        .arg(path)
        .arg(sql)
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let (send, done) = mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let read = out.take(max_output + 1).read_to_end(&mut bytes);
            let _ = send.send(read.map(|_| bytes));
        });
    }
    let out = done.recv_timeout(deadline);
    // The answer is complete, too large or too late: in every case the process has nothing left to do.
    let _ = child.kill();
    let _ = child.wait();
    let bytes = out.ok()?.ok()?;
    if bytes.len() as u64 > max_output {
        return None;
    }
    parse(&bytes)
}

/// The rows in `-json` output. Older versions (3.45 in Ubuntu 24.04) first print the limit set with
/// `.limit`, and no version prints anything for no rows.
fn parse(out: &[u8]) -> Option<Vec<Value>> {
    match out.iter().position(|b| *b == b'[') {
        Some(start) => serde_json::from_slice(&out[start..]).ok(),
        None => Some(Vec::new()),
    }
}

/// `sqlite3` from an absolute folder in `PATH`. The current folder is never searched (Windows would
/// look there first), nor is a folder next to the file or above it, which can belong to the project.
fn program(file: &Path) -> Option<PathBuf> {
    let name = if cfg!(windows) { "sqlite3.exe" } else { "sqlite3" };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .find_map(|dir| program_in(&dir, name, file))
}

fn program_in(dir: &Path, name: &str, file: &Path) -> Option<PathBuf> {
    if !dir.is_absolute() {
        return None;
    }
    let path = dunce::canonicalize(dir.join(name)).ok()?;
    // The project is the folder that holds the file's own folder (`<project>/.crush/crush.db`).
    let project = file.parent()?.parent()?;
    (path.is_file() && !path.starts_with(project)).then_some(path)
}

#[cfg(test)]
mod tests {
    use std::process::Command;
    use std::time::Instant;

    use super::*;

    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir()
                .join(format!("cozzle-session-db-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("p/.crush")).unwrap();
            Self(dunce::canonicalize(dir).unwrap())
        }

        /// `false` without `sqlite3` here: the reader then finds no rows, as documented.
        fn make(&self, sql: &str) -> bool {
            Command::new("sqlite3")
                .arg(self.0.join("p/.crush/crush.db"))
                .arg(sql)
                .status()
                .is_ok_and(|s| s.success())
        }

        fn rows(&self) -> Vec<Value> {
            rows(&self.0.join("p"), ".crush/crush.db", "sessions", "id, substr(title, 1, 200) as title", "")
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const ENDLESS: &str =
        "with recursive n(i) as (select 1 union all select i + 1 from n) select i as id, 'x' as title from n";

    #[test]
    fn a_view_is_not_read_and_an_endless_query_ends_at_the_deadline() {
        let dir = Temp::new("view");
        if !dir.make(&format!("create view sessions as {ENDLESS};")) {
            return;
        }
        assert!(dir.rows().is_empty());
        // The same recursion reached past the table check: sorting never ends, so nothing is printed.
        let path = dir.0.join("p/.crush/crush.db");
        let started = Instant::now();
        let sql = format!("select * from ({ENDLESS}) order by id desc");
        assert_eq!(run(&path, &sql, Duration::from_millis(300), MAX_OUTPUT), None);
        // Printing without end stops at the byte limit instead.
        assert_eq!(run(&path, ENDLESS, Duration::from_secs(20), 1 << 16), None);
        assert!(started.elapsed() < Duration::from_secs(15));
    }

    #[test]
    fn rows_are_read_after_the_limit_an_older_sqlite3_prints() {
        let rows = parse(b"              length 16000000\n[{\"id\":\"a\"}]\n").unwrap();
        assert_eq!(rows[0]["id"], "a");
        assert_eq!(parse(b"              length 16000000\n"), Some(Vec::new()));
        assert_eq!(parse(b""), Some(Vec::new()));
        assert_eq!(parse(b"[{\"id\":"), None);
    }

    #[test]
    fn values_are_cut_and_oversized_ones_never_arrive() {
        let dir = Temp::new("big");
        if !dir.make(
            "create table sessions(id, title);
             insert into sessions values('a', printf('%.*c', 500000, 'x'));",
        ) {
            return;
        }
        assert_eq!(dir.rows()[0]["title"].as_str().map(str::len), Some(200));
        assert!(dir.make("insert into sessions values('b', printf('%.*c', 3000000, 'x'));"));
        assert!(dir.rows().iter().all(|r| r["title"].as_str().is_some_and(|t| t.len() == 200)));
        // Asked for whole, more than the output limit never reaches the app.
        let path = dir.0.join("p/.crush/crush.db");
        assert_eq!(run(&path, "select title from sessions", DEADLINE, MAX_OUTPUT), None);
    }

    #[test]
    fn a_malformed_file_or_a_link_out_gives_no_rows() {
        let dir = Temp::new("malformed");
        let file = dir.0.join("p/.crush/crush.db");
        std::fs::write(&file, "SQLite format 3\0garbage").unwrap();
        assert!(dir.rows().is_empty());
        std::fs::remove_file(&file).unwrap();
        assert!(dir.rows().is_empty());
        #[cfg(unix)]
        {
            std::fs::write(dir.0.join("outside.db"), "x").unwrap();
            std::os::unix::fs::symlink(dir.0.join("outside.db"), &file).unwrap();
            assert_eq!(inside(&dir.0.join("p"), ".crush/crush.db"), None);
        }
        assert_eq!(inside(&dir.0.join("p"), "../p"), None, "a folder is not a file");
    }

    #[test]
    fn the_program_never_comes_from_the_project() {
        let dir = Temp::new("program");
        let project = dir.0.join("p");
        let file = project.join(".crush/crush.db");
        std::fs::create_dir_all(dir.0.join("bin")).unwrap();
        for at in [project.join("sqlite3"), dir.0.join("bin/sqlite3")] {
            std::fs::write(at, "").unwrap();
        }
        assert_eq!(program_in(&project, "sqlite3", &file), None);
        assert_eq!(program_in(Path::new("."), "sqlite3", &file), None);
        assert_eq!(program_in(Path::new(""), "sqlite3", &file), None);
        assert!(program_in(&dir.0.join("bin"), "sqlite3", &file).is_some());
    }
}
