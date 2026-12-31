//! Managed policy set by an organization's IT. The app only reads it; the user cannot override it.
//!
//! - macOS: managed preferences for the bundle id (delivered by a configuration profile). Only keys
//!   that CFPreferences reports as forced count, so a value the user wrote with `defaults` is ignored.
//! - Windows: values under `HKLM\Software\Policies\Buzzle\cozzle`.
//! - Linux: `/etc/cozzle/policy.json`, only when it and its folder are owned by root and not writable
//!   by group or others.
//!
//! Precedence is policy > user > project. Every key is optional and only ever makes the app stricter
//! (except `auditLog`, which may also force the log on, and `updateHour`, which only moves the
//! automatic update check to one hour of the day).

use std::path::PathBuf;
use std::sync::{Arc, RwLock};

use serde_json::{Map, Value};

use crate::computer_mode::Mode;
use crate::settings::{Removals, VaultLock};

/// Bundle id from `assets/macos/Info.plist`; managed preferences are stored under it.
#[cfg(target_os = "macos")]
const BUNDLE_ID: &str = "tools.buzzle.cozzle";
#[cfg(target_os = "linux")]
const LINUX_FILE: &str = "/etc/cozzle/policy.json";
#[cfg(windows)]
const WINDOWS_KEY: &str = r"HKLM\Software\Policies\Buzzle\cozzle";

/// Keys that may only turn a feature off (`false`).
const OFF_ONLY: &[&str] = &[
    "bypassPermissions",
    "extensions",
    "userScripts",
    "savedLogins",
    "updateCheck",
    "editorAgentActions",
    "remoteWorkspaces",
    "designMode",
    "agentTabInput",
    "chromiumEngine",
];
/// Keys that may only turn a safeguard on (`true`).
const ON_ONLY: &[&str] = &["agentLoginConfirm"];
/// All keys read from the platform store.
pub const KEYS: &[&str] = &[
    "bypassPermissions",
    "allowedAgents",
    "extensions",
    "userScripts",
    "savedLogins",
    "updateCheck",
    "updateHour",
    "fanOut",
    "editorAgentActions",
    "remoteWorkspaces",
    "designMode",
    "agentTabInput",
    "chromiumEngine",
    "agentLoginConfirm",
    "loginVaultLock",
    "agentContainers",
    COMPUTER_USE,
    "auditLog",
    "auditLogPath",
    REMOVALS,
];
/// The widest step for removals in the working folder (`Settings::bypass_removals`) that a user may choose. A value that is there but not
/// valid counts as `Removals::Ask`, so a typo never leaves the user a wider step.
const REMOVALS: &str = "bypassRemovals";
const COMPUTER_USE: &str = "computerUse";
/// Settings rows that a policy key locks: (policy key, settings key).
const SETTING_KEYS: &[(&str, &str)] = &[
    ("bypassPermissions", "bypassPermissions"),
    // An agent the user starts that way by hand still gets cozzle's cards.
    ("bypassPermissions", "bypassAutoAllow"),
    ("updateCheck", "updateCheck"),
    ("updateHour", "updateHour"),
    ("auditLog", "auditLog"),
    ("auditLogPath", "auditLogPath"),
    ("agentLoginConfirm", "browser.agentLoginConfirm"),
    ("chromiumEngine", "browser.engine"),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Policy {
    /// Accepted keys only, already validated.
    values: Map<String, Value>,
}

impl Policy {
    /// Keeps only known keys with a valid value. Returns the policy and the keys it dropped.
    pub fn from_json(value: &Value) -> (Self, Vec<String>) {
        let mut values = Map::new();
        let mut dropped = Vec::new();
        for (key, v) in value.as_object().into_iter().flatten() {
            let ok = match key.as_str() {
                k if OFF_ONLY.contains(&k) => *v == Value::Bool(false),
                k if ON_ONLY.contains(&k) => *v == Value::Bool(true),
                "auditLog" => v.is_boolean(),
                "auditLogPath" => v.as_str().is_some_and(|p| PathBuf::from(p).is_absolute()),
                "fanOut" => v.as_u64().is_some(),
                "updateHour" => v.as_u64().is_some_and(|h| h < 24),
                "loginVaultLock" => VaultLock::parse(v).is_some(),
                REMOVALS => Removals::parse(v).is_some(),
                "agentContainers" => matches!(v.as_str(), Some("off" | "required")),
                // An invalid value stays: it means "off" (`computer_use`), not "no rule".
                COMPUTER_USE => true,
                "allowedAgents" => v
                    .as_array()
                    .is_some_and(|a| a.iter().all(|id| id.as_str().is_some_and(|s| !s.is_empty()))),
                _ => false,
            };
            if ok {
                values.insert(key.clone(), v.clone());
            } else {
                if key == REMOVALS {
                    values.insert(key.clone(), Value::from(Removals::Ask.name()));
                }
                dropped.push(key.clone());
            }
        }
        (Self { values }, dropped)
    }

    #[allow(dead_code)] // cozzle-cli only
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    #[allow(dead_code)] // cozzle-cli only
    pub fn to_json(&self) -> Value {
        Value::Object(self.values.clone())
    }

    /// Whether the policy turned this feature off.
    fn off(&self, key: &str) -> bool {
        self.values.get(key) == Some(&Value::Bool(false))
    }

    pub fn extensions(&self) -> bool {
        !self.off("extensions")
    }
    pub fn user_scripts(&self) -> bool {
        !self.off("userScripts")
    }
    pub fn saved_logins(&self) -> bool {
        !self.off("savedLogins")
    }
    pub fn editor_agent_actions(&self) -> bool {
        !self.off("editorAgentActions")
    }
    #[allow(dead_code)] // app only
    pub fn remote_workspaces(&self) -> bool {
        !self.off("remoteWorkspaces")
    }
    #[allow(dead_code)] // app only
    pub fn design_mode(&self) -> bool {
        !self.off("designMode")
    }
    /// `agentTabInput: false`: agents cannot type into tabs they did not create, even with approval.
    #[allow(dead_code)] // app only
    pub fn agent_tab_input(&self) -> bool {
        !self.off("agentTabInput")
    }

    /// `chromiumEngine: false`: browser tabs use the system web view only.
    #[allow(dead_code)] // app only
    pub fn chromium_engine(&self) -> bool {
        !self.off("chromiumEngine")
    }

    /// `agentContainers`: "off" turns agent containers off, "required" runs every agent cozzle starts in one.
    #[allow(dead_code)] // app only
    pub fn containers_allowed(&self) -> bool {
        self.values.get("agentContainers").and_then(Value::as_str) != Some("off")
    }
    pub fn containers_required(&self) -> bool {
        self.values.get("agentContainers").and_then(Value::as_str) == Some("required")
    }

    /// `computerUse`: the most a user may choose for computer use, "off", "ask" or "bypass". Anything else means "off".
    pub fn computer_use(&self) -> Mode {
        match self.values.get(COMPUTER_USE) {
            None => Mode::Bypass,
            Some(value) => value.as_str().and_then(Mode::parse).unwrap_or_default(),
        }
    }

    /// Whether cozzle integrates this agent (guide injection, skip-prompts flag, launch environment).
    #[allow(dead_code)] // cozzle-cli only
    pub fn agent_allowed(&self, id: &str) -> bool {
        self.values
            .get("allowedAgents")
            .and_then(Value::as_array)
            .is_none_or(|list| list.iter().any(|a| a.as_str() == Some(id)))
    }

    /// Lowers `max` to the policy's fan-out limit (0 turns fan-out off).
    pub fn fan_out_max(&self, max: usize) -> usize {
        self.values
            .get("fanOut")
            .and_then(Value::as_u64)
            .map_or(max, |n| max.min(n as usize))
    }

    /// `loginVaultLock`: the longest auto-lock of the saved-login vault a user may choose.
    pub fn vault_lock_cap(&self) -> Option<VaultLock> {
        self.values.get("loginVaultLock").and_then(VaultLock::parse)
    }

    /// `bypassRemovals`: the widest step a user may choose.
    pub fn removals_cap(&self) -> Option<Removals> {
        self.values.get(REMOVALS).map(|v| Removals::parse(v).unwrap_or(Removals::Ask))
    }

    /// The settings row `key` (a settings key) is fixed by the policy.
    pub fn locks(&self, key: &str) -> bool {
        // A cap at the first step leaves nothing to choose.
        if key == REMOVALS {
            return self.removals_cap() == Some(Removals::Ask);
        }
        // A cap at the shortest time leaves nothing to choose.
        if key == "browser.loginVaultLock" {
            return self.vault_lock_cap() == Some(VaultLock::Min15);
        }
        SETTING_KEYS
            .iter()
            .any(|(policy, setting)| *setting == key && self.values.contains_key(*policy))
    }

    /// Policy values that replace user and project settings, as settings keys.
    pub fn setting_values(&self) -> impl Iterator<Item = (&'static str, &Value)> {
        SETTING_KEYS
            .iter()
            .filter_map(|(policy, setting)| Some((*setting, self.values.get(*policy)?)))
    }
}

static CURRENT: RwLock<Option<Arc<Policy>>> = RwLock::new(None);

/// The policy read at startup or at the last `reload`.
pub fn current() -> Arc<Policy> {
    if let Some(p) = CURRENT.read().unwrap_or_else(|e| e.into_inner()).as_ref() {
        return p.clone();
    }
    reload()
}

/// Reads the policy again (at startup and when the app becomes active). Windows runs a program for it, so once
/// the window is open this belongs in the background. When it cannot be read, the last known one stays in force. On
/// Windows that holds only when `reg` does not start or is stopped: its other failures look like no policy.
pub fn reload() -> Arc<Policy> {
    let read = read_store();
    let mut current = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    if let (None, Some(last)) = (&read, current.as_ref()) {
        return last.clone();
    }
    let (policy, dropped) = Policy::from_json(&read.unwrap_or_default());
    if !dropped.is_empty() {
        eprintln!("cozzle: ignored policy keys: {}", dropped.join(", "));
    }
    let policy = Arc::new(policy);
    *current = Some(policy.clone());
    policy
}

/// What a test reads instead of this computer's policy. Every test of a process shares it, so only a test with a
/// process of its own (`test_home::isolated`) sets it.
#[cfg(test)]
pub static TEST_STORE: std::sync::Mutex<Option<fn() -> Option<Value>>> = std::sync::Mutex::new(None);

fn read_store() -> Option<Value> {
    #[cfg(test)]
    if let Some(read) = *TEST_STORE.lock().unwrap_or_else(|e| e.into_inner()) {
        return read();
    }
    read()
}

/// What the platform holds, Null without a policy. None: it could not be read.
#[cfg(target_os = "macos")]
fn read() -> Option<Value> {
    Some(mac::read())
}

#[cfg(target_os = "linux")]
fn read() -> Option<Value> {
    linux_read(std::path::Path::new(LINUX_FILE))
}

#[cfg(windows)]
fn read() -> Option<Value> {
    /// How `reg` ends when the key is not there. It ends the same way on every other failure, such as a key it may
    /// not read, and only its translated text tells them apart. So those count as no policy too.
    const NO_KEY: i32 = 1;
    let reg = std::env::var_os("SystemRoot")
        .map_or_else(|| PathBuf::from("reg.exe"), |r| PathBuf::from(r).join(r"System32\reg.exe"));
    let mut command = crate::background::command(reg);
    command.args(["query", WINDOWS_KEY]);
    let out = command.output().ok()?;
    match out.status.code() {
        Some(0) => Some(parse_reg(&String::from_utf8_lossy(&out.stdout))),
        Some(NO_KEY) => Some(Value::Null),
        _ => None,
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn read() -> Option<Value> {
    Some(Value::Null)
}

/// Output of `reg query <key>`: `    name    REG_TYPE    data` lines. Multi-strings show `\0` between items.
#[cfg_attr(not(windows), allow(dead_code))]
fn parse_reg(text: &str) -> Value {
    let mut out = Map::new();
    for line in text.lines() {
        let mut parts = line.trim().splitn(3, "    ");
        let (Some(name), Some(kind)) = (parts.next(), parts.next()) else {
            continue;
        };
        if !KEYS.contains(&name) {
            continue;
        }
        let data = parts.next().unwrap_or("").trim();
        let value = match kind {
            "REG_DWORD" | "REG_QWORD" => {
                let n = u64::from_str_radix(data.trim_start_matches("0x"), 16).ok();
                match (name, n) {
                    ("fanOut" | "updateHour", Some(n)) => Value::from(n),
                    (_, Some(n)) => Value::Bool(n != 0),
                    (REMOVALS, None) => Value::Null,
                    _ => continue,
                }
            }
            "REG_SZ" | "REG_EXPAND_SZ" if name == "allowedAgents" => {
                Value::Array(data.split([',', ' ']).filter(|s| !s.is_empty()).map(Value::from).collect())
            }
            "REG_SZ" | "REG_EXPAND_SZ" => Value::from(data),
            "REG_MULTI_SZ" => {
                Value::Array(data.split("\\0").filter(|s| !s.is_empty()).map(Value::from).collect())
            }
            // No valid value, but not "no value" either.
            _ if [REMOVALS, COMPUTER_USE].contains(&name) => Value::Null,
            _ => continue,
        };
        out.insert(name.to_owned(), value);
    }
    Value::Object(out)
}

/// The Linux file counts only when nobody but root can have written it.
#[cfg_attr(not(unix), allow(dead_code))]
fn trusted(uid: u32, mode: u32) -> bool {
    uid == 0 && mode & 0o022 == 0
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn linux_read(path: &std::path::Path) -> Option<Value> {
    use std::os::unix::fs::MetadataExt as _;
    read_file(path, |p| std::fs::metadata(p).map(|m| trusted(m.uid(), m.mode())))
}

/// The policy in the file `path`, Null without one or when `is_trusted` refuses it or its folder. None when it cannot
/// be read, also while it is only half written.
#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn read_file(
    path: &std::path::Path,
    is_trusted: impl Fn(&std::path::Path) -> std::io::Result<bool>,
) -> Option<Value> {
    let unread = |p: &std::path::Path, e: &dyn std::fmt::Display| eprintln!("cozzle: could not read {}: {e}", p.display());
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(Value::Null),
        Err(e) => {
            unread(path, &e);
            return None;
        }
    };
    for p in [Some(path), path.parent()].into_iter().flatten() {
        match is_trusted(p) {
            Ok(true) => {}
            Ok(false) => {
                eprintln!(
                    "cozzle: ignored {}: must be owned by root and not writable by group or others",
                    p.display()
                );
                return Some(Value::Null);
            }
            Err(e) => {
                unread(p, &e);
                return None;
            }
        }
    }
    serde_json::from_str(&text).inspect_err(|e| unread(path, e)).ok()
}

#[cfg(target_os = "macos")]
mod mac {
    use core_foundation::array::CFArray;
    use core_foundation::base::{CFType, TCFType};
    use core_foundation::boolean::CFBoolean;
    use core_foundation::number::CFNumber;
    use core_foundation::string::CFString;
    use core_foundation_sys::preferences::{
        CFPreferencesAppValueIsForced, CFPreferencesCopyAppValue,
    };
    use serde_json::{Map, Value};

    fn to_json(v: &CFType) -> Option<Value> {
        if let Some(b) = v.downcast::<CFBoolean>() {
            return Some(Value::Bool(b.into()));
        }
        if let Some(n) = v.downcast::<CFNumber>() {
            return n.to_i64().map(Value::from);
        }
        if let Some(s) = v.downcast::<CFString>() {
            return Some(Value::from(s.to_string()));
        }
        let a = v.downcast::<CFArray>()?;
        Some(Value::Array(
            a.iter()
                // SAFETY: array items are CF objects the array keeps alive; get rule retains them.
                .filter_map(|item| to_json(&unsafe { CFType::wrap_under_get_rule(*item) }))
                .collect(),
        ))
    }

    pub fn read() -> Value {
        let app = CFString::new(super::BUNDLE_ID);
        let mut out = Map::new();
        for key in super::KEYS {
            let k = CFString::new(key);
            // SAFETY: both strings live for the call; a non-null result is a +1 reference we own.
            unsafe {
                if CFPreferencesAppValueIsForced(k.as_concrete_TypeRef(), app.as_concrete_TypeRef()) == 0 {
                    continue;
                }
                let raw = CFPreferencesCopyAppValue(k.as_concrete_TypeRef(), app.as_concrete_TypeRef());
                let value = (!raw.is_null()).then(|| to_json(&CFType::wrap_under_create_rule(raw))).flatten();
                // Forced, but of a type cozzle doesn't know: no valid value, but not "no value" either.
                if let Some(v) = value.or([super::REMOVALS, super::COMPUTER_USE].contains(key).then_some(Value::Null)) {
                    out.insert((*key).to_owned(), v);
                }
            }
        }
        Value::Object(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn keeps_only_stricter_valid_values() {
        let (p, dropped) = Policy::from_json(&json!({
            "bypassPermissions": true,
            "updateCheck": false,
            "extensions": false,
            "fanOut": 2,
            "allowedAgents": ["claude"],
            "auditLog": true,
            "auditLogPath": "relative/log.jsonl",
            "unknown": 1,
        }));
        let mut dropped = dropped;
        dropped.sort();
        assert_eq!(dropped, ["auditLogPath", "bypassPermissions", "unknown"]);
        assert!(!p.extensions() && p.user_scripts() && p.saved_logins());
        assert_eq!(p.fan_out_max(4), 2);
        assert_eq!(p.fan_out_max(1), 1);
        assert!(p.agent_allowed("claude") && !p.agent_allowed("gemini"));
        assert!(p.locks("updateCheck") && p.locks("auditLog") && !p.locks("bypassPermissions"));
        assert!(Policy::default().agent_allowed("gemini"));
        assert!(Policy::default().remote_workspaces() && Policy::default().design_mode());
        let (off, dropped) = Policy::from_json(&json!({
            "remoteWorkspaces": false,
            "designMode": false,
            "agentTabInput": false,
        }));
        assert!(dropped.is_empty() && !off.remote_workspaces() && !off.design_mode());
        assert!(!off.agent_tab_input() && Policy::default().agent_tab_input());
        // Off-only: a policy cannot force them on.
        let (on, dropped) = Policy::from_json(&json!({ "remoteWorkspaces": true, "designMode": true }));
        assert!(on.is_empty() && dropped.len() == 2);
        // On-only: it can force the saved-login prompt on, never off, and locks that row.
        let (ask, dropped) = Policy::from_json(&json!({ "agentLoginConfirm": true }));
        assert!(dropped.is_empty() && ask.locks("browser.agentLoginConfirm"));
        assert!(!ask.locks("agentLoginConfirm"));
        let (engine, _) = Policy::from_json(&json!({ "chromiumEngine": false }));
        assert!(!engine.chromium_engine() && engine.locks("browser.engine"));
        let (engine, dropped) = Policy::from_json(&json!({ "chromiumEngine": true }));
        assert!(engine.chromium_engine() && dropped == ["chromiumEngine"]);
        let (_, dropped) = Policy::from_json(&json!({ "agentLoginConfirm": false }));
        assert_eq!(dropped, ["agentLoginConfirm"]);
        assert_eq!(Policy::default().fan_out_max(4), 4);
    }

    #[test]
    fn a_step_for_removals_is_a_cap_and_a_bad_one_is_the_strictest() {
        let cap = |v: Value| {
            let (policy, dropped) = Policy::from_json(&json!({ "bypassRemovals": v }));
            (policy.removals_cap(), policy.locks("bypassRemovals"), dropped.len())
        };
        assert_eq!(cap(json!("ask")), (Some(Removals::Ask), true, 0));
        assert_eq!(cap(json!("basic")), (Some(Removals::Basic), false, 0));
        assert_eq!(cap(json!("wider")), (Some(Removals::Wider), false, 0));
        for bad in [json!("Wider"), json!("all"), json!(""), json!(true), json!(2), json!(null), json!(["wider"])] {
            assert_eq!(cap(bad.clone()), (Some(Removals::Ask), true, 1), "{bad}");
        }
        assert_eq!(Policy::default().removals_cap(), None);
        for (line, expected) in [
            ("REG_SZ    basic", Removals::Basic),
            ("REG_SZ    ", Removals::Ask),
            ("REG_DWORD    0x2", Removals::Ask),
            ("REG_DWORD    ?", Removals::Ask),
            ("REG_BINARY    00", Removals::Ask),
        ] {
            let (policy, _) = Policy::from_json(&parse_reg(&format!("    bypassRemovals    {line}\r\n")));
            assert_eq!(policy.removals_cap(), Some(expected), "{line}");
        }
    }

    #[test]
    fn a_policy_that_cannot_be_read_again_stays_in_force() {
        let test = concat!(module_path!(), "::a_policy_that_cannot_be_read_again_stays_in_force");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let read_as = |read: fn() -> Option<Value>| *TEST_STORE.lock().expect("no test panicked") = Some(read);
        read_as(|| Some(json!({ "designMode": false })));
        assert!(!current().design_mode(), "the first read comes before the first answer");
        read_as(|| None);
        assert!(!reload().design_mode() && !current().design_mode());
        // The organization took it back.
        read_as(|| Some(Value::Null));
        assert!(reload().design_mode() && current().design_mode());
    }

    #[test]
    fn agent_containers_off_or_required() {
        let d = Policy::default();
        assert!(d.containers_allowed() && !d.containers_required());
        let (off, dropped) = Policy::from_json(&json!({ "agentContainers": "off" }));
        assert!(dropped.is_empty() && !off.containers_allowed() && !off.containers_required());
        let (req, _) = Policy::from_json(&json!({ "agentContainers": "required" }));
        assert!(req.containers_allowed() && req.containers_required());
        for bad in [json!(true), json!("on"), json!(1)] {
            let (p, dropped) = Policy::from_json(&json!({ "agentContainers": bad }));
            assert!(p.is_empty() && dropped == ["agentContainers"]);
        }
    }

    #[test]
    fn computer_use_has_a_highest_value_and_an_invalid_one_forbids_it() {
        assert_eq!(Policy::default().computer_use(), Mode::Bypass, "no rule");
        for mode in Mode::ALL {
            assert_eq!(Policy::from_json(&json!({ "computerUse": mode.name() })).0.computer_use(), mode);
        }
        for bad in [json!(true), json!(false), json!(1), json!("on"), json!("Ask"), json!(null), json!(["ask"])] {
            let (p, dropped) = Policy::from_json(&json!({ "computerUse": bad }));
            assert!(p.computer_use() == Mode::Off && dropped.is_empty() && !p.is_empty(), "{bad}");
        }
        for line in ["REG_DWORD    0x1", "REG_BINARY    00", "REG_SZ    yes"] {
            let policy = Policy::from_json(&parse_reg(&format!("    computerUse    {line}\r\n"))).0;
            assert_eq!(policy.computer_use(), Mode::Off, "{line}");
        }
        let policy = Policy::from_json(&parse_reg("    computerUse    REG_SZ    ask\r\n")).0;
        assert_eq!(policy.computer_use(), Mode::Ask);
    }

    #[test]
    fn update_hour_is_an_hour_of_the_day_and_locks_its_row() {
        let (p, dropped) = Policy::from_json(&json!({ "updateHour": 3 }));
        assert!(dropped.is_empty() && p.locks("updateHour"));
        assert_eq!(p.setting_values().collect::<Vec<_>>(), [("updateHour", &json!(3))]);
        for bad in [json!(24), json!(-1), json!("3"), json!(true)] {
            let (p, dropped) = Policy::from_json(&json!({ "updateHour": bad }));
            assert!(p.is_empty() && dropped == ["updateHour"]);
        }
        assert_eq!(
            parse_reg("    updateHour    REG_DWORD    0x3\r\n"),
            json!({ "updateHour": 3 })
        );
    }

    #[test]
    fn zero_fan_out_turns_it_off() {
        let (p, _) = Policy::from_json(&json!({ "fanOut": 0 }));
        assert_eq!(p.fan_out_max(4), 0);
    }

    #[test]
    fn reads_reg_query_output() {
        let text = "\r\nHKEY_LOCAL_MACHINE\\Software\\Policies\\Buzzle\\cozzle\r\n    updateCheck    REG_DWORD    0x0\r\n    fanOut    REG_DWORD    0x2\r\n    allowedAgents    REG_MULTI_SZ    claude\\0codex\r\n    auditLogPath    REG_SZ    C:\\Logs\\cozzle.jsonl\r\n    other    REG_SZ    x\r\n";
        assert_eq!(
            parse_reg(text),
            json!({
                "updateCheck": false,
                "fanOut": 2,
                "allowedAgents": ["claude", "codex"],
                "auditLogPath": "C:\\Logs\\cozzle.jsonl",
            })
        );
    }

    #[test]
    fn linux_file_must_be_root_owned_and_not_shared_writable() {
        assert!(trusted(0, 0o100644));
        assert!(!trusted(0, 0o100664));
        assert!(!trusted(0, 0o100646));
        assert!(!trusted(501, 0o100644));
    }

    /// Only root can own a policy file that counts, so the check of the owner is left out here.
    #[cfg(unix)]
    #[test]
    fn a_policy_file_that_is_being_written_changes_nothing() {
        let test = concat!(module_path!(), "::a_policy_file_that_is_being_written_changes_nothing");
        let Some(home) = crate::test_home::isolated(test) else {
            return;
        };
        fn file() -> PathBuf {
            crate::test_home::home().expect("this is the child").join("policy.json")
        }
        assert_eq!(file(), home.join("policy.json"));
        *TEST_STORE.lock().expect("no test panicked") = Some(|| read_file(&file(), |_| Ok(true)));
        std::fs::write(file(), r#"{"designMode": false}"#).expect("writes");
        assert!(!current().design_mode());
        for half in ["", r#"{"designMode": fal"#] {
            std::fs::write(file(), half).expect("writes");
            assert!(!reload().design_mode(), "{half:?}");
        }
        std::fs::remove_file(file()).expect("removes");
        std::fs::create_dir(file()).expect("makes");
        assert!(!reload().design_mode(), "nothing to read there");
        std::fs::remove_dir(file()).expect("removes");
        assert!(reload().design_mode(), "the organization took it back");
    }

    #[cfg(unix)]
    #[test]
    fn ignores_a_file_the_user_owns() {
        let dir = std::env::temp_dir().join(format!("cozzle-policy-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("policy.json");
        std::fs::write(&file, r#"{"updateCheck": false}"#).unwrap();
        // Tests never run as root here, so the user-owned file must be refused.
        if unsafe { libc::geteuid() } != 0 {
            assert_eq!(linux_read(&file), Some(Value::Null));
        }
        std::fs::remove_dir_all(&dir).ok();
    }
}
