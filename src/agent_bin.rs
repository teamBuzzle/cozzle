//! `claude`·`codex` 실행 파일 찾기. 앱과 `cozzle` 명령이 함께 쓴다.
//!
//! PATH에서 먼저 찾고, 없으면 설치 프로그램이 흔히 두는 자리를 본다.
//! 예: Codex는 데스크톱 앱 번들 안에만 있고 PATH에는 없을 수 있다.

use std::path::{Path, PathBuf};

/// PATH 또는 알려진 자리에서 찾은 실행 파일. 못 찾으면 None.
pub fn find(name: &str) -> Option<PathBuf> {
    on_path(name).or_else(|| known(name))
}

/// PATH에 있는 실행 파일.
pub fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|path| executable(path))
}

/// PATH 밖의 알려진 자리에서 찾은 실행 파일.
pub fn known(name: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    candidates(name, &home).into_iter().find(|p| executable(p))
}

fn candidates(name: &str, home: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    match name {
        "claude" => {
            out.push(home.join(".local/bin/claude"));
            // 네이티브 설치본은 버전마다 실행 파일 하나다. 가장 높은 버전을 쓴다.
            out.extend(latest_version(&home.join(".local/share/claude/versions")));
            out.push(home.join(".claude/local/claude"));
        }
        "codex" => {
            let codex_home = std::env::var_os("CODEX_HOME")
                .filter(|d| !d.is_empty())
                .map_or_else(|| home.join(".codex"), PathBuf::from);
            for apps in [PathBuf::from("/Applications"), home.join("Applications")] {
                out.push(apps.join("ChatGPT.app/Contents/Resources/codex-cli/bin/codex"));
            }
            out.push(codex_home.join("bin/codex"));
            out.push(home.join(".local/bin/codex"));
        }
        _ => {}
    }
    for dir in [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/home/linuxbrew/.linuxbrew/bin",
    ] {
        out.push(Path::new(dir).join(name));
    }
    for dir in [".volta/bin", ".npm-global/bin", ".bun/bin", "bin"] {
        out.push(home.join(dir).join(name));
    }
    out
}

/// `versions/<점으로 나눈 숫자>` 가운데 가장 높은 것.
fn latest_version(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let parts: Option<Vec<u64>> = name.split('.').map(|p| p.parse().ok()).collect();
            Some((parts?, entry.path()))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, path)| path)
}

fn executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_highest_native_version() {
        let dir = std::env::temp_dir().join(format!("cozzle-agent-bin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for v in ["2.1.9", "2.1.332", "2.1.40", "latest.tmp"] {
            std::fs::create_dir_all(dir.join(v)).unwrap();
        }
        assert_eq!(latest_version(&dir), Some(dir.join("2.1.332")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn only_executable_files_count() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("cozzle-agent-exec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("folder")).unwrap();
        let file = dir.join("tool");
        std::fs::write(&file, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!executable(&file));
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(executable(&file));
        assert!(!executable(&dir.join("folder")));
        assert!(!executable(&dir.join("missing")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn other_tools_are_looked_for_in_common_folders_only() {
        let list = candidates("glab", Path::new("/h"));
        assert!(list.contains(&PathBuf::from("/opt/homebrew/bin/glab")));
        assert!(list.contains(&PathBuf::from("/h/.bun/bin/glab")));
        // The agent-specific places are only for those agents.
        let codex = candidates("codex", Path::new("/h"));
        assert!(!list.contains(&codex[0]));
    }

    #[test]
    fn knows_desktop_app_codex() {
        let list = candidates("codex", Path::new("/h"));
        assert!(list.contains(&PathBuf::from(
            "/Applications/ChatGPT.app/Contents/Resources/codex-cli/bin/codex"
        )));
        assert!(
            candidates("claude", Path::new("/h")).contains(&PathBuf::from("/h/.local/bin/claude"))
        );
    }
}
