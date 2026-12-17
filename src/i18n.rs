//! 화면 글의 번역. 글은 `locales/<언어>.json`에 키별로 두고 빌드에 넣는다.
//! 언어는 켤 때와 설정이 바뀔 때 정한다. "system"이면 macOS가 고른 언어 순서를 따른다.
//! 키가 없으면 영어, 영어에도 없으면 키 그대로 보인다. 자리 표시는 `{name}`이다.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

/// (코드, 그 언어로 쓴 이름). README와 같은 여덟 언어다.
pub const LOCALES: [(&str, &str); 8] = [
    ("ko", "한국어"),
    ("en", "English"),
    ("ja", "日本語"),
    ("zh-CN", "简体中文"),
    ("es", "Español"),
    ("pt-BR", "Português (Brasil)"),
    ("de", "Deutsch"),
    ("fr", "Français"),
];

const SOURCES: [&str; 8] = [
    include_str!("../locales/ko.json"),
    include_str!("../locales/en.json"),
    include_str!("../locales/ja.json"),
    include_str!("../locales/zh-CN.json"),
    include_str!("../locales/es.json"),
    include_str!("../locales/pt-BR.json"),
    include_str!("../locales/de.json"),
    include_str!("../locales/fr.json"),
];

const EN: usize = 1;

/// 지금 언어. 켤 때 `set`을 부르기 전(테스트 포함)에는 한국어다.
static CURRENT: AtomicUsize = AtomicUsize::new(0);

type Table = HashMap<&'static str, &'static str>;

static TABLES: [OnceLock<Table>; 8] = [const { OnceLock::new() }; 8];

/// 언어마다 처음 쓸 때 한 번 읽는다. 글은 앱이 끝날 때까지 쓰므로 놓아 둔다(언어당 한 번뿐이다).
pub(crate) fn table(index: usize) -> &'static Table {
    TABLES[index].get_or_init(|| {
        let map: HashMap<String, String> =
            serde_json::from_str(SOURCES[index]).expect("locales/*.json이 깨졌습니다");
        map.into_iter()
            .map(|(k, v)| {
                let k: &'static str = Box::leak(k.into_boxed_str());
                let v: &'static str = Box::leak(v.into_boxed_str());
                (k, v)
            })
            .collect()
    })
}

/// 지금 언어로 쓴 글.
pub fn tr(key: &'static str) -> &'static str {
    let current = CURRENT.load(Ordering::Relaxed);
    table(current)
        .get(key)
        .or_else(|| table(EN).get(key))
        .copied()
        .unwrap_or(key)
}

/// `{name}` 자리에 값을 넣은 글.
pub fn tr_args(key: &'static str, args: &[(&str, &dyn Display)]) -> String {
    let mut text = tr(key).to_owned();
    for (name, value) in args {
        text = text.replace(&format!("{{{name}}}"), &value.to_string());
    }
    text
}

/// 지금 언어 코드(`ko`·`en` 등).
#[allow(dead_code)]
pub fn current() -> &'static str {
    LOCALES[CURRENT.load(Ordering::Relaxed)].0
}

/// 설정 값("system" 또는 언어 코드)으로 언어를 정한다. 바뀌었으면 true.
pub fn set(choice: &str) -> bool {
    let index = LOCALES
        .iter()
        .position(|(code, _)| *code == choice)
        .unwrap_or_else(|| resolve(&preferred()));
    CURRENT.swap(index, Ordering::Relaxed) != index
}

/// 사용자가 고른 언어 순서에서 처음 맞는 언어. 맞는 게 없으면 영어.
/// `zh-Hans-CN`·`zh-CN`은 간체, `pt-PT`도 포르투갈어로 본다.
fn resolve(preferred: &[String]) -> usize {
    for tag in preferred {
        let tag = tag.replace('_', "-");
        let lang = tag
            .split('-')
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        let found = LOCALES.iter().position(|(code, _)| {
            code.eq_ignore_ascii_case(&tag) || code.split('-').next() == Some(lang.as_str())
        });
        // 번체(zh-Hant·zh-TW·zh-HK)는 간체로 바꾸지 않는다.
        let traditional = lang == "zh"
            && ["hant", "tw", "hk", "mo"]
                .iter()
                .any(|t| tag.to_ascii_lowercase().split('-').skip(1).any(|p| p == *t));
        if let Some(index) = found
            && !traditional
        {
            return index;
        }
    }
    EN
}

/// Tests are written against the first table (Korean), so the machine's language must not leak in
/// when a test app applies the "system" setting.
#[cfg(test)]
fn preferred() -> Vec<String> {
    vec![LOCALES[0].0.to_owned()]
}

/// macOS가 고른 언어 순서. 다른 운영체제는 `LANG`.
#[cfg(all(target_os = "macos", not(test)))]
fn preferred() -> Vec<String> {
    objc2_foundation::NSLocale::preferredLanguages()
        .iter()
        .map(|lang| lang.to_string())
        .collect()
}

#[cfg(all(not(target_os = "macos"), not(test)))]
fn preferred() -> Vec<String> {
    std::env::var("LANG")
        .ok()
        .map(|lang| lang.split('.').next().unwrap_or_default().to_owned())
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(text: &str) -> Vec<String> {
        let mut out: Vec<String> = text
            .split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}').map(|(name, _)| name.to_owned()))
            .collect();
        out.sort();
        out
    }

    #[test]
    fn every_locale_has_every_key_with_the_same_placeholders() {
        let base = table(0);
        for (index, (code, _)) in LOCALES.iter().enumerate() {
            let table = table(index);
            let mut missing: Vec<_> = base.keys().filter(|k| !table.contains_key(*k)).collect();
            let mut extra: Vec<_> = table.keys().filter(|k| !base.contains_key(*k)).collect();
            missing.sort();
            extra.sort();
            assert!(missing.is_empty(), "{code}에 없는 키: {missing:?}");
            assert!(extra.is_empty(), "{code}에만 있는 키: {extra:?}");
            for (key, text) in table {
                assert_eq!(
                    placeholders(text),
                    placeholders(base[key]),
                    "{code} {key}의 자리 표시가 다릅니다"
                );
                assert!(!text.trim().is_empty(), "{code} {key}가 비었습니다");
            }
        }
    }

    /// A tooltip finds its shortcut by its text (`shortcuts::hint`), so a file status that reads like
    /// a command would show that command's keys.
    #[test]
    fn no_file_status_reads_like_a_command() {
        for (index, (code, _)) in LOCALES.iter().enumerate() {
            let table = table(index);
            for (key, text) in table.iter().filter(|(k, _)| k.starts_with("files.status.")) {
                let same = table.iter().find(|(k, v)| k.starts_with("shortcuts.") && *v == text);
                assert!(same.is_none(), "{code} {key} reads like {same:?}");
            }
        }
    }

    #[test]
    fn missing_key_falls_back_and_args_fill() {
        assert_eq!(tr("no.such.key"), "no.such.key");
        assert_eq!(tr("settings.language"), table(0)["settings.language"]);
        assert_eq!(
            placeholders("{a} 그리고 {b}{a}"),
            ["a".to_owned(), "a".to_owned(), "b".to_owned()]
        );
    }

    #[test]
    fn resolves_preferred_languages() {
        let pick = |tags: &[&str]| {
            LOCALES[resolve(&tags.iter().map(|t| t.to_string()).collect::<Vec<_>>())].0
        };
        assert_eq!(pick(&["ko-KR", "en-US"]), "ko");
        assert_eq!(pick(&["ja"]), "ja");
        assert_eq!(pick(&["zh-Hans-CN"]), "zh-CN");
        assert_eq!(pick(&["zh-Hant-TW", "fr-FR"]), "fr");
        assert_eq!(pick(&["pt-PT"]), "pt-BR");
        assert_eq!(pick(&["de_DE"]), "de");
        assert_eq!(pick(&["it-IT", "es-419"]), "es");
        assert_eq!(pick(&["it-IT"]), "en");
        assert_eq!(pick(&[]), "en");
    }
}
