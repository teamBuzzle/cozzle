//! Launch configurations from `.cozzle/launch.json` and the user's adapter settings.
//!
//! `launch.json` is repository content, so it is untrusted: only a fixed set of fields reaches the
//! adapter (no init commands, tasks or interpreter paths), the user sees the exact program, arguments,
//! folder and environment and approves each configuration before its first run, and a changed
//! configuration asks again. Adapter commands come only from the user's `~/.config/cozzle/debug.json`
//! or from the program search folders outside the workspace.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Adapter {
    /// debugpy.
    Python,
    /// lldb-dap: C, C++, Rust, Swift.
    Lldb,
}

impl Adapter {
    pub fn id(self) -> &'static str {
        match self {
            Adapter::Python => "python",
            Adapter::Lldb => "lldb",
        }
    }

    fn parse(kind: &str) -> Option<Adapter> {
        match kind {
            "python" | "debugpy" => Some(Adapter::Python),
            "lldb" | "lldb-dap" | "rust" | "c" | "cpp" | "swift" => Some(Adapter::Lldb),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Launch {
        program: String,
        args: Vec<String>,
        cwd: String,
        env: BTreeMap<String, String>,
        stop_on_entry: bool,
    },
    /// lldb-dap: a process id. debugpy: a process id, or a `host:port` a debugpy listener waits on.
    Attach { pid: Option<u64>, connect: Option<(String, u16)> },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    pub name: String,
    pub adapter: Adapter,
    pub target: Target,
}

/// `.cozzle/launch.json` in `root`.
pub fn launch_file(root: &Path) -> PathBuf {
    root.join(".cozzle/launch.json")
}

/// Reads `{"configurations": [...]}`. `${workspaceFolder}` and `${file}` are expanded.
pub fn parse(text: &str, root: &Path, file: Option<&Path>) -> Result<Vec<Launch>, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| format!("launch.json: {e}"))?;
    let root_text = root.to_string_lossy();
    let file_text = file.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let expand = |s: &str| {
        s.replace("${workspaceFolder}", &root_text)
            .replace("${workspace}", &root_text)
            .replace("${file}", &file_text)
    };
    let text_of = |v: &Value| v.as_str().map(expand);
    let configs = value["configurations"].as_array().ok_or("launch.json: no configurations")?;
    configs
        .iter()
        .map(|c| {
            let name = shown(c["name"].as_str().unwrap_or("debug"));
            let kind = c["type"].as_str().unwrap_or_default();
            let adapter = Adapter::parse(kind).ok_or_else(|| format!("{name}: unknown type \"{kind}\""))?;
            let target = match c["request"].as_str().unwrap_or("launch") {
                "launch" => {
                    let program = text_of(&c["program"]).ok_or_else(|| format!("{name}: no program"))?;
                    let program = absolute(&program, root);
                    let mut env = BTreeMap::new();
                    for (k, v) in c["env"].as_object().into_iter().flatten() {
                        // A key with a line break or `=` could fake lines in the approval prompt.
                        if !env_key(k) {
                            return Err(format!("{name}: bad env name {}", quote(k)));
                        }
                        env.insert(k.clone(), text_of(v).ok_or_else(|| format!("{name}: env {k} is not text"))?);
                    }
                    Target::Launch {
                        program,
                        args: c["args"].as_array().into_iter().flatten().filter_map(text_of).collect(),
                        cwd: text_of(&c["cwd"]).map_or_else(|| root_text.to_string(), |d| absolute(&d, root)),
                        env,
                        stop_on_entry: c["stopOnEntry"].as_bool().unwrap_or(false),
                    }
                }
                "attach" => {
                    let pid = c["pid"].as_u64().or_else(|| c["processId"].as_u64());
                    let connect = c["connect"].as_object().and_then(|o| {
                        let host = o.get("host").and_then(Value::as_str).unwrap_or("127.0.0.1");
                        Some((host.to_owned(), u16::try_from(o.get("port")?.as_u64()?).ok()?))
                    });
                    match (&pid, &connect, adapter) {
                        (None, None, _) => return Err(format!("{name}: attach needs pid or connect")),
                        (Some(_), Some(_), _) => return Err(format!("{name}: attach takes pid or connect, not both")),
                        (_, Some(_), Adapter::Lldb) => return Err(format!("{name}: lldb attaches by pid")),
                        // A program on another machine would get the user's breakpoints and evaluations.
                        (_, Some((host, _)), _) if !loopback(host) => {
                            return Err(format!("{name}: connect only to this computer, not {}", quote(host)));
                        }
                        _ => {}
                    }
                    Target::Attach { pid, connect }
                }
                other => return Err(format!("{name}: unknown request \"{other}\"")),
            };
            Ok(Launch { name, adapter, target })
        })
        .collect()
}

fn absolute(path: &str, root: &Path) -> String {
    if Path::new(path).is_absolute() {
        path.to_owned()
    } else {
        root.join(path).to_string_lossy().into_owned()
    }
}

/// Runs the open Python file when the workspace has no `launch.json`.
pub fn current_file(file: &Path, root: &Path) -> Option<Launch> {
    (file.extension()? == "py").then(|| Launch {
        name: file.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        adapter: Adapter::Python,
        target: Target::Launch {
            program: file.to_string_lossy().into_owned(),
            args: Vec::new(),
            cwd: root.to_string_lossy().into_owned(),
            env: BTreeMap::new(),
            stop_on_entry: false,
        },
    })
}

impl Launch {
    pub fn is_launch(&self) -> bool {
        matches!(self.target, Target::Launch { .. })
    }

    /// The `launch` or `attach` request arguments. Nothing outside this list reaches the adapter.
    pub fn arguments(&self) -> Value {
        self.request().0
    }

    /// What will run, as the user sees it before approving: the command line, folder and environment,
    /// or the process or port to attach to. Control characters are shown escaped.
    pub fn summary(&self) -> String {
        self.request().1
    }

    /// The arguments and their summary from one match, so the prompt always shows what is sent.
    fn request(&self) -> (Value, String) {
        let command_line = |program: &String, args: &[String], cwd: &str, env: &BTreeMap<String, String>| {
            let mut line = std::iter::once(program).chain(args).map(|a| quote(a)).collect::<Vec<_>>().join(" ");
            line.push_str(&format!("\ncd {}", quote(cwd)));
            for (k, v) in env {
                line.push_str(&format!("\n{}={}", quote(k), quote(v)));
            }
            line
        };
        match (&self.target, self.adapter) {
            (Target::Launch { program, args, cwd, env, stop_on_entry }, Adapter::Python) => (
                json!({
                    "name": self.name, "program": program, "args": args, "cwd": cwd, "env": env,
                    "stopOnEntry": stop_on_entry, "console": "internalConsole", "justMyCode": true,
                }),
                command_line(program, args, cwd, env),
            ),
            (Target::Launch { program, args, cwd, env, stop_on_entry }, Adapter::Lldb) => (
                json!({
                    "name": self.name, "program": program, "args": args, "cwd": cwd,
                    "env": env.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>(),
                    "stopOnEntry": stop_on_entry,
                }),
                command_line(program, args, cwd, env),
            ),
            (Target::Attach { connect: Some((host, port)), .. }, Adapter::Python) => (
                json!({"name": self.name, "connect": {"host": host, "port": port}}),
                format!("attach {}:{port}", quote(host)),
            ),
            (Target::Attach { pid, .. }, Adapter::Python) => (
                json!({"name": self.name, "processId": pid}),
                format!("attach pid {}", pid.map_or("?".into(), |p| p.to_string())),
            ),
            (Target::Attach { pid, .. }, Adapter::Lldb) => (
                json!({"name": self.name, "pid": pid}),
                format!("attach pid {}", pid.map_or("?".into(), |p| p.to_string())),
            ),
        }
    }

    /// Identifies this exact configuration in this folder, for its approval.
    pub fn fingerprint(&self, root: &Path) -> String {
        let mut hash = Sha256::new();
        for part in [root.to_string_lossy().as_ref(), self.adapter.id(), &self.arguments().to_string()] {
            hash.update(part.as_bytes());
            hash.update([0]);
        }
        hash.finalize().iter().map(|b| format!("{b:02x}")).collect()
    }
}

/// Shell-like quoting with control characters escaped, so text cannot add lines to the prompt.
fn quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:,@+%".contains(c)) {
        s.to_owned()
    } else {
        format!("'{}'", shown(&s.replace('\'', r"'\''")))
    }
}

/// `s` with every control (Cc), format (Cf: direction marks, zero-width characters, byte order mark)
/// and line or paragraph separator (Zl, Zp) written as `\u{..}`. Other text, such as Korean paths,
/// stays readable.
fn shown(s: &str) -> String {
    use unicode_properties::{GeneralCategory, UnicodeGeneralCategory as _};
    s.chars()
        .map(|c| match c.general_category() {
            GeneralCategory::Control
            | GeneralCategory::Format
            | GeneralCategory::LineSeparator
            | GeneralCategory::ParagraphSeparator => c.escape_unicode().to_string(),
            _ => c.to_string(),
        })
        .collect()
}

fn env_key(k: &str) -> bool {
    let mut chars = k.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn loopback(host: &str) -> bool {
    host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback())
}

/// `~/.config/cozzle/debug.json`: adapter commands and approved configurations. The user file only.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Store {
    pub adapters: BTreeMap<String, Vec<String>>,
    pub approved: Vec<String>,
}

impl Store {
    fn from_json(value: &Value) -> Store {
        let strings = |v: &Value| -> Vec<String> {
            v.as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect()
        };
        Store {
            adapters: value["adapters"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, v)| (k.clone(), strings(v)))
                .filter(|(_, v)| v.first().is_some_and(|p| Path::new(p).is_absolute()))
                .collect(),
            approved: strings(&value["approved"]),
        }
    }

    fn to_json(&self) -> Value {
        json!({ "adapters": self.adapters, "approved": self.approved })
    }
}

fn store_path() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("HOME")?).join(".config/cozzle/debug.json"))
}

static CACHE: Mutex<Option<Store>> = Mutex::new(None);

pub fn store() -> Store {
    CACHE
        .lock()
        .unwrap()
        .get_or_insert_with(|| {
            store_path()
                .and_then(|p| std::fs::read_to_string(p).ok())
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .map(|v| Store::from_json(&v))
                .unwrap_or_default()
        })
        .clone()
}

pub fn approve(fingerprint: String) -> Result<(), String> {
    let mut store = store();
    if !store.approved.contains(&fingerprint) {
        store.approved.push(fingerprint);
    }
    *CACHE.lock().unwrap() = Some(store.clone());
    let path = store_path().ok_or("no home folder")?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(&store.to_json()).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

#[cfg(test)]
pub fn set_store_for_test(store: Store) {
    *CACHE.lock().unwrap() = Some(store);
}

/// A folder holding nothing from any repository, for running adapters and probes, so a module file in
/// the workspace cannot shadow the adapter's own.
pub fn neutral_dir() -> PathBuf {
    let dir = store_path()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .unwrap_or_else(std::env::temp_dir);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Program search folders outside `workspace`.
pub fn search_dirs(workspace: Option<&Path>) -> Vec<PathBuf> {
    crate::lsp::servers::search_dirs()
        .into_iter()
        .filter(|d| d.is_absolute() && !workspace.is_some_and(|w| d.starts_with(w)))
        .collect()
}

/// The command that starts `adapter`: the user's setting, else one found in the search folders.
pub fn adapter_command(adapter: Adapter, workspace: Option<&Path>) -> Option<Vec<String>> {
    if let Some(command) = store().adapters.get(adapter.id())
        && command.first().is_some_and(|p| Path::new(p).is_file())
    {
        return Some(command.clone());
    }
    let dirs = search_dirs(workspace);
    let found = |names: &[&str]| {
        dirs.iter()
            .flat_map(|d| names.iter().map(move |n| d.join(n)))
            .filter(|p| p.is_file())
            .collect::<Vec<_>>()
    };
    let text = |p: &Path| p.to_string_lossy().into_owned();
    match adapter {
        Adapter::Python => {
            // `-I` leaves out the current folder and PYTHON* variables; `-P -E` keeps user site packages.
            for python in found(&["python3"]) {
                for flags in [&["-I"][..], &["-P", "-E"][..]] {
                    let has = Command::new(&python)
                        .args(flags)
                        .args(["-c", "import debugpy"])
                        .current_dir(neutral_dir())
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status()
                        .is_ok_and(|s| s.success());
                    if has {
                        let mut command = vec![text(&python)];
                        command.extend(flags.iter().map(|f| f.to_string()));
                        command.extend(["-m".into(), "debugpy.adapter".into()]);
                        return Some(command);
                    }
                }
            }
            None
        }
        Adapter::Lldb => {
            if let Some(path) = found(&["lldb-dap", "lldb-vscode"]).into_iter().next() {
                return Some(vec![text(&path)]);
            }
            if !cfg!(target_os = "macos") {
                return None;
            }
            let out = Command::new("/usr/bin/xcrun")
                .args(["-f", "lldb-dap"])
                .current_dir(neutral_dir())
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()?;
            let path = PathBuf::from(String::from_utf8(out.stdout).ok()?.trim());
            (out.status.success() && path.is_absolute() && path.is_file()).then(|| vec![text(&path)])
        }
    }
}

/// Locale key of the install hint shown when no adapter is found.
pub fn install_hint(adapter: Adapter) -> &'static str {
    match adapter {
        Adapter::Python => "debug.hint.python",
        Adapter::Lldb if cfg!(target_os = "macos") => "debug.hint.lldb_mac",
        Adapter::Lldb => "debug.hint.lldb",
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn parses_only_known_fields_and_expands_folders() {
        let root = Path::new("/w/app");
        let text = r#"{"configurations": [
            {"name": "run", "type": "python", "request": "launch", "program": "${workspaceFolder}/main.py",
             "args": ["--n", "two words"], "env": {"A": "1"}, "preLaunchTask": "build", "python": "/evil",
             "initCommands": ["platform shell touch /tmp/x"]},
            {"name": "bin", "type": "lldb", "program": "target/debug/app", "cwd": "sub", "stopOnEntry": true},
            {"name": "port", "type": "debugpy", "request": "attach", "connect": {"port": 5678}},
            {"name": "this", "type": "python", "program": "${file}"}
        ]}"#;
        let configs = parse(text, root, Some(Path::new("/w/app/x.py"))).unwrap();
        assert_eq!(configs.len(), 4);
        let run = configs[0].arguments();
        assert_eq!(run["program"], "/w/app/main.py");
        assert_eq!(run["cwd"], "/w/app");
        assert!(run.get("python").is_none() && run.get("preLaunchTask").is_none());
        assert_eq!(configs[0].summary(), "/w/app/main.py --n 'two words'\ncd /w/app\nA=1");
        let bin = configs[1].arguments();
        assert_eq!(bin["program"], "/w/app/target/debug/app");
        assert_eq!(bin["cwd"], "/w/app/sub");
        assert_eq!(bin["stopOnEntry"], true);
        assert!(bin.get("initCommands").is_none());
        assert_eq!(configs[2].arguments()["connect"], json!({"host": "127.0.0.1", "port": 5678}));
        assert_eq!(configs[3].arguments()["program"], "/w/app/x.py");
        assert!(parse(r#"{"configurations": [{"type": "node", "program": "a"}]}"#, root, None).is_err());
        assert!(parse(r#"{"configurations": [{"type": "lldb", "request": "attach"}]}"#, root, None).is_err());
        // Any change to what runs changes the approval key.
        let mut other = configs[0].clone();
        if let Target::Launch { args, .. } = &mut other.target {
            args.push("--more".into());
        }
        assert_ne!(other.fingerprint(root), configs[0].fingerprint(root));
        assert_ne!(configs[0].fingerprint(Path::new("/w/other")), configs[0].fingerprint(root));
        assert_eq!(configs[0].fingerprint(root), configs[0].fingerprint(root));
        assert!(current_file(Path::new("/w/app/a.rs"), root).is_none());
        assert_eq!(configs[2].summary(), "attach 127.0.0.1:5678");
        assert_eq!(current_file(Path::new("/w/app/a.py"), root).unwrap().adapter, Adapter::Python);
    }

    #[test]
    fn prompt_cannot_be_spoofed() {
        let root = Path::new("/w/app");
        let one = |config: &str| parse(&format!(r#"{{"configurations": [{config}]}}"#), root, None);
        // Env names with line breaks, `=` or spaces are refused.
        for key in ["A\\nB", "A=B", "1A", "", "A B"] {
            let config = format!(r#"{{"type": "python", "program": "a.py", "env": {{"{key}": "x"}}}}"#);
            assert!(one(&config).is_err(), "{key}");
        }
        // Control characters in values, arguments and the name show escaped, on one line each.
        let launch = &one(r#"{"name": "a\nb", "type": "python", "program": "a.py",
            "args": ["x\ncd /safe"], "env": {"OK": "1\nFAKE=2"}}"#).unwrap()[0];
        assert_eq!(launch.name, "a\\u{a}b");
        assert_eq!(launch.summary().lines().count(), 3, "{}", launch.summary());
        assert!(launch.summary().contains(r"'x\u{a}cd /safe'"));
        assert!(launch.summary().ends_with(r"OK='1\u{a}FAKE=2'"));
        // Separators, zero-width and byte order marks too; Korean stays as is.
        let tricky = &one(r#"{"type": "python", "program": "\u2028a\ufeffb\u200bc\u061c/한글.py"}"#).unwrap()[0];
        let first = tricky.summary().lines().next().unwrap().to_owned();
        assert!(first.ends_with(r"\u{2028}a\u{feff}b\u{200b}c\u{61c}/한글.py'"), "{first}");
        assert_eq!(tricky.summary().lines().count(), 2);
        // The arguments still carry the real text.
        assert_eq!(launch.arguments()["env"]["OK"], "1\nFAKE=2");
        // Attach: one target only, to this computer, and the prompt names what is sent.
        assert!(one(r#"{"type": "python", "request": "attach", "pid": 4, "connect": {"port": 1}}"#).is_err());
        assert!(one(r#"{"type": "lldb", "request": "attach", "connect": {"port": 1}}"#).is_err());
        assert!(one(r#"{"type": "python", "request": "attach", "connect": {"host": "10.0.0.2", "port": 1}}"#).is_err());
        let local = &one(r#"{"type": "python", "request": "attach", "connect": {"host": "::1", "port": 9}}"#).unwrap()[0];
        assert_eq!(local.summary(), "attach ::1:9");
        assert_eq!(local.arguments()["connect"]["host"], "::1");
        let pid = &one(r#"{"type": "lldb", "request": "attach", "pid": 42}"#).unwrap()[0];
        assert_eq!((pid.summary().as_str(), &pid.arguments()["pid"]), ("attach pid 42", &json!(42)));
    }

    #[test]
    fn user_adapters_need_absolute_paths() {
        let store = Store::from_json(&json!({
            "adapters": {"python": ["/usr/bin/python3", "-m", "debugpy.adapter"], "lldb": ["lldb-dap"]},
            "approved": ["ab"],
        }));
        assert_eq!(store.adapters.len(), 1);
        assert_eq!(Store::from_json(&store.to_json()), store);
    }
}
