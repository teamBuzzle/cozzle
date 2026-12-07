//! 사용자의 Ghostty 설정을 읽어 터미널 겉모습에 쓴다. 읽기만 한다.
//!
//! 자리는 Ghostty가 읽는 순서대로 `$XDG_CONFIG_HOME/ghostty/`(기본 `~/.config/ghostty/`), 그다음
//! `~/Library/Application Support/com.mitchellh.ghostty/`의 `config.ghostty`·`config`다. 뒤에 읽은 값이 앞선다.
//! `config-file`로 붙인 파일은 그 파일을 다 읽은 뒤 읽는다(`?경로`는 없어도 된다). 같은 파일을 두 번 읽지 않고,
//! 깊이는 `MAX_DEPTH`까지, 홈 폴더와 Ghostty 앱 묶음 밖의 파일은 읽지 않는다.
//! 겉모습 키만 쓰고 나머지(`command`, `keybind`, `shell-integration` 등)는 읽고 버린다. 아무것도 실행하지 않는다.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use gpui_cn::terminal::TerminalColors;

const MAX_DEPTH: usize = 10;
/// 설정 파일 하나의 최대 크기. 이보다 크면 읽지 않는다.
const MAX_BYTES: u64 = 1 << 20;
const COLOR_KEYS: &[&str] = &[
    "palette",
    "background",
    "foreground",
    "cursor-color",
    "selection-background",
    "selection-foreground",
];

/// 읽을 자리. 테스트는 임시 폴더로 만든다.
#[derive(Clone, Debug)]
pub struct Env {
    pub home: PathBuf,
    /// `$XDG_CONFIG_HOME`. 없으면 `~/.config`.
    pub xdg: Option<PathBuf>,
    /// Ghostty 앱 묶음의 `Contents/Resources/ghostty` 폴더들(테마가 있는 곳).
    pub resources: Vec<PathBuf>,
    /// 앱이 어두운 모양인지. `theme = light:X,dark:Y`에서 고를 때 쓴다.
    pub dark: bool,
}

impl Env {
    /// 이 컴퓨터의 자리.
    pub fn system(dark: bool) -> Option<Self> {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let xdg = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute());
        let resources = [
            PathBuf::from("/Applications/Ghostty.app"),
            home.join("Applications/Ghostty.app"),
        ]
        .into_iter()
        .map(|app| app.join("Contents/Resources/ghostty"))
        .filter(|dir| dir.is_dir())
        .collect();
        Some(Self {
            home,
            xdg,
            resources,
            dark,
        })
    }

    fn config_dir(&self) -> PathBuf {
        self.xdg
            .clone()
            .unwrap_or_else(|| self.home.join(".config"))
            .join("ghostty")
    }

    /// Ghostty가 읽는 순서의 기본 설정 파일 자리.
    fn defaults(&self) -> Vec<PathBuf> {
        let app = self
            .home
            .join("Library/Application Support/com.mitchellh.ghostty");
        [self.config_dir(), app]
            .into_iter()
            .flat_map(|dir| [dir.join("config.ghostty"), dir.join("config")])
            .collect()
    }

    /// 읽어도 되는 파일인지. 링크를 따라간 실제 자리가 홈 폴더나 Ghostty 앱 묶음 안이어야 한다.
    fn allowed(&self, path: &Path) -> Option<PathBuf> {
        let real = dunce::canonicalize(path).ok()?;
        let inside = std::iter::once(&self.home)
            .chain(&self.resources)
            .filter_map(|root| dunce::canonicalize(root).ok())
            .any(|root| real.starts_with(root));
        (inside && real.is_file()).then_some(real)
    }

    fn read(&self, path: &Path) -> Option<String> {
        let real = self.allowed(path)?;
        if fs::metadata(&real).ok()?.len() > MAX_BYTES {
            return None;
        }
        fs::read_to_string(real).ok()
    }
}

/// `adjust-cell-height`: `20%`는 비율, `2`는 점.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CellHeight {
    Fraction(f32),
    Points(f32),
}

/// Ghostty 설정에서 Cozzle이 쓰는 값. 없는 키는 `None`.
#[derive(Clone, Debug, PartialEq)]
pub struct Ghostty {
    /// 읽은 설정 파일(포함한 파일까지). 첫 항목을 화면에 보인다.
    pub files: Vec<PathBuf>,
    /// `font-family` 목록. 첫 글꼴이 본 글꼴, 나머지는 글자가 없을 때 쓸 글꼴.
    pub fonts: Vec<String>,
    /// 설치되지 않아 버린 첫 글꼴. 앱이 채운다.
    pub missing_font: Option<String>,
    pub font_size: Option<f32>,
    /// 지금 모양(밝음·어두움)에 고른 테마 이름.
    pub theme: Option<String>,
    /// 테마 위에 설정의 색 키를 덮은 색. 테마도 색 키도 없으면 `None`.
    pub colors: Option<TerminalColors>,
    /// `settings::CURSORS`의 저장 값.
    pub cursor: Option<&'static str>,
    pub cursor_blink: Option<bool>,
    pub copy_on_select: Option<bool>,
    pub padding: Option<f32>,
    pub padding_balance: Option<bool>,
    pub cell_height: Option<CellHeight>,
    /// 밝음·어두움에 따라 테마가 바뀌는지.
    pub follows_appearance: bool,
    /// 다시 읽을지 볼 파일과 고친 때. 없는 기본 자리도 들어 있어 새로 생기면 안다.
    stamps: Vec<(PathBuf, Option<SystemTime>)>,
}

fn stamp(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// `key = value` 줄을 읽는다. `#`로 시작하는 줄은 주석이다(값 안의 `#`는 색이라 지우지 않는다).
/// 따옴표로 감싼 값은 따옴표를 벗긴다.
pub fn parse(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                return None;
            }
            let (key, value) = line.split_once('=')?;
            let value = value.trim();
            let value = value
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(value);
            Some((key.trim().to_owned(), value.to_owned()))
        })
        .collect()
}

/// 파일 하나와 그 파일이 붙인 파일들을 차례로 읽어 `out`에 줄을 더한다.
fn read_tree(
    env: &Env,
    path: &Path,
    depth: usize,
    seen: &mut HashSet<PathBuf>,
    files: &mut Vec<PathBuf>,
    stamps: &mut Vec<(PathBuf, Option<SystemTime>)>,
    out: &mut Vec<(String, String)>,
) {
    if depth > MAX_DEPTH {
        return;
    }
    let Some(real) = env.allowed(path) else {
        return;
    };
    if !seen.insert(real.clone()) {
        return;
    }
    let Some(text) = env.read(&real) else {
        return;
    };
    files.push(path.to_owned());
    if depth > 0 {
        stamps.push((path.to_owned(), stamp(path)));
    }
    let base = real.parent().map(Path::to_owned).unwrap_or_default();
    let mut includes = Vec::new();
    for (key, value) in parse(&text) {
        if key == "config-file" {
            let value = value.strip_prefix('?').unwrap_or(&value);
            if !value.is_empty() {
                includes.push(expand(env, &base, value));
            }
        } else {
            out.push((key, value));
        }
    }
    for include in includes {
        read_tree(env, &include, depth + 1, seen, files, stamps, out);
    }
}

/// `~/`는 홈 폴더, 상대 경로는 그 설정 파일이 있는 폴더 기준.
fn expand(env: &Env, base: &Path, value: &str) -> PathBuf {
    match value.strip_prefix("~/") {
        Some(rest) => env.home.join(rest),
        None => base.join(value),
    }
}

/// `light:A,dark:B`에서 지금 모양의 이름을 고른다. 접두어가 없으면 둘 다 그 이름.
fn pick_theme(value: &str, dark: bool) -> Option<String> {
    let mut chosen = None;
    for part in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        match part.split_once(':') {
            Some(("light", name)) if !dark => chosen = Some(name.trim()),
            Some(("dark", name)) if dark => chosen = Some(name.trim()),
            Some(("light" | "dark", _)) => {}
            _ => chosen = chosen.or(Some(part)),
        }
    }
    chosen.filter(|n| !n.is_empty()).map(str::to_owned)
}

/// 테마 파일 자리: 경로면 그대로, 이름이면 사용자 테마 폴더, 그다음 앱 묶음의 테마 폴더.
fn theme_file(env: &Env, name: &str) -> Option<PathBuf> {
    if name.starts_with('/') || name.starts_with("~/") {
        return env.allowed(&expand(env, &env.home, name));
    }
    if name.contains('/') || name.contains("..") {
        return None;
    }
    std::iter::once(env.config_dir())
        .chain(env.resources.iter().cloned())
        .map(|dir| dir.join("themes").join(name))
        .find_map(|path| env.allowed(&path))
}

/// 읽을 수 있는 색 줄만 남긴다. 한 줄이 틀려도 나머지는 쓴다.
fn color_lines(lines: impl IntoIterator<Item = (String, String)>) -> Vec<String> {
    lines
        .into_iter()
        .filter(|(key, value)| COLOR_KEYS.contains(&key.as_str()) && !value.is_empty())
        .map(|(key, value)| format!("{key} = {value}"))
        .filter(|line| TerminalColors::from_ghostty_theme(line).is_ok())
        .collect()
}

fn first_number(value: &str) -> Option<f32> {
    value.split(',').next()?.trim().parse().ok()
}

fn flag(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

impl Ghostty {
    /// 설정 파일을 읽는다. 기본 자리에 파일이 하나도 없으면 `None`.
    pub fn load(env: &Env) -> Option<Self> {
        let defaults = env.defaults();
        let mut stamps: Vec<_> = defaults.iter().map(|p| (p.clone(), stamp(p))).collect();
        let (mut seen, mut files, mut lines) = (HashSet::new(), Vec::new(), Vec::new());
        for path in &defaults {
            read_tree(env, path, 0, &mut seen, &mut files, &mut stamps, &mut lines);
        }
        if files.is_empty() {
            return None;
        }
        // 같은 키는 마지막 값, 빈 값은 기본값으로 되돌림. 글꼴은 쌓이고 빈 값이 비운다. 색 줄은 차례대로 둔다.
        let mut last = BTreeMap::new();
        let mut fonts = Vec::new();
        let mut colors = Vec::new();
        for (key, value) in lines {
            match key.as_str() {
                "font-family" if value.is_empty() => fonts.clear(),
                "font-family" => fonts.push(value),
                k if COLOR_KEYS.contains(&k) => colors.push((key, value)),
                _ if value.is_empty() => {
                    last.remove(&key);
                }
                _ => {
                    last.insert(key, value);
                }
            }
        }
        let get = |key: &str| last.get(key).map(String::as_str);
        let theme_value = get("theme");
        let theme = theme_value.and_then(|v| pick_theme(v, env.dark));
        let theme_path = theme.as_deref().and_then(|name| theme_file(env, name));
        let mut text = Vec::new();
        if let Some(path) = &theme_path {
            stamps.push((path.clone(), stamp(path)));
            text = color_lines(env.read(path).map(|t| parse(&t)).unwrap_or_default());
        }
        // 설정 파일의 색 키는 테마 위에 덮는다(Ghostty와 같다).
        text.extend(color_lines(colors));
        let colors = (!text.is_empty())
            .then(|| TerminalColors::from_ghostty_theme(&text.join("\n")).ok())
            .flatten();
        let cursor = get("cursor-style").and_then(|v| match v {
            "block" | "block_hollow" => Some("block"),
            "bar" => Some("bar"),
            "underline" => Some("underline"),
            _ => None,
        });
        let cell_height = get("adjust-cell-height").and_then(|v| match v.strip_suffix('%') {
            Some(pct) => pct
                .trim()
                .parse::<f32>()
                .ok()
                .map(|p| CellHeight::Fraction(p / 100.)),
            None => v.parse().ok().map(CellHeight::Points),
        });
        Some(Self {
            files,
            fonts,
            missing_font: None,
            font_size: get("font-size")
                .and_then(|v| v.parse().ok())
                .filter(|s: &f32| *s > 0.),
            theme: theme_path.is_some().then_some(theme).flatten(),
            colors,
            cursor,
            cursor_blink: get("cursor-style-blink").and_then(flag),
            copy_on_select: get("copy-on-select").map(|v| v != "false"),
            padding: get("window-padding-x")
                .or(get("window-padding-y"))
                .and_then(first_number)
                .filter(|p| *p >= 0.),
            padding_balance: get("window-padding-balance").and_then(flag),
            cell_height,
            follows_appearance: theme_value.is_some_and(|v| v.contains(':')),
            stamps,
        })
    }

    /// 읽은 뒤 파일이 바뀌었거나 새로 생겼는지.
    pub fn stale(this: Option<&Self>, env: &Env) -> bool {
        match this {
            Some(g) => g.stamps.iter().any(|(path, at)| stamp(path) != *at),
            None => env.defaults().iter().any(|p| p.exists()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_cn::terminal::frame::Rgb;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp(name: &str) -> (Temp, Env) {
        let home =
            std::env::temp_dir().join(format!("cozzle-ghostty-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        fs::create_dir_all(home.join(".config/ghostty/themes")).unwrap();
        let env = Env {
            home: home.clone(),
            xdg: None,
            resources: Vec::new(),
            dark: true,
        };
        (Temp(home), env)
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn parses_comments_quotes_and_repeats() {
        let lines = parse(
            "# 주석\n\nfont-family = \"JetBrains Mono\"\n  font-size=14 \nbackground = #102030\nbad line\n",
        );
        assert_eq!(
            lines,
            [
                ("font-family".into(), "JetBrains Mono".into()),
                ("font-size".into(), "14".into()),
                ("background".into(), "#102030".into()),
            ]
        );
        let (_t, env) = temp("repeat");
        write(
            &env.home.join(".config/ghostty/config"),
            "font-size = 12\nfont-size = 15\nfont-family = A\nfont-family = B\n\
             palette = 1=#ff0000\npalette = 2=#00ff00\npalette = 1=#0000ff\n\
             cursor-style = bar\ncursor-style-blink = false\ncopy-on-select = clipboard\n\
             window-padding-x = 6,8\nadjust-cell-height = 20%\ncommand = rm -rf /\nkeybind = x=y\n",
        );
        let g = Ghostty::load(&env).unwrap();
        assert_eq!(g.font_size, Some(15.));
        assert_eq!(g.fonts, ["A", "B"]);
        let colors = g.colors.unwrap();
        assert_eq!(colors.palette()[1], Rgb(0, 0, 0xff));
        assert_eq!(colors.palette()[2], Rgb(0, 0xff, 0));
        assert_eq!((g.cursor, g.cursor_blink), (Some("bar"), Some(false)));
        assert_eq!(g.copy_on_select, Some(true));
        assert_eq!(g.padding, Some(6.));
        assert_eq!(g.cell_height, Some(CellHeight::Fraction(0.2)));
        // 빈 값은 앞의 값을 지운다.
        write(
            &env.home.join(".config/ghostty/config"),
            "font-family = A\nfont-family =\nfont-size = 12\nfont-size =\n",
        );
        let g = Ghostty::load(&env).unwrap();
        assert!(g.fonts.is_empty() && g.font_size.is_none() && g.colors.is_none());
    }

    #[test]
    fn includes_are_read_after_the_file_and_cycles_stop() {
        let (_t, env) = temp("include");
        let dir = env.home.join(".config/ghostty");
        write(
            &dir.join("config"),
            "config-file = extra\nconfig-file = ?missing\nfont-size = 11\n",
        );
        // 붙인 파일은 다 읽은 뒤 읽으므로 이 값이 앞선다. 자기를 다시 붙여도 멈춘다.
        write(
            &dir.join("extra"),
            "font-size = 17\nconfig-file = config\nconfig-file = extra\n",
        );
        let g = Ghostty::load(&env).unwrap();
        assert_eq!(g.font_size, Some(17.));
        assert_eq!(g.files.len(), 2);
        // 홈 밖은 읽지 않는다.
        let outside =
            std::env::temp_dir().join(format!("cozzle-ghostty-out-{}", std::process::id()));
        write(&outside, "font-size = 20\n");
        write(
            &dir.join("config"),
            &format!("config-file = {}\n", outside.display()),
        );
        assert_eq!(Ghostty::load(&env).unwrap().font_size, None);
        let _ = fs::remove_file(outside);
        // 바뀌면 다시 읽을 때다.
        let g = Ghostty::load(&env).unwrap();
        assert!(!Ghostty::stale(Some(&g), &env));
        std::thread::sleep(std::time::Duration::from_millis(20));
        write(&dir.join("config"), "font-size = 9\n");
        let _ = fs::File::options()
            .write(true)
            .open(dir.join("config"))
            .and_then(|f| f.set_modified(SystemTime::now() + std::time::Duration::from_secs(5)));
        assert!(Ghostty::stale(Some(&g), &env));
    }

    #[test]
    fn deep_chains_stop_at_the_limit() {
        let (_t, env) = temp("deep");
        let dir = env.home.join(".config/ghostty");
        write(&dir.join("config"), "config-file = c0\n");
        for i in 0..20 {
            write(
                &dir.join(format!("c{i}")),
                &format!("font-size = {}\nconfig-file = c{}\n", i + 1, i + 1),
            );
        }
        assert_eq!(
            Ghostty::load(&env).unwrap().font_size,
            Some(MAX_DEPTH as f32)
        );
    }

    #[test]
    fn themes_resolve_by_appearance_and_config_colors_win() {
        let (_t, mut env) = temp("theme");
        let resources = env.home.join("Ghostty.app/Contents/Resources/ghostty");
        env.resources = vec![resources.clone()];
        write(
            &resources.join("themes/Builtin Dark"),
            "background = #111111\nforeground = #eeeeee\npalette = 1=#aa0000\n",
        );
        write(
            &env.home.join(".config/ghostty/themes/Mine Light"),
            "background = #fafafa\nforeground = #222222\n",
        );
        let config = env.home.join(".config/ghostty/config");
        write(
            &config,
            "theme = light:Mine Light,dark:Builtin Dark\nforeground = #00ff00\n",
        );
        let g = Ghostty::load(&env).unwrap();
        assert_eq!(g.theme.as_deref(), Some("Builtin Dark"));
        assert!(g.follows_appearance);
        let c = g.colors.unwrap();
        assert_eq!(
            (c.background(), c.foreground()),
            (Rgb(0x11, 0x11, 0x11), Rgb(0, 0xff, 0))
        );
        assert_eq!(c.palette()[1], Rgb(0xaa, 0, 0));
        env.dark = false;
        let g = Ghostty::load(&env).unwrap();
        assert_eq!(g.theme.as_deref(), Some("Mine Light"));
        assert_eq!(g.colors.unwrap().background(), Rgb(0xfa, 0xfa, 0xfa));
        // 없는 테마나 폴더를 벗어나는 이름은 버린다.
        write(&config, "theme = ../../../etc/passwd\n");
        let g = Ghostty::load(&env).unwrap();
        assert!(g.theme.is_none() && g.colors.is_none());
        assert_eq!(pick_theme("Plain", false).as_deref(), Some("Plain"));
        assert_eq!(pick_theme("dark:D", false), None);
    }

    #[test]
    fn no_file_means_none() {
        let (_t, env) = temp("none");
        assert!(Ghostty::load(&env).is_none());
        assert!(!Ghostty::stale(None, &env));
        write(
            &env.home
                .join("Library/Application Support/com.mitchellh.ghostty/config.ghostty"),
            "",
        );
        assert!(Ghostty::stale(None, &env));
        assert!(Ghostty::load(&env).is_some());
    }
}

#[cfg(test)]
mod prop_tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn config_parse_never_panics(text in "[a가 =#\"'\\\\\n\t-]{0,60}") {
            parse(&text);
        }
    }
}
