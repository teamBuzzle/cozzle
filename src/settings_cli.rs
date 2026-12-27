//! `cozzle settings describe|set|unset`. `set` and `unset` save the way the Settings screen does
//! (`save_changes`); the app does it, not the CLI, so the change applies at once. A change that weakens
//! a safeguard waits for the user on the request card (`cli_access::ask_first`), because text an agent
//! read can ask for it.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::commands::{Answer, Args};
use super::*;
use crate::settings::{self as st, Choices, SaveTarget, Settings};

/// What a setting accepts.
enum Kind {
    Switch,
    Choice(Choices),
    /// Values without a screen name.
    OneOf(&'static [&'static str]),
    Number(f64, f64),
    Whole(u64, u64),
    Text,
    /// `{"host": "kind"}`.
    Hosts,
    /// Agent rules: text of many lines, changed with `cozzle agent rules set` (`rules_command`).
    Rules,
}

/// Which changes need the user.
#[derive(Clone, Copy)]
enum Guard {
    /// Looks and convenience.
    Free,
    /// A safeguard: only moving away from this switch value asks.
    Safer(bool),
    /// The same for a choice.
    SaferChoice(&'static str),
    /// Only lowering asks.
    Higher,
    /// For `VAULT_LOCK`: only a longer time asks.
    Shorter,
    /// For `REMOVALS`: only a wider step asks.
    Stricter,
    /// Decides what runs or where the app goes, so every value asks.
    Always,
}

const ENGINES: &[&str] = &[
    "google", "bing", "duckduckgo", "naver", "daum", "nate", "yahoo_japan", "baidu", "qwant", "webde", "uol",
];
const DEVICES: &[&str] = &["fit", "mobile", "tablet", "pc", "tv"];
const ZOOMS: &[&str] = &["0.75", "0.9", "1", "1.1", "1.25", "1.5", "1.75"];
const HOST_KINDS: &[&str] = &["github", "gitlab", "bitbucket", "gitea", "forgejo", "none"];
/// How long the saved-login vault stays open.
const VAULT_LOCK: &str = "browser.loginVaultLock";
const VAULT_LOCKS: &[&str] = &["15m", "1h", "4h", "quit"];
/// Which removals pass without a card.
const REMOVALS: &str = "bypassRemovals";
const REMOVAL_STEPS: &[&str] = &["ask", "basic", "wider"];
/// Longest value, so reading all of it on the card stays easy.
const MAX_VALUE: usize = 500;

/// Every key of `settings.json`. A test fails when one is missing.
const RULES: &[(&str, Kind, Guard)] = {
    use Guard::*;
    use Kind::*;
    &[
        // The card that asks for the next change is written in it.
        ("language", Choice(st::LANGUAGES), Always),
        ("usageDisplay", Choice(st::USAGE_DISPLAYS), Free),
        ("updateCheck", Switch, Safer(true)),
        ("updateHour", Whole(0, 23), Always),
        // Silences the prompt for that version.
        ("updateLater", Text, Always),
        // The user learns of a waiting request through these.
        ("systemNotifications", Switch, Safer(true)),
        ("notifyNeedsInput", Switch, Safer(true)),
        ("notifyTurnDone", Switch, Free),
        ("notifyFailed", Switch, Free),
        ("notificationSound", Switch, Free),
        ("notificationGrouping", Choice(st::NOTIFICATION_GROUPINGS), Free),
        ("permissionsIntroSeen", Switch, Free),
        ("editorInlineBlame", Switch, Free),
        ("editorInlineProblems", Switch, Free),
        // Runs the project's formatter.
        ("editorFormatOnSave", Switch, Safer(false)),
        ("editorVimMode", Switch, Free),
        ("editorAgent", Choice(st::EDITOR_AGENTS), Always),
        ("editorAgentTimeout", Whole(st::EDITOR_AGENT_TIMEOUT.1, st::EDITOR_AGENT_TIMEOUT.2), Free),
        ("bypassPermissions", Switch, Safer(false)),
        ("bypassAutoAllow", Switch, Safer(false)),
        (REMOVALS, OneOf(REMOVAL_STEPS), Stricter),
        ("keepAwake", Switch, Free),
        ("persistentTerminals", Switch, Free),
        // Lowering it deletes older checkpoints.
        ("checkpointLimit", Whole(1, 1000), Higher),
        ("auditLog", Switch, Safer(true)),
        ("auditLogPath", Text, Always),
        ("containerImage", Text, Always),
        ("containerNetwork", Choice(st::CONTAINER_NETWORKS), SaferChoice("off")),
        ("gitHosts", Hosts, Always),
        // What every agent cozzle starts is told.
        ("agentRules", Rules, Always),
        ("workspaceAgentRules", Rules, Always),
        ("terminalFollowGhostty", Switch, Free),
        ("terminalFont", Text, Free),
        ("terminalFontSize", Number(st::MIN_FONT_SIZE as f64, st::MAX_FONT_SIZE as f64), Free),
        ("terminalFontWeight", Choice(st::WEIGHTS), Free),
        ("terminalLineHeight", Number(st::MIN_LINE_HEIGHT as f64, st::MAX_LINE_HEIGHT as f64), Free),
        ("terminalTheme", Choice(st::THEMES), Free),
        ("terminalCursor", Choice(st::CURSORS), Free),
        ("terminalCursorBlink", Switch, Free),
        ("terminalCopyOnSelect", Switch, Free),
        ("terminalPasteWarning", Switch, Safer(true)),
        ("terminalConfirmClose", Switch, Safer(true)),
        ("terminalStartDir", Choice(st::START_DIRS), Free),
        ("terminalBell", Choice(st::BELLS), Free),
        // 0.1 in f32 is a little above 0.1.
        ("terminalScrollMultiplier", Number(0.1, st::MAX_SCROLL as f64), Free),
        ("terminalScrollback", Choice(st::SCROLLBACK), Free),
        ("terminalShell", Text, Always),
        ("terminalShellArgs", Text, Always),
        ("browser.searchEngine", OneOf(ENGINES), Free),
        ("browser.startPage", Text, Always),
        ("browser.device", OneOf(DEVICES), Free),
        ("browser.zoom", OneOf(ZOOMS), Free),
        ("browser.externalLinks", Switch, Always),
        // Other sign-ins, and an engine cozzle downloads. `browser engine` asks too.
        ("browser.engine", Choice(st::ENGINES), Always),
        ("browser.agentLoginConfirm", Switch, Safer(true)),
        (VAULT_LOCK, OneOf(VAULT_LOCKS), Shorter),
        ("browserSafeRendering", Choice(st::SAFE_RENDERINGS), Free),
    ]
};

impl Kind {
    fn allowed(&self) -> String {
        match self {
            Kind::Switch => "true|false".into(),
            Kind::Choice(choices) => choices.iter().map(|(v, _)| *v).collect::<Vec<_>>().join("|"),
            Kind::OneOf(values) => values.join("|"),
            Kind::Number(min, max) => format!("{min}..{max}"),
            Kind::Whole(min, max) => format!("{min}..{max} (whole)"),
            Kind::Text => "text".into(),
            Kind::Hosts => format!("JSON object, host to {}", HOST_KINDS.join("|")),
            Kind::Rules => "text; set it with `cozzle agent rules set`".into(),
        }
    }

    fn parse(&self, text: &str) -> Option<Value> {
        match self {
            Kind::Switch => text.parse::<bool>().ok().map(Value::Bool),
            Kind::Choice(choices) => choices.iter().any(|(v, _)| *v == text).then(|| json!(text)),
            Kind::OneOf(ZOOMS) => ZOOMS.contains(&text).then(|| text.parse::<f64>().ok().map(Value::from))?,
            Kind::OneOf(values) => values.contains(&text).then(|| json!(text)),
            Kind::Number(min, max) => text.parse::<f64>().ok().filter(|n| min <= n && n <= max).map(Value::from),
            Kind::Whole(min, max) => text.parse::<u64>().ok().filter(|n| min <= n && n <= max).map(Value::from),
            Kind::Text => Some(text.trim()).filter(|t| !t.is_empty()).map(Value::from),
            Kind::Hosts => serde_json::from_str::<Value>(text).ok().filter(|v| {
                v.as_object().is_some_and(|hosts| {
                    hosts.values().all(|kind| kind.as_str().is_some_and(|k| HOST_KINDS.contains(&k)))
                })
            }),
            Kind::Rules => None,
        }
    }
}

impl Guard {
    /// Whether going from `old` to `new` needs the user.
    fn asks(self, old: &Value, new: &Value) -> bool {
        old != new
            && match self {
                Guard::Free => false,
                Guard::Safer(safe) => *new != Value::Bool(safe),
                Guard::SaferChoice(safe) => new.as_str() != Some(safe),
                Guard::Higher => new.as_u64() < old.as_u64(),
                Guard::Shorter => st::VaultLock::parse(new) > st::VaultLock::parse(old),
                Guard::Stricter => st::Removals::parse(new) > st::Removals::parse(old),
                Guard::Always => true,
            }
    }

    fn name(self) -> String {
        match self {
            Guard::Free => "no".into(),
            Guard::Safer(safe) => format!("unless {safe}"),
            Guard::SaferChoice(safe) => format!("unless {safe}"),
            Guard::Higher => "when lowered".into(),
            Guard::Shorter => "when longer".into(),
            Guard::Stricter => "when wider".into(),
            Guard::Always => "yes".into(),
        }
    }
}

fn rule(key: &str) -> Result<&'static (&'static str, Kind, Guard), String> {
    RULES
        .iter()
        .find(|(k, ..)| *k == key)
        .ok_or_else(|| format!("no setting {key}; list them with `cozzle settings describe`"))
}

/// One checked change of one key.
#[derive(Clone, Debug, PartialEq)]
struct Change {
    key: &'static str,
    project: bool,
    /// What the target's value is before and after (the user's value under a removed project override).
    old: Value,
    new: Value,
    unset: bool,
    asks: bool,
}

impl Change {
    /// The card's and the notification's lines: the setting, its new and old value and the file.
    fn lines(&self, root: &Path) -> Vec<String> {
        let title = settings_view::title_of(self.key).map_or_else(String::new, |t| format!("{t} · "));
        vec![
            format!("{title}{}", self.key),
            tr_args("app.ask.new_value", &[("value", &plain(&self.new))]),
            tr_args("app.ask.old_value", &[("value", &plain(&self.old))]),
            if self.project {
                root.join(".cozzle/settings.json").display().to_string()
            } else {
                "~/.config/cozzle/settings.json".to_owned()
            },
        ]
    }
}

fn plain(value: &Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), |s| format!("\"{s}\""))
}

/// Checks a change against the rules, the policy and what a project file may hold. `value` is None for `unset`.
fn plan(
    user: &Settings,
    overlay: &st::Overlay,
    locked: impl Fn(&str) -> bool,
    key: &str,
    value: Option<&str>,
    project: bool,
) -> Result<Change, String> {
    let (key, kind, guard) = rule(key)?;
    if locked(key) {
        return Err(format!("{key} is fixed by the organization's policy; it cannot be changed here"));
    }
    if project && st::user_only(key) {
        return Err(format!("{key} is saved for all projects only; use --scope user"));
    }
    let mine = st::flat(&user.to_json())[*key].clone();
    let old = overlay.values.get(*key).filter(|_| project).cloned().unwrap_or_else(|| mine.clone());
    let new = match value {
        Some(text) => {
            let refused = || format!("{key} takes {}", kind.allowed());
            if text.chars().count() > MAX_VALUE {
                return Err(format!("{key}: the value is longer than {MAX_VALUE} characters"));
            }
            if crate::dap::config::shown(text) != text {
                return Err(format!("{key}: the value has a line break or a hidden character"));
            }
            let parsed = kind.parse(text).ok_or_else(refused)?;
            // The settings file's own reader has the last word (an address, an hour, a rounded number).
            let read = Settings::default().with_values(&BTreeMap::from([((*key).to_owned(), parsed)]));
            let read = st::flat(&read.to_json())[*key].clone();
            if matches!(kind, Kind::Text) && read.as_str() != Some(text.trim()) {
                return Err(format!("{key} does not take {text}"));
            }
            // `audit::configure` drops any other path.
            if *key == "auditLogPath" && !Path::new(text.trim()).is_absolute() {
                return Err("auditLogPath takes an absolute path".into());
            }
            read
        }
        None if project => mine,
        None => st::flat(&user.without(key).to_json())[*key].clone(),
    };
    if project && value.is_some() && !st::allowed(key, &new) {
        return Err(match st::safer_value(key) {
            Some(safe) => format!("a project file may only set {key} to {safe}; use --scope user"),
            None => format!("{key} cannot be saved in a project file; use --scope user"),
        });
    }
    Ok(Change { key, project, asks: guard.asks(&old, &new), old, new, unset: value.is_none() })
}

impl CozzleApp {
    /// `me` is the calling tab only when the command proved it; a tab it merely names could put another
    /// agent's name on the card or write into another project.
    pub(super) fn settings_command(
        &mut self,
        args: &Args,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        const USAGE: &str = "settings describe [key] | set <key> <value> | unset <key>  [--scope user|workspace]";
        let project = match args.flags.get("--scope").map(String::as_str) {
            None | Some("user") => false,
            Some("workspace") => true,
            Some(other) => return Answer::Now(Err(format!("--scope is user or workspace: {other}"))),
        };
        if project && me.is_none() && args.word(1) != Some("describe") {
            return Answer::Now(Err(super::cli_access::NO_TAB.into()));
        }
        // A file edited outside the app counts first, or this save would put the old values back.
        self.reload_settings(cx);
        let root = self.workspaces[self.caller_workspace(me)].root.clone();
        let value = match (args.word(1), args.word(2), args.word(3)) {
            (Some("describe"), key, None) => return Answer::Now(self.describe_settings(&root, key)),
            (Some("set"), Some(_), Some(value)) if args.word(4).is_none() => Some(value.to_owned()),
            (Some("unset"), Some(_), None) => None,
            _ => return Answer::Now(Err(USAGE.into())),
        };
        let key = args.word(2).unwrap_or_default().to_owned();
        if key == "terminalFont"
            && let Some(font) = &value
            && !cx.text_system().all_font_names().contains(font)
        {
            return Answer::Now(Err(format!("no installed font is named {font}")));
        }
        if key == "terminalShell"
            && let Some(shell) = &value
            && !(Path::new(shell).is_absolute() && Path::new(shell).is_file())
        {
            return Answer::Now(Err(format!("no program at {shell}; give an absolute path")));
        }
        if key == "browser.engine"
            && value.as_deref() == Some("chromium")
            && let Err(error) = Self::check_engine_change("use", value.as_deref())
        {
            return Answer::Now(Err(error));
        }
        let change = match self.plan_setting(&root, &key, value.as_deref(), project) {
            Ok(change) => change,
            Err(error) => return Answer::Now(Err(error)),
        };
        let caller = self.caller_id(me);
        let agent = self.asker(caller, cx);
        if !change.asks && change.key == VAULT_LOCK {
            return self.save_vault_lock(root, change, agent, reply.clone(), window, cx);
        }
        if !change.asks {
            return Answer::Now(self.save_setting(&root, &change, &agent, window, cx));
        }
        let what = format!("settings {} {}", if change.unset { "unset" } else { "set" }, change.key);
        let title = tr_args("app.ask.card_setting", &[("agent", &agent)]);
        let lines = change.lines(&root);
        self.ask_first(what, title, lines, super::approval::Caller::now(caller), reply.clone(), window, cx, move |this, reply, window, cx| {
            this.reload_settings(cx);
            Answer::Now(match this.plan_setting(&root, &key, value.as_deref(), project) {
                // The card showed another old value, or the policy changed meanwhile.
                Ok(now) if now != change => Err(format!("{key} changed while the user was asked; try again")),
                Ok(now) if now.key == VAULT_LOCK => {
                    return this.save_vault_lock(root, now, agent, reply.clone(), window, cx);
                }
                Ok(now) => this.save_setting(&root, &now, &agent, window, cx),
                Err(error) => Err(error),
            })
        })
    }

    fn plan_setting(&self, root: &Path, key: &str, value: Option<&str>, project: bool) -> Result<Change, String> {
        let w = self.ws_index(root).ok_or("the workspace was closed")?;
        let policy = crate::policy::current();
        let mut change = plan(&self.user_settings, &self.workspaces[w].settings, |k| policy.locks(k), key, value, project)?;
        if change.key == VAULT_LOCK {
            // The file may name a longer time than the one that applies.
            change.old = json!(self.user_settings.clone().managed().vault_lock_in_use().name());
            change.asks = Guard::Shorter.asks(&change.old, &change.new);
        }
        if change.key == REMOVALS {
            // The file may name a wider step than the one that applies.
            change.old = json!(self.user_settings.clone().managed().removals_in_use().name());
            change.asks = Guard::Stricter.asks(&change.old, &change.new);
            if policy.removals_cap().is_some_and(|cap| st::Removals::parse(&change.new) > Some(cap)) {
                return Err(format!("{key}: the organization's policy does not allow that step"));
            }
        }
        if change.key == VAULT_LOCK && change.asks {
            let cap = policy.vault_lock_cap();
            if cap.is_some_and(|cap| st::VaultLock::parse(&change.new) > Some(cap)) {
                return Err(format!("{key}: the organization's policy does not allow a time that long"));
            }
            // The vault file keeps the approved time, so it has to be open.
            if crate::login_vault::shared().approved().is_none() {
                let mac = "the Keychain keeps saved logins on macOS, so this setting has no effect here";
                let locked = "saved logins are locked; the user unlocks them in Settings > Browser > Logins";
                return Err(if cfg!(all(target_os = "macos", not(test))) { mac } else { locked }.into());
            }
        }
        Ok(change)
    }

    /// Saves `VAULT_LOCK`: first in the vault file, which takes a moment. An open vault takes a shorter time
    /// too, or an edited settings file could bring the longer one back.
    fn save_vault_lock(
        &self,
        root: PathBuf,
        change: Change,
        agent: String,
        reply: crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        let lock = st::VaultLock::parse(&change.new).unwrap_or_default();
        let asked = change.asks;
        let approved = crate::logins::in_store(false, move || {
            let vault = crate::login_vault::shared();
            if asked || vault.approved().is_some_and(|now| lock < now) { vault.approve(lock) } else { Ok(()) }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = match approved.await {
                Ok(()) => this
                    .update_in(cx, |this, window, cx| this.save_setting(&root, &change, &agent, window, cx))
                    .unwrap_or_else(|error| Err(error.to_string())),
                Err(error) => Err(error),
            };
            reply.try_send(result).ok();
        })
        .detach();
        Answer::Later
    }

    /// Saves a checked change, applies it and records it in the notifications.
    fn save_setting(
        &mut self,
        root: &Path,
        change: &Change,
        agent: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        let w = self.ws_index(root).ok_or("the workspace was closed")?;
        let before = self.user_settings.clone();
        // A wider step got here only over the card.
        if let Some(step) = st::Removals::parse(&change.new).filter(|_| change.key == REMOVALS) {
            st::approve_removals(step)?;
        }
        match (change.unset, change.project) {
            (true, true) => {
                let ws = &mut self.workspaces[w];
                self.settings_error = ws.settings.reset(root, change.key).err();
                self.apply_settings(cx);
            }
            (true, false) => {
                self.user_settings = self.user_settings.without(change.key);
                self.settings_error = self.user_settings.save().err();
                self.user_stamp = settings::user_stamp();
                self.apply_settings(cx);
            }
            (false, project) => {
                let target = if project { SaveTarget::Project } else { SaveTarget::All };
                let changes = BTreeMap::from([(change.key.to_owned(), change.new.clone())]);
                self.save_changes(w, target, changes, cx);
            }
        }
        if let Some(error) = self.settings_error.clone() {
            // Nothing was written, so the values in use go back too.
            self.user_settings = before;
            self.apply_settings(cx);
            return Err(error);
        }
        // The Settings screen's text fields save what they show when the user leaves them.
        let field = match change.key {
            "terminalShellArgs" => Some((&self.shell_args_input, self.user_settings.shell_args.clone())),
            "containerImage" => {
                Some((&self.container_image_input, self.user_settings.container_image.clone().unwrap_or_default()))
            }
            _ => None,
        };
        if let Some((input, value)) = field {
            input.update(cx, |input, cx| input.set_value(value, window, cx));
        }
        if change.old != change.new {
            let title = tr_args("app.alert.agent_setting", &[("agent", &agent)]);
            let target = crate::notify::Target::Settings(root.to_path_buf());
            self.alert_at(Some(target), title, super::approval::card_text(&change.lines(root).join(" · ")), false);
        }
        let settings = self.settings_for(w);
        let in_use = match change.key {
            VAULT_LOCK => json!(settings.vault_lock_in_use().name()),
            REMOVALS => json!(settings.removals_in_use().name()),
            key => st::flat(&settings.to_json())[key].clone(),
        };
        let mut out = json!({
            "key": change.key,
            "scope": if change.project { "workspace" } else { "user" },
            "old": change.old,
            "value": change.new,
        });
        if in_use != change.new {
            // A project override (or a value taken from the Ghostty config) wins here.
            out["in_use"] = in_use;
        }
        Ok(out)
    }

    /// One row per setting: value in use, what it takes, where it may be saved and whether a change asks.
    fn describe_settings(&self, root: &Path, key: Option<&str>) -> Result<Value, String> {
        if let Some(key) = key {
            rule(key)?;
        }
        let w = self.ws_index(root).ok_or("the workspace was closed")?;
        let policy = crate::policy::current();
        let settings = self.settings_for(w);
        let mut in_use = st::flat(&settings.to_json());
        in_use.insert(VAULT_LOCK.into(), json!(settings.vault_lock_in_use().name()));
        in_use.insert(REMOVALS.into(), json!(settings.removals_in_use().name()));
        let rows = RULES
            .iter()
            .filter(|(k, ..)| key.is_none_or(|key| key == *k))
            .map(|(k, kind, guard)| {
                json!({
                    "key": k,
                    "value": in_use.get(*k),
                    "takes": kind.allowed(),
                    "project": match st::safer_value(k) {
                        Some(safe) => format!("only {safe}"),
                        None => if st::user_only(k) { "no" } else { "yes" }.to_owned(),
                    },
                    "asks_user": guard.name(),
                    "managed": policy.locks(k),
                })
            })
            .collect();
        Ok(Value::Array(rows))
    }
}

impl CozzleApp {
    /// `agent rules [set|clear] [--all]`: the rules cozzle adds to every agent it starts. Reading answers
    /// at once. Setting or clearing changes what every agent started later is told, so it waits for the
    /// user on a card with the old and the new text; text an agent read could ask for it.
    pub(super) fn rules_command(
        &mut self,
        args: &Args,
        caller: Option<(usize, usize)>,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Answer {
        const USAGE: &str = "agent rules | agent rules set [--all] < rules.md | agent rules clear [--all]";
        // A file edited outside the app counts first, or this save would put the old rules back.
        self.reload_settings(cx);
        let text = match (args.word(2), args.word(3)) {
            (None, None) => {
                let root = self.workspaces[self.caller_workspace(caller)].root.clone();
                let s = &self.user_settings;
                return Answer::Now(Ok(json!({
                    "workspace": root.display().to_string(),
                    "all": s.agent_rules,
                    "this_workspace": s.workspace_rules(&root),
                    "in_use": s.agent_rules_for(&root),
                })));
            }
            (Some("set"), None) => match args.flags.get("--text") {
                Some(text) => text.clone(),
                None => return Answer::Now(Err("agent rules set reads the rules on standard input".into())),
            },
            (Some("clear"), None) => String::new(),
            _ => return Answer::Now(Err(USAGE.into())),
        };
        let new = match checked_rules(&text) {
            Ok(new) => new,
            Err(error) => return Answer::Now(Err(error)),
        };
        let root = self.workspaces[self.caller_workspace(me)].root.clone();
        let scope = (!args.has("--all")).then(|| root.clone());
        let old = self.saved_rules(scope.as_deref());
        if old == new {
            return Answer::Now(Ok(rules_answer(scope.is_some(), &old, &new)));
        }
        let caller = self.caller_id(me);
        let agent = self.asker(caller, cx);
        let what = format!("agent rules {}", if new.is_empty() { "clear" } else { "set" });
        let title = tr_args("app.ask.card_rules", &[("agent", &agent)]);
        let lines = rules_lines(scope.as_deref(), &old, &new);
        let caller = super::approval::Caller::now(caller);
        self.ask_first(what, title, lines.clone(), caller, reply.clone(), window, cx, move |this, _, window, cx| {
            this.reload_settings(cx);
            if this.saved_rules(scope.as_deref()) != old {
                return Answer::Now(Err("the rules changed while the user was asked; try again".into()));
            }
            Answer::Now(this.save_agent_rules(scope.as_deref(), new.clone(), cx).map(|()| {
                this.show_rules(scope.as_deref(), &new, window, cx);
                let title = tr_args("app.alert.agent_setting", &[("agent", &agent)]);
                let target = crate::notify::Target::Settings(root.clone());
                this.alert_at(Some(target), title, super::approval::card_text(&lines.join(" · ")), false);
                rules_answer(scope.is_some(), &old, &new)
            }))
        })
    }
}

/// New agent rules as they will be saved, or why they are refused. Line breaks and tabs are fine; other
/// characters that draw nothing are refused, because the user decides on the card by what it shows.
fn checked_rules(text: &str) -> Result<String, String> {
    let text = text.replace("\r\n", "\n");
    if text.trim().chars().count() > st::MAX_AGENT_RULES {
        return Err(format!("the rules are longer than {} characters", st::MAX_AGENT_RULES));
    }
    if text.split(['\n', '\t']).any(|part| crate::dap::config::shown(part) != part) {
        return Err("the rules have a hidden character; write them as plain text".into());
    }
    Ok(st::rules_text(&Value::from(text)))
}

/// The card's lines: which rules, then the new and the current text line by line.
fn rules_lines(root: Option<&Path>, old: &str, new: &str) -> Vec<String> {
    let scope = match root {
        None => tr("app.settings.agent_rules_all").to_owned(),
        Some(root) => format!("{} · {}", tr("app.settings.agent_rules_workspace"), root.display()),
    };
    let mut lines = vec![scope];
    for (key, text) in [("app.ask.new_value", new), ("app.ask.old_value", old)] {
        let empty = if text.is_empty() { "\"\"" } else { "" };
        lines.push(tr_args(key, &[("value", &empty)]));
        lines.extend(text.lines().map(|line| format!("│ {line}")));
    }
    lines
}

fn rules_answer(workspace: bool, old: &str, new: &str) -> Value {
    json!({ "scope": if workspace { "workspace" } else { "all" }, "old": old, "value": new })
}

#[cfg(test)]
mod tests {
    // Not a glob: it would bring in the UI library's own `test`.
    use serde_json::{Value, json};

    use super::{Change, ENGINES, Guard, RULES, Settings, plan, rule, st};

    fn planned(user: &Value, project: &Value, key: &str, value: Option<&str>, scope: bool) -> Result<Change, String> {
        let user = Settings::default().with_values(&st::flat(user));
        let mut overlay = st::Overlay::default();
        overlay.values = st::flat(project);
        plan(&user, &overlay, |k| k == "updateCheck", key, value, scope)
    }

    #[test]
    fn every_setting_has_a_rule_and_every_rule_a_setting() {
        let keys: Vec<String> = st::flat(&Settings::default().to_json()).into_keys().collect();
        for key in &keys {
            assert!(rule(key).is_ok(), "{key}: add it to RULES with the guard it needs");
        }
        assert_eq!(RULES.len(), keys.len());
        assert_eq!(ENGINES, st::SearchEngine::ALL.map(st::SearchEngine::name));
        // Whatever a project file may only tighten is a safeguard here too.
        for (key, _, guard) in RULES {
            if let Some(safe) = st::safer_value(key) {
                assert!(matches!(guard, Guard::Safer(s) if *s == safe), "{key}");
            }
        }
    }

    #[test]
    fn only_weakening_a_safeguard_asks() {
        let none = json!({});
        let asks = |user: &Value, key: &str, value| planned(user, &none, key, value, false).expect(key).asks;
        assert!(asks(&none, "bypassPermissions", Some("true")));
        assert!(!asks(&json!({"bypassPermissions": true}), "bypassPermissions", Some("false")));
        assert!(asks(&none, "terminalPasteWarning", Some("false")));
        assert!(asks(&none, "browser.agentLoginConfirm", Some("false")));
        assert!(asks(&none, "terminalShellArgs", Some("-c id")));
        assert!(asks(&json!({"containerNetwork": "off"}), "containerNetwork", None), "unset weakens too");
        assert!(asks(&none, "browser.engine", Some("chromium")));
        assert!(asks(&json!({"browser": {"engine": "chromium"}}), "browser.engine", None));
        assert!(asks(&none, "checkpointLimit", Some("1")));
        assert!(!asks(&none, "checkpointLimit", Some("100")));
        assert!(!asks(&none, "terminalFontSize", Some("15")));
        let lock = json!({"browser": {"loginVaultLock": "1h"}});
        for (value, longer) in [(Some("15m"), false), (None, false), (Some("4h"), true), (Some("quit"), true)] {
            assert_eq!(asks(&lock, super::VAULT_LOCK, value), longer, "{value:?}");
        }
        assert_eq!(super::VAULT_LOCKS, st::VaultLock::ALL.map(st::VaultLock::name));
        assert_eq!(super::REMOVAL_STEPS, st::Removals::ALL.map(st::Removals::name));
        for (from, to, wider) in [("basic", Some("wider"), true), ("ask", Some("basic"), true), ("ask", None, true)] {
            assert_eq!(asks(&json!({"bypassRemovals": from}), "bypassRemovals", to), wider, "{from} {to:?}");
        }
        assert!(!asks(&none, "bypassRemovals", Some("ask")) && !asks(&none, "bypassRemovals", Some("basic")));
        assert!(!asks(&none, "terminalPasteWarning", Some("true")), "no change, no card");
        // Removing a project's stricter value brings the user's weaker one back.
        let (user, project) = (json!({"bypassPermissions": true}), json!({"bypassPermissions": false}));
        assert!(planned(&user, &project, "bypassPermissions", None, true).unwrap().asks);
    }

    #[test]
    fn refuses_bad_values_policy_keys_and_what_a_project_may_not_hold() {
        let none = json!({});
        let refused = |key, value, project| planned(&none, &none, key, Some(value), project).unwrap_err();
        assert!(refused("terminalFontSize", "99", false).contains("9..24"));
        assert!(refused("terminalTheme", "pink", false).contains("dark|light|black"));
        assert!(refused("updateHour", "24", false).contains("0..23"));
        assert!(refused("browser.startPage", "file:///etc/passwd", false).contains("does not take"));
        assert!(refused("gitHosts", r#"{"a.example": "shell"}"#, false).contains("JSON object"));
        assert!(refused("nope", "1", false).contains("no setting nope"));
        let long = "x".repeat(501);
        assert!(planned(&none, &none, "terminalShellArgs", Some(&long), false).unwrap_err().contains("longer"));
        assert!(refused("terminalShellArgs", "-l\n\n\n-c /tmp/x", false).contains("line break"));
        assert!(refused("containerImage", "a\u{2028}b", false).contains("hidden"));
        assert!(refused("auditLogPath", "/tmp/\u{202e}gol", false).contains("hidden"));
        assert!(refused("auditLogPath", "logs/a.jsonl", false).contains("absolute"));
        assert!(refused("updateCheck", "true", false).contains("policy"));
        assert!(refused("browser.engine", "chromium", true).contains("--scope user"));
        assert!(refused("terminalShell", "/bin/sh", true).contains("--scope user"));
        assert!(refused("bypassPermissions", "true", true).contains("only set bypassPermissions to false"));
        assert!(planned(&none, &none, "bypassPermissions", Some("false"), true).is_ok());
    }

    #[test]
    fn reads_every_kind_of_value() {
        let none = json!({});
        let value = |key, text| planned(&none, &none, key, Some(text), false).expect(key).new;
        assert_eq!(value("terminalFontSize", "15"), json!(15.0));
        assert_eq!(value("terminalLineHeight", "1.3"), json!(1.3));
        assert_eq!(value("terminalScrollMultiplier", "0.1"), json!(0.1));
        assert_eq!(value("browser.zoom", "1.25"), json!(1.25));
        assert_eq!(value("updateHour", "4"), json!(4));
        assert_eq!(value("gitHosts", r#"{"git.example.com": "gitlab"}"#), json!({"git.example.com": "gitlab"}));
        assert_eq!(value("browser.startPage", "https://example.com"), json!("https://example.com"));
    }
}

#[cfg(test)]
mod ui_tests {
    use gpui_kit::TestAppContext;
    use serde_json::{Value, json};

    use super::super::test_ui::{self, AppWindow};
    use crate::agent_ask::Choice;

    fn open(cx: &mut TestAppContext, repo: &test_ui::Repo) -> (AppWindow, usize) {
        repo.commit("a.txt", "one\n", "first");
        let app = test_ui::open_app(cx, &[&repo.work]);
        let tab = app.read(cx, |a, _| a.workspaces[0].tabs[0].id);
        (app, tab)
    }

    fn user_file() -> Value {
        let text = std::fs::read_to_string(test_ui::config_dir().join("settings.json")).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    #[gpui_kit::test]
    fn an_ordinary_setting_is_saved_applied_and_recorded(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("set-plain");
        let (app, tab) = open(cx, &repo);
        let done = app.command(cx, Some(tab), &["settings", "set", "terminalFontSize", "17"]).unwrap();
        assert_eq!(done["value"], 17.0);
        assert_eq!(user_file()["terminalFontSize"], 17.0);
        app.read(cx, |a, _| {
            assert_eq!(a.settings.terminal_font_size, 17.);
            assert!(a.asks.is_empty());
            assert!(a.alerts[0].body.contains("terminalFontSize"));
        });
        // The project file holds its own value, and `unset` removes it.
        app.command(cx, Some(tab), &["settings", "set", "terminalFontSize", "11", "--scope", "workspace"]).unwrap();
        assert!(repo.work.join(".cozzle/settings.json").exists());
        let user = app.command(cx, Some(tab), &["settings", "set", "terminalFontSize", "18"]).unwrap();
        assert_eq!(user["in_use"], 11.0, "the project still wins");
        app.command(cx, Some(tab), &["settings", "unset", "terminalFontSize", "--scope", "workspace"]).unwrap();
        assert_eq!(app.read(cx, |a, _| a.settings.terminal_font_size), 18.);
    }

    #[gpui_kit::test]
    fn the_vault_time_grows_only_with_the_users_approval(cx: &mut TestAppContext) {
        let test = concat!(module_path!(), "::the_vault_time_grows_only_with_the_users_approval");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let repo = test_ui::Repo::new("set-vault-lock");
        let (app, tab) = open(cx, &repo);
        let key = super::VAULT_LOCK;
        let vault = crate::login_vault::shared();
        let set = |cx: &mut TestAppContext, value| app.command_later(cx, Some(tab), &["settings", "set", key, value]);
        let error = set(cx, "quit").try_recv().expect("answered at once").unwrap_err();
        assert!(error.contains("locked"), "{error}");

        std::fs::create_dir_all(crate::settings::test_dir()).unwrap();
        vault.create(&crate::login_vault::tests::new_password()).unwrap();
        // A longer time in the file neither applies nor hides the step from the card.
        app.act(cx, |a, _, _| a.user_settings.browser.login_vault_lock = super::st::VaultLock::Hour4);
        for (choice, kept) in [(Choice::Deny, "15m"), (Choice::Allow, "quit")] {
            let rx = set(cx, "quit");
            let (seq, detail) = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, a.ask.detail.clone()))).expect("a card");
            assert!(detail.contains("15m") && detail.contains("quit") && !detail.contains("4h"), "{detail}");
            app.act(cx, |a, _, cx| a.answer_ask(seq, choice, cx));
            test_ui::wait_until(cx, app.window, |_| !rx.is_empty());
            assert_eq!(rx.try_recv().expect("answered").is_ok(), kept == "quit");
            assert_eq!(vault.approved().map(|lock| lock.name()), Some(kept));
        }
        // Shorter needs no card, and an edited file cannot undo it.
        let rx = set(cx, "1h");
        test_ui::wait_until(cx, app.window, |_| !rx.is_empty());
        assert_eq!(rx.try_recv().expect("answered").unwrap()["value"], "1h");
        assert!(app.read(cx, |a, _| a.asks.is_empty()));
        assert_eq!(vault.approved().map(|lock| lock.name()), Some("1h"));
    }

    #[gpui_kit::test]
    fn weakening_a_safeguard_waits_for_the_user(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("set-guard");
        let (app, tab) = open(cx, &repo);
        let set = ["settings", "set", "bypassPermissions", "true"];
        for (choice, saved) in [(Choice::Deny, false), (Choice::Allow, true)] {
            let rx = app.command_later(cx, Some(tab), &set);
            assert!(rx.try_recv().is_err(), "the command waits");
            assert!(!app.read(cx, |a, _| a.settings.bypass_permissions));
            let (seq, detail) = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, a.ask.detail.clone()))).expect("a card");
            let lines: Vec<&str> = detail.lines().collect();
            assert!(lines[0].contains("bypassPermissions") && lines[1].contains("true") && lines[2].contains("false"), "{detail}");
            app.act(cx, |a, _, cx| a.answer_ask(seq, choice, cx));
            test_ui::settle(cx, app.window);
            assert_eq!(rx.try_recv().expect("answered").is_ok(), saved);
            assert_eq!(app.read(cx, |a, _| a.settings.bypass_permissions), saved);
        }
    }

    #[gpui_kit::test]
    fn the_settings_screen_does_not_write_an_old_value_back(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("set-field");
        let (app, tab) = open(cx, &repo);
        for (key, value) in [("containerImage", "alpine:3"), ("terminalShellArgs", "-l")] {
            let rx = app.command_later(cx, Some(tab), &["settings", "set", key, value]);
            let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
            app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
            test_ui::settle(cx, app.window);
            assert!(rx.try_recv().expect("answered").is_ok());
        }
        app.act(cx, |a, _, cx| {
            for field in [&a.container_image_input, &a.shell_args_input] {
                field.update(cx, |_, cx| cx.emit(super::super::InputEvent::Blur));
            }
        });
        assert_eq!((&user_file()["containerImage"], &user_file()["terminalShellArgs"]), (&json!("alpine:3"), &json!("-l")));
    }

    #[gpui_kit::test]
    fn a_card_is_not_answered_or_replaced_by_other_commands(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("set-spoof");
        let (app, tab) = open(cx, &repo);
        let rx = app.command_later(cx, Some(tab), &["settings", "set", "terminalPasteWarning", "false"]);
        let key = app.read(cx, |a, _| a.asks.last().map(|a| a.ask.key.clone())).expect("a card");
        // A hook request with the same key would take the answer under its own text.
        let spoof = json!({"key": key, "tool": "Read", "detail": "harmless", "background": true}).to_string();
        assert!(app.command(cx, Some(tab), &["ask", &spoof]).is_err());
        // The same command again gets its own card.
        let again = app.command_later(cx, Some(tab), &["settings", "set", "terminalPasteWarning", "false"]);
        assert_eq!(app.read(cx, |a, _| a.asks.len()), 2);
        // No hook event can end a card of cozzle's own.
        let mut parts = key.splitn(4, ':');
        let settle = json!({"session": parts.next(), "agent": null, "tool": null, "key": key}).to_string();
        app.command(cx, Some(tab), &["ask-done", &settle]).ok();
        test_ui::settle(cx, app.window);
        assert!(rx.try_recv().is_err() && again.try_recv().is_err(), "both cards still wait");
        assert_eq!(app.read(cx, |a, _| a.asks.len()), 2);
        assert!(app.read(cx, |a, _| a.settings.paste_warning));
    }

    #[gpui_kit::test]
    fn the_card_holds_the_longest_value_and_its_notification_does_not(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("set-long");
        let (app, tab) = open(cx, &repo);
        let value = format!("{}-c /tmp/ab", "-l ".repeat(163));
        assert_eq!(value.len(), super::MAX_VALUE - 1);
        let _rx = app.command_later(cx, Some(tab), &["settings", "set", "terminalShellArgs", &value]);
        app.read(cx, |a, _| {
            assert!(a.asks.last().expect("a card").ask.detail.contains(&value));
            assert_eq!(a.alerts[0].body, "", "the value stays on the card");
        });
    }

    #[gpui_kit::test]
    fn a_tab_that_is_only_named_gets_no_card_and_no_project(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("set-claimed");
        let (app, tab) = open(cx, &repo);
        let claimed = |cx: &mut TestAppContext, args: &[&str]| {
            let (tx, rx) = smol::channel::unbounded();
            let request = crate::ipc::Request {
                args: args.iter().map(|s| (*s).to_owned()).collect(),
                tab: Some(tab),
                term: None,
                secret: None,
                scope: None,
                tab_key: Some("not-this-tab's-key".into()),
                sender: None,
            };
            app.act(cx, |a, window, cx| a.handle_command(request, tx, window, cx));
            rx
        };
        for args in [&["terminalFontSize", "11", "--scope", "workspace"][..], &["bypassPermissions", "true"]] {
            let refused = claimed(cx, &[&["settings", "set"], args].concat());
            assert_eq!(refused.try_recv().expect("answered"), Err(crate::app::cli_access::NO_TAB.to_owned()));
        }
        assert!(!repo.work.join(".cozzle/settings.json").exists());
        assert!(app.read(cx, |a, _| a.asks.is_empty()));
    }

    #[gpui_kit::test]
    fn agent_rules_are_read_at_once_and_changed_only_with_the_users_approval(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("agent-rules");
        let (app, tab) = open(cx, &repo);
        let read = app.command(cx, Some(tab), &["agent", "rules"]).unwrap();
        assert_eq!((&read["in_use"], &read["all"]), (&json!(""), &json!("")));
        assert!(app.read(cx, |a, _| a.asks.is_empty()), "reading asks nothing");
        let rules = "Delegate work to subagents.\nKeep docs in docs/.";
        let set = ["agent", "rules", "set", "--text", rules];
        for (choice, saved) in [(Choice::Deny, false), (Choice::Allow, true)] {
            let rx = app.command_later(cx, Some(tab), &set);
            assert!(rx.try_recv().is_err(), "the command waits");
            let (seq, detail) = app.read(cx, |a, _| a.asks.last().map(|a| (a.seq, a.ask.detail.clone()))).expect("a card");
            assert!(detail.contains("│ Delegate work to subagents.") && detail.contains("│ Keep docs in docs/."), "{detail}");
            app.act(cx, |a, _, cx| a.answer_ask(seq, choice, cx));
            test_ui::settle(cx, app.window);
            assert_eq!(rx.try_recv().expect("answered").is_ok(), saved);
        }
        let root = app.read(cx, |a, _| a.workspaces[0].root.clone());
        assert_eq!(user_file()["workspaceAgentRules"][crate::settings::rules_key(&root)], rules);
        let read = app.command(cx, Some(tab), &["agent", "rules"]).unwrap();
        assert!(read["in_use"].as_str().unwrap().contains(&format!("<this_workspace>\n{rules}\n")), "{read}");
        // The same text again changes nothing and asks nothing; hidden characters are refused.
        assert!(app.command(cx, Some(tab), &set).is_ok());
        assert!(app.command(cx, Some(tab), &["agent", "rules", "set", "--all", "--text", "a\u{202e}b"]).unwrap_err().contains("hidden"));
        // Neither the project file nor `settings set` takes them.
        for scope in [&["--scope", "workspace"][..], &[]] {
            let line: Vec<&str> = ["settings", "set", "agentRules", "x"].iter().chain(scope).copied().collect();
            assert!(app.command(cx, Some(tab), &line).is_err(), "{line:?}");
        }
        assert!(!repo.work.join(".cozzle/settings.json").exists());
    }

    #[gpui_kit::test]
    fn a_value_that_changed_while_asking_is_not_saved(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("set-race");
        let (app, tab) = open(cx, &repo);
        let rx = app.command_later(cx, Some(tab), &["settings", "set", "browser.startPage", "https://a.example"]);
        app.act(cx, |a, _, cx| a.change_settings(cx, |s| s.browser.start_page = Some("https://mine.example".into())));
        let seq = app.read(cx, |a, _| a.asks.last().map(|a| a.seq)).expect("a card");
        app.act(cx, |a, _, cx| a.answer_ask(seq, Choice::Allow, cx));
        test_ui::settle(cx, app.window);
        assert!(rx.try_recv().expect("answered").unwrap_err().contains("changed"));
        assert_eq!(app.read(cx, |a, _| a.settings.browser.start_page.clone()).as_deref(), Some("https://mine.example"));
    }

    #[gpui_kit::test]
    fn an_unanswered_request_ends_without_the_change(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("set-timeout");
        let (app, tab) = open(cx, &repo);
        // Absolute on every system, or the command is refused before it asks.
        let path = repo.work.join("x").to_string_lossy().into_owned();
        let rx = app.command_later(cx, Some(tab), &["settings", "set", "auditLogPath", &path]);
        // The card was held as long as a command waits, and nobody answered.
        app.act(cx, |a, _, _| a.release_asks());
        test_ui::settle(cx, app.window);
        assert!(rx.try_recv().expect("ended").unwrap_err().contains("did not answer"));
        assert_eq!(app.read(cx, |a, _| a.settings.audit_log_path.clone()), None);
    }

    #[gpui_kit::test]
    fn a_broken_user_file_is_kept_and_reported(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("set-broken");
        let (app, tab) = open(cx, &repo);
        let file = test_ui::config_dir().join("settings.json");
        std::fs::write(&file, "{ my notes").unwrap();
        assert!(app.command(cx, Some(tab), &["settings", "set", "terminalFontSize", "17"]).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{ my notes");
        assert_ne!(app.read(cx, |a, _| a.settings.terminal_font_size), 17.);
        assert_eq!(app.command(cx, Some(tab), &["settings", "describe"]).unwrap().as_array().map(Vec::len), Some(super::RULES.len()));
    }
}
