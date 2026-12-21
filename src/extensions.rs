//! 브라우저 확장(WebExtension)과 사용자 스크립트(.user.js).
//!
//! 사용자가 설정의 "확장" 탭에서 직접 고른 것만 들인다. 에이전트 CLI는 목록만 본다.
//! An item runs only after the user agreed to what it can read and to its exact files (`ext_consent`).
//! Agreed ones stay on every page they ask for, sign-in pages included.
//! 확장은 macOS 15.4+의 WebKit WebExtension 기능, Windows는 WebView2 프로필 확장(`extensions_win`)으로 돌린다. 고른 폴더·.zip·.crx는
//! `~/.config/cozzle/extensions/<id>`에 풀어 두고 다음 실행 때 다시 읽는다.
//! 사용자 스크립트는 모든 운영체제에서 쓴다. `~/.config/cozzle/userscripts`에 두고,
//! 페이지 문서가 다 읽히면(DOMContentLoaded) `@match`가 맞는 것을 넣는다.
//! 꺼 둔 것은 `~/.config/cozzle/extensions.json`에 적는다.

#[cfg(any(target_os = "windows", test))]
use std::cell::Cell;
use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::ext_consent as consent;
use crate::i18n::{tr, tr_args};
use crate::theme;

pub struct Extension {
    pub id: String,
    pub name: String,
    pub version: String,
    pub icon: Option<PathBuf>,
    pub enabled: bool,
    /// 툴바 동작(action·browser_action)이 있다.
    pub has_action: bool,
    access: Access,
    /// Of its files when the list was read; empty when they could not be read.
    fingerprint: String,
    /// The user agreed to these files.
    agreed: bool,
}

impl Extension {
    fn runs(&self) -> bool {
        self.enabled && self.agreed
    }

    /// Without a fingerprint nothing can be agreed to.
    fn unreadable(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            name: id.to_owned(),
            version: String::new(),
            icon: None,
            enabled: false,
            has_action: false,
            access: Access::default(),
            fingerprint: String::new(),
            agreed: false,
        }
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
    fingerprint: String,
    agreed: bool,
}

/// The error the list shows now, for a command that changed it.
pub fn last_error() -> Result<(), String> {
    STORE.with_borrow(|store| store.error.clone()).map_or(Ok(()), Err)
}

/// What an item can read, in the words the user agrees to.
#[derive(Default)]
struct Access {
    every_site: bool,
    sites: Vec<String>,
    /// Permissions that name no site, as the manifest spells them.
    other: Vec<String>,
}

impl Access {
    /// From match patterns (`https://*.a.test/*`, `<all_urls>`) and, in a manifest, permission names.
    fn of(asked: impl IntoIterator<Item = String>) -> Self {
        let mut access = Self::default();
        for item in asked {
            let site = item.split_once("://").map(|(_, rest)| rest.split('/').next().unwrap_or_default());
            match (item.as_str(), site) {
                // The debugger reads any page without naming a site. A pattern without a host counts as all.
                ("<all_urls>" | "debugger", _) | (_, Some("*" | "")) => access.every_site = true,
                (_, Some(site)) if site.starts_with("*:") => access.every_site = true,
                (_, Some(site)) => access.sites.push(site.to_owned()),
                (_, None) => access.other.push(item),
            }
        }
        for list in [&mut access.sites, &mut access.other] {
            list.sort();
            list.dedup();
        }
        access
    }

    /// With at most `limit` names in a line.
    fn lines(&self, limit: usize) -> Vec<String> {
        // Written by the author of the item, so nothing in it may hide or reorder text.
        let join = |list: &[String]| {
            let named: Vec<String> = list.iter().take(limit).map(|s| crate::app::one_line(s, 60)).collect();
            let more = list.len().saturating_sub(limit);
            if more > 0 { format!("{} +{more}", named.join(", ")) } else { named.join(", ") }
        };
        let sites = if self.every_site {
            tr("ext.access.all").to_owned()
        } else if self.sites.is_empty() {
            tr("ext.access.none").to_owned()
        } else {
            tr_args("ext.access.sites", &[("sites", &join(&self.sites))])
        };
        let other = (!self.other.is_empty()).then(|| tr_args("ext.access.other", &[("permissions", &join(&self.other))]));
        std::iter::once(sites).chain(other).collect()
    }
}

/// Names in a line of the list and in a notice. The view that asks shows all.
const FEW: usize = 8;

/// What waits for the user's answer.
enum What {
    /// The unpacked folder, still outside the installed ones, and what it is in.
    Extension(PathBuf, Staging),
    /// File name and code.
    Script(String, String),
    /// An installed item without consent: the extension id or the script's file name.
    Installed(String),
}

/// A folder to unpack into, gone with this.
struct Staging(PathBuf);

impl Staging {
    fn new() -> Result<Self, String> {
        static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let root = extensions_dir()?;
        fs::create_dir_all(&root).map_err(|e| e.to_string())?;
        let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = root.join(format!(".installing-{}-{count}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        Ok(Self(dir))
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).ok();
    }
}

/// Removes what a crash left behind. One of another running cozzle is younger than a day.
fn remove_leftovers() {
    let entries = extensions_dir().ok().and_then(|dir| fs::read_dir(dir).ok()).into_iter().flatten().flatten();
    for entry in entries.filter(|e| e.file_name().to_string_lossy().starts_with(".installing")) {
        let age = entry.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age.as_secs() > 86_400) {
            fs::remove_dir_all(entry.path()).ok();
        }
    }
}

/// The view that asks before an item runs.
pub struct Asking {
    /// An agent asked for it, not the user.
    by_agent: bool,
    since: std::time::Instant,
    what: What,
    name: String,
    access: Access,
    /// Of the very files the user is asked about.
    fingerprint: String,
}

#[derive(Default)]
struct Store {
    extensions: Vec<Extension>,
    scripts: Vec<UserScript>,
    error: Option<String>,
    /// 한 번 더 누르면 지울 항목(확장 id나 스크립트 파일 이름).
    confirm_remove: Option<String>,
    asking: Option<Asking>,
}

thread_local! {
    static STORE: RefCell<Store> = RefCell::new(Store::load());
}

pub fn root() -> Option<PathBuf> {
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

/// 꺼 둔 확장 id와 스크립트 파일 이름. None when the list is there but cannot be read: then all are off.
fn disabled() -> Option<(Vec<String>, Vec<String>)> {
    let value = match fs::read_to_string(root()?.join("extensions.json")) {
        Ok(text) => serde_json::from_str::<Value>(&text).ok()?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Null,
        Err(_) => return None,
    };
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
    Some((list("disabledExtensions"), list("disabledUserScripts")))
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
        let off = disabled();
        let given = consent::given();
        let mut extensions: Vec<Extension> = extensions_dir()
            .ok()
            .and_then(|d| fs::read_dir(d).ok())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .filter_map(|e| {
                let id = e.file_name().to_string_lossy().into_owned();
                // One that cannot be read as a whole is listed, so that the user can remove it.
                let mut extension = match read_manifest(&e.path()) {
                    Ok(extension) => extension,
                    Err(_) if e.path().join("manifest.json").is_file() => Extension::unreadable(&id),
                    Err(_) => return None,
                };
                extension.enabled = off.as_ref().is_some_and(|(off, _)| !off.contains(&id));
                extension.agreed = !extension.fingerprint.is_empty() && given.contains(&extension.fingerprint);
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
                let fingerprint = consent::of_script(&code);
                Some(UserScript {
                    enabled: off.as_ref().is_some_and(|(_, off)| !off.contains(&file)),
                    name: name.unwrap_or_else(|| file.clone()),
                    file,
                    matches,
                    excludes,
                    agreed: given.contains(&fingerprint),
                    fingerprint,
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
    remove_leftovers();
    // What WebView2 left there in an earlier run is not what the user agreed to.
    #[cfg(target_os = "windows")]
    for entry in extensions_dir().ok().and_then(|dir| fs::read_dir(dir).ok()).into_iter().flatten().flatten() {
        fs::remove_dir_all(entry.path().join("_metadata")).ok();
    }
    #[cfg(target_os = "macos")]
    if supported() && crate::policy::current().extensions() {
        running_ids().iter().for_each(|id| webkit::load(id));
    }
}

/// Names of turned-on items that wait for the user's consent and that no notice named yet: installed
/// before cozzle asked, or added or changed by another program.
pub fn waiting_for_consent() -> Vec<String> {
    let policy = crate::policy::current();
    let allowed = supported() && policy.extensions();
    let waiting: Vec<(String, String)> = STORE.with_borrow(|store| {
        let extensions = store.extensions.iter().filter(|e| allowed && e.enabled && !e.agreed);
        let scripts = store.scripts.iter().filter(|s| policy.user_scripts() && s.enabled && !s.agreed);
        extensions
            .map(|e| (&e.fingerprint, &e.name))
            .chain(scripts.map(|s| (&s.fingerprint, &s.name)))
            .map(|(of, name)| (of.clone(), crate::app::one_line(name, 60)))
            .collect()
    });
    let new = consent::untold(&waiting.iter().map(|(of, _)| of.clone()).collect::<Vec<_>>());
    waiting.into_iter().filter(|(of, _)| new.contains(of)).map(|(_, name)| name).collect()
}

#[cfg(not(target_os = "linux"))]
fn running_ids() -> Vec<String> {
    STORE.with_borrow(|store| store.extensions.iter().filter(|e| e.runs()).map(|e| e.id.clone()).collect())
}

/// The folder of an extension that may run now. From here on it counts as one that ran.
#[cfg(not(target_os = "linux"))]
fn begin(id: &str) -> Option<PathBuf> {
    let folder = extensions_dir().ok()?.join(id);
    STORE.with_borrow(|store| {
        let extension = store.extensions.iter().find(|e| e.id == id && e.runs())?;
        consent::ran(&extension.fingerprint, &extension.name, Some(&folder));
        Some(folder)
    })
}

/// Whether the extension that was just loaded may stay: still turned on, and its files are the ones the
/// user agreed to, so a change between the check and the load does not count.
#[cfg(not(target_os = "linux"))]
fn may_stay(id: &str) -> bool {
    let agreed = STORE.with_borrow(|store| {
        store.extensions.iter().find(|e| e.id == id && e.runs()).map(|e| e.fingerprint.clone())
    });
    let now = fingerprint_now(id);
    if agreed.is_some() && agreed != now {
        consent::distrust(&name_of(id));
    }
    crate::policy::current().extensions() && agreed.is_some() && agreed == now
}

#[cfg(not(target_os = "linux"))]
fn fingerprint_now(id: &str) -> Option<String> {
    extensions_dir().and_then(|dir| consent::of_folder(&dir.join(id))).ok()
}

/// Whether the files are still those the user agreed to, right before they are loaded.
#[cfg(target_os = "windows")]
fn is_unchanged(id: &str) -> bool {
    if let Ok(dir) = extensions_dir() {
        drop_old_index(&dir.join(id));
    }
    let agreed = STORE.with_borrow(|store| store.extensions.iter().find(|e| e.id == id).map(|e| e.fingerprint.clone()));
    agreed.is_some() && agreed == fingerprint_now(id)
}

#[cfg(not(target_os = "linux"))]
fn name_of(id: &str) -> String {
    installed(id).map_or_else(|| id.to_owned(), |(name, _)| name)
}

/// Ends an extension, whose folder may then change.
#[cfg(not(target_os = "linux"))]
fn end(id: &str) {
    #[cfg(test)]
    ENDED.with_borrow_mut(|ended| ended.push(id.to_owned()));
    runner::unload(id);
    if let Ok(dir) = extensions_dir() {
        consent::stopped(&dir.join(id));
    }
}

#[cfg(all(test, not(target_os = "linux")))]
thread_local! {
    static ENDED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Reads the items again. What is off here stays off, also when the file could not be written.
fn reload(store: &mut Store) {
    let extensions: Vec<String> = store.extensions.iter().filter(|e| !e.enabled).map(|e| e.id.clone()).collect();
    let scripts: Vec<String> = store.scripts.iter().filter(|s| !s.enabled).map(|s| s.file.clone()).collect();
    *store = Store { asking: store.asking.take(), ..Store::load() };
    store.extensions.iter_mut().filter(|e| extensions.contains(&e.id)).for_each(|e| e.enabled = false);
    store.scripts.iter_mut().filter(|s| scripts.contains(&s.file)).for_each(|s| s.enabled = false);
}

/// Ends every extension that is listed and may not run, whatever made it so.
fn end_what_may_not_run() {
    #[cfg(not(target_os = "linux"))]
    {
        let off = STORE.with_borrow(|store| {
            store.extensions.iter().filter(|e| !e.runs()).map(|e| e.id.clone()).collect::<Vec<_>>()
        });
        off.iter().for_each(|id| end(id));
    }
}

/// Turns the item `key` and every copy of it off, which ends those that run. They share one consent.
fn turn_off_with_copies(key: &str, cx: &mut App) {
    let Some((_, of)) = installed(key) else { return };
    let keys: Vec<String> = STORE.with_borrow(|store| {
        let extensions = store.extensions.iter().filter(|e| e.fingerprint == of).map(|e| &e.id);
        extensions.chain(store.scripts.iter().filter(|s| s.fingerprint == of).map(|s| &s.file)).cloned().collect()
    });
    keys.into_iter().for_each(|key| set_enabled(key, false, cx));
}

#[cfg(not(target_os = "linux"))]
fn report(message: String) {
    STORE.with_borrow_mut(|store| store.error = Some(message));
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

/// Runs `load` once nothing that a past run left in the profile of `session` can run any more. When WebView2
/// does not answer in time the page loads, but no saved login is filled until a restart.
#[cfg(target_os = "windows")]
pub fn when_clear(session: Option<&str>, cx: &App, load: impl FnOnce() + 'static) {
    const WAIT: std::time::Duration = std::time::Duration::from_secs(10);
    let Some(give_up) = webview2::when_clear(session, load) else { return };
    cx.spawn(async move |cx| {
        cx.background_executor().timer(WAIT).await;
        give_up();
    })
    .detach();
}

/// Forgets the profile of a deleted session, so a new one of that name gets the extensions too.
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

/// Whether an extension that answered its removal with the error `code` is one of the two that are part of
/// WebView2 (clipboard, PDF viewer). It refuses those with E_FAIL and removes every other one, also one
/// whose manifest copies such an id, so the id alone says nothing.
#[cfg(any(target_os = "windows", test))]
pub fn is_built_in(id: &str, code: i32) -> bool {
    const E_FAIL: i32 = 0x8000_4005_u32 as i32;
    code == E_FAIL && ["dgiklkfkllikcanfonkcabmbdfmgleag", "mhjfbmdgcfjbbpaeojofohoefgiehjai"].contains(&id)
}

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
/// The caller runs it, so each counts as one that ran.
pub fn user_script_code(url: &str) -> Option<String> {
    if !crate::policy::current().user_scripts() {
        return None;
    }
    STORE.with_borrow(|store| {
        let code: Vec<String> = store
            .scripts
            .iter()
            .filter(|s| s.enabled && s.agreed && applies(&s.matches, &s.excludes, url))
            .map(|s| {
                consent::ran(&s.fingerprint, &s.name, None);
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

/// `cozzle browser extensions`가 보이는 목록.
pub fn list_json() -> Value {
    STORE.with_borrow(|store| {
        json!({
            "supported": supported(),
            "extensions": store.extensions.iter().map(|e| json!({
                "id": e.id,
                "name": e.name,
                "version": e.version,
                "enabled": e.runs(),
                "needsConsent": !e.agreed,
                "action": e.has_action,
            })).collect::<Vec<_>>(),
            "userScripts": store.scripts.iter().map(|s| json!({
                "file": s.file,
                "name": s.name,
                "match": s.matches.join(" "),
                "enabled": s.enabled && s.agreed,
                "needsConsent": !s.agreed,
            })).collect::<Vec<_>>(),
        })
    })
}

// ---- 확장 설치 ----

/// manifest.json에서 이름·판·아이콘을 읽는다. id는 부른 쪽이 채운다.
fn read_manifest(dir: &Path) -> Result<Extension, String> {
    let files = consent::read_folder(dir)?;
    let text = files.get(Path::new("manifest.json")).ok_or(tr("ext.error.no_manifest"))?;
    let text = String::from_utf8_lossy(text);
    let manifest: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
    if names_metadata(&manifest) {
        return Err(tr("ext.error.metadata").into());
    }
    let name = localized(
        &files,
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
            .and_then(|(_, path)| files.get_key_value(Path::new(path.trim_start_matches('/'))))
            .map(|(path, _)| dir.join(path))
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
        access: access(&manifest),
        fingerprint: consent::of_files(dir, &files),
        agreed: false,
    })
}

/// Whether the manifest uses `_metadata`, the folder of the browser engine, whose index files are not in the
/// fingerprint. So none of them can be run as a script.
fn names_metadata(value: &Value) -> bool {
    match value {
        Value::String(text) => is_in_metadata(text),
        Value::Array(list) => list.iter().any(names_metadata),
        Value::Object(map) => map.values().any(names_metadata),
        _ => false,
    }
}

fn is_in_metadata(path: &str) -> bool {
    let mut parts = Vec::new();
    for part in path.split(['/', '\\']) {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()),
            _ => parts.push(part),
        }
    }
    // Windows opens `_metadata.` and `_metadata::$INDEX_ALLOCATION` as the same folder.
    let first = parts.first().and_then(|part| part.split(':').next()).unwrap_or_default();
    first.trim_end_matches(['.', ' ']).eq_ignore_ascii_case("_metadata")
}

/// Removes an index that WebView2 did not write in this run, before the files are compared or shown.
#[cfg(target_os = "windows")]
fn drop_old_index(folder: &Path) {
    if !consent::has_index(folder) {
        fs::remove_dir_all(folder.join("_metadata")).ok();
    }
}

/// Everything the manifest asks for, also what it may ask for later: cozzle shows no second question.
fn access(manifest: &Value) -> Access {
    let strings = |value: &Value| -> Vec<String> {
        value.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
    };
    let scripts = manifest["content_scripts"].as_array().into_iter().flatten();
    let pages = scripts.flat_map(|script| strings(&script["matches"]));
    let keys = ["host_permissions", "optional_host_permissions", "permissions", "optional_permissions"];
    Access::of(pages.chain(keys.iter().flat_map(|key| strings(&manifest[*key]))))
}

/// `__MSG_appName__`이면 기본 언어의 messages.json에서 찾는다(이름은 대소문자를 가리지 않는다).
fn localized(files: &consent::Files, manifest: &Value, text: &str) -> String {
    let Some(key) = text
        .strip_prefix("__MSG_")
        .and_then(|t| t.strip_suffix("__"))
    else {
        return text.to_string();
    };
    let locale = manifest["default_locale"].as_str().unwrap_or("en");
    files
        .get(&Path::new("_locales").join(locale).join("messages.json"))
        .and_then(|t| serde_json::from_slice::<Value>(t).ok())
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

/// Copies what was picked. Links, special files and too much of it are refused before anything is written.
fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    for (path, bytes) in consent::read_folder(from)? {
        let target = to.join(path);
        if let Some(dir) = target.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::write(target, bytes).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// The whole file, unless it is larger than an extension may be.
fn read_source(source: &Path) -> Result<Vec<u8>, String> {
    // Opening a pipe waits for its other end.
    if !fs::metadata(source).map_err(|e| e.to_string())?.is_file() {
        return Err(tr("ext.error.pick").into());
    }
    let file = fs::File::open(source).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    let most = consent::MAX_BYTES;
    std::io::Read::read_to_end(&mut std::io::Read::take(file, most + 1), &mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > most { Err(tr("ext.error.too_big").into()) } else { Ok(bytes) }
}

/// 고른 것을 `staging`에 풀고 manifest.json이 있는 폴더를 돌려준다.
/// zip 안에 폴더가 하나 더 있으면 그 폴더를 쓴다.
fn unpack(source: &Path, staging: &Path) -> Result<PathBuf, String> {
    if source.is_dir() {
        copy_dir(source, staging)?;
    } else {
        let lower = source.to_string_lossy().to_lowercase();
        if !(lower.ends_with(".zip") || lower.ends_with(".crx")) {
            return Err(tr("ext.error.pick").into());
        }
        let bytes = read_source(source)?;
        let zip = crx_zip(&bytes).ok_or(tr("ext.error.not_zip"))?;
        crate::ext_zip::unpack(zip, staging)?;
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

/// What Finder and WebView2 write into a folder is no part of an extension. Everything that is left counts in
/// its fingerprint.
fn drop_system_files(dir: &Path) -> Result<(), String> {
    fs::remove_dir_all(dir.join("_metadata")).ok();
    for path in consent::read_folder(dir)?.keys().filter(|path| path.ends_with(".DS_Store")) {
        fs::remove_file(dir.join(path)).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Unpacks what the user picked and gives what to ask before it is added. Nothing runs yet.
fn stage_extension(source: &Path) -> Result<Asking, String> {
    let staging = Staging::new()?;
    let dir = unpack(source, &staging.0)?;
    drop_system_files(&dir)?;
    let manifest = read_manifest(&dir)?;
    Ok(Asking::new(What::Extension(dir, staging), manifest.name, manifest.access, manifest.fingerprint))
}

impl Asking {
    fn new(what: What, name: String, access: Access, fingerprint: String) -> Self {
        Self { by_agent: false, since: std::time::Instant::now(), what, name, access, fingerprint }
    }
}

/// The same for an installed item without consent, read again now.
fn ask_about(key: &str) -> Result<Asking, String> {
    let what = What::Installed(key.to_owned());
    let folder = extensions_dir()?.join(key);
    if folder.is_dir() {
        #[cfg(target_os = "windows")]
        drop_old_index(&folder);
        let manifest = read_manifest(&folder)?;
        return Ok(Asking::new(what, manifest.name, manifest.access, manifest.fingerprint));
    }
    let code = fs::read_to_string(scripts_dir()?.join(key)).map_err(|e| e.to_string())?;
    let (name, matches, _) = parse_header(&code).ok_or(tr("ext.error.no_header"))?;
    let fingerprint = consent::of_script(&code);
    Ok(Asking::new(what, name.unwrap_or_else(|| key.to_owned()), Access::of(matches), fingerprint))
}

/// The user agreed: puts the item in its place, records the consent and turns it on. One of the same name
/// is replaced. Refused when the files are not the ones that were shown.
fn add(asking: Asking) -> Result<(), String> {
    let key = match asking.what {
        What::Extension(dir, _staging) => {
            // Before the version it replaces goes. The same check follows on what then is in place.
            if consent::of_folder(&dir)? != asking.fingerprint {
                return Err(tr("ext.error.changed").into());
            }
            let root = extensions_dir()?;
            let id = slug(&asking.name);
            let target = root.join(&id);
            #[cfg(not(target_os = "linux"))]
            end(&id);
            if target.exists() {
                fs::remove_dir_all(&target).map_err(|e| e.to_string())?;
            }
            fs::rename(&dir, &target).map_err(|e| e.to_string())?;
            id
        }
        What::Script(file, code) => {
            let dir = scripts_dir()?;
            fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            fs::write(dir.join(&file), code).map_err(|e| e.to_string())?;
            file
        }
        What::Installed(key) => key,
    };
    if ask_about(&key)?.fingerprint != asking.fingerprint {
        return Err(tr("ext.error.changed").into());
    }
    consent::give(&asking.fingerprint)?;
    crate::logins::keep_consents();
    let mut store = Store::load();
    let extension = store.extensions.iter_mut().find(|e| e.id == key).map(|e| &mut e.enabled);
    let script = store.scripts.iter_mut().find(|s| s.file == key).map(|s| &mut s.enabled);
    let is_extension = extension.is_some();
    if let Some(enabled) = extension.or(script) {
        *enabled = true;
    }
    store.save()?;
    STORE.set(store);
    #[cfg(not(target_os = "linux"))]
    if is_extension {
        runner::load(&key);
    }
    #[cfg(target_os = "linux")]
    let _ = is_extension;
    Ok(())
}

/// The consents that stay when the item `key` goes. A copy of it under another name asks again.
fn agreed_without(key: &str) -> std::collections::BTreeSet<String> {
    STORE.with_borrow(|store| {
        let extensions = store.extensions.iter().filter(|e| e.id != key && e.agreed).map(|e| &e.fingerprint);
        let scripts = store.scripts.iter().filter(|s| s.file != key && s.agreed).map(|s| &s.fingerprint);
        let gone = store.extensions.iter().filter(|e| e.id == key).map(|e| &e.fingerprint);
        let gone = gone.chain(store.scripts.iter().filter(|s| s.file == key).map(|s| &s.fingerprint)).next();
        extensions.chain(scripts).filter(|of| Some(*of) != gone).cloned().collect()
    })
}

/// The user did not agree: a picked extension goes, an installed item stays off.
fn cancel(store: &mut Store) {
    store.asking = None;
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

fn stage_user_script(source: &Path) -> Result<Asking, String> {
    let code = String::from_utf8(read_source(source)?).map_err(|e| e.to_string())?;
    let (name, matches, _) = parse_header(&code).ok_or(tr("ext.error.no_header"))?;
    if matches.is_empty() {
        return Err(tr("ext.error.no_match").into());
    }
    let stem = source
        .file_name()
        .map(|n| n.to_string_lossy().trim_end_matches(".user.js").to_string())
        .unwrap_or_default();
    let name = name.unwrap_or(stem);
    let fingerprint = consent::of_script(&code);
    let file = format!("{}.user.js", slug(&name));
    Ok(Asking::new(What::Script(file, code), name, Access::of(matches), fingerprint))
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
        let staging =
            cx.background_spawn(async move { if extension { stage_extension(&path) } else { stage_user_script(&path) } });
        let staged = staging.await;
        cx.update(|cx| update(cx, |store| ask(store, staged)));
    })
    .detach();
}

/// Shows the view that asks, in place of one that still waits.
fn ask(store: &mut Store, staged: Result<Asking, String>) {
    match staged {
        Ok(asking) => (store.asking, store.error) = (Some(asking), None),
        Err(error) => (store.asking, store.error) = (None, Some(error)),
    }
}

/// Why extensions cannot run, as locale keys: a macOS that is too old can be updated; other systems
/// without support (Linux) cannot.
fn unsupported_keys(os: &str) -> (&'static str, Option<&'static str>) {
    if os == "macos" { ("ext.unsupported", Some("ext.needs_macos")) } else { ("ext.unsupported_os", None) }
}

/// Reads what an agent wants added: a folder, .zip or .crx, or a .user.js. Not for the main thread.
pub fn stage(source: &Path) -> Result<Asking, String> {
    let is_script = source.to_string_lossy().to_lowercase().ends_with(".user.js");
    allowed(is_script)?;
    if !is_script && !supported() {
        return Err(tr(unsupported_keys(std::env::consts::OS).0).into());
    }
    if is_script { stage_user_script(source) } else { stage_extension(source) }
}

pub const UNKNOWN: &str = "no such extension; see `cozzle browser extensions`";

/// Reads again what an agent wants turned on.
pub fn stage_installed(key: &str) -> Result<Asking, String> {
    let (name, _) = installed(key).ok_or(UNKNOWN)?;
    allowed(name.ends_with(".user.js") || key.ends_with(".user.js"))?;
    ask_about(key)
}

/// Shows the view for an agent and returns the name and what it can read. It never takes the place of one
/// that waits, so a click cannot land on another item than the user read about.
pub fn ask_for_agent(mut asking: Asking, cx: &mut App) -> Result<(String, Vec<String>), String> {
    let about = (crate::app::one_line(&asking.name, 80), asking.access.lines(FEW));
    (asking.by_agent, asking.since) = (true, std::time::Instant::now());
    let mut is_free = false;
    update(cx, |store| {
        is_free = store.asking.is_none();
        if is_free {
            store.asking = Some(asking);
        }
    });
    if is_free { Ok(about) } else { Err("another extension waits for the user's answer in Settings > Extensions".into()) }
}

/// Refuses what a policy turned off.
fn allowed(is_script: bool) -> Result<(), String> {
    let policy = crate::policy::current();
    let on = if is_script { policy.user_scripts() } else { policy.extensions() };
    if on { Ok(()) } else { Err(tr("policy.off").into()) }
}

/// Name and fingerprint of an installed item.
pub fn installed(key: &str) -> Option<(String, String)> {
    STORE.with_borrow(|store| {
        let extension = store.extensions.iter().find(|e| e.id == key).map(|e| (&e.name, &e.fingerprint));
        let of = extension.or_else(|| store.scripts.iter().find(|s| s.file == key).map(|s| (&s.name, &s.fingerprint)));
        of.map(|(name, of)| (crate::app::one_line(name, 80), of.clone()))
    })
}

/// The switch. Turning on an item without consent asks first.
pub fn set_enabled(key: String, on: bool, cx: &mut App) {
    let mut is_extension = false;
    update(cx, |store| {
        let extension = store.extensions.iter().position(|e| e.id == key);
        let script = store.scripts.iter().position(|s| s.file == key);
        let of = extension.map(|i| (&store.extensions[i].fingerprint, store.extensions[i].agreed));
        let of = of.or_else(|| script.map(|i| (&store.scripts[i].fingerprint, store.scripts[i].agreed)));
        if on && of.is_some_and(|(of, agreed)| !agreed || consent::is_refused(of)) {
            return ask(store, ask_about(&key));
        }
        is_extension = extension.is_some();
        if let Some(i) = extension {
            store.extensions[i].enabled = on;
        }
        if let Some(i) = script {
            store.scripts[i].enabled = on;
        }
        store.error = store.save().err();
    });
    // 웹킷이 완료 처리기에서 STORE를 고칠 수 있어 빌림 밖에서 부른다.
    #[cfg(not(target_os = "linux"))]
    if is_extension && !on {
        end(&key);
    } else if is_extension {
        runner::load(&key);
    }
    #[cfg(target_os = "linux")]
    let _ = is_extension;
}

fn remove(key: String, cx: &mut App) {
    let mut confirmed = false;
    update(cx, |store| {
        confirmed = store.confirm_remove.as_ref() == Some(&key);
        store.confirm_remove = (!confirmed).then(|| key.clone());
    });
    if confirmed {
        remove_now(key, cx).detach();
    }
}

/// Turns the item off at once, ends its consent and then deletes it. After any error, as with locked logins, the
/// item stays, off.
pub fn remove_now(key: String, cx: &mut App) -> Task<Result<(), String>> {
    let seen = installed(&key);
    turn_off_with_copies(&key, cx);
    update(cx, |store| {
        // A view that asks about this item has nothing to ask any more.
        if store.asking.as_ref().is_some_and(|a| matches!(&a.what, What::Installed(of) if *of == key)) {
            cancel(store);
        }
    });
    let ended = crate::logins::end_consents(agreed_without(&key));
    cx.spawn(async move |cx| {
        let ended = ended.await;
        cx.update(|cx| {
            // The user may have turned one on again in the meantime.
            turn_off_with_copies(&key, cx);
            let removed = ended.and_then(|()| {
                if installed(&key) != seen {
                    return Err(tr("ext.error.changed").into());
                }
                delete(&key)
            });
            update(cx, |store| {
                reload(store);
                // Without the item, so that the list of what is off does not name it.
                store.error = removed.clone().err().or(store.save().err());
            });
            end_what_may_not_run();
            removed
        })
    })
}

fn delete(key: &str) -> Result<(), String> {
    let is_extension = STORE.with_borrow(|store| store.extensions.iter().any(|e| e.id == key));
    let removed = if is_extension {
        fs::remove_dir_all(extensions_dir()?.join(key))
    } else {
        fs::remove_file(scripts_dir()?.join(key))
    };
    removed.map_err(|e| e.to_string())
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

/// A title with its button, which goes under the title when the panel is too narrow for both.
fn section(title: &'static str, action: Stateful<Div>) -> Div {
    div()
        .min_h(px(36.))
        .px(px(10.))
        .py(px(7.))
        .flex()
        .flex_wrap()
        .gap_x(px(8.))
        .gap_y(px(4.))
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
        .child(text.into())
}

/// 한 줄: (아이콘) 이름·설명·읽을 수 있는 것, 오른쪽에 동작·스위치·삭제.
struct Row {
    key: String,
    icon: Option<PathBuf>,
    name: String,
    detail: String,
    access: Vec<String>,
    on: bool,
    /// Off until the user agrees.
    asks: bool,
    confirm: bool,
    action: Option<Stateful<Div>>,
}

impl Row {
    fn draw(self) -> Div {
        let Row { key, icon, name, detail, access, on, asks, confirm, action } = self;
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
                    .child(div().truncate().child(crate::app::one_line(&name, 80)))
                    .child(muted(crate::app::one_line(&detail, 200)).truncate())
                    .children(access.into_iter().map(muted))
                    .when(asks, |d| {
                        d.child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme::modified())
                                .child(tr("ext.needs_consent")),
                        )
                    }),
            )
            .children(action)
            .child(if asks {
                button(SharedString::from(format!("ask-{key}")), tr("ext.review"))
                    .on_click(move |_, _, cx| set_enabled(toggle_key.clone(), true, cx))
            } else {
                switch(SharedString::from(format!("on-{key}")), on)
                    .on_click(move |_, _, cx| set_enabled(toggle_key.clone(), !on, cx))
            })
            .child(
                button(
                    SharedString::from(format!("rm-{key}")),
                    if confirm { tr("ext.remove_confirm") } else { tr("ext.remove") },
                )
                .when(confirm, |b| b.text_color(theme::deleted()))
                .on_click(move |_, _, cx| remove(key.clone(), cx)),
            )
    }
}

/// Notices when the view comes into sight, as after a change of the panel, so that the first moment in which
/// an agent's request takes no click (`agree`) begins again.
#[derive(IntoElement)]
struct InSight;

impl RenderOnce for InSight {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // Kept only while the view is drawn in every frame.
        let was_active = window.use_keyed_state("ext-ask-in-sight", cx, |window, _| {
            came_into_sight();
            window.is_window_active()
        });
        let is_active = window.is_window_active();
        if *was_active.read(cx) != is_active {
            came_into_sight();
            was_active.update(cx, |was, _| *was = is_active);
        }
        div().absolute()
    }
}

fn came_into_sight() {
    STORE.with_borrow_mut(|store| {
        if let Some(asking) = &mut store.asking {
            asking.since = std::time::Instant::now();
        }
    });
}

/// The installed item that a new one takes the place of, with its version.
fn replaced(store: &Store, what: &What, name: &str) -> Option<String> {
    let old = match what {
        What::Extension(..) => {
            let id = slug(name);
            store.extensions.iter().find(|e| e.id == id).map(|e| format!("{} {}", e.name, e.version))
        }
        What::Script(file, _) => store.scripts.iter().find(|s| s.file == *file).map(|s| s.name.clone()),
        What::Installed(_) => None,
    };
    old.map(|old| crate::app::one_line(old.trim(), 80))
}

/// The view that asks before an item runs: its name, what it can read, and the two answers.
fn consent_view(store: &Store, asking: &Asking) -> Div {
    let is_new = !matches!(asking.what, What::Installed(_));
    div()
        .mx(px(10.))
        .my(px(6.))
        .p(px(10.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .rounded(px(theme::RADIUS_CONTROL))
        .bg(theme::selection())
        .child(div().font_weight(FontWeight::SEMIBOLD).child(tr_args(
            if is_new { "ext.ask.add" } else { "ext.ask.allow" },
            &[("name", &crate::app::one_line(&asking.name, 80))],
        )))
        .child(InSight)
        .when(asking.by_agent, |d| d.child(muted(tr("ext.ask.agent"))))
        .children(replaced(store, &asking.what, &asking.name).map(|old| {
            div().text_size(px(theme::TEXT_SMALL)).child(tr_args("ext.ask.replaces", &[("name", &old)]))
        }))
        // Every site, however many: what is left out here the user did not agree to.
        .child(
            div().id("ext-ask-access").max_h(px(160.)).overflow_y_scroll().flex().flex_col().gap(px(2.)).children(
                asking.access.lines(usize::MAX).into_iter().map(|line| div().text_size(px(theme::TEXT_SMALL)).child(line)),
            ),
        )
        .child(muted(tr("ext.ask.trust")))
        .when(crate::logins::locked(), |d| d.child(muted(tr("ext.ask.locked"))))
        .child(
            div()
                .flex()
                .gap(px(4.))
                .child(button("ext-cancel", tr("common.cancel")).on_click(|_, _, cx| update(cx, cancel)))
                .child(
                    button("ext-agree", if is_new { tr("ext.add") } else { tr("ext.allow") })
                        .relative()
                        .children(agree_probe())
                        .bg(theme::accent())
                        .on_click(|_, _, cx| agree(cx)),
                ),
        )
}

#[cfg(debug_assertions)]
thread_local! {
    static AGREE_AT: std::cell::Cell<Option<Bounds<Pixels>>> = const { std::cell::Cell::new(None) };
}

/// Where the button for the consent is in the window, for the tests that click it (`test_input`).
#[cfg(debug_assertions)]
pub fn agree_at() -> Option<[f32; 2]> {
    AGREE_AT.get().map(|b| [f32::from(b.center().x), f32::from(b.center().y)])
}

fn agree_probe() -> Option<impl IntoElement> {
    #[cfg(debug_assertions)]
    return Some(canvas(|b, _, _| AGREE_AT.set(Some(b)), |_, _, _, _| {}).absolute().size_full());
    #[cfg(not(debug_assertions))]
    return None::<Div>;
}

/// The user's click on Add or Allow, the only way an item gets its consent.
fn agree(cx: &mut App) {
    let asking = STORE.with_borrow_mut(|store| {
        // A view an agent raised may have come up under a click meant for something else.
        let is_ready = |a: &mut Asking| !a.by_agent || a.since.elapsed() > std::time::Duration::from_secs(1);
        store.asking.take_if(is_ready)
    });
    let Some(asking) = asking else { return };
    let key = match &asking.what {
        What::Extension(..) => slug(&asking.name),
        What::Script(file, _) => file.clone(),
        What::Installed(_) => return finish(add(asking), cx),
    };
    if installed(&key).is_none_or(|(_, of)| of == asking.fingerprint) {
        return finish(add(asking), cx);
    }
    // The version it replaces stops first, then its consent ends. After an error it stays off.
    turn_off_with_copies(&key, cx);
    let ended = crate::logins::end_consents(agreed_without(&key));
    cx.spawn(async move |cx| {
        let ended = ended.await;
        cx.update(|cx| {
            turn_off_with_copies(&key, cx);
            finish(ended.and_then(|()| add(asking)), cx);
        });
    })
    .detach();
}

fn finish(added: Result<(), String>, cx: &mut App) {
    update(cx, |store| {
        if let Err(error) = added {
            reload(store);
            store.error = Some(error);
        }
    });
    end_what_may_not_run();
}

/// 설정의 "확장" 탭.
pub fn settings_panel() -> Div {
    let policy = crate::policy::current();
    let supported = supported();
    STORE.with_borrow(|store| {
        let confirm = store.confirm_remove.clone();
        let mut panel = div().flex().flex_col().children(store.asking.as_ref().map(|a| consent_view(store, a)));
        panel = panel.child(section(
            tr("ext.title"),
            button("install-extension", tr("ext.install_extension"))
                .when(!supported || !policy.extensions(), |b| b.opacity(0.4))
                .when(supported && policy.extensions(), |b| b.on_click(|_, _, cx| pick(true, cx))),
        ));
        // Only builds that can have Chromium tabs need to say that those tabs run no extensions.
        let about = if crate::chromium_engine::IS_AVAILABLE {
            format!("{} {}", tr("ext.about"), tr("ext.about_chromium"))
        } else {
            tr("ext.about").to_owned()
        };
        panel = panel.child(muted(about).px(px(10.)).pb(px(6.)));
        if !policy.extensions() {
            panel = panel.child(muted(tr("policy.managed")).px(px(10.)));
        } else if !supported {
            let (reason, hint) = unsupported_keys(std::env::consts::OS);
            panel = panel.child(
                div()
                    .px(px(10.))
                    .pb(px(6.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(tr(reason))
                    .children(hint.map(|hint| muted(tr(hint)))),
            );
        } else if store.extensions.is_empty() {
            panel = panel.child(muted(tr("ext.empty")).px(px(10.)));
        }
        for e in store.extensions.iter().filter(|_| policy.extensions()) {
            let id = e.id.clone();
            // WebView2 has no call that opens an extension's popup.
            let opens_action = cfg!(target_os = "macos") && supported;
            let action = (opens_action && e.runs() && e.has_action).then(|| {
                button(SharedString::from(format!("act-{}", e.id)), tr("ext.open")).on_click(
                    move |_, _, _| {
                        #[cfg(target_os = "macos")]
                        webkit::perform_action(&id);
                        #[cfg(not(target_os = "macos"))]
                        let _ = &id;
                    },
                )
            });
            let row = Row {
                key: e.id.clone(),
                icon: e.icon.clone(),
                name: e.name.clone(),
                detail: if e.version.is_empty() { e.id.clone() } else { format!("{} · {}", e.version, e.id) },
                access: e.access.lines(FEW),
                on: e.enabled,
                asks: !e.agreed || consent::is_refused(&e.fingerprint),
                confirm: confirm.as_ref() == Some(&e.id),
                action,
            };
            panel = panel.child(row.draw());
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
            let row = Row {
                key: s.file.clone(),
                icon: None,
                name: s.name.clone(),
                detail: s.file.clone(),
                access: Access::of(s.matches.iter().cloned()).lines(FEW),
                on: s.enabled,
                asks: !s.agreed || consent::is_refused(&s.fingerprint),
                confirm: confirm.as_ref() == Some(&s.file),
                action: None,
            };
            panel = panel.child(row.draw());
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
/// its first tab.
#[cfg(target_os = "windows")]
mod webview2 {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;
    use std::rc::Rc;

    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2, ICoreWebView2BrowserExtension, ICoreWebView2Profile7,
    };

    use crate::extensions_win as profile;

    /// Answers of WebView2 keep the profile they belong to, so a late one for a deleted session cannot
    /// change the state of a new session with its name.
    struct Profile {
        webview: ICoreWebView2Profile7,
        loaded: RefCell<HashMap<String, ICoreWebView2BrowserExtension>>,
        /// What a past run left there is gone.
        is_clear: Cell<bool>,
        /// The first page loads, kept back until then.
        waiting: RefCell<Vec<Box<dyn FnOnce()>>>,
    }

    impl Profile {
        fn let_pages_load(&self) {
            self.waiting.take().into_iter().for_each(|load| load());
        }
    }

    thread_local! {
        static PROFILES: RefCell<HashMap<Option<String>, Rc<Profile>>> = RefCell::new(HashMap::new());
    }

    fn all() -> Vec<Rc<Profile>> {
        PROFILES.with_borrow(|profiles| profiles.values().cloned().collect())
    }

    pub fn forget(session: &str) {
        let gone = PROFILES.with_borrow_mut(|profiles| profiles.remove(&Some(session.to_owned())));
        // Its tabs are closed.
        if let Some(profile) = gone {
            drop(profile.waiting.take());
        }
    }

    /// Runs `load` now, or after the answer to `clear`. In that case returns what ends a wait that takes too
    /// long.
    pub fn when_clear(session: Option<&str>, load: impl FnOnce() + 'static) -> Option<impl FnOnce() + 'static> {
        let found = PROFILES.with_borrow(|profiles| profiles.get(&session.map(str::to_owned)).cloned());
        let Some(profile) = found.filter(|profile| !profile.is_clear.get()) else {
            load();
            return None;
        };
        profile.waiting.borrow_mut().push(Box::new(load));
        Some(move || {
            if !profile.waiting.borrow().is_empty() {
                super::consent::distrust("WebView2");
                profile.let_pages_load();
            }
        })
    }

    /// The first tab of a profile clears what a past run left there and adds the turned-on extensions; a
    /// later tab only drops everything when a policy forbids them.
    pub fn attach(session: Option<&str>, webview: &ICoreWebView2) {
        let key = session.map(str::to_owned);
        if PROFILES.with_borrow(|profiles| profiles.contains_key(&key)) {
            if !crate::policy::current().extensions() {
                unload_all();
            }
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
            is_clear: Cell::new(false),
            waiting: RefCell::default(),
        });
        PROFILES.with_borrow_mut(|profiles| profiles.insert(key, this.clone()));
        let answered = this.clone();
        profile::clear(&this.webview, move |left| {
            // Neither cozzle nor the user added these, so no consent covers them: they hold saved logins back.
            for id in left {
                eprintln!("cozzle: WebView2 kept the extension {id:?}, which cozzle did not add");
                super::consent::ran(&format!("webview2:{id}"), &id, None);
            }
            answered.is_clear.set(true);
            // Read now: the user may have turned one on or off while this ran, and `load` waited.
            if crate::policy::current().extensions() {
                super::running_ids().iter().for_each(|id| add(&answered, id));
            }
            answered.let_pages_load();
        });
    }

    /// Adds an extension to every profile in use. `attach` adds it to one that is not clear yet.
    pub fn load(id: &str) {
        all().iter().filter(|p| p.is_clear.get()).for_each(|profile| add(profile, id));
    }

    fn add(this: &Rc<Profile>, id: &str) {
        if !super::is_unchanged(id) {
            let error = crate::i18n::tr("ext.error.changed");
            return super::report(crate::i18n::tr_args("ext.error.enable", &[("id", &id), ("error", &error)]));
        }
        let Some(folder) = super::begin(id) else { return };
        let (id, answered, target) = (id.to_owned(), this.clone(), folder.clone());
        super::consent::adding(&folder);
        profile::add(&this.webview, &folder, move |added| {
            super::consent::added(&target, added.is_ok());
            match added {
                Ok(extension) => {
                    answered.loaded.borrow_mut().insert(id.clone(), extension);
                    // The policy or the user may have turned it off while it was being added.
                    if !super::may_stay(&id) {
                        remove(&answered, &id);
                    }
                }
                Err(error) => {
                    // The version it was to replace may have been added in the meantime.
                    remove(&answered, &id);
                    super::report(crate::i18n::tr_args("ext.error.enable", &[("id", &id), ("error", &error)]));
                }
            }
        });
    }

    pub fn unload(id: &str) {
        all().iter().for_each(|profile| remove(profile, id));
    }

    fn remove(this: &Rc<Profile>, id: &str) {
        // Taken out in a statement of its own: WebView2 may answer at once, and the answer borrows it too.
        let extension = this.loaded.borrow_mut().remove(id);
        let Some(extension) = extension else { return };
        let (id, kept, answered) = (id.to_owned(), extension.clone(), this.clone());
        profile::remove(&extension, move |removed| {
            if let Err(error) = removed {
                // Still loaded: keep it, so a later unload finds it.
                answered.loaded.borrow_mut().entry(id.clone()).or_insert(kept);
                super::consent::distrust(&id);
                eprintln!("cozzle: WebView2 did not remove the extension {id}: {error}");
            }
        });
    }

    pub fn unload_all() {
        for profile in all() {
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

    use super::report;

    /// 폴더의 확장을 읽어 올린다. 사용자가 고른 것이라 요청한 권한과 주소를 모두 허락한다.
    pub fn load(id: &str) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let Some(controller) = controller(mtm) else {
            return;
        };
        // A second context of one id would leave the first one running, and nothing could stop that.
        super::end(id);
        if CONTEXTS.with_borrow(|contexts| contexts.contains_key(id)) {
            return;
        }
        let Some(dir) = super::begin(id) else {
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
                CONTEXTS.with_borrow_mut(|contexts| contexts.insert(id.clone(), context));
            }
            if !super::may_stay(&id) {
                super::end(&id);
                report(crate::i18n::tr("ext.error.changed").into());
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
            // Still loaded: keep it, so a later unload finds it.
            eprintln!("cozzle: WebKit did not unload the extension {id}: {}", error.localizedDescription());
            CONTEXTS.with_borrow_mut(|contexts| {
                contexts.entry(id.to_owned()).or_insert(context);
            });
            super::consent::distrust(id);
        }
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
        STORE, Store, access, applies, consent, crx_zip, list_json, match_pattern, parse_header, read_manifest,
        slug, stage_user_script, tr, unpack, user_script_code,
    };

    /// What the click on Add does.
    fn add_script(source: &Path) -> String {
        let asking = stage_user_script(source).unwrap();
        let name = asking.name.clone();
        super::add(asking).unwrap();
        name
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
    fn only_macos_is_told_to_update() {
        assert_eq!(super::unsupported_keys("macos"), ("ext.unsupported", Some("ext.needs_macos")));
        assert_eq!(super::unsupported_keys("linux"), ("ext.unsupported_os", None));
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
    fn only_an_extension_webview2_refuses_to_remove_is_its_own() {
        const E_FAIL: i32 = 0x8000_4005_u32 as i32;
        const E_ACCESSDENIED: i32 = 0x8007_0005_u32 as i32;
        for id in ["dgiklkfkllikcanfonkcabmbdfmgleag", "mhjfbmdgcfjbbpaeojofohoefgiehjai"] {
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
        write(&t.0.join("i128.png"), "");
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

    fn nothing_staged(home: &Path) -> bool {
        let entries = std::fs::read_dir(home.join(".config/cozzle/extensions")).into_iter().flatten().flatten();
        !entries.into_iter().any(|e| e.file_name().to_string_lossy().starts_with(".installing"))
    }

    fn write_all(dir: &Path, files: &[(&str, &str)]) {
        for (name, text) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
    }

    #[test]
    fn a_manifest_cannot_name_files_outside_its_folder() {
        let test = concat!(module_path!(), "::a_manifest_cannot_name_files_outside_its_folder");
        let Some(home) = crate::test_home::isolated(test) else { return };
        write_all(&home, &[("out/messages.json", r#"{"n": {"message": "Outside"}}"#), ("out/a.png", "x")]);
        let out = home.join("out");
        for locale in ["../../out", "../out", out.to_str().unwrap()] {
            let icon = if locale.starts_with('.') { "../out/a.png".to_owned() } else { format!("/{}/a.png", out.display()) };
            let manifest = serde_json::json!({ "name": "__MSG_n__", "default_locale": locale, "icons": { "16": icon } });
            write_all(&home, &[("ext/manifest.json", &manifest.to_string()), ("ext/_locales/en/messages.json", "{}")]);
            let read = read_manifest(&home.join("ext")).unwrap();
            assert_eq!((read.name.as_str(), read.icon), ("n", None), "{locale}");
        }
        write_all(&home, &[("ext/manifest.json", r#"{"name": "In", "icons": {"16": "/i/a.png"}}"#), ("ext/i/a.png", "x")]);
        assert_eq!(read_manifest(&home.join("ext")).unwrap().icon, Some(home.join("ext").join("i/a.png")));
    }

    /// A folder, a .zip and a .crx, each with a link or a path that leaves it: refused before anything is
    /// read or put among the installed ones.
    #[test]
    fn a_crafted_source_is_refused_in_every_form() {
        let test = concat!(module_path!(), "::a_crafted_source_is_refused_in_every_form");
        let Some(home) = crate::test_home::isolated(test) else { return };
        let manifest = ("manifest.json", 0, br#"{"name": "Bad"}"#.as_slice());
        for (n, bad) in [("link", 0o120_777), ("../up", 0), ("pipe", 0o010_644)].into_iter().enumerate() {
            let zip = crate::ext_zip::tests::zip(&[manifest, (bad.0, bad.1, b"/etc/hosts")]);
            let crx = [b"Cr24".as_slice(), &3u32.to_le_bytes(), &2u32.to_le_bytes(), b"xx", &zip].concat();
            for (end, bytes) in [("zip", zip), ("crx", crx)] {
                let source = home.join(format!("{n}.{end}"));
                std::fs::write(&source, bytes).unwrap();
                assert!(super::stage_extension(&source).is_err(), "{source:?}");
                assert!(nothing_staged(&home) && !home.join(".config/cozzle/extensions/up").exists());
            }
        }
        // What the system writes is dropped when it is added, and nothing is left out of the fingerprint then.
        write_all(
            &home,
            &[("odd/manifest.json", r#"{"name": "Odd"}"#), ("odd/js/.DS_Store", "x"), ("odd/_metadata/a.js", "x")],
        );
        let odd = super::stage_extension(&home.join("odd")).unwrap();
        let super::What::Extension(dir, _) = &odd.what else { panic!("an extension") };
        assert!(!dir.join("js/.DS_Store").exists() && !dir.join("_metadata").exists());
        write_all(dir, &[("js/.DS_Store", "y")]);
        assert!(super::add(odd).is_err());
        // Nor may the manifest use the engine's folder.
        for path in ["_metadata/generated_indexed_rulesets/_ruleset1", "js/../\\u005fMetadata/a.js", "./_METADATA/x"] {
            let text = format!(r#"{{"name": "Bad", "content_scripts": [{{"js": ["{path}"]}}]}}"#);
            write_all(&home, &[("named/manifest.json", &text)]);
            assert_eq!(super::stage_extension(&home.join("named")).err(), Some(super::tr("ext.error.metadata").to_owned()));
        }
        assert!([r"\_metadata\x", "/_metadata", "_metadata./x", "_metadata::$INDEX_ALLOCATION/x"].into_iter().all(super::is_in_metadata));
        assert!(!["js/extract_metadata.js", "_metadata.js", "js/_metadata/x", "Reads _metadata", ""].into_iter().any(super::is_in_metadata));
        // The same three forms without the bad entry are fine.
        let zip = crate::ext_zip::tests::zip(&[manifest]);
        let crx = [b"Cr24".as_slice(), &3u32.to_le_bytes(), &2u32.to_le_bytes(), b"xx", &zip].concat();
        std::fs::write(home.join("good.zip"), zip).unwrap();
        std::fs::write(home.join("good.crx"), crx).unwrap();
        write_all(&home, &[("good/manifest.json", r#"{"name": "Bad"}"#)]);
        for good in ["good.zip", "good.crx", "good"] {
            assert_eq!(super::stage_extension(&home.join(good)).unwrap().name, "Bad", "{good}");
        }
        assert!(nothing_staged(&home));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/hosts", home.join("good/link")).unwrap();
            let error = super::stage_extension(&home.join("good")).map(|a| a.name).unwrap_err();
            assert!(error.contains("link") && nothing_staged(&home), "{error}");
            // One that is already installed stays in the list, off, so that the user can remove it.
            let installed = home.join(".config/cozzle/extensions/old");
            write_all(&installed, &[("manifest.json", r#"{"name": "Old"}"#)]);
            std::os::unix::fs::symlink("/etc/hosts", installed.join("link")).unwrap();
            let store = Store::load();
            assert_eq!((store.extensions[0].id.as_str(), store.extensions[0].runs()), ("old", false));
            assert!(super::ask_about("old").is_err());
        }
    }

    /// The user agrees to what the view showed, not to what another program put there meanwhile.
    #[test]
    fn files_swapped_after_the_view_are_refused() {
        let test = concat!(module_path!(), "::files_swapped_after_the_view_are_refused");
        let Some(home) = crate::test_home::isolated(test) else { return };
        let small = r#"{"name": "Ext", "version": "1"}"#;
        let greedy = r#"{"name": "Ext", "version": "1", "permissions": ["<all_urls>"]}"#;
        write_all(&home, &[("ext/manifest.json", small)]);
        super::add(super::stage_extension(&home.join("ext")).unwrap()).unwrap();
        assert!(Store::load().extensions[0].runs());
        // In the copy that waits: the version in place stays, and stays agreed to.
        write_all(&home, &[("ext/manifest.json", &small.replace("\"1\"", "\"2\""))]);
        let asking = super::stage_extension(&home.join("ext")).unwrap();
        let super::What::Extension(dir, _) = &asking.what else { panic!("an extension") };
        write_all(dir, &[("manifest.json", greedy)]);
        assert_eq!(super::add(asking).unwrap_err(), tr("ext.error.changed"));
        let store = Store::load();
        assert!(store.extensions[0].runs() && store.extensions[0].version == "1");
        // In an installed one: it is off as soon as it changed, and agreeing to the old view does not help.
        let installed = home.join(".config/cozzle/extensions/ext");
        write_all(&installed, &[("manifest.json", &small.replace("\"1\"", "\"3\""))]);
        let asking = super::ask_about("ext").unwrap();
        write_all(&installed, &[("manifest.json", greedy)]);
        assert_eq!(super::add(asking).unwrap_err(), tr("ext.error.changed"));
        assert!(!Store::load().extensions[0].runs());
    }

    /// The list that is shown, the file and what runs always agree.
    #[test]
    fn an_extension_turned_off_runs_again_only_when_the_user_adds_it() {
        let test = concat!(module_path!(), "::an_extension_turned_off_runs_again_only_when_the_user_adds_it");
        let Some(home) = crate::test_home::isolated(test) else { return };
        write_all(&home, &[("ext/manifest.json", r#"{"name": "Ext"}"#)]);
        super::add(super::stage_extension(&home.join("ext")).unwrap()).unwrap();
        let off = || {
            STORE.with_borrow_mut(|s| {
                s.extensions[0].enabled = false;
                s.save().unwrap();
            });
        };
        off();
        assert!(!Store::load().extensions[0].runs());
        // Only looking at it again changes nothing.
        drop(super::stage_extension(&home.join("ext")).unwrap());
        assert!(!Store::load().extensions[0].runs());
        super::add(super::stage_extension(&home.join("ext")).unwrap()).unwrap();
        assert!(STORE.with_borrow(|s| s.extensions[0].runs()) && Store::load().extensions[0].runs());
        // Removed from outside and put back while it is off: still off.
        off();
        let installed = home.join(".config/cozzle/extensions/ext");
        std::fs::remove_dir_all(&installed).unwrap();
        write_all(&installed, &[("manifest.json", r#"{"name": "Ext"}"#)]);
        assert!(!Store::load().extensions[0].runs());
    }

    #[gpui_kit::test]
    fn an_agent_can_only_ask_and_never_replaces_a_waiting_view(cx: &mut gpui_kit::TestAppContext) {
        let test = concat!(module_path!(), "::an_agent_can_only_ask_and_never_replaces_a_waiting_view");
        let Some(home) = crate::test_home::isolated(test) else { return };
        let source = home.join("wide.user.js");
        std::fs::write(&source, SCRIPT).unwrap();
        let file = home.join(".config/cozzle/userscripts/wide-pages.user.js");
        let (name, reads) = cx.update(|cx| super::ask_for_agent(super::stage(&source).unwrap(), cx)).unwrap();
        assert_eq!(name, "Wide Pages");
        assert!(reads[0].contains("example.test"), "{reads:?}");
        // A second one waits for its turn.
        std::fs::write(&source, SCRIPT.replace("Wide Pages", "Other")).unwrap();
        assert!(cx.update(|cx| super::ask_for_agent(super::stage(&source).unwrap(), cx)).is_err());
        // A click in the first moment is not an answer.
        cx.update(super::agree);
        assert!(!file.exists() && STORE.with_borrow(|s| s.asking.is_some()));
        STORE.with_borrow_mut(|s| {
            let asking = s.asking.as_mut().unwrap();
            asking.since = asking.since.checked_sub(std::time::Duration::from_secs(5)).unwrap();
        });
        // It comes into sight only now, so the wait begins again.
        let (window, _) = crate::app::test_ui::open(cx, |_, _| Panel);
        draw(cx, window);
        cx.update(super::agree);
        assert!(!file.exists());
        STORE.with_borrow_mut(|s| {
            let asking = s.asking.as_mut().unwrap();
            asking.since = asking.since.checked_sub(std::time::Duration::from_secs(5)).unwrap();
        });
        // Drawn again without leaving: nothing changes.
        cx.update(|cx| cx.refresh_windows());
        draw(cx, window);
        cx.update(super::agree);
        assert!(file.is_file() && super::installed("wide-pages.user.js").is_some());
        assert!(super::stage_installed("gone").is_err());
        // An unreadable list of what is off turns all of it off.
        assert!(Store::load().scripts[0].enabled);
        std::fs::write(home.join(".config/cozzle/extensions.json"), "{").unwrap();
        assert!(!Store::load().scripts[0].enabled);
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
        assert_eq!(add_script(&source), "Wide Pages");
        let file = home.join(".config/cozzle/userscripts/wide-pages.user.js");
        assert_eq!(std::fs::read_to_string(file).unwrap(), SCRIPT);
        let code = user_script_code("https://docs.example.test/a").unwrap();
        assert!(code.contains("maxWidth") && code.contains("\"Wide Pages\""), "{code}");
        assert!(user_script_code("https://other.test/").is_none());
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
        assert_eq!(stage_user_script(&plain).err().unwrap(), tr("ext.error.no_header"));
        let nowhere = home.join("nowhere.user.js");
        std::fs::write(&nowhere, "// ==UserScript==\n// @name X\n// ==/UserScript==\n").unwrap();
        assert_eq!(stage_user_script(&nowhere).err().unwrap(), tr("ext.error.no_match"));
        assert!(stage_user_script(&home.join("missing.user.js")).is_err());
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
        add_script(&source);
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

    /// One consent covers the copies of an item, so it ends for all of them, also for one that is turned on
    /// while it ends. And an item whose removal fails does not run either.
    #[gpui_kit::test]
    fn what_lost_its_consent_is_stopped(cx: &mut gpui_kit::TestAppContext) {
        use crate::logins::{Secret, fake_store};
        let Some(home) = crate::test_home::isolated(concat!(module_path!(), "::what_lost_its_consent_is_stopped"))
        else {
            return;
        };
        cx.executor().allow_parking();
        for id in ["dark", "copy"] {
            write_all(&home, &[(&format!(".config/cozzle/extensions/{id}/manifest.json"), r#"{"name": "Dark"}"#)]);
            super::add(super::ask_about(id).unwrap()).unwrap();
        }
        let (window, _) = crate::app::test_ui::open(cx, |_, _| Panel);
        let runs = |id: &str| STORE.with_borrow(|s| s.extensions.iter().any(|e| e.id == id && e.runs()));
        #[cfg(not(target_os = "linux"))]
        let ended = || super::ENDED.take();
        #[cfg(target_os = "linux")]
        let ended = || vec!["dark".to_owned(), "copy".to_owned()];
        assert!(runs("dark") && runs("copy"));
        ended();
        // The consent cannot end: the item stays, off and stopped, and the user is told.
        let secret = Secret { password: crate::login_vault::tests::new_password(), totp: String::new(), seal: String::new() };
        fake_store::set("", "https://a.test me", &secret).unwrap();
        fake_store::FULL.lock().unwrap().push("extension consents".into());
        cx.update(|cx| super::remove_now("dark".into(), cx).detach());
        cx.update(|cx| super::set_enabled("dark".into(), true, cx));
        wait(cx, window, || STORE.with_borrow(|s| s.error.is_some()));
        assert!(home.join(".config/cozzle/extensions/dark").exists());
        assert!(!runs("dark") && !runs("copy"));
        assert!(ended().contains(&"dark".to_owned()));
        fake_store::FULL.lock().unwrap().clear();
        // The list on disk still says on, as when it could not be written.
        std::fs::write(home.join(".config/cozzle/extensions.json"), "{}").unwrap();
        cx.update(|cx| super::finish(Err("x".into()), cx));
        assert!(!runs("dark") && !runs("copy"));
        // It ends: the copy stops too and asks again.
        cx.update(|cx| super::set_enabled("copy".into(), true, cx));
        assert!(runs("copy"));
        ended();
        cx.update(|cx| super::remove_now("dark".into(), cx).detach());
        cx.update(|cx| super::set_enabled("copy".into(), true, cx));
        wait(cx, window, || !home.join(".config/cozzle/extensions/dark").exists());
        assert!(!runs("copy") && ended().contains(&"copy".to_owned()));
        cx.update(|cx| super::set_enabled("copy".into(), true, cx));
        assert!(!runs("copy") && STORE.with_borrow(|s| s.asking.is_some()));
    }

    /// The store of the logins answers from a thread of its own.
    fn wait(cx: &mut gpui_kit::TestAppContext, window: gpui_kit::AnyWindowHandle, until: impl Fn() -> bool) {
        for _ in 0..400 {
            draw(cx, window);
            if until() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("it did not happen");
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
        // Nothing is installed before the user agrees, and Cancel leaves nothing behind.
        assert!(!home.join(".config/cozzle/extensions/dark-mode").exists());
        assert_eq!(STORE.with_borrow(|s| s.asking.as_ref().map(|a| a.name.clone())).as_deref(), Some("Dark Mode"));
        cx.update(|cx| super::update(cx, super::cancel));
        assert!(nothing_staged(&home));
        cx.update(|cx| super::update(cx, |s| super::ask(s, super::stage_extension(&home.join("picked")))));
        cx.update(super::agree);
        draw(cx, window);
        assert!(home.join(".config/cozzle/extensions/dark-mode/manifest.json").is_file());
        assert!(nothing_staged(&home));
        assert_eq!(list_json()["extensions"][0]["name"], "Dark Mode");
        // Installing the same name again replaces it.
        write(&home.join("again/manifest.json"), r#"{"name": "Dark Mode", "version": "3"}"#);
        let again = super::stage_extension(&home.join("again")).unwrap();
        // Until the user agrees the old version stays.
        assert_eq!(super::read_manifest(&home.join(".config/cozzle/extensions/dark-mode")).unwrap().version, "2");
        super::add(again).unwrap();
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
        assert_eq!(list_json()["userScripts"], serde_json::json!([]));
        cx.update(super::agree);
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
        cx.executor().allow_parking();
        let source = home.join("wide.user.js");
        std::fs::write(&source, SCRIPT).unwrap();
        add_script(&source);
        write(&home.join(".config/cozzle/extensions/dark/manifest.json"), r#"{"name": "Dark", "action": {}}"#);
        super::add(super::ask_about("dark").unwrap()).unwrap();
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
        wait(cx, window, || !home.join(".config/cozzle/userscripts").join(&file).exists());
        assert!(!home.join(".config/cozzle/userscripts").join(&file).exists());
        assert_eq!(list_json()["userScripts"], serde_json::json!([]));
        // An extension is removed as a folder.
        cx.update(|cx| super::remove("dark".into(), cx));
        cx.update(|cx| super::remove("dark".into(), cx));
        wait(cx, window, || list_json()["extensions"] == serde_json::json!([]));
        assert!(!home.join(".config/cozzle/extensions/dark").exists());
        assert_eq!(STORE.with_borrow(|s| s.error.clone()), None);
        // Removing what is already gone reports why.
        cx.update(|cx| super::remove("ghost.user.js".into(), cx));
        cx.update(|cx| super::remove("ghost.user.js".into(), cx));
        wait(cx, window, || STORE.with_borrow(|s| s.error.is_some()));
        assert!(STORE.with_borrow(|s| s.error.is_some()));
    }
    #[test]
    fn the_view_names_what_an_item_can_read() {
        let of = |manifest: serde_json::Value| {
            let access = access(&manifest);
            (access.every_site, access.sites, access.other)
        };
        let some = of(serde_json::json!({
            "content_scripts": [{ "matches": ["https://a.test/app/*"] }, { "matches": ["*://*.b.test/*"] }],
            "host_permissions": ["https://a.test/*"],
            "permissions": ["storage", "https://c.test/api"],
            "optional_permissions": ["cookies"],
        }));
        assert_eq!(some, (false, ["*.b.test", "a.test", "c.test"].map(String::from).into(), ["cookies", "storage"].map(String::from).into()));
        for every in [
            serde_json::json!({ "content_scripts": [{ "matches": ["<all_urls>"] }] }),
            serde_json::json!({ "optional_host_permissions": ["https://*/*"] }),
            serde_json::json!({ "permissions": ["debugger"] }),
            serde_json::json!({ "permissions": ["file:///*"] }),
        ] {
            assert!(of(every.clone()).0, "{every}");
        }
        // Nothing of the author's text can hide another part.
        let odd = super::Access::of(["https://good.test\u{202e}tset.live/*".to_owned()]);
        assert!(!odd.lines(super::FEW)[0].contains('\u{202e}'));
        let many = super::Access::of((0..20).map(|i| format!("https://s{i}.test/*")));
        assert!(many.lines(super::FEW)[0].contains("+12"));
        // The view that asks leaves none out, so that filler names hide nothing.
        let all = many.lines(usize::MAX);
        assert!((0..20).all(|i| all[0].contains(&format!("s{i}.test"))) && !all[0].contains('+'));
        assert!(super::Access::of(["https://*:8443/*".to_owned()]).every_site);
    }

    #[test]
    fn an_item_another_program_put_there_does_not_run() {
        let test = concat!(module_path!(), "::an_item_another_program_put_there_does_not_run");
        let Some(home) = crate::test_home::isolated(test) else { return };
        let page = "https://docs.example.test/a";
        let file = home.join(".config/cozzle/userscripts/wide-pages.user.js");
        write(&file, SCRIPT);
        write(&home.join(".config/cozzle/extensions/dark/manifest.json"), r#"{"name": "Dark", "version": "1"}"#);
        STORE.with_borrow_mut(|s| *s = Store::load());
        assert!(user_script_code(page).is_none());
        let list = list_json();
        assert_eq!((&list["extensions"][0]["enabled"], &list["extensions"][0]["needsConsent"]), (&false.into(), &true.into()));
        assert_eq!(list["userScripts"][0]["needsConsent"], true);
        let mut named = super::waiting_for_consent();
        named.sort();
        // Where no extension can run, none waits.
        assert_eq!(named, if super::supported() { vec!["Dark", "Wide Pages"] } else { vec!["Wide Pages"] });
        assert!(super::waiting_for_consent().is_empty(), "one notice");
        super::add(super::ask_about("wide-pages.user.js").unwrap()).unwrap();
        assert!(user_script_code(page).is_some());
        assert!(consent::Basis::new(None, "").check().is_ok());
        // Changed outside cozzle: off again.
        write(&file, &SCRIPT.replace("none", "0"));
        STORE.with_borrow_mut(|s| *s = Store::load());
        assert!(user_script_code(page).is_none());
        // Changed between the question and the answer: the answer is for other files.
        let asking = super::ask_about("wide-pages.user.js").unwrap();
        write(&file, SCRIPT);
        assert_eq!(super::add(asking).unwrap_err(), tr("ext.error.changed"));
    }
}
