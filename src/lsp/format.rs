//! Format on save with the formatter a project configures: Prettier, Biome, Ruff, rustfmt and
//! gofmt.
//!
//! Only in trusted folders, and only these fixed program names: found in the project's
//! `node_modules/.bin` (when the user allowed workspace binaries) or the usual install folders,
//! never a command string from the project. The text goes in on stdin and comes back on stdout.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::servers;
use super::trust::Store;

/// A formatter that hangs must not hold the save.
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Formatter {
    Prettier,
    Biome,
    Ruff,
    Rustfmt,
    Gofmt,
}

/// How a save formats the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Tool(Formatter),
    /// The language server's `textDocument/formatting`.
    Server,
    None,
}

const PRETTIER_CONFIGS: &[&str] = &[
    ".prettierrc",
    ".prettierrc.json",
    ".prettierrc.json5",
    ".prettierrc.yaml",
    ".prettierrc.yml",
    ".prettierrc.toml",
    ".prettierrc.js",
    ".prettierrc.cjs",
    ".prettierrc.mjs",
    ".prettierrc.ts",
    ".prettierrc.cts",
    ".prettierrc.mts",
    "prettier.config.js",
    "prettier.config.cjs",
    "prettier.config.mjs",
    "prettier.config.ts",
    "prettier.config.cts",
    "prettier.config.mts",
];

const PRETTIER_FILES: &[&str] = &[
    "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "json", "jsonc", "css", "scss", "less",
    "html", "htm", "vue", "md", "markdown", "yaml", "yml", "graphql",
];

const BIOME_FILES: &[&str] = &[
    "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "json", "jsonc", "css", "graphql",
];

/// Picks how saving `file` formats it. Nothing outside a trusted `folder`; a formatter the
/// project configures first, then the language server when it formats, then the language's own
/// formatter (rustfmt, gofmt).
pub fn choose(file: &Path, folder: &Path, server_formats: bool, store: &Store) -> Choice {
    if !store.is_trusted(folder) {
        return Choice::None;
    }
    if let Some(formatter) = configured(file, folder) {
        return Choice::Tool(formatter);
    }
    if server_formats {
        return Choice::Server;
    }
    match extension(file).as_deref() {
        Some("rs") => Choice::Tool(Formatter::Rustfmt),
        Some("go") => Choice::Tool(Formatter::Gofmt),
        _ => Choice::None,
    }
}

fn extension(file: &Path) -> Option<String> {
    Some(file.extension()?.to_str()?.to_ascii_lowercase())
}

/// The formatter whose config is nearest to `file`, looking up to `folder` and never above it.
fn configured(file: &Path, folder: &Path) -> Option<Formatter> {
    let ext = extension(file)?;
    let ext = ext.as_str();
    let dir = file.parent()?;
    dir.ancestors()
        .take_while(|d| d.starts_with(folder))
        .find_map(|d| {
            if PRETTIER_FILES.contains(&ext) && prettier_config(d) {
                Some(Formatter::Prettier)
            } else if BIOME_FILES.contains(&ext) && servers::linter_configured("biome", d) {
                Some(Formatter::Biome)
            } else if matches!(ext, "py" | "pyi") && servers::linter_configured("ruff", d) {
                Some(Formatter::Ruff)
            } else if ext == "rs" && (d.join("rustfmt.toml").is_file() || d.join(".rustfmt.toml").is_file()) {
                Some(Formatter::Rustfmt)
            } else {
                None
            }
        })
}

fn prettier_config(dir: &Path) -> bool {
    PRETTIER_CONFIGS.iter().any(|name| dir.join(name).is_file())
        || std::fs::read_to_string(dir.join("package.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .is_some_and(|v| v.get("prettier").is_some())
}

impl Formatter {
    fn program(self) -> &'static str {
        match self {
            Formatter::Prettier => "prettier",
            Formatter::Biome => "biome",
            Formatter::Ruff => "ruff",
            Formatter::Rustfmt => "rustfmt",
            Formatter::Gofmt => "gofmt",
        }
    }

    /// Arguments to format `file`'s text read from stdin and written to stdout.
    fn args(self, file: &Path) -> Vec<String> {
        let path = file.display().to_string();
        match self {
            Formatter::Prettier => vec!["--stdin-filepath".into(), path],
            Formatter::Biome => vec!["format".into(), format!("--stdin-file-path={path}")],
            Formatter::Ruff => vec!["format".into(), "--stdin-filename".into(), path, "-".into()],
            // Without an edition rustfmt reads the code as the oldest one.
            Formatter::Rustfmt => vec!["--emit".into(), "stdout".into(), "--edition".into(), edition(file)],
            Formatter::Gofmt => Vec::new(),
        }
    }
}

/// The `edition` of the nearest `Cargo.toml` that names one.
fn edition(file: &Path) -> String {
    file.ancestors()
        .filter_map(|d| std::fs::read_to_string(d.join("Cargo.toml")).ok())
        .find_map(|text| {
            text.lines().find_map(|l| {
                let value = l.trim().strip_prefix("edition")?.trim_start().strip_prefix('=')?;
                Some(value.trim().trim_matches('"').to_owned())
            })
        })
        .filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or_else(|| "2021".into())
}

/// The program for `formatter`: the project's copy first (when allowed), then the usual folders.
fn locate(formatter: Formatter, file: &Path, workspace: &Path, store: &Store) -> Option<PathBuf> {
    let name = formatter.program();
    let local = servers::project_bins(&[(name, ())], Some(workspace), file.parent(), store);
    local
        .into_iter()
        .map(|(path, ())| path)
        .next()
        .or_else(|| servers::find_program(name, Some(workspace), store))
}

/// Formats `text` as `file` with `formatter`. `Err` holds a short reason for the status line.
pub fn run(formatter: Formatter, file: &Path, text: &str, workspace: &Path, store: &Store) -> Result<String, String> {
    let name = formatter.program();
    let program = locate(formatter, file, workspace, store).ok_or_else(|| format!("{name}: not found"))?;
    let mut child = Command::new(&program)
        .args(formatter.args(file))
        .current_dir(file.parent().unwrap_or(workspace))
        .env("PATH", servers::path_env(Some(workspace), store))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{name}: {e}"))?;
    // Write and read on their own threads, so a large file cannot fill a pipe and stall both.
    let mut stdin = child.stdin.take().ok_or("stdin")?;
    let input = text.to_owned();
    std::thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let reader = |pipe: Option<Box<dyn std::io::Read + Send>>| {
        std::thread::spawn(move || {
            let mut out = String::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_string(&mut out);
            }
            out
        })
    };
    let stdout = reader(child.stdout.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
    let stderr = reader(child.stderr.take().map(|p| Box::new(p) as Box<dyn std::io::Read + Send>));
    let deadline = Instant::now() + TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{name}: timed out"));
            }
        }
    };
    let out = stdout.join().unwrap_or_default();
    if !status.success() {
        let error = stderr.join().unwrap_or_default();
        let last = error.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or_default();
        return Err(format!("{name}: {}", last.trim()));
    }
    if out.is_empty() && !text.is_empty() {
        return Err(format!("{name}: no output"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("cozzle-format-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("src")).expect("the temp dir is writable");
            Self(dunce::canonicalize(&dir).expect("just created"))
        }

        fn write(&self, name: &str, text: &str) {
            std::fs::write(self.0.join(name), text).expect("the temp dir is writable");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn trusting(dir: &Path) -> Store {
        Store { trusted: vec![dir.to_path_buf()], ..Store::default() }
    }

    #[test]
    fn the_project_config_picks_the_formatter() {
        let ws = TempDir::new("pick");
        let store = trusting(&ws.0);
        let pick = |file: &str, server: bool| choose(&ws.0.join(file), &ws.0, server, &store);
        // Nothing configured: the server if it formats, else the language's own formatter.
        assert_eq!(pick("src/a.ts", false), Choice::None);
        assert_eq!(pick("src/a.ts", true), Choice::Server);
        assert_eq!(pick("src/main.rs", true), Choice::Server);
        assert_eq!(pick("src/main.rs", false), Choice::Tool(Formatter::Rustfmt));
        assert_eq!(pick("main.go", false), Choice::Tool(Formatter::Gofmt));
        ws.write("biome.json", "{}");
        assert_eq!(pick("src/a.ts", true), Choice::Tool(Formatter::Biome));
        // The nearer config wins, and a package.json counts with its prettier key.
        ws.write("src/package.json", r#"{"prettier": {}}"#);
        assert_eq!(pick("src/a.ts", true), Choice::Tool(Formatter::Prettier));
        assert_eq!(pick("src/notes.md", true), Choice::Tool(Formatter::Prettier));
        ws.write("pyproject.toml", "[tool.ruff]\n");
        assert_eq!(pick("a.py", true), Choice::Tool(Formatter::Ruff));
        ws.write("rustfmt.toml", "");
        assert_eq!(pick("src/main.rs", true), Choice::Tool(Formatter::Rustfmt));
    }

    #[test]
    fn untrusted_folders_never_format() {
        let ws = TempDir::new("untrusted");
        ws.write(".prettierrc", "{}");
        let store = Store::default();
        for (file, server) in [("a.ts", false), ("a.ts", true), ("main.rs", false)] {
            assert_eq!(choose(&ws.0.join(file), &ws.0, server, &store), Choice::None);
        }
    }

    #[test]
    fn formatters_read_stdin_with_the_file_path() {
        let file = Path::new("/w/src/a.ts");
        assert_eq!(Formatter::Prettier.args(file), ["--stdin-filepath", "/w/src/a.ts"]);
        assert_eq!(Formatter::Biome.args(file), ["format", "--stdin-file-path=/w/src/a.ts"]);
        assert_eq!(Formatter::Ruff.args(file), ["format", "--stdin-filename", "/w/src/a.ts", "-"]);
        assert!(Formatter::Gofmt.args(file).is_empty());
    }

    #[test]
    fn rustfmt_gets_the_crate_edition() {
        let ws = TempDir::new("edition");
        assert_eq!(edition(&ws.0.join("src/main.rs")), "2021");
        ws.write("Cargo.toml", "[package]\nname = \"x\"\nedition = \"2024\"\n");
        assert_eq!(edition(&ws.0.join("src/main.rs")), "2024");
    }

    // A shell script stands in for the formatter.
    #[cfg(unix)]
    #[test]
    fn a_stub_formatter_gets_the_text_on_stdin() {
        use std::os::unix::fs::PermissionsExt as _;
        let ws = TempDir::new("stub");
        std::fs::create_dir_all(ws.0.join("node_modules/.bin")).expect("writable");
        let stub = ws.0.join("node_modules/.bin/prettier");
        std::fs::write(&stub, "#!/bin/sh\necho \"$@\" > args.txt\ntr a-z A-Z\n").expect("writable");
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).expect("writable");
        let file = ws.0.join("src/a.ts");
        let mut store = trusting(&ws.0);
        // The project's copy is used only when the user allowed workspace binaries.
        let _ = run(Formatter::Prettier, &file, "let a = 1;\n", &ws.0, &store);
        assert!(!ws.0.join("src/args.txt").exists());
        store.local_servers = true;
        assert_eq!(run(Formatter::Prettier, &file, "let a = 1;\n", &ws.0, &store), Ok("LET A = 1;\n".into()));
        let args = std::fs::read_to_string(ws.0.join("src/args.txt")).expect("the stub ran in the file's folder");
        assert_eq!(args.trim(), format!("--stdin-filepath {}", file.display()));
        // A failing formatter gives its last error line.
        std::fs::write(&stub, "#!/bin/sh\necho 'SyntaxError: bad' >&2\nexit 2\n").expect("writable");
        assert_eq!(run(Formatter::Prettier, &file, "x", &ws.0, &store), Err("prettier: SyntaxError: bad".into()));
    }
}
