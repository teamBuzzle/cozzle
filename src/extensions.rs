//! 브라우저 확장(WebExtension)과 사용자 스크립트(.user.js).
//!
//! 사용자가 설정의 "확장" 탭에서 직접 고른 것만 들인다. 에이전트 CLI는 목록만 본다.
//! 확장은 macOS 15.4+의 WebKit WebExtension 기능, Windows는 WebView2 프로필 확장(`extensions_win`)으로 돌린다. 고른 폴더·.zip·.crx는
//! `~/.config/cozzle/extensions/<id>`에 풀어 두고 다음 실행 때 다시 읽는다.
//! 사용자 스크립트는 모든 운영체제에서 쓴다. `~/.config/cozzle/userscripts`에 두고,
//! 페이지 문서가 다 읽히면(DOMContentLoaded) `@match`가 맞는 것을 넣는다.
//! 꺼 둔 것은 `~/.config/cozzle/extensions.json`에 적는다.

#[cfg(any(not(target_os = "linux"), test))]
use std::cell::Cell;
use std::cell::RefCell;
#[cfg(any(target_os = "windows", test))]
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::i18n::tr;
use crate::theme;

pub struct Extension {
    pub id: String,
    pub name: String,
    pub version: String,
    pub icon: Option<PathBuf>,
    pub enabled: bool,
    /// 툴바 동작(action·browser_action)이 있다.
    pub has_action: bool,
    /// Match patterns of the pages it can run code on (`reach`).
    #[cfg_attr(target_os = "linux", allow(dead_code))]
    reach: Reach,
}

/// The sites an extension may run code on: match patterns, each group with the sites it leaves out.
#[derive(Default)]
struct Reach(Vec<(Vec<String>, Vec<String>)>);

#[cfg_attr(target_os = "linux", allow(dead_code))]
impl Reach {
    #[cfg(any(target_os = "windows", test))]
    fn everywhere() -> Self {
        Self(vec![(vec!["<all_urls>".to_owned()], Vec::new())])
    }

    fn covers(&self, url: &str) -> bool {
        // Not `applies`: its globs for user scripts would also find a left-out site in the query.
        let any = |patterns: &[String]| patterns.iter().any(|p| match_pattern(p, url));
        self.0.iter().any(|(matches, excludes)| any(matches) && !any(excludes))
    }
}

pub struct UserScript {
    pub file: String,
    pub name: String,
    pub matches: Vec<String>,
    /// `@exclude` / `@exclude-match`: pages the script must stay out of even when `@match` fits.
    excludes: Vec<String>,
    pub enabled: bool,
    code: String,
}

#[derive(Default)]
struct Store {
    extensions: Vec<Extension>,
    scripts: Vec<UserScript>,
    error: Option<String>,
    /// 한 번 더 누르면 지울 항목(확장 id나 스크립트 파일 이름).
    confirm_remove: Option<String>,
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::new(Store::load());
}

fn root() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config/cozzle"))
}

fn extensions_dir() -> Result<PathBuf, String> {
    root()
        .map(|r| r.join("extensions"))
        .ok_or(tr("ext.error.no_home").into())
}

fn scripts_dir() -> Result<PathBuf, String> {
    root()
        .map(|r| r.join("userscripts"))
        .ok_or(tr("ext.error.no_home").into())
}

/// 꺼 둔 확장 id와 스크립트 파일 이름.
fn disabled() -> (Vec<String>, Vec<String>) {
    let value = root()
        .and_then(|r| fs::read_to_string(r.join("extensions.json")).ok())
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .unwrap_or_default();
    let list = |key: &str| {
        value[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect()
            })
            .unwrap_or_default()
    };
    (list("disabledExtensions"), list("disabledUserScripts"))
}

/// 운영체제가 확장을 돌릴 수 있는지(macOS 15.4+, Windows).
pub fn supported() -> bool {
    #[cfg(target_os = "macos")]
    return webkit::supported();
    #[cfg(target_os = "windows")]
    return true;
    #[cfg(target_os = "linux")]
    false
}

/// The system's extension runner: the same `load` and `unload` on macOS and Windows.
#[cfg(target_os = "macos")]
use webkit as runner;
#[cfg(target_os = "windows")]
use webview2 as runner;

impl Store {
    fn load() -> Self {
        let (off_extensions, off_scripts) = disabled();
        let mut extensions: Vec<Extension> = extensions_dir()
            .ok()
            .and_then(|d| fs::read_dir(d).ok())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .filter_map(|e| {
                let id = e.file_name().to_string_lossy().into_owned();
                let mut extension = read_manifest(&e.path()).ok()?;
                extension.enabled = !off_extensions.contains(&id);
                extension.id = id;
                Some(extension)
            })
            .collect();
        extensions.sort_by(|a, b| a.name.cmp(&b.name));
        let mut scripts: Vec<UserScript> = scripts_dir()
            .ok()
            .and_then(|d| fs::read_dir(d).ok())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let file = e.file_name().to_string_lossy().into_owned();
                let code = fs::read_to_string(e.path()).ok()?;
                let (name, matches, excludes) = parse_header(&code)?;
                Some(UserScript {
                    enabled: !off_scripts.contains(&file),
                    name: name.unwrap_or_else(|| file.clone()),
                    file,
                    matches,
                    excludes,
                    code,
                })
            })
            .collect();
        scripts.sort_by(|a, b| a.name.cmp(&b.name));
        Self {
            extensions,
            scripts,
            ..Default::default()
        }
    }

    fn save(&self) -> Result<(), String> {
        let root = root().ok_or(tr("ext.error.no_home"))?;
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(&json!({
            "disabledExtensions": self.extensions.iter().filter(|e| !e.enabled).map(|e| &e.id).collect::<Vec<_>>(),
            "disabledUserScripts": self.scripts.iter().filter(|s| !s.enabled).map(|s| &s.file).collect::<Vec<_>>(),
        }))
        .map_err(|e| e.to_string())?;
        fs::write(root.join("extensions.json"), text).map_err(|e| e.to_string())
    }
}

/// 앱 시작 때 켜 둔 확장을 웹킷에 올린다. 브라우저 탭보다 먼저 부른다.
pub fn start() {
    #[cfg(target_os = "macos")]
    if supported() && crate::policy::current().extensions() {
        let Ok(dir) = extensions_dir() else {
            return;
        };
        let ids: Vec<String> = STORE.with_borrow(|store| {
            store
                .extensions
                .iter()
                .filter(|e| e.enabled)
                .map(|e| e.id.clone())
                .collect()
        });
        for id in ids {
            webkit::load(&id, &dir.join(&id));
        }
    }
}

/// 새 브라우저 탭이 확장을 쓰게 한다. 확장을 못 쓰는 운영체제에서는 그대로 돌려준다.
#[cfg(target_os = "windows")]
pub fn with_extensions<'a>(
    builder: wry::WebViewBuilder<'a>,
    _session: Option<&str>,
) -> wry::WebViewBuilder<'a> {
    use wry::WebViewBuilderExtWindows as _;
    builder.with_browser_extensions_enabled(environment_allows())
}

/// Whether this run's web view environment allows extensions, fixed by the policy at the first tab:
/// WebView2 refuses a tab whose environment differs from the others. Without it no extension runs,
/// not even one a past run left in the profile.
#[cfg(target_os = "windows")]
fn environment_allows() -> bool {
    static ALLOWS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ALLOWS.get_or_init(|| crate::policy::current().extensions())
}

/// Loads the turned-on extensions into the WebView2 profile of `session` (None: the default one) when its
/// first tab exists, and drops them once a policy turns extensions off.
#[cfg(target_os = "windows")]
pub fn attach(session: Option<&str>, webview: &webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2) {
    if !environment_allows() {
        return;
    }
    webview2::attach(session, webview);
}

/// Forgets the profile of a deleted session, so a new one of that name is checked again.
#[cfg(target_os = "windows")]
pub fn forget(session: &str) {
    webview2::forget(session);
}

/// Applies a new policy to the tabs already open: Windows drops every loaded extension when it
/// turns extensions off. Elsewhere new tabs follow the policy.
pub fn apply_policy() {
    #[cfg(target_os = "windows")]
    if !crate::policy::current().extensions() {
        webview2::unload_all();
    }
}

/// Ids of the two extensions that are part of WebView2: the clipboard and the PDF viewer.
#[cfg(any(target_os = "windows", test))]
const BUILT_IN: [&str; 2] = ["dgiklkfkllikcanfonkcabmbdfmgleag", "mhjfbmdgcfjbbpaeojofohoefgiehjai"];

/// `done` for both ends of a WebView2 call: its answer, and a call that never starts. The first one to
/// speak runs it; keeping a clone, or a call that starts well, does not use it up.
#[cfg(any(target_os = "windows", test))]
pub fn once<T>(done: impl FnOnce(T) + 'static) -> impl Fn(T) + Clone + 'static {
    let done = std::rc::Rc::new(Cell::new(Some(done)));
    move |value| {
        if let Some(done) = done.take() {
            done(value);
        }
    }
}

/// Whether an extension that answered its removal with the error `code` is WebView2's own. WebView2
/// refuses those with E_FAIL and removes every other one, also one whose manifest copies such an id, so
/// the id alone says nothing.
#[cfg(any(target_os = "windows", test))]
pub fn is_built_in(id: &str, code: i32) -> bool {
    const E_FAIL: i32 = 0x8000_4005_u32 as i32;
    code == E_FAIL && BUILT_IN.contains(&id)
}

/// What removing every extension of the profile left there.
#[cfg(any(target_os = "windows", test))]
#[derive(Default)]
pub struct Left {
    /// Whether any went.
    pub removed: bool,
    /// WebView2's own, which it refuses to remove.
    pub built_in: bool,
    /// Ids of all others.
    pub others: Vec<String>,
}

#[cfg(any(target_os = "windows", test))]
impl Left {
    /// Ok when only WebView2's own are left, with whether any other was removed; Err with the ids of the
    /// others. None asks for a second pass: one refusal is not enough, as E_FAIL names no reason. `first`
    /// is what the first pass removed, None for that pass itself.
    pub fn verdict(&self, first: Option<bool>) -> Option<Result<bool, Vec<String>>> {
        if !self.others.is_empty() {
            return Some(Err(self.others.clone()));
        }
        (first.is_some() || !self.built_in).then_some(Ok(self.removed || first == Some(true)))
    }
}

/// What the WebView2 profile may run, as far as cozzle has confirmed. Anything unconfirmed (the
/// profile not yet cleared of a past run's extensions, an add or remove without an answer) counts as
/// reaching every page, so fills and the save offer stay off until it is known.
#[cfg(any(target_os = "windows", test))]
#[derive(Default)]
struct ProfileGate {
    cleared: bool,
    /// Ids that stayed after the clean-up and that cozzle does not know, so fills stay off.
    unknown: Vec<String>,
    pending: usize,
    /// Adds without an answer: how many, and whether the extension is still wanted when one lands.
    adding: HashMap<String, (usize, bool)>,
    /// Loaded extensions and the pages they reach.
    loaded: HashMap<String, Reach>,
    /// How many went or were replaced (`gone`).
    gone: u32,
}

#[cfg(any(target_os = "windows", test))]
impl ProfileGate {
    fn reaches(&self, url: &str) -> bool {
        let unsure = !self.cleared || self.pending > 0 || !self.adding.is_empty();
        unsure || self.loaded.values().any(|reach| reach.covers(url))
    }

    fn started(&mut self) {
        self.pending += 1;
    }

    fn answered(&mut self) {
        self.pending = self.pending.saturating_sub(1);
    }

    fn cleared(&mut self, left: Result<bool, Vec<String>>) {
        self.answered();
        self.cleared = left.is_ok();
        match left {
            Ok(removed) => {
                self.loaded.clear();
                self.gone += u32::from(removed);
            }
            Err(unknown) => self.unknown = unknown,
        }
    }

    fn adding(&mut self, id: String) {
        let add = self.adding.entry(id).or_default();
        *add = (add.0 + 1, true);
    }

    /// An unload or a policy came while the add was out: the extension goes once it lands.
    fn withdraw(&mut self, id: &str) {
        if let Some((_, wanted)) = self.adding.get_mut(id) {
            *wanted = false;
        }
    }

    fn withdraw_all(&mut self) {
        self.adding.values_mut().for_each(|(_, wanted)| *wanted = false);
    }

    /// `reach` is None when WebView2 did not add it. Returns whether to keep it; an extension added
    /// but no longer wanted stays counted until its removal answers.
    fn added(&mut self, id: String, reach: Option<Reach>) -> bool {
        let (open, wanted) = self.adding.remove(&id).unwrap_or((1, false));
        if open > 1 {
            self.adding.insert(id.clone(), (open - 1, wanted));
        }
        let Some(reach) = reach else {
            // Its files are new, but the old one may still be loaded and read them at any time.
            if let Some(old) = self.loaded.get_mut(&id) {
                *old = Reach::everywhere();
            }
            return false;
        };
        // The new one took its place, and the old one's scripts live on in the open documents.
        if self.loaded.insert(id, reach).is_some() {
            self.gone += 1;
        }
        wanted
    }

    /// `is_back`: it was added again before its removal answered, so the new one still counts.
    fn removed(&mut self, id: &str, ok: bool, is_back: bool) {
        self.answered();
        self.gone += u32::from(ok);
        if ok && !is_back {
            self.loaded.remove(id);
        }
    }
}

#[cfg(target_os = "windows")]
fn enabled_ids() -> Vec<String> {
    STORE.with_borrow(|store| {
        store
            .extensions
            .iter()
            .filter(|e| e.enabled)
            .map(|e| e.id.clone())
            .collect()
    })
}

#[cfg(not(target_os = "windows"))]
/// `session` is the tab's named browser session: a configuration of our own replaces wry's, data
/// store included, so it must carry that session's store.
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub fn with_extensions<'a>(
    builder: wry::WebViewBuilder<'a>,
    session: Option<&str>,
) -> wry::WebViewBuilder<'a> {
    // Checked per web view, not only at start: an organization policy that turns extensions off
    // while the app runs must keep new tabs from loading them.
    #[cfg(target_os = "macos")]
    if crate::policy::current().extensions()
        && let Some(config) = webkit::webview_configuration(session)
    {
        use wry::WebViewBuilderExtMacos as _;
        return builder.with_webview_configuration(config);
    }
    builder
}

/// 이 주소에 넣을 켜 둔 사용자 스크립트를 한 덩어리 JS로. 맞는 것이 없으면 None.
pub fn user_script_code(url: &str) -> Option<String> {
    if !crate::policy::current().user_scripts() {
        return None;
    }
    STORE.with_borrow(|store| {
        let code: Vec<String> = store
            .scripts
            .iter()
            .filter(|s| s.enabled && applies(&s.matches, &s.excludes, url))
            .map(|s| {
                format!(
                    "try {{ (function () {{\n{}\n}})(); }} catch (e) {{ console.error({}, e); }}",
                    s.code,
                    json!(s.name)
                )
            })
            .collect();
        (!code.is_empty()).then(|| code.join("\n"))
    })
}

/// 켜 둔 사용자 스크립트나 확장의 content script가 이 주소에 들어갈 수 있는지.
/// 로그인 정보를 채울 때 본다(그 코드는 페이지 안에서 돌아 채운 칸을 읽을 수 있다).
#[cfg(target_os = "macos")]
pub fn injects_into(_session: Option<&str>, url: &str) -> bool {
    webkit::injects_into(url) || !injectors(_session, url).is_empty()
}

/// Names of the user scripts and extensions that may run on `url`, for the message that says why nothing
/// is filled.
pub fn injectors(_session: Option<&str>, url: &str) -> Vec<String> {
    // WebKit answers only for that very address, but a script stays when the page moves in place, also one
    // that WebKit put into a page that was already open.
    #[cfg(target_os = "macos")]
    let runs = |e: &Extension| webkit::is_loaded(&e.id) && (e.reach.covers(url) || webkit::injects(&e.id, url));
    #[cfg(target_os = "windows")]
    let ids = if environment_allows() { webview2::reaching(_session, url) } else { Vec::new() };
    #[cfg(target_os = "windows")]
    let runs = |e: &Extension| ids.contains(&e.id);
    #[cfg(target_os = "linux")]
    let runs = |_: &Extension| false;
    STORE.with_borrow(|store| names(store, crate::policy::current().user_scripts(), runs, url))
}

fn names(store: &Store, scripts_allowed: bool, runs: impl Fn(&Extension) -> bool, url: &str) -> Vec<String> {
    let scripts = store.scripts.iter().filter(|s| scripts_allowed && s.enabled && applies(&s.matches, &s.excludes, url));
    let extensions = store.extensions.iter().filter(|e| runs(e));
    scripts.map(|s| s.name.clone()).chain(extensions.map(|e| e.name.clone())).collect()
}

/// Windows asks the loaded extensions' manifests, since WebView2 cannot say which pages an
/// extension runs on.
#[cfg(target_os = "windows")]
pub fn injects_into(session: Option<&str>, url: &str) -> bool {
    user_script_code(url).is_some() || (environment_allows() && webview2::reaches(session, url))
}

#[cfg(target_os = "macos")]
thread_local! {
    static GONE: Cell<u32> = const { Cell::new(0) };
}

/// How many extensions went or were replaced in this run, on Windows in the profile of `session`. Their
/// scripts live on in the documents that were open then, so each document is stamped with the count from
/// before it began (`browser::epoch_script`), and an older stamp means it may still run such code.
pub fn gone(_session: Option<&str>) -> u32 {
    #[cfg(target_os = "macos")]
    return GONE.get();
    #[cfg(target_os = "windows")]
    return webview2::gone(_session);
    // Only user scripts, which mark their document themselves.
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    0
}

/// Whether an extension runs in the document that just began at `url`. WebKit answers for the address shown
/// now, and an in-page move can leave the addresses of an extension but not its script. On Windows `reach`
/// covers whole sites instead.
pub fn runs_in_new_document(_url: &str) -> bool {
    #[cfg(target_os = "macos")]
    return webkit::injects_into(_url);
    #[cfg(not(target_os = "macos"))]
    false
}

/// Ids of extensions in the WebView2 profile of `session` that cozzle neither loaded nor knows, for the
/// message that says why nothing is filled.
#[cfg(target_os = "windows")]
pub fn unknown_ids(session: Option<&str>) -> Vec<String> {
    if environment_allows() { webview2::unknown_ids(session) } else { Vec::new() }
}

/// Elsewhere there are no extensions, only user scripts.
#[cfg(target_os = "linux")]
pub fn injects_into(_session: Option<&str>, url: &str) -> bool {
    user_script_code(url).is_some()
}

/// `cozzle browser extensions`가 보이는 목록.
pub fn list_json() -> Value {
    STORE.with_borrow(|store| {
        json!({
            "supported": supported(),
            "extensions": store.extensions.iter().map(|e| json!({
                "id": e.id,
                "name": e.name,
                "version": e.version,
                "enabled": e.enabled,
                "action": e.has_action,
            })).collect::<Vec<_>>(),
            "userScripts": store.scripts.iter().map(|s| json!({
                "file": s.file,
                "name": s.name,
                "match": s.matches.join(" "),
                "enabled": s.enabled,
            })).collect::<Vec<_>>(),
        })
    })
}

// ---- 확장 설치 ----

/// manifest.json에서 이름·판·아이콘을 읽는다. id는 부른 쪽이 채운다.
fn read_manifest(dir: &Path) -> Result<Extension, String> {
    let text = fs::read_to_string(dir.join("manifest.json"))
        .map_err(|_| tr("ext.error.no_manifest").to_string())?;
    let manifest: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    let name = localized(
        dir,
        &manifest,
        manifest["name"].as_str().unwrap_or_default(),
    );
    if name.is_empty() {
        return Err(tr("ext.error.no_name").into());
    }
    // 가장 큰 아이콘.
    let icon = manifest["icons"].as_object().and_then(|icons| {
        icons
            .iter()
            .filter_map(|(size, path)| Some((size.parse::<u32>().ok()?, path.as_str()?)))
            .max_by_key(|(size, _)| *size)
            .map(|(_, path)| dir.join(path.trim_start_matches('/')))
    });
    Ok(Extension {
        id: String::new(),
        name,
        version: manifest["version"].as_str().unwrap_or_default().into(),
        icon,
        enabled: true,
        has_action: ["action", "browser_action", "page_action"]
            .iter()
            .any(|key| manifest.get(key).is_some()),
        reach: reach(&manifest),
    })
}

/// The match patterns of every page an extension may run code on: its content scripts and its host
/// permissions (any path, since a host permission covers the whole site). `activeTab` lets it run
/// on whatever page the user invokes it on, so it counts as every page.
fn reach(manifest: &Value) -> Reach {
    let strings = |value: &Value| -> Vec<String> {
        value
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_str().map(String::from))
            .collect()
    };
    // Whole sites: a script that started on one path stays when the page moves to another in place.
    let site = |pattern: &str| {
        let (scheme, rest) = pattern.split_once("://")?;
        // Without the port, and in the small letters of an address, so that it never counts too little.
        let host = rest.split('/').next().unwrap_or(rest).split(':').next().unwrap_or_default();
        // An address writes other letters as `xn--`, so such a pattern counts as every page.
        Some(if host.is_ascii() { format!("{scheme}://{}/*", host.to_ascii_lowercase()) } else { "<all_urls>".to_owned() })
    };
    let scripts = manifest["content_scripts"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|script| {
            // A pattern that cannot be read counts as every page.
            let matches = strings(&script["matches"]).into_iter();
            let matches = matches.map(|p| site(&p).unwrap_or_else(|| "<all_urls>".to_owned()));
            // Only a site that is left out as a whole: the script never starts there.
            let excludes = strings(&script["exclude_matches"]).into_iter().filter(|p| site(p).as_ref() == Some(p));
            (matches.collect(), excludes.collect())
        });
    let permissions = strings(&manifest["host_permissions"])
        .into_iter()
        .chain(strings(&manifest["permissions"]))
        .chain(strings(&manifest["optional_host_permissions"]))
        // macOS asks WebKit instead. Counting permissions would turn fills off everywhere for extensions
        // that declare no page script. Count them here as well once cozzle tells WebKit about its tabs.
        .filter(|_| !cfg!(target_os = "macos"))
        .filter_map(|p| match p.as_str() {
            // The debugger reads any page without a site permission.
            "<all_urls>" | "activeTab" | "debugger" => Some("<all_urls>".to_owned()),
            _ => site(&p),
        });
    let permissions = (permissions.collect(), Vec::new());
    Reach(scripts.chain([permissions]).collect())
}

/// `__MSG_appName__`이면 기본 언어의 messages.json에서 찾는다(이름은 대소문자를 가리지 않는다).
fn localized(dir: &Path, manifest: &Value, text: &str) -> String {
    let Some(key) = text
        .strip_prefix("__MSG_")
        .and_then(|t| t.strip_suffix("__"))
    else {
        return text.to_string();
    };
    let locale = manifest["default_locale"].as_str().unwrap_or("en");
    fs::read_to_string(dir.join("_locales").join(locale).join("messages.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|messages| {
            messages.as_object()?.iter().find_map(|(k, v)| {
                k.eq_ignore_ascii_case(key)
                    .then(|| v["message"].as_str().map(String::from))?
            })
        })
        .unwrap_or_else(|| key.to_string())
}

/// 폴더 이름으로 쓸 수 있게 글자·숫자만 남긴다.
fn slug(name: &str) -> String {
    let slug: String = name
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_lowercase().next().unwrap_or(c)
            } else {
                '-'
            }
        })
        .collect();
    let slug = slug.trim_matches('-');
    if slug.is_empty() {
        "extension".into()
    } else {
        slug.into()
    }
}

/// .crx(웹 스토어 꾸러미)의 머리를 떼고 zip 부분만. 이미 zip이면 그대로.
fn crx_zip(bytes: &[u8]) -> Option<&[u8]> {
    let word = |i: usize| -> Option<usize> {
        Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?) as usize)
    };
    let start = if bytes.starts_with(b"PK\x03\x04") {
        0
    } else if bytes.starts_with(b"Cr24") {
        match word(4)? {
            // 2판: 공개 키 길이, 서명 길이
            2 => 16usize.checked_add(word(8)?)?.checked_add(word(12)?)?,
            // 3판: 머리 길이
            3 => 12usize.checked_add(word(8)?)?,
            _ => return None,
        }
    } else {
        return None;
    };
    bytes.get(start..).filter(|zip| zip.starts_with(b"PK"))
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

fn unzip(zip: &Path, to: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let status = crate::background::command("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(zip)
            .arg(to)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(tr("ext.error.unzip").into())
        }
    }
    // The system's own `tar` (Windows 10 and later) reads zip files.
    #[cfg(target_os = "windows")]
    {
        let root = std::env::var_os("SystemRoot").ok_or(tr("ext.error.unzip"))?;
        fs::create_dir_all(to).map_err(|e| e.to_string())?;
        let status = crate::background::command(Path::new(&root).join("System32").join("tar.exe"))
            .arg("-xf")
            .arg(zip)
            .arg("-C")
            .arg(to)
            .status()
            .map_err(|e| e.to_string())?;
        if status.success() {
            Ok(())
        } else {
            Err(tr("ext.error.unzip").into())
        }
    }
    #[cfg(target_os = "linux")]
    {
        let _ = (zip, to);
        Err(tr("ext.unsupported").into())
    }
}

/// 고른 것을 `staging`에 풀고 manifest.json이 있는 폴더를 돌려준다.
/// zip 안에 폴더가 하나 더 있으면 그 폴더를 쓴다.
fn unpack(source: &Path, staging: &Path) -> Result<PathBuf, String> {
    if source.is_dir() {
        copy_dir(source, staging).map_err(|e| e.to_string())?;
    } else {
        let lower = source.to_string_lossy().to_lowercase();
        if !(lower.ends_with(".zip") || lower.ends_with(".crx")) {
            return Err(tr("ext.error.pick").into());
        }
        let bytes = fs::read(source).map_err(|e| e.to_string())?;
        let zip = crx_zip(&bytes).ok_or(tr("ext.error.not_zip"))?;
        let archive = staging.with_extension("zip");
        fs::write(&archive, zip).map_err(|e| e.to_string())?;
        let result = unzip(&archive, staging);
        fs::remove_file(&archive).ok();
        result?;
    }
    if staging.join("manifest.json").is_file() {
        return Ok(staging.to_path_buf());
    }
    let inner: Vec<PathBuf> = fs::read_dir(staging)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("manifest.json").is_file())
        .collect();
    match inner.as_slice() {
        [only] => Ok(only.clone()),
        _ => Err(tr("ext.error.no_manifest").into()),
    }
}

/// 사용자가 고른 확장을 들인다. 같은 이름이 있으면 새 것으로 바꾼다.
fn install_extension(source: &Path) -> Result<String, String> {
    let root = extensions_dir()?;
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let staging = root.join(".installing");
    fs::remove_dir_all(&staging).ok();
    let installed = unpack(source, &staging).and_then(|dir| {
        let manifest = read_manifest(&dir)?;
        let id = slug(&manifest.name);
        let target = root.join(&id);
        #[cfg(not(target_os = "linux"))]
        runner::unload(&id);
        if target.exists() {
            fs::remove_dir_all(&target).map_err(|e| e.to_string())?;
        }
        fs::rename(&dir, &target).map_err(|e| e.to_string())?;
        #[cfg(not(target_os = "linux"))]
        runner::load(&id, &target);
        Ok(manifest.name)
    });
    fs::remove_dir_all(&staging).ok();
    installed
}

/// @name, @match and the exclude lines from a `// ==UserScript==` header. None without a header.
#[allow(clippy::type_complexity)]
fn parse_header(code: &str) -> Option<(Option<String>, Vec<String>, Vec<String>)> {
    let mut lines = code.lines().map(str::trim);
    lines.find(|l| l.starts_with("// ==UserScript=="))?;
    let mut name = None;
    let mut matches = Vec::new();
    let mut excludes = Vec::new();
    for line in lines {
        if line.starts_with("// ==/UserScript==") {
            return Some((name, matches, excludes));
        }
        let Some(rest) = line.strip_prefix("//") else {
            continue;
        };
        let mut parts = rest.trim().splitn(2, char::is_whitespace);
        let (Some(key), Some(value)) = (parts.next(), parts.next()) else {
            continue;
        };
        match key {
            "@name" if name.is_none() => name = Some(value.trim().to_string()),
            "@match" => matches.push(value.trim().to_string()),
            "@exclude" | "@exclude-match" => excludes.push(value.trim().to_string()),
            _ => {}
        }
    }
    None
}

fn install_user_script(source: &Path) -> Result<String, String> {
    let code = fs::read_to_string(source).map_err(|e| e.to_string())?;
    let (name, matches, _) = parse_header(&code).ok_or(tr("ext.error.no_header"))?;
    if matches.is_empty() {
        return Err(tr("ext.error.no_match").into());
    }
    let stem = source
        .file_name()
        .map(|n| n.to_string_lossy().trim_end_matches(".user.js").to_string())
        .unwrap_or_default();
    let name = name.unwrap_or(stem);
    let dir = scripts_dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::write(dir.join(format!("{}.user.js", slug(&name))), code).map_err(|e| e.to_string())?;
    Ok(name)
}

/// Whether a user script goes into `url`: some `@match` fits and no exclude does. An exclude is read
/// both as a match pattern (`@exclude-match`) and as a whole-URL `*` glob (`@exclude`); excluding too
/// much is the safe side.
fn applies(matches: &[String], excludes: &[String], url: &str) -> bool {
    matches.iter().any(|m| match_pattern(m, url))
        && !excludes
            .iter()
            .any(|e| match_pattern(e, url) || glob(e, url.split('#').next().unwrap_or(url)))
}

/// 확장 match pattern(`*://*.example.com/*`, `<all_urls>`). 포트가 없는 패턴은 모든 포트에 맞는다.
fn match_pattern(pattern: &str, url: &str) -> bool {
    let url = url.split('#').next().unwrap_or(url);
    let Some((scheme, url_rest)) = url.split_once("://") else {
        return false;
    };
    if pattern == "<all_urls>" {
        return matches!(scheme, "http" | "https" | "file");
    }
    let Some((want_scheme, rest)) = pattern.split_once("://") else {
        return false;
    };
    let scheme_ok = match want_scheme {
        "*" => matches!(scheme, "http" | "https"),
        other => other == scheme,
    };
    let (Some((want_host, want_path)), Some((host, path))) =
        (rest.split_once('/'), url_rest.split_once('/'))
    else {
        return false;
    };
    let host = host.rsplit('@').next().unwrap_or(host);
    let host = if want_host.contains(':') {
        host
    } else {
        host.split(':').next().unwrap_or(host)
    };
    let host_ok = match want_host.strip_prefix("*") {
        Some("") => true,
        Some(suffix) => {
            let base = suffix.trim_start_matches('.');
            host == base || host.ends_with(suffix)
        }
        None => want_host == host,
    };
    scheme_ok && host_ok && glob(want_path, path)
}

/// `*`만 아는 글자 맞추기.
fn glob(pattern: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pattern.chars().collect(), text.chars().collect());
    let (mut i, mut j, mut star, mut mark) = (0, 0, None, 0);
    while j < t.len() {
        if i < p.len() && p[i] == '*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if i < p.len() && p[i] == t[j] {
            i += 1;
            j += 1;
        } else if let Some(s) = star {
            i = s + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

// ---- 설정 화면 ----

fn update(cx: &mut App, change: impl FnOnce(&mut Store)) {
    STORE.with_borrow_mut(change);
    cx.refresh_windows();
}

fn pick(extension: bool, cx: &mut App) {
    let picked = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: extension,
        multiple: false,
        prompt: Some(
            if extension {
                tr("ext.install_extension")
            } else {
                tr("ext.install_script")
            }
            .into(),
        ),
    });
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(paths))) = picked.await else {
            return;
        };
        let Some(path) = paths.into_iter().next() else {
            return;
        };
        cx.update(|cx| {
            let result = if extension {
                install_extension(&path)
            } else {
                install_user_script(&path)
            };
            update(cx, |store| {
                *store = Store::load();
                store.error = result.err();
            });
        });
    })
    .detach();
}

fn set_enabled(key: String, on: bool, cx: &mut App) {
    let mut is_extension = false;
    update(cx, |store| {
        if let Some(extension) = store.extensions.iter_mut().find(|e| e.id == key) {
            extension.enabled = on;
            is_extension = true;
        }
        if let Some(script) = store.scripts.iter_mut().find(|s| s.file == key) {
            script.enabled = on;
        }
        store.error = store.save().err();
    });
    // 웹킷이 완료 처리기에서 STORE를 고칠 수 있어 빌림 밖에서 부른다.
    #[cfg(not(target_os = "linux"))]
    if is_extension && !on {
        runner::unload(&key);
    } else if is_extension && let Ok(dir) = extensions_dir() {
        runner::load(&key, &dir.join(&key));
    }
    #[cfg(target_os = "linux")]
    let _ = is_extension;
}

fn remove(key: String, cx: &mut App) {
    update(cx, |store| {
        if store.confirm_remove.as_ref() != Some(&key) {
            store.confirm_remove = Some(key);
            return;
        }
        store.confirm_remove = None;
        let is_extension = store.extensions.iter().any(|e| e.id == key);
        let path = if is_extension {
            #[cfg(not(target_os = "linux"))]
            runner::unload(&key);
            extensions_dir().map(|d| d.join(&key))
        } else {
            scripts_dir().map(|d| d.join(&key))
        };
        let removed = path.and_then(|p| {
            if is_extension {
                fs::remove_dir_all(p)
            } else {
                fs::remove_file(p)
            }
            .map_err(|e| e.to_string())
        });
        let saved_error = store.save().err();
        *store = Store::load();
        store.error = removed.err().or(saved_error);
    });
}

fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_shrink_0()
        .px(px(10.))
        .h(px(theme::CONTROL_H))
        .flex()
        .items_center()
        .rounded(px(theme::RADIUS_CONTROL))
        .bg(theme::control())
        .text_size(px(theme::TEXT_SMALL))
        .hover(|s| s.bg(theme::control_hover()))
        .child(label.into())
}

fn switch(id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_shrink_0()
        .child(crate::motion::switch(on))
}

fn section(title: &'static str, action: Stateful<Div>) -> Div {
    div()
        .h(px(36.))
        .px(px(10.))
        .flex()
        .items_center()
        .justify_between()
        .font_weight(FontWeight::SEMIBOLD)
        .child(title)
        .child(action)
}

fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .text_color(theme::text_muted())
        .truncate()
        .child(text.into())
}

/// 한 줄: (아이콘) 이름·설명, 오른쪽에 동작·스위치·삭제.
fn row(
    key: String,
    icon: Option<PathBuf>,
    name: String,
    detail: String,
    on: bool,
    confirm: bool,
    action: Option<Stateful<Div>>,
) -> Div {
    let toggle_key = key.clone();
    div()
        .px(px(10.))
        .py(px(6.))
        .flex()
        .items_center()
        .gap(px(8.))
        .children(icon.map(|path| img(path).size(px(20.)).flex_shrink_0()))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .child(div().truncate().child(name))
                .child(muted(detail)),
        )
        .children(action)
        .child(
            switch(SharedString::from(format!("on-{key}")), on)
                .on_click(move |_, _, cx| set_enabled(toggle_key.clone(), !on, cx)),
        )
        .child(
            button(
                SharedString::from(format!("rm-{key}")),
                if confirm {
                    tr("ext.remove_confirm")
                } else {
                    tr("ext.remove")
                },
            )
            .when(confirm, |b| b.text_color(theme::deleted()))
            .on_click(move |_, _, cx| remove(key.clone(), cx)),
        )
}

/// 설정의 "확장" 탭.
pub fn settings_panel() -> Div {
    let policy = crate::policy::current();
    let supported = supported();
    STORE.with_borrow(|store| {
        let confirm = store.confirm_remove.clone();
        let mut panel = div().flex().flex_col();
        panel = panel.child(section(
            tr("ext.title"),
            button("install-extension", tr("ext.install_extension"))
                .when(!supported || !policy.extensions(), |b| b.opacity(0.4))
                .when(supported && policy.extensions(), |b| b.on_click(|_, _, cx| pick(true, cx))),
        ));
        if !policy.extensions() {
            panel = panel.child(muted(tr("policy.managed")).px(px(10.)));
        } else if !supported {
            panel = panel.child(
                div()
                    .px(px(10.))
                    .pb(px(6.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(tr("ext.unsupported"))
                    .child(muted(tr("ext.needs_macos"))),
            );
        } else if store.extensions.is_empty() {
            panel = panel.child(muted(tr("ext.empty")).px(px(10.)));
        }
        for e in store.extensions.iter().filter(|_| policy.extensions()) {
            let id = e.id.clone();
            // WebView2 has no call that opens an extension's popup.
            let opens_action = cfg!(target_os = "macos") && supported;
            let action = (opens_action && e.enabled && e.has_action).then(|| {
                button(SharedString::from(format!("act-{}", e.id)), tr("ext.open")).on_click(
                    move |_, _, _| {
                        #[cfg(target_os = "macos")]
                        webkit::perform_action(&id);
                        #[cfg(not(target_os = "macos"))]
                        let _ = &id;
                    },
                )
            });
            panel = panel.child(row(
                e.id.clone(),
                e.icon.clone(),
                e.name.clone(),
                if e.version.is_empty() {
                    e.id.clone()
                } else {
                    format!("{} · {}", e.version, e.id)
                },
                e.enabled,
                confirm.as_ref() == Some(&e.id),
                action,
            ));
        }
        panel = panel.child(section(
            tr("ext.scripts_title"),
            button("install-userscript", tr("ext.install_script"))
                .when(!policy.user_scripts(), |b| b.opacity(0.4))
                .when(policy.user_scripts(), |b| b.on_click(|_, _, cx| pick(false, cx))),
        ));
        if !policy.user_scripts() {
            panel = panel.child(muted(tr("policy.managed")).px(px(10.)));
        } else if store.scripts.is_empty() {
            panel = panel.child(muted(tr("ext.scripts_empty")).px(px(10.)));
        }
        for s in store.scripts.iter().filter(|_| policy.user_scripts()) {
            panel = panel.child(row(
                s.file.clone(),
                None,
                s.name.clone(),
                s.matches.join(" "),
                s.enabled,
                confirm.as_ref() == Some(&s.file),
                None,
            ));
        }
        panel
            .child(muted(tr("ext.reload_note")).px(px(10.)).pt(px(8.)))
            .children(store.error.clone().map(|e| {
                div()
                    .px(px(10.))
                    .pt(px(4.))
                    .text_size(px(12.))
                    .text_color(theme::deleted())
                    .child(e)
            }))
    })
}

/// The WebView2 side: one profile for the default tabs and one for each named session, each found through
/// its first tab and checked by itself.
#[cfg(target_os = "windows")]
mod webview2 {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::Path;
    use std::rc::Rc;

    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2BrowserExtension, ICoreWebView2Profile7,
    };

    use super::ProfileGate;
    use crate::extensions_win as profile;

    /// Answers of WebView2 keep the profile they belong to, so a late one for a deleted session cannot
    /// change the state of a new session with its name.
    struct Profile {
        webview: ICoreWebView2Profile7,
        loaded: RefCell<HashMap<String, ICoreWebView2BrowserExtension>>,
        gate: RefCell<ProfileGate>,
    }

    thread_local! {
        static PROFILES: RefCell<HashMap<Option<String>, Rc<Profile>>> = RefCell::new(HashMap::new());
        /// Held until the app ends.
        static LOCK: RefCell<Option<std::fs::File>> = const { RefCell::new(None) };
    }

    fn of(session: Option<&str>) -> Option<Rc<Profile>> {
        PROFILES.with_borrow(|profiles| profiles.get(&session.map(str::to_owned)).cloned())
    }

    fn all() -> Vec<Rc<Profile>> {
        PROFILES.with_borrow(|profiles| profiles.values().cloned().collect())
    }

    pub fn forget(session: &str) {
        PROFILES.with_borrow_mut(|profiles| profiles.remove(&Some(session.to_owned())));
    }

    /// Makes this the only cozzle that changes the extensions of the shared profiles: another one could
    /// add an extension that this one's gates do not see.
    fn lock_profiles() -> std::io::Result<()> {
        if LOCK.with_borrow(Option::is_some) {
            return Ok(());
        }
        let folder = crate::browser_data::data_dir().ok_or(std::io::ErrorKind::NotFound)?;
        std::fs::create_dir_all(&folder)?;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join("cozzle-extensions.lock"))?;
        file.try_lock()?;
        LOCK.set(Some(file));
        Ok(())
    }

    /// A profile that was never checked counts as reaching every page.
    pub fn reaches(session: Option<&str>, url: &str) -> bool {
        of(session).is_none_or(|profile| profile.gate.borrow().reaches(url))
    }

    /// Ids of the loaded extensions that reach `url`.
    pub fn reaching(session: Option<&str>, url: &str) -> Vec<String> {
        let Some(profile) = of(session) else { return Vec::new() };
        let gate = profile.gate.borrow();
        gate.loaded.iter().filter(|(_, reach)| reach.covers(url)).map(|(id, _)| id.clone()).collect()
    }

    pub fn gone(session: Option<&str>) -> u32 {
        of(session).map_or(0, |profile| profile.gate.borrow().gone)
    }

    pub fn unknown_ids(session: Option<&str>) -> Vec<String> {
        of(session).map(|profile| profile.gate.borrow().unknown.clone()).unwrap_or_default()
    }

    /// The first tab of a profile clears what a past run left there and adds the turned-on extensions; a
    /// later tab only drops everything when there are none left under a policy.
    pub fn attach(session: Option<&str>, webview: &ICoreWebView2) {
        if of(session).is_some() {
            if wanted().is_empty() {
                unload_all();
            }
            return;
        }
        // The next tab tries again, so an app that was just ending does not block this one for good.
        if let Err(error) = lock_profiles() {
            eprintln!("cozzle: another cozzle may use the browser extensions; fills stay off: {error}");
            return;
        }
        let found = match profile::profile(webview) {
            Ok(found) => found,
            Err(error) => {
                eprintln!("cozzle: this WebView2 runtime cannot run extensions: {error}");
                return;
            }
        };
        let this = Rc::new(Profile {
            webview: found,
            loaded: RefCell::default(),
            // Pages from before this check keep the stamp 0: another cozzle's extensions may run in them.
            gate: RefCell::new(ProfileGate { gone: 1, ..Default::default() }),
        });
        PROFILES.with_borrow_mut(|profiles| profiles.insert(session.map(str::to_owned), this.clone()));
        this.gate.borrow_mut().started();
        let answered = this.clone();
        let cleared = profile::clear(&this.webview, move |left| {
            let ok = left.is_ok();
            answered.gate.borrow_mut().cleared(left);
            if !ok {
                eprintln!("cozzle: could not clear the browser extensions; fills stay off");
                return;
            }
            // Read now: the user may have turned one on or off while this ran, and `load` waited.
            if let Ok(dir) = super::extensions_dir() {
                wanted().iter().for_each(|id| add(&answered, id, &dir.join(id)));
            }
        });
        if let Err(error) = cleared {
            this.gate.borrow_mut().cleared(Err(Vec::new()));
            eprintln!("cozzle: could not clear the browser extensions: {error}");
        }
    }

    /// The turned-on extensions, none when a policy forbids them.
    fn wanted() -> Vec<String> {
        if crate::policy::current().extensions() { super::enabled_ids() } else { Vec::new() }
    }

    /// Adds an extension to every profile in use. During a clean-up an add could go uncounted; `attach`
    /// adds it once that profile is clear.
    pub fn load(id: &str, dir: &Path) {
        for profile in all().iter().filter(|p| p.gate.borrow().cleared) {
            add(profile, id, dir);
        }
    }

    fn add(this: &Rc<Profile>, id: &str, dir: &Path) {
        // A manifest that cannot be read counts as reaching every page.
        let reach = super::read_manifest(dir)
            .map(|manifest| manifest.reach)
            .unwrap_or_else(|_| super::Reach::everywhere());
        let id = id.to_owned();
        this.gate.borrow_mut().adding(id.clone());
        let answered = this.clone();
        profile::add(&this.webview, dir, move |added| match added {
            Ok(extension) => {
                // It took the place of WebView2's own, which the clean-up could then mistake it for.
                let is_copy = super::BUILT_IN.contains(&profile::id(&extension).as_str());
                if is_copy {
                    eprintln!("cozzle: the extension {id} has the id of one of WebView2's own; it is not used");
                }
                answered.loaded.borrow_mut().insert(id.clone(), extension);
                let wanted = answered.gate.borrow_mut().added(id.clone(), Some(reach)) && !is_copy;
                // The policy or the user may have turned it off while it was being added.
                let still_on = crate::policy::current().extensions() && super::enabled_ids().contains(&id);
                if !(wanted && still_on) {
                    remove(&answered, &id);
                }
            }
            Err(error) => {
                answered.gate.borrow_mut().added(id.clone(), None);
                eprintln!("cozzle: WebView2 did not add the extension {id}: {error}");
            }
        });
    }

    pub fn unload(id: &str) {
        all().iter().for_each(|profile| remove(profile, id));
    }

    fn remove(this: &Rc<Profile>, id: &str) {
        // Taken out in a statement of its own: WebView2 may answer at once, and the answer borrows it too.
        let extension = this.loaded.borrow_mut().remove(id);
        let Some(extension) = extension else {
            this.gate.borrow_mut().withdraw(id);
            return;
        };
        this.gate.borrow_mut().started();
        let (id, kept, answered) = (id.to_owned(), extension.clone(), this.clone());
        profile::remove(&extension, move |removed| {
            let ok = removed.is_ok();
            if !ok {
                // Still loaded: keep it, so the gate and a later unload see it.
                answered.loaded.borrow_mut().entry(id.clone()).or_insert(kept);
                eprintln!("cozzle: WebView2 did not remove the extension {id}");
            }
            let is_back = answered.loaded.borrow().contains_key(&id);
            answered.gate.borrow_mut().removed(&id, ok, is_back);
        });
    }

    pub fn unload_all() {
        for profile in all() {
            profile.gate.borrow_mut().withdraw_all();
            let ids: Vec<String> = profile.loaded.borrow().keys().cloned().collect();
            ids.iter().for_each(|id| remove(&profile, id));
        }
    }
}

/// 웹킷 쪽 확장 실행(macOS 15.4+).
#[cfg(target_os = "macos")]
mod webkit {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::path::Path;

    use block2::{DynBlock, RcBlock};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{MainThreadMarker, MainThreadOnly, available, class, define_class, msg_send};
    use objc2_foundation::{NSError, NSPoint, NSRect, NSSize, NSString, NSURL};
    use objc2_web_kit::{
        WKWebExtension, WKWebExtensionAction, WKWebExtensionContext,
        WKWebExtensionContextPermissionStatus, WKWebExtensionController,
        WKWebExtensionControllerConfiguration, WKWebExtensionControllerDelegate,
        WKWebViewConfiguration,
    };

    thread_local! {
        static CONTROLLER: RefCell<Option<(Retained<WKWebExtensionController>, Retained<Delegate>)>> =
            const { RefCell::new(None) };
        static CONTEXTS: RefCell<HashMap<String, Retained<WKWebExtensionContext>>> =
            RefCell::new(HashMap::new());
        /// The newest load or unload of each extension. The answer of an older load is dropped, or an
        /// extension removed or replaced meanwhile would run without being listed.
        static TURNS: RefCell<HashMap<String, u32>> = RefCell::new(HashMap::new());
    }

    fn next_turn(id: &str) -> u32 {
        TURNS.with_borrow_mut(|turns| {
            let turn = turns.entry(id.to_owned()).or_default();
            *turn += 1;
            *turn
        })
    }

    pub fn supported() -> bool {
        available!(macos = 15.4)
    }

    /// 올려 둔 확장 중 이 주소에 넣을 content script·stylesheet가 있는 것이 있는지.
    pub fn injects_into(url: &str) -> bool {
        let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) else {
            return false;
        };
        CONTEXTS.with_borrow(|contexts| {
            contexts
                .values()
                // SAFETY: 메인 스레드에서 부르고, url은 살아 있는 NSURL이다.
                .any(|context| unsafe { context.hasInjectedContentForURL(&url) })
        })
    }

    /// Whether the extension `id` has content for this very address.
    pub fn injects(id: &str, url: &str) -> bool {
        let Some(url) = NSURL::URLWithString(&NSString::from_str(url)) else {
            return false;
        };
        CONTEXTS.with_borrow(|contexts| {
            // SAFETY: on the main thread, with a live NSURL.
            contexts.get(id).is_some_and(|context| unsafe { context.hasInjectedContentForURL(&url) })
        })
    }

    pub fn is_loaded(id: &str) -> bool {
        CONTEXTS.with_borrow(|contexts| contexts.contains_key(id))
    }

    /// 앱 하나에 하나. 처음 부를 때 만든다.
    fn controller(mtm: MainThreadMarker) -> Option<Retained<WKWebExtensionController>> {
        if !supported() {
            return None;
        }
        CONTROLLER.with_borrow_mut(|slot| {
            let (controller, _) = slot.get_or_insert_with(|| {
                // SAFETY: macOS 15.4+인 것을 위에서 확인했고 메인 스레드다.
                unsafe {
                    let config = WKWebExtensionControllerConfiguration::defaultConfiguration(mtm);
                    let controller = WKWebExtensionController::initWithConfiguration(
                        WKWebExtensionController::alloc(mtm),
                        &config,
                    );
                    let delegate = Delegate::new(mtm);
                    controller.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                    (controller, delegate)
                }
            });
            Some(controller.clone())
        })
    }

    pub fn webview_configuration(session: Option<&str>) -> Option<Retained<WKWebViewConfiguration>> {
        let mtm = MainThreadMarker::new()?;
        let controller = controller(mtm)?;
        let store = crate::browser_data::data_store(session)?;
        // SAFETY: main thread, macOS 15.4+; `store` is a WKWebsiteDataStore.
        unsafe {
            let config = WKWebViewConfiguration::new(mtm);
            config.setWebExtensionController(Some(&controller));
            let _: () = objc2::msg_send![&config, setWebsiteDataStore: &*store];
            Some(config)
        }
    }

    fn report(message: String) {
        super::STORE.with_borrow_mut(|store| store.error = Some(message));
    }

    /// 폴더의 확장을 읽어 올린다. 사용자가 고른 것이라 요청한 권한과 주소를 모두 허락한다.
    pub fn load(id: &str, dir: &Path) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(controller) = controller(mtm) else {
            return;
        };
        let id = id.to_string();
        let turn = next_turn(&id);
        let block = RcBlock::new(move |extension: *mut WKWebExtension, error: *mut NSError| {
            if TURNS.with_borrow(|turns| turns.get(&id) != Some(&turn)) {
                return;
            }
            // SAFETY: 웹킷이 넘긴 값은 nil이거나 살아 있는 객체다.
            let Some(extension) = (unsafe { extension.as_ref() }) else {
                let why = unsafe { error.as_ref() }
                    .map(|e| e.localizedDescription().to_string())
                    .unwrap_or_default();
                report(crate::i18n::tr_args(
                    "ext.error.load",
                    &[("id", &id), ("error", &why)],
                ));
                return;
            };
            // SAFETY: 메인 스레드에서 웹킷이 부른 완료 처리기다.
            unsafe {
                let context = WKWebExtensionContext::contextForExtension(extension);
                context.setUniqueIdentifier(&NSString::from_str(&id));
                let granted = WKWebExtensionContextPermissionStatus::GrantedExplicitly;
                for permission in extension.requestedPermissions().iter() {
                    context.setPermissionStatus_forPermission(granted, &permission);
                }
                for pattern in extension.allRequestedMatchPatterns().iter() {
                    context.setPermissionStatus_forMatchPattern(granted, &pattern);
                }
                if let Err(error) = controller.loadExtensionContext_error(&context) {
                    report(crate::i18n::tr_args(
                        "ext.error.enable",
                        &[
                            ("id", &id),
                            ("error", &error.localizedDescription().to_string()),
                        ],
                    ));
                    return;
                }
                if CONTEXTS.with_borrow_mut(|contexts| contexts.insert(id.clone(), context)).is_some() {
                    went();
                }
            }
        });
        let path = NSString::from_str(&dir.to_string_lossy());
        // SAFETY: 파일 주소와 완료 처리기를 넘긴다. 메인 스레드다.
        unsafe {
            let url = NSURL::fileURLWithPath_isDirectory(&path, true);
            WKWebExtension::extensionWithResourceBaseURL_completionHandler(&url, &block, mtm);
        }
    }

    pub fn unload(id: &str) {
        next_turn(id);
        let Some(context) = CONTEXTS.with_borrow_mut(|contexts| contexts.remove(id)) else {
            return;
        };
        let Some(controller) = MainThreadMarker::new().and_then(controller) else {
            return;
        };
        // SAFETY: 이 controller에 올린 context다.
        if let Err(error) = unsafe { controller.unloadExtensionContext_error(&context) } {
            // Still loaded, so it still counts.
            eprintln!("cozzle: WebKit did not unload the extension {id}: {}", error.localizedDescription());
            CONTEXTS.with_borrow_mut(|contexts| {
                contexts.entry(id.to_owned()).or_insert(context);
            });
            return;
        }
        went();
    }

    fn went() {
        super::GONE.set(super::GONE.get().saturating_add(1));
    }

    /// 툴바 단추를 누른 것처럼. 팝업이 있으면 웹킷이 읽은 뒤 delegate로 보여 달라고 한다.
    pub fn perform_action(id: &str) {
        CONTEXTS.with_borrow(|contexts| {
            if let Some(context) = contexts.get(id) {
                // SAFETY: 올린 context, 메인 스레드.
                unsafe { context.performActionForTab(None) };
            }
        });
    }

    /// 팝업을 지금 마우스 자리(방금 누른 "열기" 단추)에 띄운다.
    fn show_popup(action: &WKWebExtensionAction) {
        // SAFETY: AppKit 객체를 메인 스레드에서 다룬다. 값이 없으면 띄우지 않는다.
        unsafe {
            let popover: Option<Retained<AnyObject>> = msg_send![action, popupPopover];
            let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
            let key: Option<Retained<AnyObject>> = msg_send![&app, keyWindow];
            let window: Option<Retained<AnyObject>> = key.or_else(|| msg_send![&app, mainWindow]);
            let (Some(popover), Some(window)) = (popover, window) else {
                return;
            };
            let view: Option<Retained<AnyObject>> = msg_send![&window, contentView];
            let Some(view) = view else {
                return;
            };
            let mouse: NSPoint = msg_send![class!(NSEvent), mouseLocation];
            let in_window: NSPoint = msg_send![&window, convertPointFromScreen: mouse];
            let none: Option<&AnyObject> = None;
            let point: NSPoint = msg_send![&view, convertPoint: in_window, fromView: none];
            let flipped: bool = msg_send![&view, isFlipped];
            // NSRectEdge: MinY=1, MaxY=3. 단추 아래에 띄운다.
            let edge: usize = if flipped { 3 } else { 1 };
            let rect = NSRect::new(point, NSSize::new(1., 1.));
            let _: () =
                msg_send![&popover, showRelativeToRect: rect, ofView: &*view, preferredEdge: edge];
        }
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "CozzleWebExtensionDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl WKWebExtensionControllerDelegate for Delegate {
            #[unsafe(method(webExtensionController:presentPopupForAction:forExtensionContext:completionHandler:))]
            fn present_popup(
                &self,
                _controller: &WKWebExtensionController,
                action: &WKWebExtensionAction,
                _context: &WKWebExtensionContext,
                done: &DynBlock<dyn Fn(*mut NSError)>,
            ) {
                show_popup(action);
                done.call((std::ptr::null_mut(),));
            }
        }
    );

    impl Delegate {
        fn new(mtm: MainThreadMarker) -> Retained<Self> {
            // SAFETY: NSObject의 init.
            unsafe { msg_send![Self::alloc(mtm), init] }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{
        STORE, Store, applies, crx_zip, install_user_script, list_json, match_pattern,
        ProfileGate, parse_header, reach, read_manifest, slug, tr, unpack, user_script_code,
    };

    fn only(host: &str) -> super::Reach {
        super::Reach(vec![(vec![format!("https://{host}/*")], Vec::new())])
    }

    /// A fresh temp folder for one test, removed on drop.
    struct Temp(PathBuf);

    impl Temp {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("cozzle-ext-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn an_add_that_replaces_an_extension_counts_as_one_that_went() {
        let reach = |host: &str| Some(only(host));
        let mut gate = ProfileGate::default();
        gate.cleared(Ok(false));
        gate.adding("x".into());
        gate.added("x".into(), reach("a.test"));
        assert_eq!(gate.gone, 0, "the first one replaced nothing");
        // The update no longer reaches a.test, but the old version still runs in its open pages.
        gate.adding("x".into());
        gate.added("x".into(), reach("b.test"));
        assert!(!gate.reaches("https://a.test/login"));
        assert_eq!(gate.gone, 1);
        // A removal counts once it worked; so does what a past run left.
        gate.started();
        gate.removed("x", false, true);
        assert_eq!(gate.gone, 1);
        gate.started();
        gate.removed("x", true, false);
        assert_eq!(gate.gone, 2);
        let mut kept = ProfileGate::default();
        kept.cleared(Ok(true));
        assert_eq!(kept.gone, 1);
    }

    #[test]
    fn an_answer_after_a_good_start_is_heard_once() {
        let heard = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let log = heard.clone();
        let done = super::once(move |value: Result<(), &str>| log.borrow_mut().push(value));
        let answer = done.clone();
        let started: Result<(), &str> = Ok(());
        if let Err(error) = started {
            done(Err(error));
        }
        drop(done);
        assert!(heard.borrow().is_empty());
        answer(Ok(()));
        answer(Err("again"));
        assert_eq!(*heard.borrow(), [Ok(())]);
    }

    #[test]
    fn a_reinstall_never_counts_less_than_what_may_run() {
        let page = "https://a.test/login";
        let other = || Some(only("b.test"));
        let mut gate = ProfileGate::default();
        gate.cleared(Ok(false));
        gate.adding("x".into());
        assert!(gate.added("x".into(), other()));
        assert!(!gate.reaches(page));
        // Neither the removal nor the add of the new files worked: the reach is unknown.
        gate.started();
        gate.removed("x", false, true);
        gate.adding("x".into());
        assert!(!gate.added("x".into(), None));
        assert!(gate.reaches(page));
        // Two adds are out: one answer does not settle the other.
        let mut gate = ProfileGate::default();
        gate.cleared(Ok(false));
        gate.adding("x".into());
        gate.adding("x".into());
        assert!(gate.added("x".into(), other()));
        assert!(gate.reaches(page));
        assert!(gate.added("x".into(), other()));
        assert!(!gate.reaches(page));
    }

    #[test]
    fn the_clean_up_accepts_built_ins_only_after_a_second_pass() {
        let left = |built_in, others: &[&str]| super::Left {
            removed: false,
            built_in,
            others: others.iter().map(|id| id.to_string()).collect(),
        };
        assert_eq!(left(false, &[]).verdict(None), Some(Ok(false)));
        assert_eq!(left(true, &[]).verdict(None), None);
        assert_eq!(left(true, &[]).verdict(Some(false)), Some(Ok(false)));
        assert_eq!(left(true, &[]).verdict(Some(true)), Some(Ok(true)), "the first pass removed one");
        for first in [None, Some(false), Some(true)] {
            assert_eq!(left(true, &["abc"]).verdict(first), Some(Err(vec!["abc".to_owned()])));
        }
    }

    #[test]
    fn only_an_extension_webview2_refuses_to_remove_is_its_own() {
        const E_FAIL: i32 = 0x8000_4005_u32 as i32;
        const E_ACCESSDENIED: i32 = 0x8007_0005_u32 as i32;
        for id in super::BUILT_IN {
            assert!(super::is_built_in(id, E_FAIL));
            assert!(!super::is_built_in(id, E_ACCESSDENIED), "another error says nothing");
        }
        for id in ["", "mdncillkodinopemljhemenebhikdoej", "Microsoft Edge PDF Viewer"] {
            assert!(!super::is_built_in(id, E_FAIL), "{id}");
        }
    }

    #[test]
    fn manifest_gives_name_version_largest_icon_and_action() {
        let t = Temp::new("manifest");
        write(
            &t.0.join("manifest.json"),
            &format!(
                "\u{feff}{}",
                r#"{"name": "Dark Reader", "version": "4.9", "action": {},
                    "icons": {"16": "/i16.png", "128": "i128.png", "x": "bad.png"}}"#
            ),
        );
        let ext = read_manifest(&t.0).unwrap();
        assert_eq!((ext.name.as_str(), ext.version.as_str()), ("Dark Reader", "4.9"));
        assert_eq!(ext.icon, Some(t.0.join("i128.png")));
        assert!(ext.has_action && ext.enabled);
    }

    #[test]
    fn manifest_name_comes_from_the_default_locale() {
        let t = Temp::new("locale");
        write(
            &t.0.join("manifest.json"),
            r#"{"name": "__MSG_appName__", "default_locale": "ko"}"#,
        );
        write(
            &t.0.join("_locales/ko/messages.json"),
            r#"{"APPNAME": {"message": "다크 모드"}}"#,
        );
        let ext = read_manifest(&t.0).unwrap();
        assert_eq!(ext.name, "다크 모드");
        assert!(!ext.has_action && ext.icon.is_none());
        // A missing message falls back to the key itself.
        std::fs::remove_file(t.0.join("_locales/ko/messages.json")).unwrap();
        assert_eq!(read_manifest(&t.0).unwrap().name, "appName");
    }

    #[test]
    fn manifest_without_a_file_or_name_is_refused() {
        let t = Temp::new("noname");
        assert_eq!(read_manifest(&t.0).err().as_deref(), Some(tr("ext.error.no_manifest")));
        write(&t.0.join("manifest.json"), r#"{"version": "1"}"#);
        assert_eq!(read_manifest(&t.0).err().as_deref(), Some(tr("ext.error.no_name")));
        write(&t.0.join("manifest.json"), "{");
        assert!(read_manifest(&t.0).is_err());
    }

    #[test]
    fn folder_is_copied_and_a_single_inner_folder_is_found() {
        let t = Temp::new("unpackdir");
        let source = t.0.join("src");
        write(&source.join("ext/manifest.json"), r#"{"name": "A"}"#);
        write(&source.join("ext/js/a.js"), "1");
        let found = unpack(&source, &t.0.join("staging")).unwrap();
        assert_eq!(found, t.0.join("staging/ext"));
        assert_eq!(std::fs::read_to_string(found.join("js/a.js")).unwrap(), "1");
        // The manifest at the top is used directly.
        let flat = unpack(&source.join("ext"), &t.0.join("flat")).unwrap();
        assert_eq!(flat, t.0.join("flat"));
    }

    #[test]
    fn folder_without_one_manifest_is_refused() {
        let t = Temp::new("unpacknone");
        let source = t.0.join("src");
        write(&source.join("a/manifest.json"), "{}");
        write(&source.join("b/manifest.json"), "{}");
        let error = unpack(&source, &t.0.join("staging")).unwrap_err();
        assert_eq!(error, tr("ext.error.no_manifest"));
    }

    #[test]
    fn only_zip_and_crx_files_are_unpacked() {
        let t = Temp::new("unpackfile");
        let text = t.0.join("readme.txt");
        write(&text, "hi");
        assert_eq!(unpack(&text, &t.0.join("s1")).unwrap_err(), tr("ext.error.pick"));
        let fake = t.0.join("fake.crx");
        write(&fake, "not a zip");
        assert_eq!(unpack(&fake, &t.0.join("s2")).unwrap_err(), tr("ext.error.not_zip"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn zip_is_unpacked_to_its_manifest_folder() {
        let t = Temp::new("unpackzip");
        write(&t.0.join("pack/ext/manifest.json"), r#"{"name": "Zipped"}"#);
        let zip = t.0.join("ext.zip");
        let ok = std::process::Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(t.0.join("pack/ext"))
            .arg(&zip)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let staging = t.0.join("staging");
        let found = unpack(&zip, &staging).unwrap();
        assert_eq!(read_manifest(&found).unwrap().name, "Zipped");
        // The temporary archive next to the staging folder is gone.
        assert!(!staging.with_extension("zip").exists());
        // A broken zip after a valid header fails to unpack.
        let broken = t.0.join("broken.zip");
        write(&broken, "PK\u{3}\u{4}garbage");
        assert_eq!(unpack(&broken, &t.0.join("s3")).unwrap_err(), tr("ext.error.unzip"));
    }

    const SCRIPT: &str = "// ==UserScript==\n// @name Wide Pages\n// @match https://*.example.test/*\n// ==/UserScript==\ndocument.body.style.maxWidth = 'none';\n";

    #[test]
    fn installed_user_script_runs_only_on_its_pages() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::installed_user_script_runs_only_on_its_pages"
        )) else {
            return;
        };
        let source = home.join("wide.user.js");
        std::fs::write(&source, SCRIPT).unwrap();
        assert_eq!(install_user_script(&source).unwrap(), "Wide Pages");
        let file = home.join(".config/cozzle/userscripts/wide-pages.user.js");
        assert_eq!(std::fs::read_to_string(file).unwrap(), SCRIPT);
        // The store is read on first use, after the install.
        let code = user_script_code("https://docs.example.test/a").unwrap();
        assert!(code.contains("maxWidth") && code.contains("\"Wide Pages\""), "{code}");
        assert!(user_script_code("https://other.test/").is_none());
        assert!(super::injects_into(None, "https://docs.example.test/a"));
        assert_eq!(super::injectors(None, "https://docs.example.test/a"), ["Wide Pages"]);
        let list = list_json();
        assert_eq!(list["userScripts"][0]["file"], "wide-pages.user.js");
        assert_eq!(list["userScripts"][0]["enabled"], true);
        assert_eq!(list["extensions"], serde_json::json!([]));
    }

    #[test]
    fn user_scripts_without_header_or_match_are_refused() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::user_scripts_without_header_or_match_are_refused"
        )) else {
            return;
        };
        let plain = home.join("plain.user.js");
        std::fs::write(&plain, "alert(1)").unwrap();
        assert_eq!(install_user_script(&plain).unwrap_err(), tr("ext.error.no_header"));
        let nowhere = home.join("nowhere.user.js");
        std::fs::write(&nowhere, "// ==UserScript==\n// @name X\n// ==/UserScript==\n").unwrap();
        assert_eq!(install_user_script(&nowhere).unwrap_err(), tr("ext.error.no_match"));
        assert!(install_user_script(&home.join("missing.user.js")).is_err());
        assert!(!home.join(".config/cozzle/userscripts").exists());
    }

    #[test]
    fn turned_off_items_stay_off_after_a_reload() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::turned_off_items_stay_off_after_a_reload"
        )) else {
            return;
        };
        let source = home.join("wide.user.js");
        std::fs::write(&source, SCRIPT).unwrap();
        install_user_script(&source).unwrap();
        write(&home.join(".config/cozzle/extensions/dark/manifest.json"), r#"{"name": "Dark", "version": "1"}"#);
        // Hidden folders (an install in progress) are not extensions.
        write(&home.join(".config/cozzle/extensions/.installing/manifest.json"), r#"{"name": "Half"}"#);
        let mut store = Store::load();
        assert_eq!(store.extensions.len(), 1);
        assert_eq!((store.extensions[0].id.as_str(), store.extensions[0].enabled), ("dark", true));
        store.extensions[0].enabled = false;
        store.scripts[0].enabled = false;
        store.save().unwrap();
        let back = Store::load();
        assert!(!back.extensions[0].enabled && !back.scripts[0].enabled);
        let saved = std::fs::read_to_string(home.join(".config/cozzle/extensions.json")).unwrap();
        assert!(saved.contains("dark") && saved.contains("wide-pages.user.js"), "{saved}");
        // A turned-off script is not injected.
        STORE.with_borrow_mut(|s| *s = Store::load());
        assert!(user_script_code("https://docs.example.test/a").is_none());
    }

    #[test]
    fn slug_of_symbols_only_falls_back() {
        assert_eq!(slug("!!!"), "extension");
        assert_eq!(slug("Ünï Côde"), "ünï-côde");
    }

    #[test]
    fn profile_gate_fails_closed_until_confirmed() {
        let mut gate = ProfileGate::default();
        let page = "https://a.test/login";
        // Before the profile is confirmed clear, every page counts as reached.
        assert!(gate.reaches(page));
        gate.started();
        assert!(gate.reaches(page));
        gate.cleared(Ok(false));
        assert!(!gate.reaches(page));
        // An add without an answer counts; a refused add does not load anything.
        gate.adding("other".into());
        assert!(gate.reaches(page));
        assert!(gate.added("other".into(), Some(only("b.test"))));
        assert!(!gate.reaches(page));
        assert!(gate.reaches("https://b.test/x"));
        gate.adding("refused".into());
        assert!(!gate.added("refused".into(), None));
        assert!(!gate.reaches(page));
        // Turned off while its add was out: it lands counted, and the caller removes it.
        gate.adding("late".into());
        gate.withdraw_all();
        assert!(!gate.added("late".into(), Some(super::Reach::everywhere())));
        assert!(gate.reaches(page), "counted until the removal answers");
        gate.started();
        gate.removed("late", true, false);
        assert!(!gate.reaches(page));
        gate.adding("one".into());
        gate.withdraw("one");
        assert!(!gate.added("one".into(), Some(Default::default())));
        // A failed removal keeps the extension counted; a working one drops it.
        gate.started();
        assert!(gate.reaches(page));
        gate.removed("other", false, false);
        assert!(gate.reaches("https://b.test/x"));
        gate.started();
        gate.removed("other", true, false);
        assert!(!gate.reaches("https://b.test/x"));
        // A failed clear stays closed.
        let mut failed = ProfileGate::default();
        failed.started();
        failed.cleared(Err(vec!["abc".into()]));
        assert!(failed.reaches(page));
        assert_eq!(failed.unknown, ["abc"], "the message names it");
    }

    #[test]
    fn reach_covers_content_scripts_and_host_permissions() {
        let manifest = serde_json::json!({
            "content_scripts": [{ "matches": ["https://a.test/app/*"] }],
            "host_permissions": ["https://*.b.test/api"],
            "permissions": ["storage"],
        });
        let pages = reach(&manifest);
        assert!(pages.covers("https://a.test/app/x"));
        // Its script stays when the page moves to another path in place.
        assert!(pages.covers("https://a.test/login"));
        assert!(!pages.covers("https://b.a.test/app/x"));
        // A site left out as a whole stays free, a path that is left out does not.
        let wide = serde_json::json!({ "content_scripts": [{
            "matches": ["<all_urls>"], "exclude_matches": ["*://mail.test/*", "*://a.test/login*"],
        }] });
        assert!(!reach(&wide).covers("https://mail.test/login"));
        assert!(reach(&wide).covers("https://a.test/in?next=https://mail.test/inbox"), "the host counts, not the query");
        let odd = serde_json::json!({ "content_scripts": [{ "matches": ["https://A.test:443/*", "https://b.test:*/*"] }] });
        assert!(reach(&odd).covers("https://a.test/") && reach(&odd).covers("https://b.test/"));
        let umlaut = serde_json::json!({ "content_scripts": [{ "matches": ["https://b\u{fc}cher.test/*"] }] });
        assert!(reach(&umlaut).covers("https://xn--bcher-kva.test/login"));
        assert!(reach(&wide).covers("https://a.test/login"));
        // A host permission covers the whole site, whatever path it names.
        assert_eq!(pages.covers("https://x.b.test/login"), !cfg!(target_os = "macos"));
        assert!(!pages.covers("https://c.test/"));
        let active = serde_json::json!({ "permissions": ["activeTab"] });
        assert_eq!(reach(&active).covers("https://any.test/"), !cfg!(target_os = "macos"));
        assert!(!reach(&serde_json::json!({})).covers("https://a.test/"));
        // The message names the extension.
        let extension = super::Extension {
            id: "x".into(),
            name: "Reader".into(),
            version: String::new(),
            icon: None,
            enabled: true,
            has_action: false,
            reach: pages,
        };
        let store = Store { extensions: vec![extension], ..Default::default() };
        let names = |url: &str| super::names(&store, true, |e| e.reach.covers(url), url);
        assert_eq!(names("https://a.test/login"), ["Reader"]);
        assert!(names("https://c.test/").is_empty());
    }

    #[test]
    fn matches_patterns() {
        assert!(match_pattern("<all_urls>", "https://a.com/x"));
        assert!(!match_pattern("<all_urls>", "about:blank"));
        assert!(match_pattern("*://*.example.com/*", "https://example.com/"));
        assert!(match_pattern(
            "*://*.example.com/*",
            "http://a.b.example.com/p?q=1"
        ));
        assert!(!match_pattern(
            "*://*.example.com/*",
            "https://badexample.com/"
        ));
        assert!(!match_pattern("*://*.example.com/*", "ftp://example.com/"));
        assert!(match_pattern(
            "http://localhost/*",
            "http://localhost:3000/a"
        ));
        assert!(!match_pattern(
            "http://localhost:8000/*",
            "http://localhost:3000/a"
        ));
        assert!(match_pattern(
            "https://a.com/foo*bar",
            "https://a.com/fooXXbar"
        ));
        assert!(!match_pattern(
            "https://a.com/foo*bar",
            "https://a.com/fooXXbaz"
        ));
        assert!(match_pattern("file:///*", "file:///tmp/a.html"));
    }

    #[test]
    fn reads_userscript_header() {
        let code = "// ==UserScript==\n// @name  테두리\n// @match https://*/*\n// @match http://localhost/*\n// ==/UserScript==\nalert(1)";
        let (name, matches, _) = parse_header(code).unwrap();
        assert_eq!(name.as_deref(), Some("테두리"));
        assert_eq!(matches, ["https://*/*", "http://localhost/*"]);
        assert!(parse_header("alert(1)").is_none());
    }

    #[test]
    fn excludes_keep_a_script_out() {
        let code = "// ==UserScript==\n// @match https://*/*\n// @exclude https://bank.test/*\n// @exclude-match https://*.mail.test/*\n// ==/UserScript==\n";
        let (_, matches, excludes) = parse_header(code).unwrap();
        assert!(applies(&matches, &excludes, "https://news.test/a"));
        assert!(!applies(&matches, &excludes, "https://bank.test/login"));
        assert!(!applies(&matches, &excludes, "https://x.mail.test/inbox"));
        assert!(!applies(&matches, &excludes, "http://news.test/a"));
    }

    #[test]
    fn strips_crx_header() {
        let zip = b"PK\x03\x04rest";
        let mut v3 = b"Cr24".to_vec();
        v3.extend(3u32.to_le_bytes());
        v3.extend(2u32.to_le_bytes());
        v3.extend([0, 0]);
        v3.extend(zip);
        assert_eq!(crx_zip(&v3), Some(&zip[..]));
        let mut v2 = b"Cr24".to_vec();
        v2.extend(2u32.to_le_bytes());
        v2.extend(1u32.to_le_bytes());
        v2.extend(1u32.to_le_bytes());
        v2.extend([0, 0]);
        v2.extend(zip);
        assert_eq!(crx_zip(&v2), Some(&zip[..]));
        assert_eq!(crx_zip(zip), Some(&zip[..]));
        assert_eq!(crx_zip(b"Cr24\x03\0\0\0\xff\xff\xff\xff"), None);
        assert_eq!(slug("My Ext! 2"), "my-ext--2");
    }

    /// The Extensions settings page alone in a test window.
    struct Panel;

    impl gpui_kit::Render for Panel {
        fn render(&mut self, _: &mut gpui_kit::Window, _: &mut gpui_kit::Context<Self>) -> impl gpui_kit::IntoElement {
            super::settings_panel()
        }
    }

    fn draw(cx: &mut gpui_kit::TestAppContext, window: gpui_kit::AnyWindowHandle) {
        crate::app::test_ui::settle(cx, window);
    }

    #[gpui_kit::test]
    fn the_panel_installs_a_picked_folder_and_script(cx: &mut gpui_kit::TestAppContext) {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::the_panel_installs_a_picked_folder_and_script"
        )) else {
            return;
        };
        let (window, _) = crate::app::test_ui::open(cx, |_, _| Panel);
        // An empty store draws its empty notes.
        STORE.with_borrow_mut(|s| *s = Store::load());
        draw(cx, window);
        // The picker for an extension takes folders; the chosen one is copied in under its slug.
        write(&home.join("picked/manifest.json"), r#"{"name": "Dark Mode", "version": "2", "action": {}}"#);
        cx.update(|cx| super::pick(true, cx));
        let folder = home.join("picked");
        cx.simulate_path_prompt_response(move |options| {
            assert!(options.directories && options.files);
            Some(vec![folder])
        });
        draw(cx, window);
        assert!(home.join(".config/cozzle/extensions/dark-mode/manifest.json").is_file());
        assert!(!home.join(".config/cozzle/extensions/.installing").exists());
        assert_eq!(list_json()["extensions"][0]["name"], "Dark Mode");
        // Installing the same name again replaces it.
        write(&home.join("again/manifest.json"), r#"{"name": "Dark Mode", "version": "3"}"#);
        assert_eq!(super::install_extension(&home.join("again")).unwrap(), "Dark Mode");
        assert_eq!(super::read_manifest(&home.join(".config/cozzle/extensions/dark-mode")).unwrap().version, "3");
        // A script picked from a file; a refused file shows its error on the page.
        std::fs::write(home.join("wide.user.js"), SCRIPT).unwrap();
        cx.update(|cx| super::pick(false, cx));
        let script = home.join("wide.user.js");
        cx.simulate_path_prompt_response(move |options| {
            assert!(!options.directories);
            Some(vec![script])
        });
        draw(cx, window);
        assert_eq!(list_json()["userScripts"][0]["name"], "Wide Pages");
        std::fs::write(home.join("bare.user.js"), "alert(1)").unwrap();
        cx.update(|cx| super::pick(false, cx));
        let bare = home.join("bare.user.js");
        cx.simulate_path_prompt_response(move |_| Some(vec![bare]));
        draw(cx, window);
        assert_eq!(STORE.with_borrow(|s| s.error.clone()).as_deref(), Some(tr("ext.error.no_header")));
        // A cancelled picker changes nothing.
        cx.update(|cx| super::pick(false, cx));
        cx.simulate_path_prompt_response(|_| None);
        draw(cx, window);
        assert_eq!(list_json()["userScripts"].as_array().map(Vec::len), Some(1));
    }

    #[gpui_kit::test]
    fn switching_off_and_removing_take_effect_and_removal_asks_twice(cx: &mut gpui_kit::TestAppContext) {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::switching_off_and_removing_take_effect_and_removal_asks_twice"
        )) else {
            return;
        };
        let source = home.join("wide.user.js");
        std::fs::write(&source, SCRIPT).unwrap();
        install_user_script(&source).unwrap();
        write(&home.join(".config/cozzle/extensions/dark/manifest.json"), r#"{"name": "Dark", "action": {}}"#);
        STORE.with_borrow_mut(|s| *s = Store::load());
        let (window, _) = crate::app::test_ui::open(cx, |_, _| Panel);
        let file = "wide-pages.user.js".to_owned();
        cx.update(|cx| super::set_enabled(file.clone(), false, cx));
        cx.update(|cx| super::set_enabled("dark".into(), false, cx));
        draw(cx, window);
        let list = list_json();
        assert_eq!((list["userScripts"][0]["enabled"].clone(), list["extensions"][0]["enabled"].clone()), (false.into(), false.into()));
        let saved = std::fs::read_to_string(home.join(".config/cozzle/extensions.json")).unwrap();
        assert!(saved.contains("dark") && saved.contains(&file), "{saved}");
        cx.update(|cx| super::set_enabled("dark".into(), true, cx));
        assert_eq!(list_json()["extensions"][0]["enabled"], true);
        // The first press only asks; the second deletes the file.
        cx.update(|cx| super::remove(file.clone(), cx));
        draw(cx, window);
        assert_eq!(STORE.with_borrow(|s| s.confirm_remove.clone()), Some(file.clone()));
        assert!(home.join(".config/cozzle/userscripts").join(&file).exists());
        cx.update(|cx| super::remove(file.clone(), cx));
        assert!(!home.join(".config/cozzle/userscripts").join(&file).exists());
        assert_eq!(list_json()["userScripts"], serde_json::json!([]));
        // An extension is removed as a folder.
        cx.update(|cx| super::remove("dark".into(), cx));
        cx.update(|cx| super::remove("dark".into(), cx));
        draw(cx, window);
        assert!(!home.join(".config/cozzle/extensions/dark").exists());
        assert_eq!(STORE.with_borrow(|s| s.error.clone()), None);
        // Removing what is already gone reports why.
        cx.update(|cx| super::remove("ghost.user.js".into(), cx));
        cx.update(|cx| super::remove("ghost.user.js".into(), cx));
        draw(cx, window);
        assert!(STORE.with_borrow(|s| s.error.is_some()));
    }
}
