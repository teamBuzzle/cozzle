//! 파일 종류와 터미널에서 도는 프로그램에 맞는 아이콘과 색.

/// (아이콘 이름, 색). 색은 각 언어·도구가 흔히 쓰는 색이다.
pub type Icon = (&'static str, u32);

const FOLDER: u32 = 0x6174FB;
const PLAIN: u32 = 0x8E8E93;

pub fn folder(name: &str, open: bool) -> Icon {
    let icon = match name {
        ".git" => "folder-git",
        ".github" | ".gitlab" => "folder-git-2",
        "node_modules" | "vendor" | ".pnpm-store" => "package",
        "src" | "lib" | "app" | "packages" => "folder-code",
        "test" | "tests" | "__tests__" | "e2e" | "spec" | "specs" => "test-tube",
        "docs" | "doc" => "book",
        "public" | "assets" | "static" | "images" | "img" => "images",
        "dist" | "build" | "out" | "target" | ".next" | "coverage" => "folder-output",
        "scripts" | "bin" => "folder-cog",
        ".vscode" | ".idea" | ".config" | "config" => "folder-cog",
        _ if open => "folder-open",
        _ => "folder",
    };
    (icon, FOLDER)
}

pub fn file(name: &str) -> Icon {
    let lower = name.to_ascii_lowercase();
    if lower.contains(".test.") || lower.contains(".spec.") {
        return ("test-tube", 0x4CAF50);
    }
    match lower.as_str() {
        "dockerfile" | "docker-compose.yml" | "docker-compose.yaml" | "compose.yaml" => {
            return ("container", 0x2496ED);
        }
        "license" | "license.md" | "licence" => return ("key", 0xD4AF37),
        ".gitignore" | ".gitattributes" | ".gitmodules" => return ("git-branch", 0xF14E32),
        "package.json" => return ("package", 0xCB3837),
        "cargo.toml" | "cargo.lock" => return ("package", 0xDEA584),
        _ => {}
    }
    if lower.ends_with(".lock") || lower.ends_with("-lock.json") || lower.ends_with("lock.yaml") {
        return ("lock", PLAIN);
    }
    if lower.starts_with(".env") {
        return ("key", 0xECD53F);
    }
    let ext = lower.rsplit_once('.').map_or("", |(_, e)| e);
    match ext {
        "rs" => ("file-code", 0xDEA584),
        "ts" | "mts" | "cts" => ("file-code", 0x3178C6),
        "tsx" | "jsx" => ("file-code", 0x61DAFB),
        "js" | "mjs" | "cjs" => ("file-code", 0xF7DF1E),
        "py" => ("file-code", 0x3572A5),
        "go" => ("file-code", 0x00ADD8),
        "java" | "kt" | "swift" | "c" | "h" | "cpp" | "hpp" | "cs" | "rb" | "php" | "zig" => {
            ("file-code", 0xB07219)
        }
        "vue" | "svelte" | "astro" => ("file-code", 0x41B883),
        "html" | "htm" | "xml" => ("code-xml", 0xE34C26),
        "css" | "scss" | "sass" | "less" => ("palette", 0x42A5F5),
        "json" | "jsonc" | "json5" => ("file-braces", 0xCBCB41),
        "md" | "mdx" | "txt" | "rst" => ("file-text", 0x519ABA),
        "toml" | "yaml" | "yml" | "ini" | "conf" | "cfg" | "editorconfig" => ("file-cog", 0x6D8086),
        "sh" | "zsh" | "bash" | "fish" | "ps1" => ("file-terminal", 0x89E051),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "ico" | "avif" | "bmp" => {
            ("file-image", 0xA074C4)
        }
        "mp4" | "mov" | "webm" | "mkv" => ("file-video-camera", 0xFD971F),
        "mp3" | "wav" | "ogg" | "flac" | "m4a" => ("file-music", 0xFD971F),
        "zip" | "tar" | "gz" | "tgz" | "7z" | "rar" | "dmg" => ("file-archive", 0xAFB42B),
        "pdf" => ("file-text", 0xE53935),
        "sql" | "db" | "sqlite" | "prisma" => ("database", 0xE38C00),
        "csv" | "xlsx" | "xls" => ("file-spreadsheet", 0x21A366),
        "woff" | "woff2" | "ttf" | "otf" => ("file-type", PLAIN),
        _ if lower.starts_with('.') && lower.ends_with("rc") => ("file-cog", 0x6D8086),
        _ => ("file", PLAIN),
    }
}

/// 터미널 앞에서 도는 프로그램의 아이콘. 셸이면 None(기본 터미널 아이콘).
// 탭 아이콘 작업이 쓴다. 그 전까지는 테스트에서만 부른다.
#[allow(dead_code)]
pub fn program(name: &str) -> Option<Icon> {
    let name = name.rsplit('/').next().unwrap_or(name).to_ascii_lowercase();
    Some(match name.as_str() {
        "claude" => ("sparkles", 0xD97757),
        "codex" => ("bot", 0x10A37F),
        "vim" | "nvim" | "vi" | "nano" | "hx" | "helix" | "emacs" | "micro" => {
            ("file-pen", 0x57A143)
        }
        "node" | "npm" | "pnpm" | "yarn" | "npx" | "bun" | "bunx" | "deno" | "tsx" => {
            ("package", 0x83CD29)
        }
        "python" | "python3" | "ipython" | "uv" | "pip" | "pip3" => ("code", 0x3572A5),
        "cargo" | "rustc" => ("package", 0xDEA584),
        "go" => ("code", 0x00ADD8),
        "git" | "lazygit" | "tig" | "gh" => ("git-branch", 0xF14E32),
        "ssh" | "mosh" => ("server", 0x6174FB),
        "docker" | "podman" | "kubectl" | "k9s" => ("container", 0x2496ED),
        "htop" | "top" | "btop" => ("cpu", 0xFF9F0A),
        "less" | "man" | "more" | "bat" => ("book-open", 0x8E8E93),
        "psql" | "mysql" | "sqlite3" | "redis-cli" | "mongosh" => ("database", 0xE38C00),
        "make" | "just" | "cmake" => ("hammer", 0xFF9F0A),
        "zsh" | "bash" | "fish" | "sh" | "login" | "nu" => return None,
        _ => ("terminal", 0x8E8E93),
    })
}

/// 숨김 파일(점으로 시작)인지. 흐리게 그린다.
pub fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_icons() {
        assert_eq!(file("main.rs").0, "file-code");
        assert_eq!(file("App.test.tsx").0, "test-tube");
        assert_eq!(file("pnpm-lock.yaml").0, "lock");
        assert_eq!(file(".env.local").0, "key");
        assert_eq!(folder("node_modules", false).0, "package");
        assert_eq!(program("/Users/x/.local/bin/claude").unwrap().0, "sparkles");
        assert!(program("zsh").is_none());
        assert!(is_hidden(".github") && !is_hidden("src"));
    }
}
