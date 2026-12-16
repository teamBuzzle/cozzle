//! The user's side of the optional Chromium engine: its state for the settings and the CLI, the
//! `browser engine` command, and the notices around a download. `cef_store.rs` does the work.

use gpui_kit::prelude::*;
use serde_json::{Value, json};

use crate::app::CozzleApp;
use crate::i18n::tr;
#[cfg(chromium)]
use crate::{cef_runtime, cef_store, i18n::tr_args};

/// Whether this build can have Chromium tabs. Elsewhere the setting is hidden.
pub const IS_AVAILABLE: bool = cfg!(chromium);

#[cfg(chromium)]
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Missing,
    Downloading(u64),
    Checking,
    Failed(String),
    /// Too old to be started (`cef_store::Age::Refused`).
    Refused,
    /// Downloaded, and Chromium tabs are off.
    Installed,
    /// The choice counts from the next start on.
    Restart,
    InUse,
}

#[cfg(chromium)]
impl State {
    fn name(&self) -> &'static str {
        match self {
            State::Missing => "missing",
            State::Downloading(_) => "downloading",
            State::Checking => "checking",
            State::Failed(_) => "failed",
            State::Refused => "outdated",
            State::Installed => "installed",
            State::Restart => "restart",
            State::InUse => "in-use",
        }
    }

    /// `loaded` is the result of loading the engine at startup, None when Chromium tabs were off.
    fn of(
        is_on: bool,
        work: cef_store::Work,
        loaded: Option<Result<(), String>>,
        is_installed: bool,
        is_refused: bool,
    ) -> Self {
        let is_new = work == cef_store::Work::Done;
        match work {
            cef_store::Work::Downloading(got) => return State::Downloading(got),
            cef_store::Work::Checking => return State::Checking,
            cef_store::Work::Failed(error) => return State::Failed(error),
            cef_store::Work::Idle | cef_store::Work::Done => {}
        }
        match loaded {
            Some(Ok(())) if is_on && is_refused => State::Refused,
            Some(Ok(())) if is_on && is_installed => State::InUse,
            Some(Ok(())) => State::Restart,
            _ if is_refused => State::Refused,
            _ if !is_installed => State::Missing,
            _ if !is_on => State::Installed,
            // Downloaded after the start, so the failure is over.
            Some(Err(error)) if !is_new => State::Failed(error),
            _ => State::Restart,
        }
    }
}

#[cfg(chromium)]
pub fn state(is_on: bool) -> State {
    let (is_installed, is_refused) = (cef_store::is_installed(), cef_store::is_refused());
    State::of(is_on, cef_store::work(), cef_runtime::loaded(), is_installed, is_refused)
}

#[cfg(chromium)]
pub fn megabytes(bytes: u64) -> String {
    format!("{} MB", bytes.div_ceil(1_000_000))
}

/// One line for the settings row.
#[cfg(chromium)]
pub fn describe(state: &State) -> String {
    let version = cef_runtime::VERSION;
    let is_old = cef_store::age() == cef_store::Age::Old;
    match state {
        State::Missing => {
            let (download, disk) = (megabytes(cef_store::DOWNLOAD_BYTES), megabytes(cef_store::DISK_BYTES));
            tr_args("chromium.missing", &[("download", &download), ("disk", &disk)])
        }
        State::Downloading(got) => {
            let total = megabytes(cef_store::DOWNLOAD_BYTES);
            tr_args("chromium.downloading", &[("done", &megabytes(*got)), ("total", &total)])
        }
        State::Checking => tr("chromium.checking").into(),
        State::Failed(error) => error.clone(),
        State::Refused => tr("chromium.refused").into(),
        State::Installed => tr_args("chromium.installed", &[("version", &version)]),
        State::Restart => tr("chromium.restart").into(),
        State::InUse if is_old => tr("chromium.old").into(),
        State::InUse => tr_args("chromium.in_use", &[("version", &version)]),
    }
}

impl CozzleApp {
    /// Cannot open Chromium tabs here, whatever the user chooses.
    fn chromium_refusal() -> Option<String> {
        if !IS_AVAILABLE {
            return Some(tr("chromium.error.unavailable").into());
        }
        let is_allowed = crate::policy::current().chromium_engine();
        (!is_allowed).then(|| tr("chromium.error.policy").into())
    }

    /// Whether `browser engine <verb> <value>` is a change that can be made here.
    pub(crate) fn check_engine_change(verb: &str, value: Option<&str>) -> Result<(), String> {
        match (verb, value) {
            ("use", Some("system")) => Ok(()),
            // Also while the policy forbids the engine.
            ("remove", None) if IS_AVAILABLE => Ok(()),
            ("use", Some("chromium")) | ("install" | "remove", None) => Self::chromium_refusal().map_or(Ok(()), Err),
            _ => Err("browser engine [status|use <system|chromium>|install|remove]".into()),
        }
    }

    /// Makes the change of `browser engine`, once the user allowed it on the card. The policy may have
    /// changed while the card waited, so it is checked again.
    pub(crate) fn change_engine(
        &mut self,
        verb: &str,
        value: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Result<Value, String> {
        Self::check_engine_change(verb, value)?;
        match verb {
            "install" => self.install_chromium(cx)?,
            "remove" => self.remove_chromium(cx)?,
            _ => self.use_engine(if value == Some("chromium") { "chromium" } else { "system" }, cx),
        }
        #[cfg(chromium)]
        {
            let now = describe(&state(self.user_settings.browser.engine == "chromium"));
            self.alert_at(None, tr("chromium.title"), now, false);
        }
        Ok(self.chromium_json())
    }

    /// Writes the user file itself: a key the policy locks would be dropped on the usual way, and then
    /// the engine could not be turned off any more.
    fn use_engine(&mut self, engine: &'static str, cx: &mut Context<Self>) {
        self.user_settings.browser.engine = engine;
        self.settings_error = self.user_settings.save().err();
        cx.notify();
    }

    #[cfg(not(chromium))]
    pub(crate) fn chromium_json(&self) -> Value {
        json!({ "engine": "system", "available": false })
    }

    #[cfg(chromium)]
    pub(crate) fn chromium_json(&self) -> Value {
        let engine = self.user_settings.browser.engine;
        let state = state(engine == "chromium");
        json!({
            "engine": engine,
            "available": Self::chromium_refusal().is_none(),
            "state": state.name(),
            "detail": describe(&state),
            "version": cef_runtime::VERSION,
            "outdated": cef_store::age() != cef_store::Age::Fine,
            "downloadBytes": cef_store::DOWNLOAD_BYTES,
            "diskBytes": cef_store::DISK_BYTES,
            "licenses": cef_store::credits(),
        })
    }

    #[cfg(not(chromium))]
    fn install_chromium(&mut self, _: &mut Context<Self>) -> Result<(), String> {
        Self::chromium_refusal().map_or(Ok(()), Err)
    }

    #[cfg(not(chromium))]
    fn remove_chromium(&mut self, _: &mut Context<Self>) -> Result<(), String> {
        Self::chromium_refusal().map_or(Ok(()), Err)
    }

    /// Downloads the engine in the background and tells the user when it is there or failed.
    #[cfg(chromium)]
    pub(crate) fn install_chromium(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        const REDRAW: std::time::Duration = std::time::Duration::from_millis(300);
        Self::chromium_refusal().map_or(Ok(()), Err)?;
        if cef_store::is_busy() {
            return Ok(());
        }
        cef_store::install()?;
        cx.spawn(async move |this, cx| {
            loop {
                let is_done = !cef_store::is_busy();
                let drawn = this.update(cx, |this, cx| {
                    if is_done {
                        this.tell_chromium_result();
                    }
                    cx.notify();
                });
                if is_done || drawn.is_err() {
                    return;
                }
                cx.background_executor().timer(REDRAW).await;
            }
        })
        .detach();
        cx.notify();
        Ok(())
    }

    #[cfg(chromium)]
    fn tell_chromium_result(&mut self) {
        match cef_store::work() {
            cef_store::Work::Failed(error) => {
                self.alert_at(None, tr("chromium.title"), error, true);
            }
            _ => self.alert_at(None, tr("chromium.title"), tr("chromium.restart"), false),
        }
    }

    /// Deletes the engine and goes back to the system web view. Sign-ins of Chromium tabs stay.
    #[cfg(chromium)]
    pub(crate) fn remove_chromium(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        cef_store::remove()?;
        self.use_engine("system", cx);
        // A loaded engine stays in the bundle until the next start, since its pages still use it.
        if cef_runtime::loaded().is_none_or(|result| result.is_err()) {
            cef_store::clear_bundle()?;
        }
        Ok(())
    }

    /// After a start with Chromium tabs on, and when the engine's age changes later: says why they are not there, warns about an old engine,
    /// and gets the version this cozzle needs when the user had an older one.
    #[cfg(chromium)]
    pub(crate) fn check_chromium(&mut self, cx: &mut Context<Self>) {
        let is_on = self.user_settings.browser.engine == "chromium";
        if !is_on {
            return;
        }
        if Self::chromium_refusal().is_some() {
            // The start could not know the policy yet. The next one takes the engine out of the app.
            self.use_engine("system", cx);
            return;
        }
        match state(true) {
            State::Missing if cef_store::had_engine() => {
                if let Err(error) = self.install_chromium(cx) {
                    self.alert_at(None, tr("chromium.title"), error, true);
                }
            }
            state @ (State::Missing | State::Failed(_) | State::Refused) => {
                self.alert_at(None, tr("chromium.unavailable"), describe(&state), true);
            }
            State::InUse if cef_store::age() == cef_store::Age::Old => {
                self.alert_at(None, tr("chromium.title"), tr("chromium.old"), false);
            }
            _ => {}
        }
        let age = cef_store::age();
        if age != cef_store::Age::Refused {
            // A test clock that jumps a whole day would run every other timer of the window that long.
            const SECONDS: u64 = if cfg!(test) { 1 } else { 24 * 60 * 60 };
            const DAY: std::time::Duration = std::time::Duration::from_secs(SECONDS);
            cx.spawn(async move |this, cx| {
                while cef_store::age() == age {
                    cx.background_executor().timer(DAY).await;
                }
                let _ = this.update(cx, |this, cx| this.check_chromium(cx));
            })
            .detach();
        }
    }
}

#[cfg(all(test, chromium))]
mod tests {
    use super::*;
    use cef_store::Work;

    #[test]
    fn the_state_follows_the_setting_the_start_and_the_download() {
        let ok = || Some(Ok(()));
        let failed = || Some(Err("why".to_owned()));
        assert_eq!(State::of(false, Work::Idle, None, false, false), State::Missing);
        assert_eq!(State::of(true, Work::Downloading(5), failed(), false, false), State::Downloading(5));
        assert_eq!(State::of(false, Work::Done, None, true, false), State::Installed);
        assert_eq!(State::of(true, Work::Done, failed(), true, false), State::Restart);
        assert_eq!(State::of(true, Work::Idle, ok(), true, false), State::InUse);
        assert_eq!(State::of(true, Work::Idle, failed(), true, false), State::Failed("why".into()));
        assert_eq!(State::of(true, Work::Idle, None, true, true), State::Refused);
        // It got too old while cozzle was running.
        assert_eq!(State::of(true, Work::Idle, ok(), true, true), State::Refused);
        // Turned off or removed while tabs still use it.
        assert_eq!(State::of(false, Work::Idle, ok(), true, false), State::Restart);
        assert_eq!(State::of(true, Work::Idle, ok(), false, false), State::Restart);
    }

    #[test]
    fn every_state_has_its_own_name_and_line() {
        let states = [
            State::Missing,
            State::Downloading(70_000_000),
            State::Checking,
            State::Failed("why".into()),
            State::Refused,
            State::Installed,
            State::Restart,
            State::InUse,
        ];
        let names: std::collections::HashSet<_> = states.iter().map(State::name).collect();
        let lines: std::collections::HashSet<_> = states.iter().map(describe).collect();
        assert_eq!((names.len(), lines.len()), (states.len(), states.len()));
        // The sizes are shown before the user agrees to them.
        let missing = describe(&State::Missing);
        assert!(missing.contains(&megabytes(cef_store::DOWNLOAD_BYTES)), "{missing}");
        assert!(missing.contains(&megabytes(cef_store::DISK_BYTES)), "{missing}");
        assert!(describe(&State::Downloading(70_000_000)).contains("70 MB"));
    }
}
