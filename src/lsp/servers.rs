//! 언어별 서버 표와 실행 파일 찾기.
//!
//! 실행 파일 경로는 사용자 설정(`~/.config/cozzle/language.json`의 `servers`)으로만
//! 바꿀 수 있다. 워크스페이스 안 실행 파일(node_modules/.bin, PATH에 든 프로젝트
//! 폴더)은 사용자가 따로 허용했을 때만 쓴다. 남이 만든 저장소를 열기만 해도
//! 그 저장소의 프로그램이 도는 일을 막으려는 것이다.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::trust::Store;

pub struct Server {
    /// 설정 키이자 레지스트리 키.
    pub id: &'static str,
    /// 설정 화면에 보이는 언어 이름.
    pub label: &'static str,
    /// (실행 파일, 인자) 후보. 앞에서부터 찾는다.
    pub commands: &'static [(&'static str, &'static [&'static str])],
    /// 이 서버가 맡는 LSP languageId.
    pub languages: &'static [&'static str],
    /// 워크스페이스 루트를 알리는 파일. 가까운 조상부터 찾는다.
    pub markers: &'static [&'static str],
    /// 설치 방법. 앞에서부터, 설치 프로그램이 있는 첫 방법을 쓴다.
    pub install: &'static [Install],
}

/// 서버 설치 명령. cozzle에 박아 둔 이 표에서만 오고, 워크스페이스 파일로는 바꿀 수 없다.
pub struct Install {
    /// 설치에 쓰는 프로그램. 찾기 폴더에서 절대 경로로 찾아 실행한다.
    pub tool: &'static str,
    /// `tool` 뒤에 붙는 인자. 셸에 넘길 때 하나씩 따옴표로 감싼다.
    pub args: &'static [&'static str],
    /// `tool`이 없을 때 여는 설치 안내.
    pub help: &'static str,
}

const STDIO: &[&str] = &["--stdio"];

macro_rules! npm {
    ($($package:literal),+) => {
        Install {
            tool: "npm",
            args: &["install", "-g", $($package),+],
            help: "https://nodejs.org/ko/download",
        }
    };
}

macro_rules! brew {
    ($formula:literal) => {
        Install {
            tool: "brew",
            args: &["install", $formula],
            help: "https://brew.sh/ko/",
        }
    };
}

pub const SERVERS: &[Server] = &[
    Server {
        id: "rust",
        label: "Rust",
        commands: &[("rust-analyzer", &[])],
        languages: &["rust"],
        markers: &["Cargo.toml"],
        install: &[Install {
            tool: "rustup",
            args: &["component", "add", "rust-analyzer"],
            help: "https://rustup.rs",
        }],
    },
    Server {
        id: "typescript",
        label: "TypeScript·JavaScript",
        // TypeScript 7 has no tsserver for the first one to wrap; its `tsc` serves LSP itself.
        commands: &[
            ("typescript-language-server", STDIO),
            ("tsc", &["--lsp", "--stdio"]),
        ],
        languages: &[
            "typescript",
            "typescriptreact",
            "javascript",
            "javascriptreact",
        ],
        markers: &["tsconfig.json", "jsconfig.json", "package.json"],
        install: &[npm!("typescript", "typescript-language-server")],
    },
    Server {
        id: "python",
        label: "Python",
        commands: &[("pyright-langserver", STDIO), ("pylsp", &[])],
        languages: &["python"],
        markers: &["pyproject.toml", "setup.py", "requirements.txt"],
        install: &[
            npm!("pyright"),
            Install {
                tool: "pipx",
                args: &["install", "python-lsp-server"],
                help: "https://pipx.pypa.io/stable/installation/",
            },
        ],
    },
    Server {
        id: "go",
        label: "Go",
        commands: &[("gopls", &[])],
        languages: &["go"],
        markers: &["go.mod", "go.work"],
        install: &[Install {
            tool: "go",
            args: &["install", "golang.org/x/tools/gopls@latest"],
            help: "https://go.dev/doc/install",
        }],
    },
    Server {
        id: "c",
        label: "C·C++",
        commands: &[("clangd", &[])],
        languages: &["c", "cpp"],
        markers: &["compile_commands.json", "CMakeLists.txt", ".clangd"],
        install: &[
            brew!("llvm"),
            Install {
                tool: "xcode-select",
                args: &["--install"],
                help: "https://developer.apple.com/xcode/resources/",
            },
        ],
    },
    Server {
        id: "java",
        label: "Java",
        commands: &[("jdtls", &[])],
        languages: &["java"],
        markers: &["pom.xml", "build.gradle", "build.gradle.kts"],
        install: &[brew!("jdtls")],
    },
    Server {
        id: "kotlin",
        label: "Kotlin",
        commands: &[("kotlin-language-server", &[])],
        languages: &["kotlin"],
        markers: &["settings.gradle.kts", "build.gradle.kts", "settings.gradle"],
        install: &[brew!("kotlin-language-server")],
    },
    Server {
        id: "php",
        label: "PHP",
        commands: &[("intelephense", STDIO)],
        languages: &["php"],
        markers: &["composer.json"],
        install: &[npm!("intelephense")],
    },
    Server {
        id: "html",
        label: "HTML",
        commands: &[("vscode-html-language-server", STDIO)],
        languages: &["html"],
        markers: &["package.json"],
        install: &[npm!("vscode-langservers-extracted")],
    },
    Server {
        id: "css",
        label: "CSS",
        commands: &[("vscode-css-language-server", STDIO)],
        languages: &["css", "scss", "less"],
        markers: &["package.json"],
        install: &[npm!("vscode-langservers-extracted")],
    },
    Server {
        id: "json",
        label: "JSON",
        commands: &[("vscode-json-language-server", STDIO)],
        languages: &["json", "jsonc"],
        markers: &["package.json"],
        install: &[npm!("vscode-langservers-extracted")],
    },
    Server {
        id: "yaml",
        label: "YAML",
        commands: &[("yaml-language-server", STDIO)],
        languages: &["yaml"],
        markers: &[],
        install: &[npm!("yaml-language-server")],
    },
    Server {
        id: "bash",
        label: "Bash",
        commands: &[("bash-language-server", &["start"])],
        languages: &["shellscript"],
        markers: &[],
        install: &[npm!("bash-language-server")],
    },
];

/// Linters that run beside a file's main server, each only when its project config is present
/// (`configured`). Their `markers` are those config files.
pub const LINTERS: &[Server] = &[
    Server {
        id: "eslint",
        label: "ESLint",
        commands: &[("vscode-eslint-language-server", STDIO)],
        languages: JS_LIKE,
        markers: ESLINT_CONFIGS,
        install: &[npm!("vscode-langservers-extracted")],
    },
    Server {
        id: "biome",
        label: "Biome",
        commands: &[("biome", &["lsp-proxy"])],
        languages: &[
            "typescript",
            "typescriptreact",
            "javascript",
            "javascriptreact",
            "json",
            "jsonc",
            "css",
        ],
        markers: &["biome.json", "biome.jsonc"],
        install: &[npm!("@biomejs/biome"), brew!("biome")],
    },
    Server {
        id: "ruff",
        label: "Ruff",
        commands: &[("ruff", &["server"])],
        languages: &["python"],
        markers: &["ruff.toml", ".ruff.toml", "pyproject.toml"],
        install: &[
            Install {
                tool: "pipx",
                args: &["install", "ruff"],
                help: "https://pipx.pypa.io/stable/installation/",
            },
            brew!("ruff"),
        ],
    },
];

const JS_LIKE: &[&str] = &[
    "typescript",
    "typescriptreact",
    "javascript",
    "javascriptreact",
];

const ESLINT_CONFIGS: &[&str] = &[
    "eslint.config.js",
    "eslint.config.mjs",
    "eslint.config.cjs",
    "eslint.config.ts",
    "eslint.config.mts",
    "eslint.config.cts",
    ".eslintrc",
    ".eslintrc.js",
    ".eslintrc.cjs",
    ".eslintrc.json",
    ".eslintrc.yaml",
    ".eslintrc.yml",
    "package.json",
];

/// Main servers and linters, for the settings list and installs.
pub fn all() -> impl Iterator<Item = &'static Server> {
    SERVERS.iter().chain(LINTERS)
}

fn is_linter(server: &Server) -> bool {
    LINTERS.iter().any(|l| l.id == server.id)
}

/// Whether `dir` holds `linter`'s project config. A `package.json` or `pyproject.toml` counts
/// only with the linter's own section, since most projects have one.
fn configured(linter: &Server, dir: &Path) -> bool {
    linter.markers.iter().any(|name| {
        let file = dir.join(name);
        match *name {
            "package.json" => std::fs::read_to_string(&file)
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .is_some_and(|v| v.get("eslintConfig").is_some()),
            "pyproject.toml" => std::fs::read_to_string(&file)
                .is_ok_and(|t| t.lines().any(|l| l.trim_start().starts_with("[tool.ruff"))),
            _ => file.is_file(),
        }
    })
}

/// Linters configured for `file`, each with its root (the folder of the nearest config).
/// Looks only from the file's folder up to `folder`, the trusted workspace, never above it.
pub fn linters_for(file: &Path, folder: &Path) -> Vec<(&'static Server, PathBuf)> {
    let Some(language) = language_id(file) else {
        return Vec::new();
    };
    let dir = file.parent().unwrap_or(file);
    LINTERS
        .iter()
        .filter(|l| l.languages.contains(&language))
        .filter_map(|l| {
            let root = dir
                .ancestors()
                .take_while(|d| d.starts_with(folder))
                .find(|d| configured(l, d))?;
            Some((l, root.to_path_buf()))
        })
        .collect()
}

/// What a server gets when it asks for its settings (`workspace/configuration`). `Null` for
/// servers that use their own defaults.
pub fn settings(server: &Server, root: &Path) -> serde_json::Value {
    if server.id != "eslint" {
        return serde_json::Value::Null;
    }
    // The ESLint server has no defaults of its own and stops on a missing setting.
    let name = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    serde_json::json!({
        "validate": "on",
        "run": "onType",
        "format": false,
        "quiet": false,
        "useESLintClass": false,
        "onIgnoredFiles": "off",
        "rulesCustomizations": [],
        "problems": {"shortenToSingleLine": false},
        "nodePath": null,
        "workingDirectory": {"mode": "location"},
        "workspaceFolder": {"uri": super::convert::file_uri(root), "name": name},
        "experimental": {},
        "codeAction": {
            "disableRuleComment": {"enable": true, "location": "separateLine"},
            "showDocumentation": {"enable": false},
        },
        "codeActionOnSave": {"enable": false, "mode": "all"},
    })
}

/// 파일 이름으로 LSP languageId를 고른다. 모르는 파일은 None.
pub fn language_id(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "rs" => "rust",
        "ts" | "mts" | "cts" => "typescript",
        "tsx" => "typescriptreact",
        "js" | "mjs" | "cjs" => "javascript",
        "jsx" => "javascriptreact",
        "py" | "pyi" => "python",
        "go" => "go",
        "c" | "h" => "c",
        "cc" | "cpp" | "cxx" | "hh" | "hpp" | "hxx" => "cpp",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "php" => "php",
        "html" | "htm" => "html",
        "css" => "css",
        "scss" => "scss",
        "less" => "less",
        "json" => "json",
        "jsonc" => "jsonc",
        "yaml" | "yml" => "yaml",
        "sh" | "bash" | "zsh" => "shellscript",
        "toml" => "toml",
        _ => return None,
    })
}

pub fn for_language(language: &str) -> Option<&'static Server> {
    SERVERS.iter().find(|s| s.languages.contains(&language))
}

fn home() -> Option<PathBuf> {
    std::env::var_os("HOME").map(PathBuf::from)
}

static LOGIN_PATH: OnceLock<Vec<PathBuf>> = OnceLock::new();

/// Reads the login shell's PATH once in the background. An app started from the Dock gets a
/// short PATH, while servers often live where only shell startup files point (version managers).
pub fn warm() {
    if LOGIN_PATH.get().is_none() {
        std::thread::spawn(|| LOGIN_PATH.get_or_init(login_path));
    }
}

const PATH_MARK: &str = "__cozzle_path=";

fn login_path() -> Vec<PathBuf> {
    if cfg!(windows) {
        return Vec::new();
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let Ok(mut child) = crate::background::command(shell)
        .args(["-ilc", &format!("printf '\\n{PATH_MARK}%s\\n' \"$PATH\"")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };
    // Startup files can hang (prompts, network); give up after a few seconds.
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().ok().flatten().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Vec::new();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut out = String::new();
    if let Some(mut stdout) = child.stdout.take() {
        let _ = std::io::Read::read_to_string(&mut stdout, &mut out);
    }
    parse_login_path(&out)
}

/// The PATH line among whatever startup files printed.
fn parse_login_path(out: &str) -> Vec<PathBuf> {
    out.lines()
        .rev()
        .find_map(|l| l.strip_prefix(PATH_MARK))
        .map(|p| std::env::split_paths(p).filter(|d| d.is_absolute()).collect())
        .unwrap_or_default()
}

/// Version manager folders that hold globally installed node tools.
fn version_manager_dirs(home: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    // Newest node version first.
    if let Ok(read) = std::fs::read_dir(home.join(".nvm/versions/node")) {
        let mut versions: Vec<PathBuf> = read.flatten().map(|e| e.path()).collect();
        versions.sort_by_key(|p| std::cmp::Reverse(version_key(p)));
        dirs.extend(versions.into_iter().map(|v| v.join("bin")));
    }
    for sub in [
        ".local/share/fnm/aliases/default/bin",
        "Library/Application Support/fnm/aliases/default/bin",
        ".asdf/shims",
        ".local/share/mise/shims",
    ] {
        dirs.push(home.join(sub));
    }
    dirs
}

/// `v20.11.0` → (20, 11, 0).
fn version_key(path: &Path) -> Vec<u64> {
    path.file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .trim_start_matches('v')
        .split('.')
        .map(|p| p.parse().unwrap_or(0))
        .collect()
}

/// 서버를 찾을 폴더. 앱을 Dock에서 띄우면 PATH가 짧아서 로그인 셸 PATH와 흔한 설치 위치를 더한다.
pub fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(login) = LOGIN_PATH.get() {
        dirs.extend(login.iter().cloned());
    }
    if let Some(home) = home() {
        for sub in [
            ".cargo/bin",
            ".local/bin",
            "go/bin",
            ".npm-global/bin",
            ".bun/bin",
            ".volta/bin",
            ".deno/bin",
            "Library/pnpm",
        ] {
            dirs.push(home.join(sub));
        }
        dirs.extend(version_manager_dirs(&home));
    }
    for dir in [
        "/opt/homebrew/bin",
        "/opt/homebrew/opt/llvm/bin",
        "/usr/local/bin",
        "/usr/bin",
    ] {
        dirs.push(PathBuf::from(dir));
    }
    let mut seen = std::collections::HashSet::new();
    dirs.retain(|d| seen.insert(d.clone()));
    dirs
}

/// 설치 프로그램을 찾기 폴더의 절대 경로에서 찾는다. 상대 PATH 항목은 보지 않는다.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    search_dirs()
        .into_iter()
        .filter(|d| d.is_absolute())
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// 지금 쓸 수 있는 설치 방법: 설치 프로그램이 있는 첫 방법과 그 셸 명령 줄.
/// 하나도 없으면 첫 방법을 `Err`로 돌려 무엇이 필요한지 보인다.
pub fn install_plan(
    server: &'static Server,
) -> Option<Result<(&'static Install, String), &'static Install>> {
    let first = server.install.first()?;
    Some(
        server
            .install
            .iter()
            .find_map(|i| Some((i, command_line(&find_tool(i.tool)?, i.args))))
            .ok_or(first),
    )
}

/// 프로그램과 인자를 하나씩 작은따옴표로 감싸 셸 한 줄로 만든다.
fn command_line(program: &Path, args: &[&str]) -> String {
    let quote = |s: &str| format!("'{}'", s.replace('\'', r"'\''"));
    std::iter::once(quote(&program.to_string_lossy()))
        .chain(args.iter().map(|a| quote(a)))
        .collect::<Vec<_>>()
        .join(" ")
}

/// 실행 파일을 찾아도 되는 폴더. 워크스페이스 안 서버를 허용하지 않았으면 상대 경로와
/// 워크스페이스 안 폴더를 뺀다(저장소가 넣어 둔 `node`·서버가 대신 돌지 않게).
fn allowed_dirs(workspace: Option<&Path>, store: &Store) -> Vec<PathBuf> {
    let mut dirs = search_dirs();
    if !store.local_servers {
        dirs.retain(|d| d.is_absolute() && !workspace.is_some_and(|w| d.starts_with(w)));
    }
    dirs
}

/// 서버 프로세스에 줄 PATH. node로 도는 서버가 `node`를 찾게 한다. `find`와 같이 거른다.
pub fn path_env(workspace: Option<&Path>, store: &Store) -> String {
    std::env::join_paths(allowed_dirs(workspace, store))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// 사용자 설정이 준 경로. 절대 경로의 파일만 받는다.
fn user_override(server: &Server, store: &Store) -> Option<PathBuf> {
    let path = store.servers.get(server.id).map(PathBuf::from)?;
    (path.is_absolute() && path.is_file()).then_some(path)
}

/// A rustup proxy (`~/.cargo/bin/rust-analyzer` → `rustup`) exists even when the component is not
/// installed, and then fails on start. Asks rustup once per path.
fn usable(path: &Path) -> bool {
    static CHECKED: Mutex<Option<HashMap<PathBuf, bool>>> = Mutex::new(None);
    let Ok(real) = std::fs::canonicalize(path) else {
        return false;
    };
    let proxy = real.file_name().is_some_and(|n| n == "rustup")
        && path.file_name().is_some_and(|n| n != "rustup");
    if !proxy {
        return true;
    }
    let mut checked = CHECKED.lock().unwrap();
    *checked
        .get_or_insert_default()
        .entry(path.to_path_buf())
        .or_insert_with(|| {
            let name = path.file_name().unwrap_or_default();
            crate::background::command(&real)
                .arg("which")
                .arg(name)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .is_ok_and(|s| s.success())
        })
}

/// 쓸 실행 파일과 인자. 사용자 설정 → PATH와 흔한 위치 → (허용했으면) 워크스페이스 node_modules/.bin.
pub fn find(
    server: &Server,
    workspace: Option<&Path>,
    root: Option<&Path>,
    store: &Store,
) -> Option<(PathBuf, &'static [&'static str])> {
    find_all(server, workspace, root, store).into_iter().next()
}

/// Every usable command in the order to try: when one fails to initialize the next one starts.
///
/// `workspace` 안에 있는 폴더와 상대 경로 PATH 항목은 허용하지 않았으면 건너뛴다.
/// 허용했을 때도 node_modules/.bin은 서버 루트(`root`)에서 워크스페이스 폴더까지만 올라가며
/// 찾고, 워크스페이스 밖(홈·상위 폴더)은 보지 않는다.
pub fn find_all(
    server: &Server,
    workspace: Option<&Path>,
    root: Option<&Path>,
    store: &Store,
) -> Vec<(PathBuf, &'static [&'static str])> {
    if let Some(path) = user_override(server, store) {
        // 이름이 같은 후보의 인자를 쓴다. 모르면 첫 후보 인자.
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let args = server
            .commands
            .iter()
            .find(|(bin, _)| name.starts_with(bin))
            .unwrap_or(&server.commands[0])
            .1;
        return vec![(path, args)];
    }
    let dirs = allowed_dirs(workspace, store);
    let mut found: Vec<(PathBuf, &'static [&'static str])> = Vec::new();
    for (bin, args) in server.commands {
        if let Some(path) = dirs
            .iter()
            .map(|d| d.join(bin))
            .find(|p| p.is_file() && usable(p))
        {
            found.push((path, args));
        }
    }
    // A linter must match the project's own version and its plugins, so the project copy goes
    // first; a language server from the project is used only when none is installed globally.
    if is_linter(server) {
        let mut local = project_bins(server.commands, workspace, root, store);
        local.extend(found);
        return local;
    }
    if found.is_empty() {
        found = project_bins(server.commands, workspace, root, store);
    }
    found
}

/// Commands found in the nearest `node_modules/.bin`, from `root` up to `workspace` and never
/// above it. Nothing unless the user allowed workspace binaries.
pub(super) fn project_bins<A: Copy>(
    commands: &[(&str, A)],
    workspace: Option<&Path>,
    root: Option<&Path>,
    store: &Store,
) -> Vec<(PathBuf, A)> {
    let Some(workspace) = workspace.filter(|_| store.local_servers) else {
        return Vec::new();
    };
    let start = root
        .filter(|r| r.starts_with(workspace))
        .unwrap_or(workspace);
    for dir in start.ancestors().take_while(|d| d.starts_with(workspace)) {
        let found: Vec<(PathBuf, A)> = commands
            .iter()
            .map(|(bin, args)| (dir.join("node_modules/.bin").join(bin), *args))
            .filter(|(path, _)| path.is_file())
            .collect();
        if !found.is_empty() {
            return found;
        }
    }
    Vec::new()
}

/// `program` from the folders servers may come from (`allowed_dirs`), for the formatters.
pub(super) fn find_program(program: &str, workspace: Option<&Path>, store: &Store) -> Option<PathBuf> {
    allowed_dirs(workspace, store)
        .into_iter()
        .filter(|d| d.is_absolute())
        .map(|d| d.join(program))
        .find(|p| p.is_file() && usable(p))
}

/// Whether `dir` holds the config of the linter `id` (the formatters share Biome's and Ruff's).
pub(super) fn linter_configured(id: &str, dir: &Path) -> bool {
    LINTERS.iter().find(|l| l.id == id).is_some_and(|l| configured(l, dir))
}

/// 파일에서 가장 가까운 루트 표시 파일의 폴더, 없으면 .git 폴더, 그것도 없으면 파일의 폴더.
pub fn root_for(server: &Server, file: &Path) -> PathBuf {
    let dir = file.parent().unwrap_or(file);
    let found = |names: &[&str]| {
        dir.ancestors()
            .find(|d| names.iter().any(|m| d.join(m).exists()))
            .map(Path::to_path_buf)
    };
    found(server.markers)
        .or_else(|| found(&[".git"]))
        .unwrap_or_else(|| dir.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_files_to_servers() {
        let server = |p: &str| {
            language_id(Path::new(p))
                .and_then(for_language)
                .map(|s| s.id)
        };
        assert_eq!(server("a/main.rs"), Some("rust"));
        assert_eq!(server("App.TSX"), Some("typescript"));
        assert_eq!(server("x.jsx"), Some("typescript"));
        assert_eq!(server("x.hpp"), Some("c"));
        assert_eq!(server("x.toml"), None);
        assert_eq!(server("README"), None);
    }

    #[test]
    fn install_commands_are_quoted_argv() {
        // 표의 인자는 셸이 따로 읽는 글자가 없는 낱말뿐이다.
        for server in all() {
            assert!(!server.install.is_empty(), "{}", server.id);
            for install in server.install {
                for word in std::iter::once(&install.tool).chain(install.args) {
                    assert!(
                        word.chars()
                            .all(|c| c.is_ascii_alphanumeric() || "-_.@/".contains(c)),
                        "{word}"
                    );
                }
                assert!(install.help.starts_with("https://"));
            }
        }
        assert_eq!(
            command_line(Path::new("/a b/npm"), &["install", "-g", "x'; rm -rf ~"]),
            r"'/a b/npm' 'install' '-g' 'x'\''; rm -rf ~'"
        );
    }

    #[test]
    fn workspace_binaries_need_opt_in() {
        let base = std::env::temp_dir().join(format!("cozzle-lsp-local-{}", std::process::id()));
        let place = |dir: &Path| {
            let bin = dir.join("node_modules/.bin");
            std::fs::create_dir_all(&bin).unwrap();
            std::fs::write(bin.join("yaml-language-server"), "").unwrap();
            bin.join("yaml-language-server")
        };
        // 워크스페이스 바깥(상위 폴더)에 둔 서버.
        let bin = place(&base);
        let workspace = base.join("ws");
        let root = workspace.join("pkg");
        std::fs::create_dir_all(&root).unwrap();
        let yaml = for_language("yaml").unwrap();
        let mut store = Store::default();
        // 전역 설치가 없는 서버라 기본으로는 찾지 못해야 한다.
        if find(yaml, Some(&workspace), Some(&root), &store).is_none() {
            store.local_servers = true;
            // 허용해도 워크스페이스 위로는 올라가지 않는다.
            assert_eq!(find(yaml, Some(&workspace), Some(&root), &store), None);
            // 워크스페이스 안(서버 루트에서 워크스페이스까지)은 찾는다.
            let inside = place(&workspace);
            assert_eq!(
                find(yaml, Some(&workspace), Some(&root), &store).map(|(p, _)| p),
                Some(inside)
            );
            let nearer = place(&root);
            assert_eq!(
                find(yaml, Some(&workspace), Some(&root), &store).map(|(p, _)| p),
                Some(nearer)
            );
            // 서버 루트가 워크스페이스 밖이면 워크스페이스에서 시작한다.
            assert_eq!(
                find(yaml, Some(&workspace), Some(&base), &store).map(|(p, _)| p),
                Some(workspace.join("node_modules/.bin/yaml-language-server"))
            );
        }
        // 사용자 설정의 절대 경로는 허용 없이도 쓴다.
        let store = Store {
            servers: [("yaml".to_owned(), bin.display().to_string())].into(),
            ..Store::default()
        };
        assert!(find(yaml, None, None, &store).is_some());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn child_path_drops_workspace_dirs_unless_allowed() {
        // 찾기 폴더 하나를 워크스페이스로 본다.
        let Some(dir) = search_dirs().into_iter().find(|d| d.is_absolute()) else {
            return;
        };
        let split = |s: String| std::env::split_paths(&s).collect::<Vec<_>>();
        let mut store = Store::default();
        let path = split(path_env(Some(&dir), &store));
        assert!(!path.iter().any(|p| p.starts_with(&dir)));
        assert!(path.iter().all(|p| p.is_absolute()));
        store.local_servers = true;
        assert!(split(path_env(Some(&dir), &store)).contains(&dir));
    }

    // The login shell PATH is a Unix idea: `:`-separated, with `/`-rooted folders.
    #[cfg(unix)]
    #[test]
    fn login_path_ignores_startup_noise() {
        let out = "welcome!\n__cozzle_path=/opt/x/bin:relative:/usr/bin\nbye\n";
        assert_eq!(
            parse_login_path(out),
            vec![PathBuf::from("/opt/x/bin"), PathBuf::from("/usr/bin")]
        );
        assert!(parse_login_path("no marker").is_empty());
    }

    #[test]
    fn finds_node_versions_newest_first() {
        let home = std::env::temp_dir().join(format!("cozzle-lsp-home-{}", std::process::id()));
        for v in ["v9.0.0", "v20.11.0", "v18.2.1"] {
            std::fs::create_dir_all(home.join(".nvm/versions/node").join(v).join("bin")).unwrap();
        }
        let dirs = version_manager_dirs(&home);
        let node = |v: &str| home.join(".nvm/versions/node").join(v).join("bin");
        assert_eq!(dirs[..3], [node("v20.11.0"), node("v18.2.1"), node("v9.0.0")]);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn linters_run_only_with_their_project_config() {
        let base = std::env::temp_dir().join(format!("cozzle-lsp-linters-{}", std::process::id()));
        let ws = base.join("ws");
        std::fs::create_dir_all(ws.join("web/src")).unwrap();
        let ids = |file: &str| {
            linters_for(&ws.join(file), &ws)
                .into_iter()
                .map(|(l, root)| (l.id, root))
                .collect::<Vec<_>>()
        };
        // A config above the workspace is not read.
        std::fs::write(base.join("biome.json"), "{}").unwrap();
        std::fs::write(ws.join("package.json"), r#"{"name": "x"}"#).unwrap();
        std::fs::write(ws.join("pyproject.toml"), "[project]\nname = \"x\"\n").unwrap();
        assert!(ids("web/src/a.ts").is_empty());
        assert!(ids("a.py").is_empty());
        // The nearest config sets the root; a package.json counts with its eslintConfig key.
        std::fs::write(ws.join("web/eslint.config.mjs"), "").unwrap();
        std::fs::write(ws.join("biome.jsonc"), "{}").unwrap();
        assert_eq!(
            ids("web/src/a.ts"),
            [("eslint", ws.join("web")), ("biome", ws.clone())]
        );
        std::fs::write(ws.join("package.json"), r#"{"eslintConfig": {}}"#).unwrap();
        assert_eq!(ids("b.js")[0], ("eslint", ws.clone()));
        // Biome also checks JSON and CSS; ESLint does not.
        assert_eq!(ids("x.css"), [("biome", ws.clone())]);
        std::fs::write(ws.join("pyproject.toml"), "[tool.ruff.lint]\nselect = [\"E\"]\n").unwrap();
        assert_eq!(ids("a.py"), [("ruff", ws.clone())]);
        // Linters never take the main server's place.
        assert_eq!(for_language("python").map(|s| s.id), Some("python"));
        assert_eq!(for_language("css").map(|s| s.id), Some("css"));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn linters_prefer_the_project_copy_when_allowed() {
        let base = std::env::temp_dir().join(format!("cozzle-lsp-biome-{}", std::process::id()));
        let bin = base.join("node_modules/.bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("biome"), "").unwrap();
        let biome = LINTERS.iter().find(|l| l.id == "biome").unwrap();
        let mut store = Store::default();
        let local = bin.join("biome");
        assert!(!find_all(biome, Some(&base), Some(&base), &store).iter().any(|(p, _)| *p == local));
        store.local_servers = true;
        let found = find_all(biome, Some(&base), Some(&base), &store);
        assert_eq!(found[0], (local, &["lsp-proxy"][..]));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn only_eslint_gets_settings() {
        let root = Path::new("/w/app");
        let eslint = LINTERS.iter().find(|l| l.id == "eslint").unwrap();
        let settings = settings(eslint, root);
        assert_eq!(settings["validate"], "on");
        assert_eq!(settings["workspaceFolder"]["name"], "app");
        assert!(super::settings(for_language("rust").unwrap(), root).is_null());
    }

    #[test]
    fn typescript_falls_back_to_tsc_lsp() {
        let ts = for_language("typescript").unwrap();
        assert_eq!(ts.commands[0].0, "typescript-language-server");
        assert_eq!(ts.commands[1], ("tsc", &["--lsp", "--stdio"][..]));
    }

    #[test]
    fn root_prefers_marker_then_git() {
        let base = std::env::temp_dir().join(format!("cozzle-lsp-root-{}", std::process::id()));
        let file = base.join("crate/src/main.rs");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::create_dir_all(base.join(".git")).unwrap();
        let rust = for_language("rust").unwrap();
        assert_eq!(root_for(rust, &file), base);
        std::fs::write(base.join("crate/Cargo.toml"), "").unwrap();
        assert_eq!(root_for(rust, &file), base.join("crate"));
        std::fs::remove_dir_all(&base).unwrap();
    }
}
