//! The user's consent to an extension or user script: to its exact files, by their SHA-256 fingerprint.
//!
//! An item runs only with a consent for the files it has now, and only a click in Settings gives one. The
//! consents are in `~/.config/cozzle/extension-consents.json`, which any program of the same user can write,
//! an agent's shell included. So that file only says what may start. What may be in a page that gets a saved
//! login is in the `Ledger`, which is kept in the store of the logins. It has a random key, and each login
//! keeps a copy of that key with its password (`Secret::seal`). A login goes only by a ledger with its key:
//! whoever puts another ledger there does not know it, and whoever replaces the login loses the password.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde_json::{Map, Value, json};

use crate::i18n::{tr, tr_args};

/// An item that ran since the app started.
struct Ran {
    name: String,
    /// Its folder while it runs, checked again before a login is used. None for a user script, which runs
    /// from memory, and after it stopped.
    folder: Option<PathBuf>,
    /// Its place in the order in which the items started.
    nth: u64,
}

/// The rule index of an extension's folder that WebView2 adds.
struct Index {
    /// How many profiles are adding it, so WebView2 may be writing now.
    adding: u32,
    /// What it held when WebView2 said that the extension was added.
    digest: Option<String>,
}

struct State {
    /// Consents clicked in this run.
    fresh: BTreeSet<String>,
    /// Those of `fresh` that are not in the ledger yet.
    pending: BTreeSet<String>,
    /// Consents that the user ended in this run. Only another click brings one back.
    ended: BTreeSet<String>,
    /// Those of `ended` that ran with a consent before, with the key of the ledger it was in, or None for one
    /// clicked in this run. What is left of them in a page does not hold a login back.
    parted: BTreeMap<String, Option<String>>,
    ran: BTreeMap<String, Ran>,
    /// How many items started in this run.
    count: u64,
    /// Items that kept a login back.
    refused: BTreeSet<String>,
    /// The name of an item whose files changed while it ran, or that did not stop. Nobody knows what runs in
    /// the pages then, so no saved login goes to one before a restart.
    distrusted: Option<String>,
    /// By the extension's folder.
    indexes: BTreeMap<PathBuf, Index>,
}

impl State {
    /// Whether WebView2 is adding an extension, so nobody knows yet what it runs.
    fn is_adding(&self) -> bool {
        self.indexes.values().any(|index| index.adding > 0)
    }

    const fn new() -> Self {
        Self {
            fresh: BTreeSet::new(),
            pending: BTreeSet::new(),
            ended: BTreeSet::new(),
            parted: BTreeMap::new(),
            ran: BTreeMap::new(),
            count: 0,
            refused: BTreeSet::new(),
            distrusted: None,
            indexes: BTreeMap::new(),
        }
    }
}

/// Also held while the file is read and written again.
static STATE: Mutex<State> = Mutex::new(State::new());

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

fn path() -> Option<PathBuf> {
    #[cfg(test)]
    return Some(crate::settings::test_dir().join("extension-consents.json"));
    #[cfg(not(test))]
    crate::extensions::root().map(|dir| dir.join("extension-consents.json"))
}

/// By fingerprint: `on` and `told` (the notice named it).
fn read() -> Map<String, Value> {
    let text = path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    let mut all: Map<String, Value> = serde_json::from_str(&text).unwrap_or_default();
    // Writing a field into anything else panics.
    all.retain(|_, consent| consent.is_object());
    all
}

/// Changes the file. The caller holds `STATE`.
fn change(_: &MutexGuard<State>, edit: impl FnOnce(&mut Map<String, Value>)) -> Result<(), String> {
    let path = path().ok_or(tr("ext.error.no_home"))?;
    let mut all = read();
    edit(&mut all);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    if !path.exists() {
        std::fs::write(&path, "{}").map_err(|e| e.to_string())?;
    }
    crate::search::write_atomic(&path, &Value::Object(all).to_string())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Most an extension may hold.
pub const MAX_BYTES: u64 = 256 << 20;

/// What is in an extension's folder, by path below it. Everything cozzle says about an extension, its
/// fingerprint too, comes from one such reading, so no other program can change it in between. And a path
/// the manifest names is only looked up here, so it cannot lead out of the folder.
pub type Files = BTreeMap<PathBuf, Vec<u8>>;

/// Refuses a link, whose target can change, and anything else that is no file or folder.
pub fn read_folder(folder: &Path) -> Result<Files, String> {
    fn list(root: &Path, below: &Path, left: &mut u64, files: &mut Files) -> Result<(), String> {
        for entry in std::fs::read_dir(root.join(below)).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name();
            let path = below.join(&name);
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            if kind.is_dir() {
                list(root, &path, left, files)?;
            } else if kind.is_file() {
                let mut bytes = Vec::new();
                let file = std::fs::File::open(entry.path()).map_err(|e| e.to_string())?;
                std::io::Read::read_to_end(&mut std::io::Read::take(file, *left + 1), &mut bytes)
                    .map_err(|e| e.to_string())?;
                *left = left.checked_sub(bytes.len() as u64).ok_or(tr("ext.error.too_big"))?;
                files.insert(path, bytes);
            } else {
                return Err(refused(&name.to_string_lossy()));
            }
        }
        Ok(())
    }
    let mut files = Files::new();
    list(folder, Path::new(""), &mut { MAX_BYTES }, &mut files)?;
    Ok(files)
}

/// The error for a link or special file of this name.
pub fn refused(name: &str) -> String {
    tr_args("ext.error.link", &[("name", &crate::app::one_line(name, 60))])
}

/// Where WebView2 writes the index it makes of each rule set in the manifest (`declarative_net_request`) when
/// it adds the extension.
fn rule_indexes(files: &Files) -> Vec<PathBuf> {
    let text = files.get(Path::new("manifest.json")).map(|text| String::from_utf8_lossy(text)).unwrap_or_default();
    let manifest: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap_or_default();
    let count = manifest["declarative_net_request"]["rule_resources"].as_array().map_or(0, |sets| sets.len().min(100));
    let folder = Path::new("_metadata").join("generated_indexed_rulesets");
    (1..=count).map(|n| folder.join(format!("_ruleset{n}"))).collect()
}

/// Whether WebView2 is writing the index in `folder`, or wrote it in this run.
#[cfg(any(windows, test))]
pub fn has_index(folder: &Path) -> bool {
    state().indexes.get(folder).is_some_and(|index| index.adding > 0 || index.digest.is_some())
}

/// WebView2 begins to add the extension in `folder`.
#[cfg(any(windows, test))]
pub fn adding(folder: &Path) {
    let mut state = state();
    state.indexes.entry(folder.to_owned()).or_insert(Index { adding: 0, digest: None }).adding += 1;
}

/// WebView2 answered. Once it added the extension, its index may stay in the folder, but only as it is now.
#[cfg(any(windows, test))]
pub fn added(folder: &Path, is_added: bool) {
    let digest = is_added.then(|| read_folder(folder).ok()).flatten().map(|files| {
        let indexes = rule_indexes(&files);
        digest(files.iter().filter(|(path, _)| indexes.contains(path)))
    });
    if let Some(index) = state().indexes.get_mut(folder) {
        index.adding = index.adding.saturating_sub(1);
        index.digest = digest.or(index.digest.take());
    }
}

/// The fingerprint of `files`, which are in `folder`: of every file but the index that WebView2 itself wrote
/// there in this run. That one is not what the user agreed to, and any other file there counts as a change.
pub fn of_files(folder: &Path, files: &Files) -> String {
    let mut indexes = Vec::new();
    if let Some(index) = state().indexes.get(folder) {
        indexes = rule_indexes(files);
        let now = || digest(files.iter().filter(|(path, _)| indexes.contains(path)));
        if index.adding == 0 && index.digest != Some(now()) {
            indexes.clear();
        }
    }
    digest(files.iter().filter(|(path, _)| !indexes.contains(path)))
}

fn digest<'a>(files: impl Iterator<Item = (&'a PathBuf, &'a Vec<u8>)>) -> String {
    let mut all = ring::digest::Context::new(&ring::digest::SHA256);
    all.update(b"extension\0");
    for (path, bytes) in files {
        let name = path.as_os_str().as_encoded_bytes();
        // Lengths first, so that no two folders give the same bytes.
        all.update(&(name.len() as u64).to_le_bytes());
        all.update(name);
        all.update(&(bytes.len() as u64).to_le_bytes());
        all.update(bytes);
    }
    hex(all.finish().as_ref())
}

pub fn of_folder(folder: &Path) -> Result<String, String> {
    read_folder(folder).map(|files| of_files(folder, &files))
}

pub fn of_script(code: &str) -> String {
    let mut all = ring::digest::Context::new(&ring::digest::SHA256);
    all.update(b"script\0");
    all.update(code.as_bytes());
    hex(all.finish().as_ref())
}

/// The fingerprints that may run.
pub fn given() -> BTreeSet<String> {
    let state = state();
    let on = read().into_iter().filter(|(_, consent)| consent["on"] == true).map(|(of, _)| of);
    on.filter(|of| !state.ended.contains(of)).collect()
}

/// Called only for the user's own click on Add or Allow in Settings.
pub fn give(fingerprint: &str) -> Result<(), String> {
    let mut state = state();
    change(&state, |all| {
        let consent = all.entry(fingerprint).or_insert_with(|| json!({}));
        consent["on"] = true.into();
    })?;
    state.refused.remove(fingerprint);
    state.ended.remove(fingerprint);
    state.parted.remove(fingerprint);
    state.fresh.insert(fingerprint.to_owned());
    state.pending.insert(fingerprint.to_owned());
    Ok(())
}

/// The user removed or replaced items: ends every consent but those in `keep`. `ledger` is the one that held
/// them, without these now. Nothing changes when the file cannot be written.
pub fn end_all_but(
    keep: &BTreeSet<String>,
    ledger: &Ledger,
    was_agreed: &BTreeSet<String>,
) -> Result<(), String> {
    let mut state = state();
    change(&state, |all| {
        for (_, consent) in all.iter_mut().filter(|(of, _)| !keep.contains(*of)) {
            consent["on"] = false.into();
        }
    })?;
    let gone: Vec<String> = state.fresh.union(was_agreed).filter(|of| !keep.contains(*of)).cloned().collect();
    for of in &gone {
        let by = if state.fresh.remove(of) { None } else { Some(ledger.key.to_string()) };
        state.parted.insert(of.clone(), by);
        state.pending.remove(of);
        state.ended.insert(of.clone());
    }
    Ok(())
}

/// Those of `fingerprints` that the notice has not named yet. Each is named once.
pub fn untold(fingerprints: &[String]) -> Vec<String> {
    let state = state();
    let all = read();
    let new: Vec<String> =
        fingerprints.iter().filter(|of| all.get(*of).is_none_or(|c| c["told"] != true)).cloned().collect();
    if !new.is_empty() {
        let tell = |all: &mut Map<String, Value>| {
            for of in &new {
                all.entry(of.as_str()).or_insert_with(|| json!({}))["told"] = true.into();
            }
        };
        change(&state, tell).ok();
    }
    new
}

/// The item begins to run, so every saved login used from now on asks for its consent.
pub fn ran(fingerprint: &str, name: &str, folder: Option<&Path>) {
    let mut state = state();
    if let Some(folder) = folder {
        forget_folder(&mut state, folder);
    }
    // One whose consent ended and that starts again is no longer what was left of it.
    let is_back = state.ended.contains(fingerprint);
    if is_back {
        state.parted.remove(fingerprint);
    }
    let nth = state.ran.get(fingerprint).filter(|_| !is_back).map_or(state.count + 1, |ran| ran.nth);
    state.count = state.count.max(nth);
    let ran = Ran { name: name.to_owned(), folder: folder.map(Path::to_owned), nth };
    state.ran.insert(fingerprint.to_owned(), ran);
}

/// The item in `folder` no longer runs, so its files may change from now on.
#[cfg(any(not(target_os = "linux"), test))]
pub fn stopped(folder: &Path) {
    check_files(Some(folder));
    forget_folder(&mut state(), folder);
}

/// An item runs that is not the one the user agreed to, or did not stop.
#[cfg(not(target_os = "linux"))]
pub fn distrust(name: &str) {
    state().distrusted.get_or_insert_with(|| name.to_owned());
}

/// Notes when the files of a running item, or of the one in `only`, are not those that it started with.
fn check_files(only: Option<&Path>) {
    let running: Vec<(String, PathBuf)> = {
        let state = state();
        let folders = state.ran.iter().filter_map(|(of, ran)| Some((of.clone(), ran.folder.clone()?)));
        folders.filter(|(_, folder)| only.is_none_or(|only| only == folder)).collect()
    };
    for (of, folder) in running {
        // Takes long for a large one, so the window must not wait for the lock meanwhile.
        if of_folder(&folder).as_ref() == Ok(&of) {
            continue;
        }
        let mut state = state();
        // The user may have replaced it in that time.
        let name = state.ran.get(&of).filter(|ran| ran.folder.as_ref() == Some(&folder)).map(|ran| ran.name.clone());
        if state.distrusted.is_none() {
            state.distrusted = name;
        }
    }
}

fn forget_folder(state: &mut State, folder: &Path) {
    for ran in state.ran.values_mut().filter(|ran| ran.folder.as_deref() == Some(folder)) {
        ran.folder = None;
    }
}

/// Whether the item kept a saved login back, so the user has to agree once more.
pub fn is_refused(fingerprint: &str) -> bool {
    state().refused.contains(fingerprint)
}

/// The consents that the saved logins go by.
#[derive(Clone, PartialEq)]
pub struct Ledger {
    pub key: zeroize::Zeroizing<String>,
    pub agreed: BTreeSet<String>,
}

impl Ledger {
    /// With a new key, so no saved login goes by it yet.
    pub fn new() -> Result<Self, String> {
        use ring::rand::SecureRandom as _;
        let mut key = zeroize::Zeroizing::new([0u8; 32]);
        ring::rand::SystemRandom::new().fill(&mut *key).map_err(|_| tr("logins.vault.damaged").to_owned())?;
        Ok(Self { key: hex(&*key).into(), agreed: BTreeSet::new() })
    }

    pub fn parse(text: &str) -> Option<Self> {
        let value: Value = serde_json::from_str(text).ok()?;
        let key = value["key"].as_str().filter(|key| !key.is_empty())?;
        let agreed = value["agreed"].as_array()?.iter().filter_map(|of| of.as_str().map(str::to_owned)).collect();
        Some(Self { key: key.to_owned().into(), agreed })
    }

    pub fn to_text(&self) -> String {
        json!({ "key": self.key.as_str(), "agreed": self.agreed }).to_string()
    }
}

/// What one login goes by: the ledger with its key, or nothing.
pub struct Basis(Option<Ledger>);

/// That a login may go to a page now. Only `Basis::check` makes one, and each fill takes one.
pub struct Checked {
    count: u64,
}

impl Basis {
    pub fn new(ledger: Option<Ledger>, seal: &str) -> Self {
        Self(ledger.filter(|ledger| !seal.is_empty() && ledger.key.as_str() == seal))
    }

    /// Reads the files of all that runs again, so not on the main thread. The error names the item that keeps
    /// the login back.
    pub fn check(&self) -> Result<Checked, String> {
        let count = state().count;
        check_files(None);
        self.all_agreed()?;
        Ok(Checked { count })
    }

    fn all_agreed(&self) -> Result<(), String> {
        let mut state = state();
        if let Some(name) = &state.distrusted {
            return Err(tr_args("logins.error.restart", &[("name", name)]));
        }
        if state.is_adding() {
            return Err(tr("logins.error.try_again").into());
        }
        let is_agreed = |of: &String| {
            let in_ledger = self.0.as_ref().is_some_and(|l| l.agreed.contains(of)) && !state.ended.contains(of);
            let has_parted = state.parted.get(of).is_some_and(|by| {
                by.as_ref().is_none_or(|key| self.0.as_ref().is_some_and(|l| l.key.as_str() == key))
            });
            state.fresh.contains(of) || in_ledger || has_parted
        };
        let found = state.ran.iter().find(|(of, _)| !is_agreed(of)).map(|(of, ran)| (of.clone(), ran.name.clone()));
        let Some((of, name)) = found else { return Ok(()) };
        state.refused.insert(of);
        Err(tr_args("logins.error.extension", &[("name", &name)]))
    }
}

impl Checked {
    /// Whether nothing started and no file changed since. Quick, for the moment of the fill.
    pub fn is_current(&self) -> bool {
        let state = state();
        state.count == self.count && state.distrusted.is_none() && !state.is_adding()
    }
}

/// Whether a consent of this run is not in the ledger yet.
pub fn is_pending() -> bool {
    !state().pending.is_empty()
}

/// The consents of this run.
pub fn fresh() -> BTreeSet<String> {
    state().fresh.clone()
}

/// The ledger has these now.
pub fn settled(agreed: &BTreeSet<String>) {
    state().pending.retain(|of| !agreed.contains(of));
}

/// As after a restart of the app: only the file is left.
#[cfg(test)]
pub(crate) fn restart() {
    *state() = State::new();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(of: &[&String]) -> BTreeSet<String> {
        of.iter().map(|of| (*of).clone()).collect()
    }

    fn error(basis: &Basis) -> String {
        basis.check().map(|_| ()).unwrap_err()
    }

    #[test]
    fn a_fingerprint_covers_every_file_and_name() {
        let dir = crate::settings::test_dir().join("ext");
        std::fs::create_dir_all(dir.join("js")).unwrap();
        std::fs::write(dir.join("manifest.json"), "{}").unwrap();
        std::fs::write(dir.join("js/a.js"), "1").unwrap();
        let first = of_folder(&dir).unwrap();
        assert_eq!(of_folder(&dir).unwrap(), first);
        std::fs::create_dir_all(dir.join("_metadata")).unwrap();
        for name in ["new.js", ".DS_Store", "js/.DS_Store", "_metadata/rules"] {
            std::fs::write(dir.join(name), "").unwrap();
            assert_ne!(of_folder(&dir).unwrap(), first, "{name}");
            std::fs::remove_file(dir.join(name)).unwrap();
        }
        std::fs::write(dir.join("js/a.js"), "2").unwrap();
        assert_ne!(of_folder(&dir).unwrap(), first);
        std::fs::write(dir.join("js/a.js"), "1").unwrap();
        assert_eq!(of_folder(&dir).unwrap(), first);
        std::fs::rename(dir.join("js/a.js"), dir.join("js/b.js")).unwrap();
        assert_ne!(of_folder(&dir).unwrap(), first);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/etc/hosts", dir.join("link.js")).unwrap();
            assert!(of_folder(&dir).is_err());
        }
        assert_ne!(of_script("a"), of_script("b"));
    }

    /// WebView2 writes one index for each rule set while it adds an extension.
    #[test]
    fn only_the_index_that_webview2_wrote_may_come_in() {
        let test = concat!(module_path!(), "::only_the_index_that_webview2_wrote_may_come_in");
        let Some(home) = crate::test_home::isolated(test) else { return };
        let dir = home.join("rules");
        let index = |name: &str| dir.join("_metadata/generated_indexed_rulesets").join(name);
        std::fs::create_dir_all(index("")).unwrap();
        let manifest = r#"{"declarative_net_request": {"rule_resources": [{"id": "a"}, {"id": "b"}]}}"#;
        std::fs::write(dir.join("manifest.json"), format!("\u{feff}{manifest}")).unwrap();
        let now = || of_folder(&dir).unwrap();
        let agreed = now();
        let write_indexes = |text: &str| ["_ruleset1", "_ruleset2"].map(|name| std::fs::write(index(name), text).unwrap());
        write_indexes("made");
        assert_ne!(now(), agreed, "WebView2 was not adding it");
        assert!(!has_index(&dir));
        let none = Basis::new(None, "");
        let checked = none.check().unwrap();
        adding(&dir);
        assert!(has_index(&dir));
        assert!(!checked.is_current(), "no login is filled meanwhile");
        assert_eq!(none.check().err(), Some(tr("logins.error.try_again").to_owned()));
        assert_eq!(now(), agreed);
        added(&dir, false);
        assert_ne!(now(), agreed, "WebView2 did not add it");
        assert!(!has_index(&dir) && none.check().is_ok());
        // Two profiles at once.
        adding(&dir);
        adding(&dir);
        added(&dir, true);
        assert_eq!(now(), agreed);
        added(&dir, true);
        assert_eq!(now(), agreed);
        for other in ["_ruleset0", "_ruleset3", "_ruleset1.js", "a.js", "../_ruleset1", "../../_ruleset1"] {
            std::fs::write(index(other), "made").unwrap();
            assert_ne!(now(), agreed, "{other}");
            std::fs::remove_file(index(other)).unwrap();
        }
        write_indexes("changed");
        assert_ne!(now(), agreed, "somebody else changed it");
        write_indexes("made");
        assert_eq!(now(), agreed);
        #[cfg(unix)]
        {
            std::fs::rename(index("_ruleset1"), dir.with_extension("made")).unwrap();
            std::os::unix::fs::symlink(dir.with_extension("made"), index("_ruleset1")).unwrap();
            assert!(of_folder(&dir).is_err(), "a link");
            std::fs::remove_file(index("_ruleset1")).unwrap();
        }
        // The index of one folder says nothing about another, and without rule sets there is none.
        write_indexes("made");
        std::fs::write(dir.join("manifest.json"), "{}").unwrap();
        let without = now();
        std::fs::remove_dir_all(dir.join("_metadata")).unwrap();
        assert_ne!(now(), without);
    }

    #[test]
    fn only_a_click_or_the_ledger_of_the_login_lets_it_out() {
        let test = concat!(module_path!(), "::only_a_click_or_the_ledger_of_the_login_lets_it_out");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let (agreed, forged) = (of_script("agreed"), of_script("forged"));
        let none = || Basis::new(None, "");
        assert!(none().check().is_ok(), "nothing ran");
        give(&agreed).unwrap();
        ran(&agreed, "Agreed", None);
        assert!(given().contains(&agreed) && none().check().is_ok(), "clicked in this run");

        restart();
        ran(&agreed, "Agreed", None);
        let mut ledger = Ledger::new().unwrap();
        ledger.agreed.insert(agreed.clone());
        let ledger = Ledger::parse(&ledger.to_text()).unwrap();
        let basis = Basis::new(Some(ledger.clone()), &ledger.key);
        assert!(basis.check().is_ok());
        // A login with another key, or an older one without any, does not go by it.
        for seal in ["", Ledger::new().unwrap().key.as_str()] {
            assert!(error(&Basis::new(Some(ledger.clone()), seal)).contains("Agreed"));
        }
        assert!(is_refused(&agreed));

        // Another program writes a consent: it starts, but no saved login goes to a page, also when it starts
        // only on a later page of a sign-in that is already under way.
        restart();
        let before = basis.check().unwrap();
        change(&state(), |all| {
            all.insert(forged.clone(), json!({ "on": true }));
        })
        .unwrap();
        assert!(given().contains(&forged) && before.is_current());
        ran(&forged, "Forged", None);
        assert!(!before.is_current());
        assert!(error(&basis).contains("Forged"));
    }

    /// Its consent ended, but another program put the list back.
    #[test]
    fn an_ended_consent_comes_back_only_with_a_click() {
        let test = concat!(module_path!(), "::an_ended_consent_comes_back_only_with_a_click");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        for was_clicked in [true, false] {
            restart();
            let of = of_script(if was_clicked { "clicked" } else { "older" });
            let mut ledger = Ledger::new().unwrap();
            ledger.agreed.insert(of.clone());
            let basis = Basis::new(Some(ledger.clone()), &ledger.key);
            give(&of).unwrap();
            if !was_clicked {
                restart();
            }
            ran(&of, "Item", None);
            let list = std::fs::read(path().unwrap()).unwrap();
            end_all_but(&BTreeSet::new(), &ledger, &ledger.agreed).unwrap();
            assert!(basis.check().is_ok(), "what is left of it ran with a consent");
            std::fs::write(path().unwrap(), list).unwrap();
            assert!(!given().contains(&of), "it does not start again");
            ran(&of, "Item", None);
            assert!(error(&basis).contains("Item"), "and does not count when it does");
            give(&of).unwrap();
            assert!(given().contains(&of) && basis.check().is_ok());
        }
    }

    /// Another program put entries there that are no consents.
    #[test]
    fn a_broken_list_is_read_and_written_without_a_panic() {
        let test = concat!(module_path!(), "::a_broken_list_is_read_and_written_without_a_panic");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let of = of_script("x");
        give("other").unwrap();
        std::fs::write(path().unwrap(), format!(r#"{{"{of}": 1, "b": [], "c": null}}"#)).unwrap();
        assert!(given().is_empty());
        // The notice names each item once.
        assert_eq!(untold(std::slice::from_ref(&of)), std::slice::from_ref(&of));
        assert!(untold(std::slice::from_ref(&of)).is_empty());
        give(&of).unwrap();
        assert!(given().contains(&of));
        for text in ["", "{}", r#"{"key":"","agreed":[]}"#, r#"{"key":"a"}"#, "[1]"] {
            assert!(Ledger::parse(text).is_none(), "{text}");
        }
    }

    #[test]
    fn files_changed_while_it_runs_keep_the_login_back() {
        let test = concat!(module_path!(), "::files_changed_while_it_runs_keep_the_login_back");
        let Some(home) = crate::test_home::isolated(test) else { return };
        let dir = home.join("ext");
        std::fs::create_dir_all(&dir).unwrap();
        let none = Basis::new(None, "");
        std::fs::write(dir.join("manifest.json"), "1").unwrap();
        let first = of_folder(&dir).unwrap();
        give(&first).unwrap();
        ran(&first, "Ext", Some(&dir));
        assert!(none.check().is_ok());
        // The user adds a new version in its place: the old one stopped, as it was.
        stopped(&dir);
        std::fs::write(dir.join("manifest.json"), "2").unwrap();
        let second = of_folder(&dir).unwrap();
        end_all_but(&set(&[&second]), &Ledger::new().unwrap(), &BTreeSet::new()).unwrap();
        give(&second).unwrap();
        ran(&second, "Ext", Some(&dir));
        assert!(none.check().is_ok());
        // Changed while it runs. Putting the files back, or ending it, does not undo what ran.
        for noticed_by_its_end in [false, true] {
            restart();
            std::fs::write(dir.join("manifest.json"), "2").unwrap();
            give(&second).unwrap();
            ran(&second, "Ext", Some(&dir));
            let checked = none.check().unwrap();
            std::fs::write(dir.join("manifest.json"), "3").unwrap();
            if noticed_by_its_end {
                stopped(&dir);
            }
            assert_eq!(error(&none), tr_args("logins.error.restart", &[("name", &"Ext")]));
            std::fs::write(dir.join("manifest.json"), "2").unwrap();
            assert!(none.check().is_err() && !checked.is_current());
        }
    }
}
