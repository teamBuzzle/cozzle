//! `cozzle computer` and its card in Settings > Permissions.
//!
//! This only says who asks and passes commands on: the helper asks the person and checks every command
//! (`computer::engine`). No command changes the setting. Only a press in the settings window does, and macOS then asks
//! the person once more.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::commands::{Answer, Args, draw_spec};
use super::*;
use crate::computer_link::{self as link, Found, Session};
use crate::computer_mode::Mode;
use crate::ipc::Reply;

const USAGE: &str = "computer <status|settings|use|windows|snapshot|text|screenshot|click|fill|type|press|check|uncheck|scroll|menu|wait|draw|ask|done>";
/// cozzle tells its helper that it lives, and looks whether the agent does.
const BEAT: Duration = Duration::from_secs(1);

/// How long the warning before "On, without asking" is up before its button counts.
const READS: Duration = Duration::from_secs(1);

/// What the settings card shows.
#[derive(Default)]
struct Card {
    /// None: not read yet.
    found: Option<Found>,
    is_reading: bool,
    /// The user pressed "On, without asking" and reads the warning, since then.
    warned_at: Option<Instant>,
    /// macOS asks the user for this mode.
    waits_for: Option<Mode>,
    error: Option<String>,
}

static CARD: Mutex<Card> = Mutex::new(Card { found: None, is_reading: false, warned_at: None, waits_for: None, error: None });

fn card() -> std::sync::MutexGuard<'static, Card> {
    CARD.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a command sends to the helper: its name there and its arguments.
fn request(args: &Args) -> Result<(&'static str, Value), String> {
    let flag = |name: &str| args.flags.get(name).map(String::as_str);
    let number = |name: &str| -> Result<Option<u64>, String> {
        flag(name).map(|n| n.parse().map_err(|_| format!("{name} takes a number"))).transpose()
    };
    let target = |usage: &str| args.word(2).map(|_| args.rest(2)).ok_or_else(|| usage.to_owned());
    Ok(match args.word(1).unwrap_or_default() {
        "windows" => ("windows", json!({})),
        "snapshot" => ("snapshot", json!({ "max": number("--max")?.or(number("--limit")?) })),
        "text" => ("text", json!({ "max": number("--max")? })),
        "screenshot" => ("screenshot", json!({ "window": number("--window")? })),
        "click" => ("click", json!({ "target": target("computer click <ref|text:label>")? })),
        op @ ("check" | "uncheck") => ("check", json!({ "target": target("computer check <ref|text:label>")?, "on": op == "check" })),
        "fill" => match args.word(2) {
            Some(target) => ("fill", json!({ "target": target, "text": args.rest(3) })),
            None => return Err("computer fill <ref|text:label> <text>".into()),
        },
        "type" => ("type", json!({ "text": target("computer type <text>")? })),
        "press" => ("press", json!({ "key": args.word(2).unwrap_or("Enter") })),
        "scroll" => ("scroll", json!({ "target": args.word(2).unwrap_or("down") })),
        "menu" => ("menu", json!({ "path": args.words.get(2..).unwrap_or_default() })),
        "wait" => {
            let target = args.word(2).map(|_| args.rest(2));
            if target.is_none() && flag("--gone").is_none() {
                return Err("computer wait <ref|text:label> | --gone <ref|text:label> [--timeout ms]".into());
            }
            ("wait", json!({ "target": target, "gone": flag("--gone"), "timeout": number("--timeout")? }))
        }
        "ask" if args.has("--done") || args.has("--cancel") => ("ask-end", json!({ "done": args.has("--done") })),
        "ask" => {
            let text = target("computer ask \"<what the user must do>\" [--until <target> | --gone <target>] [--timeout ms]")?;
            ("ask", json!({ "text": text, "until": flag("--until"), "gone": flag("--gone"), "timeout": number("--timeout")? }))
        }
        "draw" if args.word(2) == Some("clear") => {
            let mark = args.word(3).map(|n| n.parse::<u64>().map_err(|_| "computer draw clear [<mark>]")).transpose()?;
            ("clear", json!({ "mark": mark }))
        }
        "draw" => {
            let mut spec = draw_spec(args)?;
            for (key, value) in [("ask", flag("--ask")), ("choices", flag("--choices"))] {
                if let Some(value) = value {
                    spec[key] = json!(value);
                }
            }
            for (key, value) in [("timeout", number("--timeout")?), ("window", number("--window")?)] {
                if let Some(value) = value {
                    spec[key] = json!(value);
                }
            }
            ("draw", spec)
        }
        _ => return Err(USAGE.into()),
    })
}

fn status_json(found: &Found) -> Value {
    json!({
        "mode": found.mode.name(),
        "problem": found.problem(),
        "chosen": found.chosen.name(),
        "policy": found.policy.name(),
        "pictures": found.pictures,
        "in_use": link::in_use().is_some(),
    })
}

/// Why nothing works on this computer, for agents.
fn why_not_here() -> Option<&'static str> {
    #[cfg(any(test, target_os = "macos", windows))]
    return None;
    #[cfg(all(not(test), target_os = "linux"))]
    return crate::computer::linux_session::fit().err().map(crate::computer::linux_session::Unfit::text);
    #[cfg(not(any(test, target_os = "macos", target_os = "linux", windows)))]
    return Some(link::NOT_HERE);
}

/// What an agent cannot do on this system, where the rest works.
fn missing_here(command: &str) -> Option<&'static str> {
    let is_missing = cfg!(all(not(target_os = "macos"), not(test))) && ["draw", "clear", "screenshot"].contains(&command);
    is_missing.then_some("marks and pictures of windows are not available on this system yet; describe the place in words, or use `cozzle computer snapshot`")
}

/// Whether the press that runs now came from a person's own mouse, trackpad or keyboard.
fn is_pressed_by_person() -> bool {
    #[cfg(test)]
    return IS_PERSON.get();
    #[cfg(all(not(test), any(target_os = "macos", windows)))]
    return crate::computer::own_ui::is_pressed_by_person();
    #[cfg(all(not(test), not(any(target_os = "macos", windows))))]
    return true;
}

/// Why the press that runs now does not count. One that only turns things off (`is_lowering`) counts at once, also when
/// something lies over the window, such as the bar of the agent to stop.
///
/// On Linux this window cannot tell who pressed, nor what lies over it. There a press here only brings up the card of the
/// helper, or the system's question for an administrator (`computer::linux_helper`).
fn hindrance(is_lowering: bool) -> Option<String> {
    if !is_pressed_by_person() {
        return Some(tr("computer.set.real_device").to_owned());
    }
    if is_lowering {
        return None;
    }
    #[cfg(test)]
    return IS_COVERED.get().then(|| tr_args("computer.card.covered", &[("app", &"X")]));
    #[cfg(all(not(test), any(target_os = "macos", windows)))]
    return crate::computer::own_ui::why_window_is_not_ready();
    #[cfg(all(not(test), not(any(target_os = "macos", windows))))]
    return None;
}

/// `own_ui::forget_own_windows`. Tests count it.
fn forget_own_windows() {
    #[cfg(test)]
    FORGOT.set(FORGOT.get() + 1);
    #[cfg(all(not(test), any(target_os = "macos", windows)))]
    crate::computer::own_ui::forget_own_windows();
}

#[cfg(test)]
thread_local! {
    static FORGOT: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static IS_PERSON: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
    static IS_COVERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Only macOS has a permission of its own, with a place in System Settings.
fn on_this_system(macos: &'static str, linux: &'static str, windows: &'static str) -> &'static str {
    match std::env::consts::OS {
        "linux" => linux,
        "windows" => windows,
        _ => macos,
    }
}

fn failed_text() -> &'static str {
    on_this_system("computer.set.failed", "computer.set.failed_linux", "computer.set.failed_windows")
}

fn stuck_text() -> &'static str {
    on_this_system("computer.set.stuck", "computer.set.stuck_linux", "computer.set.stuck_windows")
}

impl CozzleApp {
    /// `me` is the tab the caller proved to be. A command that only names one has none here.
    pub(super) fn computer_command(&mut self, args: &Args, me: Option<(usize, usize)>, reply: Reply, cx: &mut Context<Self>) -> Answer {
        if let Some(why) = why_not_here() {
            let is_status = matches!(args.word(1), Some("status") | None);
            return Answer::Now(if is_status { Ok(json!({ "mode": "off", "problem": why })) } else { Err(why.into()) });
        }
        match args.word(1) {
            Some("status") | None => {
                cx.background_spawn(async move { reply.try_send(Ok(status_json(&link::found()))).ok() }).detach();
                return Answer::Later;
            }
            Some("settings") => {
                self.settings_tab = SettingsTab::Permissions;
                self.jump_panel(Panel::Settings, cx);
                return Answer::Now(Ok(json!({ "shown": "Settings > Permissions; only the user can change it" })));
            }
            _ => {}
        }
        let session = match self.computer_session(me, cx) {
            Ok(session) => session,
            Err(error) => return Answer::Now(Err(error)),
        };
        match args.word(1) {
            Some("use") => self.computer_use(args, session, reply, cx),
            Some("done") => {
                if link::in_use().is_none_or(|(user, _)| user != session) {
                    return Answer::Now(Err("you have no confirmed app".into()));
                }
                link::end("the agent is done");
                Answer::Now(Ok(json!({ "done": true })))
            }
            _ => match request(args) {
                Ok((command, _)) if missing_here(command).is_some() => Answer::Now(Err(missing_here(command).unwrap_or_default().into())),
                Ok((command, args)) => match link::run(&session, command, &args, reply) {
                    Ok(()) => Answer::Later,
                    Err(error) => Answer::Now(Err(error)),
                },
                Err(error) => Answer::Now(Err(error)),
            },
        }
    }

    /// Who asks, or why this tab cannot: the desktop belongs to the person at this computer, and an agent that runs
    /// elsewhere or in isolation was put there on purpose.
    fn computer_session(&self, me: Option<(usize, usize)>, cx: &App) -> Result<Session, String> {
        let (w, t) = me.ok_or(super::cli_access::NO_TAB)?;
        let (workspace, tab) = (&self.workspaces[w], &self.workspaces[w].tabs[t]);
        if tab.container.is_some() || tab.ssh.is_some() || workspace.remote.is_some() {
            return Err("computer use is not available from a container, a remote workspace or an SSH tab; ask the user to do this step".into());
        }
        Ok(Session { tab: tab.id, agent: self.agent_in_front(tab.id, cx) })
    }

    fn computer_use(&mut self, args: &Args, session: Session, reply: Reply, cx: &mut Context<Self>) -> Answer {
        let (Some(_), Some(reason)) = (args.word(2), args.flags.get("--reason")) else {
            return Answer::Now(Err("computer use <app name or bundle id> --reason \"<why, in the user's language>\" [--control]".into()));
        };
        let agent = self.asker(Some(session.tab), cx);
        let level = if args.has("--control") { "control" } else { "see" };
        let request = json!({ "agent": agent, "app": args.rest(2), "level": level, "reason": reason });
        let folder = self.find_tab(session.tab).map(|(w, _)| self.workspaces[w].root.clone());
        let (actor, tab) = crate::audit::caller();
        let audit: link::Audit = Arc::new(move |event, detail| {
            crate::audit::record(folder.as_deref(), tab, actor.clone(), event, detail);
        });
        let policy = || crate::policy::current().computer_use();
        let root = self.root_tab(session.tab);
        let asked = session.clone();
        let from = session.tab;
        let opened = cx.background_spawn(async move { link::open(&*link::system(), &policy, request, session, root, audit, reply) });
        cx.spawn(async move |this, cx| {
            // The user does not see what the agent was told, and only they can put this right.
            if opened.await.as_deref() == Some(link::STUCK) {
                this.update(cx, |this, cx| this.warn_computer_stuck(Some(from), cx)).ok();
            }
        })
        .detach();
        self.watch_computer(asked, cx);
        Answer::Later
    }

    /// The tab that opened `tab`, itself or through others it opened, or `tab` itself.
    fn root_tab(&self, mut tab: usize) -> usize {
        while let Some((w, t)) = self.find_tab(tab) {
            let it = &self.workspaces[w].tabs[t];
            // A tab is always newer than the one that opened it, so this ends.
            match it.leader.or(it.spawned_by).filter(|parent| *parent < tab) {
                Some(parent) => tab = parent,
                None => break,
            }
        }
        tab
    }

    /// Keeps the helper alive for as long as the agent and its tab live.
    fn watch_computer(&self, session: Session, cx: &mut Context<Self>) {
        /// The helper needs a moment to start.
        const PATIENCE: usize = 25;
        cx.spawn(async move |this, cx| {
            let mut missing = 0;
            loop {
                cx.background_executor().timer(BEAT).await;
                match link::in_use() {
                    Some((user, mode)) if user == session => {
                        missing = 0;
                        let why = this.update(cx, |this, cx| this.why_computer_ends(&session, mode, cx));
                        match why {
                            Ok(None) => link::beat(),
                            Ok(Some(why)) => return link::end(why),
                            Err(_) => return link::end("cozzle closed"),
                        }
                    }
                    // Over, or not there yet.
                    _ => {
                        missing += 1;
                        if missing > PATIENCE {
                            return;
                        }
                    }
                }
            }
        })
        .detach();
    }

    fn why_computer_ends(&self, session: &Session, mode: Mode, cx: &App) -> Option<&'static str> {
        if self.find_tab(session.tab).is_none() {
            return Some("the tab closed");
        }
        // Between two of its own commands another program can be in front for a moment, so the process counts.
        let lives = session.agent.is_none_or(|agent| {
            #[cfg(unix)]
            let runs = crate::pty_proto::alive(agent.1);
            #[cfg(not(unix))]
            let runs = false;
            runs || self.agent_in_front(session.tab, cx) == Some(agent)
        });
        if !lives {
            return Some("the agent ended");
        }
        (mode > crate::policy::current().computer_use()).then_some("the organization's policy changed")
    }

    /// Reads the state from macOS for the card, in the background.
    fn read_computer_state(&self, cx: &Context<Self>) {
        if std::mem::replace(&mut card().is_reading, true) {
            return;
        }
        let read = cx.background_spawn(async { link::found() });
        cx.spawn(async move |this, cx| {
            let found = read.await;
            {
                let mut card = card();
                (card.found, card.is_reading) = (Some(found), false);
            }
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    /// The user's choice. `mode` counts at once when it is lower; a higher one waits for the switch in macOS.
    fn choose_computer_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        if let Some(why) = hindrance(mode == Mode::Off) {
            card().error = Some(why);
            return cx.notify();
        }
        {
            let mut card = card();
            card.error = None;
            // The one plain warning comes before anything changes.
            if mode == Mode::Bypass {
                let now = Instant::now();
                let Some(since) = card.warned_at else {
                    card.warned_at = Some(now);
                    return cx.notify();
                };
                // The second press of a double click has read nothing.
                if now.duration_since(since) < READS {
                    card.warned_at = Some(now);
                    card.error = Some(tr("computer.set.too_early").to_owned());
                    return cx.notify();
                }
            }
            card.warned_at = None;
        }
        self.set_computer_mode(mode, cx);
    }

    /// After every check of the press.
    fn set_computer_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        card().waits_for = Some(mode).filter(|m| *m != Mode::Off);
        crate::audit::event(None, "computer.setting", json!({ "mode": mode.name() }));
        let still = move || card().waits_for == Some(mode);
        let chosen = cx.background_spawn(async move { link::choose_mode(mode, still) });
        cx.spawn(async move |this, cx| {
            let result = chosen.await;
            let is_stuck = result.as_ref().is_ok_and(|found| found.is_stuck);
            {
                let mut card = card();
                if card.waits_for == Some(mode) {
                    card.waits_for = None;
                }
                match result {
                    Ok(found) => card.found = Some(found),
                    // The reason is for agents, in English.
                    Err(_) => card.error = Some(tr(failed_text()).to_owned()),
                }
            }
            this.update(cx, |this, cx| {
                if is_stuck {
                    this.warn_computer_stuck(None, cx);
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// The user lets the agents they stopped ask again.
    fn allow_computer_again(&mut self, cx: &mut Context<Self>) {
        let found = {
            let mut card = card();
            card.error = hindrance(false);
            if card.error.is_some() {
                return cx.notify();
            }
            card.found
        };
        if let Some(found) = found.filter(|f| cfg!(target_os = "linux") && f.chosen != Mode::Off) {
            // Nothing here tells who pressed, so the helper or the system asks (`linux_helper::permit`).
            return self.set_computer_mode(found.chosen, cx);
        }
        if found.is_some_and(|f| f.chosen == Mode::Bypass && f.mode == Mode::Off) {
            // The stop took the permission, so this goes on as when the user chose the mode at first.
            return self.set_computer_mode(Mode::Bypass, cx);
        }
        let allowed = cx.background_spawn(async { link::allow_again() });
        cx.spawn(async move |this, cx| {
            card().found = Some(allowed.await);
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    fn warn_computer_stuck(&mut self, tab: Option<usize>, cx: &mut Context<Self>) {
        let title = tr("computer.set.title").to_owned();
        self.alert_at(tab.map(crate::notify::Target::Tab), title, tr(stuck_text()), true);
        cx.notify();
    }

    fn allow_computer_pictures(&mut self, cx: &mut Context<Self>) {
        let why = hindrance(false);
        card().error = why.clone();
        if why.is_some() {
            return cx.notify();
        }
        let asked = cx.background_spawn(async { link::allow_pictures(|| true) });
        cx.spawn(async move |this, cx| {
            if let Ok(found) = asked.await {
                card().found = Some(found);
            }
            this.update(cx, |_, cx| cx.notify()).ok();
        })
        .detach();
    }

    /// Called for each frame of the window. A card that was hidden, also for a single frame, starts its second again.
    pub(super) fn note_computer_card(&mut self) {
        let is_shown = self.shows_computer_card();
        if std::mem::replace(&mut self.computer_card_shown, is_shown) != is_shown {
            forget_own_windows();
        }
    }

    fn shows_computer_card(&self) -> bool {
        matches!(self.panel, Panel::Settings) && self.settings_tab == SettingsTab::Permissions
    }

    /// Looks whether something covers the settings for as long as they show the card (`hindrance`).
    #[cfg(any(test, not(any(target_os = "macos", windows))))]
    #[allow(clippy::unused_self)]
    fn watch_own_windows(&self, _: &Context<Self>) {}
    #[cfg(all(not(test), any(target_os = "macos", windows)))]
    #[allow(clippy::unused_self)]
    fn watch_own_windows(&self, cx: &Context<Self>) {
        use std::sync::atomic::{AtomicBool, Ordering};
        const EVERY: Duration = Duration::from_millis(100);
        static IS_WATCHING: AtomicBool = AtomicBool::new(false);
        if IS_WATCHING.swap(true, Ordering::SeqCst) {
            return;
        }
        cx.spawn(async move |this, cx| {
            forget_own_windows();
            while this.update(cx, |this, _| this.shows_computer_card()).unwrap_or(false) {
                cx.background_spawn(async { crate::computer::own_ui::look_at_own_windows() }).await;
                cx.background_executor().timer(EVERY).await;
            }
            forget_own_windows();
            IS_WATCHING.store(false, Ordering::SeqCst);
        })
        .detach();
    }

    /// The card in Settings > Permissions.
    pub(super) fn render_computer_card(&self, cx: &Context<Self>) -> Div {
        use crate::permissions::{button, row, settings_button};
        let page = div().flex().flex_col().pt(px(12.));
        let line = |text: String, color: Rgba| div().px(px(10.)).py(px(4.)).text_size(px(12.)).text_color(color).child(text);
        if why_not_here().is_some() {
            return page.child(row(tr("computer.set.title"), None, tr("computer.set.not_this_desktop"), None));
        }
        self.watch_own_windows(cx);
        let page = page.child(row(tr("computer.set.title"), None, tr("computer.set.detail"), None));
        let page = page.when(!cfg!(target_os = "macos"), |d| d.child(line(tr("computer.set.untested").into(), theme::modified())));
        let (found, is_warning, waits_for, error) = {
            let card = card();
            (card.found, card.warned_at.is_some(), card.waits_for, card.error.clone())
        };
        let Some(found) = found else {
            self.read_computer_state(cx);
            return page.child(line(tr("computer.set.checking").into(), theme::text_muted()));
        };
        if found.policy == Mode::Off {
            return page.child(line(tr("computer.set.policy").into(), theme::text_secondary()));
        }
        if is_warning {
            let back = cx.listener(|_, _: &ClickEvent, _, cx| {
                card().warned_at = None;
                cx.notify();
            });
            let confirm = cx.listener(|this, _: &ClickEvent, _, cx| this.choose_computer_mode(Mode::Bypass, cx));
            return page.child(
                div().px(px(10.)).py(px(8.)).flex().flex_col().gap(px(8.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(tr("computer.set.warn_title")))
                    .child(div().text_size(px(12.)).text_color(theme::text_secondary()).child(tr(on_this_system("computer.set.warn_body", "computer.set.warn_body_linux", "computer.set.warn_body_linux"))))
                    .child(div().text_size(px(12.)).text_color(theme::text_secondary()).child(tr("computer.set.warn_ask")))
                    .child(div().flex().gap(px(8.))
                        .child(button("computer-back", tr("computer.set.warn_back")).on_click(back))
                        .child(button("computer-bypass", tr("computer.set.warn_confirm")).on_click(confirm)))
                    .children(error.map(|e| div().text_size(px(12.)).text_color(theme::deleted()).child(e))),
            );
        }
        let choice = |id: &'static str, mode: Mode, title: &'static str, detail: Option<&'static str>| {
            // While macOS keeps a permission above the choice, no choice is carried out.
            let is_chosen = !found.is_stuck && found.mode == mode && (mode != Mode::Off || waits_for.is_none());
            let choose = cx.listener(move |this, _: &ClickEvent, _, cx| this.choose_computer_mode(mode, cx));
            div()
                .id(id)
                .px(px(10.))
                .py(px(6.))
                .flex()
                .items_center()
                .gap(px(8.))
                .rounded(px(theme::RADIUS_CONTROL))
                .cursor_pointer()
                .hover(|s| s.bg(theme::row_hover()))
                .child(div().w(px(14.)).flex_shrink_0().when(is_chosen, |d| d.child(icon("check", 13., theme::text()))))
                .child(
                    div().flex_1().min_w(px(0.)).flex().flex_col().gap(px(2.)).child(title).children(
                        detail.map(|d| div().text_size(px(11.)).text_color(theme::text_muted()).child(d)),
                    ),
                )
                .on_click(choose)
        };
        let accessibility = || settings_button("computer-system", format!("{}Accessibility", crate::permissions::PRIVACY));
        page.child(choice("computer-off", Mode::Off, tr("computer.set.off"), None))
            .child(choice("computer-ask", Mode::Ask, tr("computer.set.ask"), Some(tr("computer.set.ask_detail"))))
            .when(found.policy == Mode::Bypass, |d| {
                d.child(choice("computer-bypass", Mode::Bypass, tr("computer.set.bypass"), Some(tr(on_this_system("computer.set.bypass_detail", "computer.set.bypass_detail_linux", "computer.set.bypass_detail_windows")))))
            })
            .child(line(tr(on_this_system("computer.set.why_system", "computer.set.why_system_linux", "computer.set.why_system_windows")).into(), theme::text_muted()))
            .when_some(waits_for, |d, mode| {
                if !cfg!(target_os = "macos") {
                    let has_card = cfg!(target_os = "linux") && mode == Mode::Ask;
                    let waits = if has_card { "computer.set.waiting_card" } else { "computer.set.waiting_linux" };
                    return d.child(line(tr(waits).into(), theme::modified()));
                }
                let name = if mode == Mode::Bypass { "cozzle Computer Use (No Questions)" } else { "cozzle Computer Use" };
                d.child(line(tr_args("computer.set.waiting", &[("name", &name)]), theme::modified())).child(div().px(px(10.)).child(accessibility()))
            })
            .when(found.has_leak, |d| d.child(line(tr("computer.set.leak").into(), theme::deleted())).child(div().px(px(10.)).child(accessibility())))
            .when(found.is_host_unknown && !found.has_leak, |d| d.child(line(tr("computer.set.host_unknown").into(), theme::modified())))
            .when(found.is_stopped, |d| {
                let again = cx.listener(|this, _: &ClickEvent, _, cx| this.allow_computer_again(cx));
                let what = if found.chosen == Mode::Bypass && found.mode == Mode::Off { tr(on_this_system("computer.set.stopped_bypass", "computer.set.stopped_bypass_linux", "computer.set.stopped_bypass_linux")) } else { tr("computer.set.stopped") };
                d.child(line(what.into(), theme::modified()))
                    .child(div().px(px(10.)).flex().child(button("computer-again", tr("computer.set.allow_again")).on_click(again)))
            })
            .when(found.is_lost && waits_for.is_none(), |d| d.child(line(tr(on_this_system("computer.set.lost", "computer.set.lost_linux", "computer.set.lost_linux")).into(), theme::modified())))
            .when(found.is_broken, |d| d.child(line(tr(failed_text()).into(), theme::deleted())))
            .when(found.is_stuck, |d| {
                let d = d.child(line(tr(stuck_text()).into(), theme::deleted()));
                if !cfg!(target_os = "macos") { d } else { d.child(div().px(px(10.)).child(accessibility())) }
            })
            .when(found.mode != Mode::Off && cfg!(target_os = "macos"), |d| {
                let allow = (!found.pictures).then(|| {
                    button("computer-pictures", tr("perm.notify.request")).on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.allow_computer_pictures(cx)))
                });
                let state = if found.pictures { (tr("perm.state.allowed"), theme::added()) } else { (tr("perm.state.not_asked"), theme::text_muted()) };
                d.child(row(tr("computer.set.pictures"), Some(state), tr("computer.set.pictures_detail"), allow))
            })
            .children(error.map(|e| line(e, theme::deleted())))
    }

    /// Reads the state again when the window comes back, for example from System Settings.
    pub(super) fn refresh_computer_card(&self, cx: &Context<Self>) {
        static LOOKED: std::sync::Once = std::sync::Once::new();
        // Said again at each start of cozzle, for as long as it is so.
        if cfg!(not(test)) && !LOOKED.is_completed() {
            LOOKED.call_once(|| {});
            let found = cx.background_spawn(async { link::is_known().then(link::found) });
            cx.spawn(async move |this, cx| {
                if found.await.is_some_and(|found| found.is_stuck) {
                    this.update(cx, |this, cx| this.warn_computer_stuck(None, cx)).ok();
                }
            })
            .detach();
        }
        if why_not_here().is_none() && self.shows_computer_card() && card().found.is_some() {
            self.read_computer_state(cx);
        }
    }
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
#[path = "cli_computer_tests.rs"]
mod tests;
