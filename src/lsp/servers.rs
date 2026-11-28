//! 언어별 서버 표와 실행 파일 찾기.
//!
//! 실행 파일 경로는 사용자 설정(`~/.config/cozzle/language.json`의 `servers`)으로만
//! 바꿀 수 있다. 워크스페이스 안 실행 파일(node_modules/.bin, PATH에 든 프로젝트
//! 폴더)은 사용자가 따로 허용했을 때만 쓴다. 남이 만든 저장소를 열기만 해도
//! 그 저장소의 프로그램이 도는 일을 막으려는 것이다.

use std::path::{Path, PathBuf};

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
    pub install: &'static str,
}

const STDIO: &[&str] = &["--stdio"];

pub const SERVERS: &[Server] = &[
    Server {
        id: "rust",
        label: "Rust",
        commands: &[("rust-analyzer", &[])],
        languages: &["rust"],
        markers: &["Cargo.toml"],
        install: "rustup component add rust-analyzer",
    },
    Server {
        id: "typescript",
        label: "TypeScript·JavaScript",
        commands: &[("typescript-language-server", STDIO)],
        languages: &[
            "typescript",
            "typescriptreact",
            "javascript",
            "javascriptreact",
        ],
        markers: &["tsconfig.json", "jsconfig.json", "package.json"],
        install: "npm i -g typescript typescript-language-server",
    },
    Server {
        id: "python",
        label: "Python",
        commands: &[("pyright-langserver", STDIO), ("pylsp", &[])],
        languages: &["python"],
        markers: &["pyproject.toml", "setup.py", "requirements.txt"],
        install: "npm i -g pyright  또는  pip install python-lsp-server",
    },
    Server {
        id: "go",
        label: "Go",
        commands: &[("gopls", &[])],
        languages: &["go"],
        markers: &["go.mod", "go.work"],
        install: "go install golang.org/x/tools/gopls@latest",
    },
    Server {
        id: "c",
        label: "C·C++",
        commands: &[("clangd", &[])],
        languages: &["c", "cpp"],
        markers: &["compile_commands.json", "CMakeLists.txt", ".clangd"],
        install: "xcode-select --install  또는  brew install llvm",
    },
    Server {
        id: "java",
        label: "Java",
        commands: &[("jdtls", &[])],
        languages: &["java"],
        markers: &["pom.xml", "build.gradle", "build.gradle.kts"],
        install: "brew install jdtls",
    },
    Server {
        id: "kotlin",
        label: "Kotlin",
        commands: &[("kotlin-language-server", &[])],
        languages: &["kotlin"],
        markers: &["settings.gradle.kts", "build.gradle.kts", "settings.gradle"],
        install: "brew install kotlin-language-server",
    },
    Server {
        id: "php",
        label: "PHP",
        commands: &[("intelephense", STDIO)],
        languages: &["php"],
        markers: &["composer.json"],
        install: "npm i -g intelephense",
    },
    Server {
        id: "html",
        label: "HTML",
        commands: &[("vscode-html-language-server", STDIO)],
        languages: &["html"],
        markers: &["package.json"],
        install: "npm i -g vscode-langservers-extracted",
    },
    Server {
        id: "css",
        label: "CSS",
        commands: &[("vscode-css-language-server", STDIO)],
        languages: &["css", "scss", "less"],
        markers: &["package.json"],
        install: "npm i -g vscode-langservers-extracted",
    },
    Server {
        id: "json",
        label: "JSON",
        commands: &[("vscode-json-language-server", STDIO)],
        languages: &["json", "jsonc"],
        markers: &["package.json"],
        install: "npm i -g vscode-langservers-extracted",
    },
    Server {
        id: "yaml",
        label: "YAML",
        commands: &[("yaml-language-server", STDIO)],
        languages: &["yaml"],
        markers: &[],
        install: "npm i -g yaml-language-server",
    },
    Server {
        id: "bash",
        label: "Bash",
        commands: &[("bash-language-server", &["start"])],
        languages: &["shellscript"],
        markers: &[],
        install: "npm i -g bash-language-server",
    },
];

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

/// 서버를 찾을 폴더. 앱을 Dock에서 띄우면 PATH가 짧아서 흔한 설치 위치를 더한다.
pub fn search_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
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

/// 쓸 실행 파일과 인자. 사용자 설정 → PATH와 흔한 위치 → (허용했으면) 워크스페이스 node_modules/.bin.
///
/// `workspace` 안에 있는 폴더와 상대 경로 PATH 항목은 허용하지 않았으면 건너뛴다.
/// 허용했을 때도 node_modules/.bin은 서버 루트(`root`)에서 워크스페이스 폴더까지만 올라가며
/// 찾고, 워크스페이스 밖(홈·상위 폴더)은 보지 않는다.
pub fn find(
    server: &Server,
    workspace: Option<&Path>,
    root: Option<&Path>,
    store: &Store,
) -> Option<(PathBuf, &'static [&'static str])> {
    if let Some(path) = user_override(server, store) {
        // 이름이 같은 후보의 인자를 쓴다. 모르면 첫 후보 인자.
        let name = path.file_name()?.to_string_lossy().into_owned();
        let args = server
            .commands
            .iter()
            .find(|(bin, _)| name.starts_with(bin))
            .unwrap_or(&server.commands[0])
            .1;
        return Some((path, args));
    }
    let dirs = allowed_dirs(workspace, store);
    for (bin, args) in server.commands {
        if let Some(path) = dirs.iter().map(|d| d.join(bin)).find(|p| p.is_file()) {
            return Some((path, args));
        }
    }
    let workspace = workspace.filter(|_| store.local_servers)?;
    let start = root
        .filter(|r| r.starts_with(workspace))
        .unwrap_or(workspace);
    // 전역 설치가 없을 때만 프로젝트에 설치된 서버를 쓴다.
    for dir in start.ancestors().take_while(|d| d.starts_with(workspace)) {
        for (bin, args) in server.commands {
            let path = dir.join("node_modules/.bin").join(bin);
            if path.is_file() {
                return Some((path, args));
            }
        }
    }
    None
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
