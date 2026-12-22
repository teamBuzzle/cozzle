//! A Files tab: one folder on a server, and the uploads and downloads of this tab. The connection and the
//! copying run in `sftp_session`; `sftp_tab` opens the tab and answers `cozzle ssh ls|get|put`.

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::app::{Tip, icon, one_line, tip};
use crate::i18n::{tr, tr_args};
use crate::ipc::Reply;
use crate::media::{bytes_text, local_time};
use crate::sftp::{Entry, Error, Kind};
use crate::sftp_session::{Ask, Event, Session, Start, error_text};
use crate::sftp_transfer::{By, Clash, Progress, Report, Way, Why};
use crate::ssh_auth::Route;
use crate::theme;

const ROW: f32 = 26.;
const SIZE_W: f32 = 76.;
const DATE_W: f32 = 124.;
const BAR_W: f32 = 80.;
/// Transfers shown before their list scrolls.
const SHOWN_JOBS: usize = 6;
/// Reasons listed in the tooltip of skipped files.
const SHOWN_SKIPS: usize = 12;
/// A server that does not react to Cancel within this time is hung up on.
const CANCEL_WITHIN: Duration = Duration::from_secs(5);

/// What the window has to do.
pub enum FilesEvent {
    /// A card has to allow the sign-in. Then `connect` again.
    NeedsCard(Route, bool),
    /// Transfers started or ended, so closing the tab asks first or not.
    Busy(bool),
    /// The user has to answer in this tab, which may be out of view.
    NeedsUser(String),
}

enum State {
    /// Not connected, for this reason if there is one.
    Closed(Option<String>),
    Connecting,
    /// ssh or the server asks for a password or code.
    Asked { text: String, reply: smol::channel::Sender<zeroize::Zeroizing<String>> },
    Open,
}

enum JobState {
    Waiting,
    Running(Progress),
    Done(Report),
    Failed(Error),
}

struct Job {
    id: u64,
    way: Way,
    /// Kept for "Try Again", whose click did not choose these files.
    by: By,
    clash: Clash,
    state: JobState,
    /// The `cozzle` command that waits for it.
    reply: Option<Reply>,
    /// The way to the server that the user allowed for a command. It runs on no other connection.
    route: Option<Route>,
}

/// Makes the program that connects this tab (`sftp_session::over_ssh`).
type Dial = Box<dyn Fn() -> Start>;

pub struct FilesView {
    tab: usize,
    dial: Dial,
    state: State,
    session: Option<Session>,
    /// Reads what the session reports.
    reports: Option<Task<()>>,
    /// The folder shown first; empty for the one the server starts in.
    first: String,
    path: String,
    list: Vec<Entry>,
    is_loading: bool,
    /// Why the last folder did not open. The list still shows the one before.
    error: Option<String>,
    selected: HashSet<String>,
    /// The row the next Shift-click or arrow key starts from.
    at: Option<usize>,
    jobs: Vec<Job>,
    next_job: u64,
    /// The name of the file that is there already; the running job waits for an answer.
    clash: Option<String>,
    for_all: bool,
    /// The answer for every file until the queue is empty.
    remembered: Option<Clash>,
    /// Listings `cozzle` commands wait for until the tab is connected, each by the route its card showed.
    lists: Vec<(String, Reply, Option<Route>)>,
    leftover: Option<String>,
    /// How the connection signed in, if by a saved login.
    route: Option<Route>,
    answer: Entity<InputState>,
    scroll: UniformListScrollHandle,
    pub focus: FocusHandle,
}

impl EventEmitter<FilesEvent> for FilesView {}

impl FilesView {
    pub fn new(tab: usize, dial: Dial, first: String, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let answer = cx.new(|cx| InputState::new(window, cx).masked(true));
        cx.subscribe_in(&answer, window, |this, _, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                this.send_answer(window, cx);
            }
        })
        .detach();
        Self {
            tab,
            dial,
            state: State::Closed(None),
            session: None,
            reports: None,
            first,
            path: String::new(),
            list: Vec::new(),
            is_loading: false,
            error: None,
            selected: HashSet::new(),
            at: None,
            jobs: Vec::new(),
            next_job: 0,
            clash: None,
            for_all: false,
            remembered: None,
            lists: Vec::new(),
            leftover: None,
            route: None,
            answer,
            scroll: UniformListScrollHandle::new(),
            focus: cx.focus_handle(),
        }
    }

    /// Signs in, if the tab is not connected. Without a fresh click or an allowed card it asks for one.
    pub fn connect(&mut self, cx: &mut Context<Self>) {
        if !self.needs_sign_in() {
            return;
        }
        let (session, events) = Session::new(self.tab, (self.dial)(), self.leftover.clone());
        self.session = Some(session);
        self.state = State::Connecting;
        self.reports = Some(cx.spawn(async move |this, cx| {
            while let Ok(event) = events.recv().await {
                if this.update(cx, |this, cx| this.heard(event, cx)).is_err() {
                    return;
                }
            }
            // The thread ended without a word.
            this.update(cx, |this, cx| this.closed(None, cx)).ok();
        }));
        cx.notify();
    }

    /// Whether `connect` would start a sign-in, which needs a grant.
    pub fn needs_sign_in(&self) -> bool {
        matches!(self.state, State::Closed(_)) || self.waits_for_card()
    }

    /// Whether a command the user allowed for `route` may use this tab: it is not connected yet, or that way.
    pub fn goes(&self, route: &Route) -> bool {
        self.needs_sign_in() || self.is_connected() && self.route.as_ref() == Some(route)
    }

    fn is_connected(&self) -> bool {
        matches!(self.state, State::Open)
    }

    /// The sign-in was not allowed.
    pub fn declined(&mut self, cx: &mut Context<Self>) {
        self.closed(Some(tr("ssh.note.declined").into()), cx);
    }

    fn heard(&mut self, event: Event, cx: &mut Context<Self>) {
        match event {
            Event::Open(home, route) => {
                self.state = State::Open;
                self.route = route;
                self.leftover = None;
                let path = [&self.path, &self.first, &home].into_iter().find(|p| !p.is_empty()).cloned().unwrap_or_default();
                for (path, reply, route) in std::mem::take(&mut self.lists) {
                    if route == self.route {
                        self.list_for(path, reply, route, cx);
                    } else {
                        reply.try_send(Err(tr("ssh.note.unavailable").into())).ok();
                    }
                }
                self.open(path, cx);
                self.go_on(cx);
            }
            Event::Listed(path, list) => self.listed(path, list),
            Event::Progress(progress) => {
                if let Some(job) = self.running() {
                    job.state = JobState::Running(progress);
                }
            }
            Event::Clash(name) => {
                let name = one_line(&name, 80);
                cx.emit(FilesEvent::NeedsUser(tr_args("files.exists", &[("name", &name)])));
                self.clash = Some(name);
            }
            Event::Done(done) => self.done(done, cx),
            Event::NeedsCard(route, clicked) => {
                // The card may take a while; `connect` starts a new session then.
                self.session = None;
                cx.emit(FilesEvent::NeedsCard(route, clicked));
            }
            Event::Closed(reason, leftover) => {
                self.leftover = leftover;
                self.closed(Some(reason), cx);
            }
        }
        cx.notify();
    }

    /// A card is open: `NeedsCard` ended the session, but the tab still waits.
    pub fn waits_for_card(&self) -> bool {
        matches!(self.state, State::Connecting) && self.session.is_none()
    }

    fn closed(&mut self, reason: Option<String>, cx: &mut Context<Self>) {
        if reason.is_none() && (self.waits_for_card() || matches!(self.state, State::Closed(_))) {
            return;
        }
        let reason = reason.filter(|r| !r.is_empty()).unwrap_or_else(|| tr("remote.error.closed").into());
        self.session = None;
        self.is_loading = false;
        self.clash = None;
        if let Some(job) = self.running() {
            job.state = JobState::Failed(Error::Lost(String::new()));
        }
        for (_, reply, _) in self.lists.drain(..) {
            reply.try_send(Err(reason.clone())).ok();
        }
        // A command cannot wait for the user to connect again. The user's own transfers do.
        for job in self.jobs.iter_mut().filter(|j| j.reply.is_some()) {
            job.state = JobState::Failed(Error::Server(reason.clone()));
            if let Some(reply) = job.reply.take() {
                reply.try_send(Err(reason.clone())).ok();
            }
        }
        self.state = State::Closed(Some(reason));
        self.tell_busy(cx);
        cx.notify();
    }

    /// Asks in this tab what ssh or the server asks (`ssh_auth::Event::Question`).
    pub fn ask(&mut self, text: &str, reply: smol::channel::Sender<zeroize::Zeroizing<String>>, window: &mut Window, cx: &mut Context<Self>) {
        // Not after the user stopped connecting.
        if !matches!(self.state, State::Connecting | State::Asked { .. }) {
            return;
        }
        let text = one_line(text, 200);
        cx.emit(FilesEvent::NeedsUser(text.clone()));
        self.state = State::Asked { text, reply };
        self.answer.update(cx, |input, cx| input.set_value("", window, cx));
        cx.notify();
    }

    /// Where the keyboard goes when the tab is shown.
    pub fn focus_target(&self, cx: &App) -> FocusHandle {
        match self.state {
            State::Asked { .. } => self.answer.read(cx).focus_handle(cx),
            _ => self.focus.clone(),
        }
    }

    fn send_answer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let State::Asked { reply, .. } = &self.state else { return };
        let typed = zeroize::Zeroizing::new(self.answer.read(cx).value().to_string());
        reply.try_send(typed).ok();
        self.answer.update(cx, |input, cx| input.set_value("", window, cx));
        self.state = State::Connecting;
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Stops signing in.
    fn stop_connecting(&mut self, cx: &mut Context<Self>) {
        self.reports = None;
        self.closed(Some(tr("files.cancelled").into()), cx);
    }

    // The list

    fn open(&mut self, path: String, cx: &mut Context<Self>) {
        self.is_loading = self.session.as_ref().is_some_and(|s| s.ask(Ask::List(path)));
        cx.notify();
    }

    fn listed(&mut self, path: String, list: Result<Vec<Entry>, Error>) {
        self.is_loading = false;
        let mut list = match list {
            Ok(list) => list,
            Err(e) => return self.error = Some(error_text(&e)),
        };
        list.sort_by_cached_key(|e| (e.kind != Kind::Folder, e.name.to_lowercase(), e.name.clone()));
        self.error = None;
        if path != self.path {
            self.selected.clear();
            self.at = None;
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.selected.retain(|name| list.iter().any(|e| e.name == *name));
        self.at = self.at.filter(|at| *at < list.len());
        (self.path, self.list) = (path, list);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.open(self.path.clone(), cx);
    }

    fn go_up(&mut self, cx: &mut Context<Self>) {
        if let Some((parent, _)) = self.path.rsplit_once('/').filter(|_| self.path != "/") {
            let parent = if parent.is_empty() { "/" } else { parent };
            self.open(parent.to_owned(), cx);
        }
    }

    /// Opens a folder, or a link in case it leads to one.
    fn enter(&mut self, at: usize, cx: &mut Context<Self>) {
        if let Some(entry) = self.list.get(at).filter(|e| matches!(e.kind, Kind::Folder | Kind::Link)) {
            self.open(crate::sftp_transfer::join(&self.path, &entry.name), cx);
        }
    }

    fn select(&mut self, at: usize, modifiers: Modifiers, cx: &mut Context<Self>) {
        let Some(name) = self.list.get(at).map(|e| e.name.clone()) else { return };
        match self.at.filter(|_| modifiers.shift) {
            Some(from) => {
                let range = from.min(at)..=from.max(at);
                self.selected = self.list[range].iter().map(|e| e.name.clone()).collect();
            }
            None => {
                self.at = Some(at);
                if !modifiers.secondary(cx) {
                    self.selected = HashSet::from([name]);
                } else if !self.selected.remove(&name) {
                    self.selected.insert(name);
                }
            }
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let last = self.list.len().saturating_sub(1);
        let to = match (event.keystroke.key.as_str(), self.at) {
            ("down", None) | ("home", _) => 0,
            ("down", Some(at)) => (at + 1).min(last),
            ("up", at) => at.unwrap_or(0).saturating_sub(1),
            ("end", _) => last,
            ("enter", Some(at)) => return self.enter(at, cx),
            ("backspace", _) => return self.go_up(cx),
            _ => return,
        };
        cx.stop_propagation();
        self.select(to, Modifiers::default(), cx);
        self.scroll.scroll_to_item(to, ScrollStrategy::Center);
    }

    // Transfers

    fn running(&mut self) -> Option<&mut Job> {
        self.jobs.iter_mut().find(|j| matches!(j.state, JobState::Running(_)))
    }

    fn add(&mut self, way: Way, clash: Clash, reply: Option<Reply>, route: Option<Route>, cx: &mut Context<Self>) {
        // What ended before does not count into the new queue.
        if !self.is_busy() {
            self.jobs.retain(|j| !matches!(j.state, JobState::Done(_)));
            self.remembered = None;
        }
        self.next_job += 1;
        let by = if reply.is_some() { By::Command } else { By::User };
        self.jobs.push(Job { id: self.next_job, way, by, clash, state: JobState::Waiting, reply, route });
        self.go_on(cx);
    }

    fn is_busy(&self) -> bool {
        self.jobs.iter().any(|j| matches!(j.state, JobState::Waiting | JobState::Running(_)))
    }

    fn tell_busy(&self, cx: &mut Context<Self>) {
        cx.emit(FilesEvent::Busy(self.is_busy()));
    }

    /// Starts the next transfer.
    fn go_on(&mut self, cx: &mut Context<Self>) {
        if self.is_connected() && self.running().is_none() {
            let remembered = self.remembered;
            // Also "Try again": what a card allowed goes only where the card said.
            let other = |j: &&mut Job| matches!(j.state, JobState::Waiting) && j.by == By::Command && j.route != self.route;
            for job in self.jobs.iter_mut().filter(other) {
                let reason = tr("ssh.note.unavailable").to_owned();
                if let Some(reply) = job.reply.take() {
                    reply.try_send(Err(reason.clone())).ok();
                }
                job.state = JobState::Failed(Error::Server(reason));
            }
            let next = self.jobs.iter_mut().find(|j| matches!(j.state, JobState::Waiting));
            if let (Some(job), Some(session)) = (next, &self.session) {
                let clash = if job.clash == Clash::Ask { remembered.unwrap_or(Clash::Ask) } else { job.clash };
                if session.ask(Ask::Copy(job.way.clone(), job.by, clash)) {
                    job.state = JobState::Running(Progress::default());
                }
            }
        }
        self.tell_busy(cx);
        cx.notify();
    }

    fn done(&mut self, done: Result<Report, Error>, cx: &mut Context<Self>) {
        self.clash = None;
        let shown = self.path.clone();
        let Some(job) = self.running() else { return };
        let is_here = matches!(&job.way, Way::Up { to, .. } if *to == shown);
        if let Some(reply) = job.reply.take() {
            reply.try_send(answer_json(&job.way, &done)).ok();
        }
        job.state = match done {
            Ok(report) => JobState::Done(report),
            Err(e) => JobState::Failed(e),
        };
        if is_here && !matches!(job.state, JobState::Failed(Error::Lost(_))) {
            self.refresh(cx);
        }
        self.go_on(cx);
    }

    fn resolve_clash(&mut self, clash: Clash, cx: &mut Context<Self>) {
        self.clash = None;
        if self.for_all {
            self.remembered = Some(clash);
        }
        if let Some(session) = &self.session {
            session.ask(Ask::Clash(clash, self.for_all));
        }
        self.for_all = false;
        cx.notify();
    }

    fn cancel(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(at) = self.jobs.iter().position(|j| j.id == id) else { return };
        if !matches!(self.jobs[at].state, JobState::Running(_)) {
            if let Some(reply) = self.jobs.remove(at).reply {
                reply.try_send(Err(tr("files.cancelled").into())).ok();
            }
            self.tell_busy(cx);
            return cx.notify();
        }
        self.clash = None;
        if let Some(session) = &self.session {
            session.ask(Ask::Cancel);
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(CANCEL_WITHIN).await;
            this.update(cx, |this, _| {
                let still = this.running().is_some_and(|j| j.id == id);
                if let Some(session) = this.session.as_ref().filter(|_| still) {
                    session.kill();
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn cancel_all(&mut self, cx: &mut Context<Self>) {
        let waiting: Vec<u64> = self.jobs.iter().filter(|j| matches!(j.state, JobState::Waiting)).map(|j| j.id).collect();
        waiting.into_iter().for_each(|id| self.cancel(id, cx));
        if let Some(id) = self.running().map(|j| j.id) {
            self.cancel(id, cx);
        }
    }

    fn clear_ended(&mut self, cx: &mut Context<Self>) {
        self.jobs.retain(|j| matches!(j.state, JobState::Waiting | JobState::Running(_)));
        cx.notify();
    }

    fn retry(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(job) = self.jobs.iter_mut().find(|j| j.id == id) {
            job.state = JobState::Waiting;
        }
        self.reconnect(cx);
        self.go_on(cx);
    }

    /// The user's click: the sign-in needs no card.
    fn reconnect(&mut self, cx: &mut Context<Self>) {
        if matches!(self.state, State::Closed(_)) {
            crate::ssh_auth::clicked(self.tab, None);
            self.connect(cx);
        }
    }

    fn upload(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if !self.is_connected() || self.path.is_empty() {
            return;
        }
        for path in paths {
            let way = Way::Up { from: path.clone(), to: self.path.clone() };
            self.add(way, Clash::Ask, None, None, cx);
        }
    }

    fn pick_upload(&mut self, cx: &mut Context<Self>) {
        // Only macOS has one dialog for both. Folders can be dropped on every system.
        let options = PathPromptOptions {
            files: true,
            directories: cfg!(target_os = "macos"),
            multiple: true,
            prompt: Some(tr("files.upload").into()),
        };
        let picked = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                this.update(cx, |this, cx| this.upload(&paths, cx)).ok();
            }
        })
        .detach();
    }

    /// Downloads what is selected into `to`.
    fn download(&mut self, to: &Path, cx: &mut Context<Self>) {
        let names: Vec<String> = self.list.iter().filter(|e| self.selected.contains(&e.name)).map(|e| e.name.clone()).collect();
        for name in names {
            let way = Way::Down { dir: self.path.clone(), name, to: to.to_path_buf() };
            self.add(way, Clash::Ask, None, None, cx);
        }
    }

    fn download_here(&mut self, cx: &mut Context<Self>) {
        match downloads() {
            Some(folder) => self.download(&folder, cx),
            None => self.pick_download(cx),
        }
    }

    fn pick_download(&mut self, cx: &mut Context<Self>) {
        let options = PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(tr("files.download").into()) };
        let picked = cx.prompt_for_paths(options);
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(folder) = paths.first()
            {
                this.update(cx, |this, cx| this.download(folder, cx)).ok();
            }
        })
        .detach();
    }

    // For `cozzle` commands. The user allowed each on a card that showed it.

    /// Copies `way` in the queue and answers when it is done.
    pub fn copy_for(&mut self, way: Way, clash: Clash, reply: Reply, route: Option<Route>, cx: &mut Context<Self>) {
        self.add(way, clash, Some(reply), route, cx);
    }

    /// Lists `path` without showing it.
    pub fn list_for(&mut self, path: String, reply: Reply, route: Option<Route>, cx: &mut Context<Self>) {
        match self.session.as_ref().filter(|_| self.is_connected()) {
            Some(session) => _ = session.ask(Ask::ListFor(path, reply)),
            None => self.lists.push((path, reply, route)),
        }
        cx.notify();
    }

    // Drawing

    fn render_bar(&self, cx: &Context<Self>) -> Div {
        let has_selection = !self.selected.is_empty() && self.is_connected();
        let round = |id: &'static str, name: &'static str, label: &'static str, is_on: bool| {
            div()
                .id(id)
                .size(px(28.))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded(px(theme::RADIUS_CONTROL))
                .tooltip(tip(label))
                .child(icon(name, 16., if is_on { theme::text_secondary() } else { theme::text_muted() }))
                .when(is_on, |d| d.cursor_pointer().hover(|s| s.bg(theme::row_hover())))
        };
        let is_on = self.is_connected();
        let can_go_up = is_on && self.path != "/" && !self.path.is_empty();
        div()
            .flex()
            .flex_wrap()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(8.))
            .child(
                round("files-up", "arrow-up", tr("files.up"), can_go_up)
                    .when(can_go_up, |d| d.on_click(cx.listener(|this, _, _, cx| this.go_up(cx)))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(96.))
                    .truncate()
                    .text_size(px(theme::TEXT))
                    .child(one_line(&self.path, 1000)),
            )
            .child(
                round("files-refresh", "refresh-cw", tr("files.refresh"), is_on)
                    .when(is_on, |d| d.on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))),
            )
            .child(
                button("files-upload", tr("files.upload_dots"), is_on)
                    .when(is_on, |d| d.on_click(cx.listener(|this, _, _, cx| this.pick_upload(cx)))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .child(
                        button("files-download", tr("files.download"), has_selection)
                            .when(has_selection, |d| d.on_click(cx.listener(|this, _, _, cx| this.download_here(cx)))),
                    )
                    .child(
                        button("files-download-to", "", has_selection)
                            .px(px(4.))
                            .child(icon("folder-down", 14., theme::text_secondary()))
                            .tooltip(tip(tr("files.download_to")))
                            .when(has_selection, |d| d.on_click(cx.listener(|this, _, _, cx| this.pick_download(cx)))),
                    ),
            )
    }

    fn render_rows(&self, range: Range<usize>, cx: &Context<Self>) -> Vec<AnyElement> {
        range.filter_map(|at| Some((at, self.list.get(at)?))).map(|(at, entry)| self.render_row(at, entry, cx)).collect()
    }

    fn render_row(&self, at: usize, entry: &Entry, cx: &Context<Self>) -> AnyElement {
        let is_selected = self.selected.contains(&entry.name);
        let (picture, color) = match entry.kind {
            Kind::Folder => ("folder", theme::accent()),
            Kind::Link => ("file-symlink", theme::text_secondary()),
            Kind::File | Kind::Special => ("file", theme::text_secondary()),
        };
        let size = entry.attrs.size.filter(|_| entry.kind == Kind::File).map(bytes_text).unwrap_or_default();
        let time = entry.attrs.mtime.and_then(|t| local_time(SystemTime::UNIX_EPOCH + Duration::from_secs(t.into())));
        let cell = |width: f32, text: String| {
            div().flex_none().w(px(width)).truncate().text_color(theme::text_muted()).child(text)
        };
        div()
            .id(("files-row", at))
            .w_full()
            .h(px(ROW))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(theme::TEXT_SMALL))
            .when(is_selected, |d| d.bg(theme::selection()))
            .when(!is_selected, |d| d.hover(|s| s.bg(theme::row_hover())))
            .child(icon(picture, 14., color))
            .child(div().flex_1().min_w(px(0.)).truncate().child(one_line(&entry.name, 300)))
            .child(cell(SIZE_W, size).text_right())
            .child(cell(DATE_W, time.unwrap_or_default()))
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                this.focus.focus(window, cx);
                if event.click_count() >= 2 {
                    return this.enter(at, cx);
                }
                this.select(at, event.modifiers(), cx);
            }))
            .into_any_element()
    }

    fn render_list(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.path.is_empty() {
            let retry = button("files-retry", tr("remote.retry"), true)
                .on_click(cx.listener(|this, _, _, cx| this.open(".".into(), cx)));
            return match &self.error {
                Some(error) => middle(error.clone()).child(retry).into_any_element(),
                None => middle(tr("remote.loading").into()).into_any_element(),
            };
        }
        if self.list.is_empty() {
            let text = if self.is_loading { "remote.loading" } else { "files.empty" };
            return middle(tr(text).into()).into_any_element();
        }
        let head = |width: Option<f32>, text: &'static str| {
            div().truncate().child(tr(text)).map(|d| match width {
                Some(width) => d.flex_none().w(px(width)),
                None => d.flex_1().min_w(px(0.)),
            })
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .px(px(12.))
                    .pb(px(4.))
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_muted())
                    .child(head(None, "files.column.name").pl(px(22.)))
                    .child(head(Some(SIZE_W), "files.column.size").text_right())
                    .child(head(Some(DATE_W), "files.column.modified")),
            )
            .child(
                uniform_list(
                    "files-list",
                    self.list.len(),
                    cx.processor(|this: &mut Self, range: Range<usize>, _, cx| this.render_rows(range, cx)),
                )
                .track_scroll(&self.scroll)
                .flex_1()
                .min_h(px(0.)),
            )
            .into_any_element()
    }

    /// What stands in the place of the list while the tab is not connected.
    fn render_state(&self, cx: &Context<Self>) -> Option<Div> {
        let connect = |label: &'static str| {
            button("files-connect", tr(label), true)
                .bg(theme::accent())
                .on_click(cx.listener(|this, _, _, cx| this.reconnect(cx)))
        };
        let cancel = button("files-stop", tr("common.cancel"), true)
            .on_click(cx.listener(|this, _, _, cx| this.stop_connecting(cx)));
        Some(match &self.state {
            State::Open => return None,
            State::Closed(None) => middle(tr("files.not_connected").into()).child(connect("ssh.connect")),
            State::Closed(Some(reason)) => middle(reason.clone()).child(connect("files.reconnect")),
            State::Connecting if self.waits_for_card() => middle(tr("ssh.note.asking").into()),
            State::Connecting => middle(tr("files.connecting").into()).child(cancel),
            State::Asked { text, .. } => middle(tr("files.asks").into())
                .child(div().max_w(px(420.)).text_color(theme::text()).child(text.clone()))
                .child(div().w(px(260.)).child(Input::new(&self.answer).mask_toggle()))
                .child(
                    div().flex().gap(px(8.)).child(cancel).child(
                        button("files-answer", tr("files.continue"), true)
                            .bg(theme::accent())
                            .on_click(cx.listener(|this, _, window, cx| this.send_answer(window, cx))),
                    ),
                ),
        })
    }

    fn render_clash(&self, name: &str, cx: &Context<Self>) -> Div {
        let choice = |id: &'static str, label: &'static str, clash: Clash| {
            button(id, tr(label), true).on_click(cx.listener(move |this, _, _, cx| this.resolve_clash(clash, cx)))
        };
        let check = if self.for_all { "square-check" } else { "square" };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(4.))
            .text_size(px(theme::TEXT_SMALL))
            .child(div().flex_1().min_w(px(160.)).truncate().child(tr_args("files.exists", &[("name", &name)])))
            .child(choice("files-replace", "files.replace", Clash::Replace))
            .child(choice("files-both", "files.keep_both", Clash::KeepBoth))
            .child(choice("files-skip", "files.skip", Clash::Skip))
            .child(
                div()
                    .id("files-for-all")
                    .h(px(theme::CONTROL_H))
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .cursor_pointer()
                    .child(icon(check, 14., if self.for_all { theme::accent() } else { theme::text_secondary() }))
                    .child(tr("files.for_all"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.for_all = !this.for_all;
                        cx.notify();
                    })),
            )
    }

    fn render_jobs(&self, cx: &mut Context<Self>) -> Option<Div> {
        if self.jobs.is_empty() {
            return None;
        }
        let ended = self.jobs.iter().filter(|j| !matches!(j.state, JobState::Waiting | JobState::Running(_))).count();
        let is_busy = self.is_busy();
        let all = match is_busy {
            true => button("files-cancel-all", tr("files.cancel_all"), true)
                .on_click(cx.listener(|this, _, _, cx| this.cancel_all(cx))),
            false => button("files-clear", tr("files.clear"), true)
                .on_click(cx.listener(|this, _, _, cx| this.clear_ended(cx))),
        };
        let count = tr_args("files.count", &[("done", &ended), ("all", &self.jobs.len())]);
        let rows = cx.processor(|this: &mut Self, range: Range<usize>, _, cx| {
            range.filter_map(|at| this.jobs.get(at)).map(|job| this.render_job(job, cx)).collect::<Vec<_>>()
        });
        let height = theme::ROW_H * self.jobs.len().min(SHOWN_JOBS) as f32;
        let area = div()
            .flex()
            .flex_col()
            .flex_none()
            .py(px(8.))
            .bg(theme::sidebar())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(12.))
                    .text_size(px(theme::TEXT_SMALL))
                    .child(tr("files.transfers"))
                    .child(div().flex_1().text_color(theme::text_muted()).child(count))
                    .child(all),
            )
            .children(self.clash.as_ref().map(|name| self.render_clash(name, cx)))
            .child(uniform_list("files-jobs", self.jobs.len(), rows).h(px(height)));
        Some(area)
    }

    fn render_job(&self, job: &Job, cx: &Context<Self>) -> AnyElement {
        let id = job.id;
        let small = |text: String, color: Rgba| div().flex_none().text_color(color).child(text);
        let (status, can_cancel, can_retry) = match &job.state {
            JobState::Waiting => (small(tr("files.waiting").into(), theme::text_muted()).into_any_element(), true, false),
            JobState::Running(p) => {
                let part = if p.total == 0 { 0. } else { (p.bytes as f32 / p.total as f32).min(1.) };
                let bytes = tr_args("files.of", &[("done", &bytes_text(p.bytes)), ("all", &bytes_text(p.total.max(p.bytes)))]);
                let bar = div()
                    .flex_none()
                    .w(px(BAR_W))
                    .h(px(4.))
                    .rounded_full()
                    .bg(theme::control_off())
                    .child(div().h_full().rounded_full().bg(theme::accent()).w(relative(part)));
                let row = div().flex().flex_none().items_center().gap(px(8.)).child(bar);
                (row.child(small(bytes, theme::text_muted())).into_any_element(), true, false)
            }
            JobState::Done(report) if report.skipped.is_empty() => {
                (small(tr("common.done").into(), theme::text_muted()).into_any_element(), false, false)
            }
            JobState::Done(report) => {
                let tip: SharedString = skipped_text(report).into();
                let text = tr_args("files.skipped", &[("n", &report.skipped.len())]);
                let row = small(text, theme::modified()).id(("files-skipped", id as usize));
                (row.tooltip(move |_, cx| cx.new(|_| Tip(tip.clone())).into()).into_any_element(), false, false)
            }
            JobState::Failed(Error::Cancelled) => {
                (small(tr("files.cancelled").into(), theme::text_muted()).into_any_element(), false, true)
            }
            JobState::Failed(e) => {
                let text = div().min_w(px(0.)).truncate().text_color(theme::deleted()).child(error_text(e));
                (text.into_any_element(), false, true)
            }
        };
        let picture = if matches!(job.way, Way::Down { .. }) { "arrow-down" } else { "arrow-up" };
        div()
            .h(px(theme::ROW_H))
            .px(px(12.))
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(theme::TEXT_SMALL))
            .child(icon(picture, 14., theme::text_secondary()))
            .child(div().flex_1().min_w(px(48.)).truncate().child(one_line(&job.way.name(), 200)))
            .child(status)
            .when(can_cancel, |d| {
                let cancel = button(("files-cancel", id as usize), tr("common.cancel"), true);
                d.child(cancel.on_click(cx.listener(move |this, _, _, cx| this.cancel(id, cx))))
            })
            .when(can_retry, |d| {
                let retry = button(("files-again", id as usize), tr("files.try_again"), true);
                d.child(retry.on_click(cx.listener(move |this, _, _, cx| this.retry(id, cx))))
            })
            .into_any_element()
    }

    /// What the tab shows, for tests of the whole app (`COZZLE_TEST_INPUT` `dump-graph`).
    #[cfg_attr(not(debug_assertions), allow(dead_code))]
    pub fn debug_json(&self) -> Value {
        let state = match &self.state {
            State::Closed(reason) => json!({ "closed": reason }),
            State::Connecting => json!("connecting"),
            State::Asked { text, .. } => json!({ "asked": text }),
            State::Open => json!("open"),
        };
        let job = |j: &Job| {
            let state = match &j.state {
                JobState::Waiting => "waiting".to_owned(),
                JobState::Running(_) => "running".to_owned(),
                JobState::Done(report) => format!("done, {} skipped", report.skipped.len()),
                JobState::Failed(e) => error_text(e),
            };
            json!({ "name": j.way.name(), "state": state })
        };
        json!({
            "state": state,
            "path": self.path,
            "names": self.list.iter().map(|e| &e.name).collect::<Vec<_>>(),
            "selected": self.selected.len(),
            "error": self.error,
            "clash": self.clash,
            "jobs": self.jobs.iter().map(job).collect::<Vec<_>>(),
        })
    }
}

/// The user's Downloads folder, if it is where every system has it by default.
fn downloads() -> Option<PathBuf> {
    Some(crate::sessions::home_dir()?.join("Downloads")).filter(|d| d.is_dir())
}

fn button(id: impl Into<ElementId>, label: &'static str, is_on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(theme::CONTROL_H))
        .px(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(theme::RADIUS_CONTROL))
        .bg(theme::control())
        .text_size(px(theme::TEXT_SMALL))
        .text_color(if is_on { theme::text() } else { theme::text_muted() })
        .when(is_on, |d| d.cursor_pointer().hover(|s| s.bg(theme::control_hover())))
        .when(!label.is_empty(), |d| d.child(label))
}

/// A message in the middle of the tab. Buttons go below it.
fn middle(text: String) -> Div {
    div()
        .size_full()
        .px(px(16.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .text_size(px(theme::TEXT))
        .text_color(theme::text_muted())
        .child(div().max_w(px(420.)).text_center().child(text))
}

fn why_text(why: &Why) -> String {
    let key = match why {
        Why::Name => "files.skip.name",
        Why::Link => "files.skip.link",
        Why::Special => "files.skip.special",
        Why::Exists => "files.skip.exists",
        Why::Deep => "files.skip.deep",
        Why::Failed(error) => return error_text(error),
    };
    tr(key).to_owned()
}

fn skipped_text(report: &Report) -> String {
    let line = |(name, why): &(String, Why)| format!("{}: {}", one_line(name, 80), why_text(why));
    let mut lines: Vec<String> = report.skipped.iter().take(SHOWN_SKIPS).map(line).collect();
    if report.skipped.len() > SHOWN_SKIPS {
        lines.push("…".into());
    }
    lines.join("\n")
}

/// What `cozzle ssh get|put` answers.
fn answer_json(way: &Way, done: &Result<Report, Error>) -> Result<Value, String> {
    /// Names listed in an answer at most.
    const MAX_LISTED: usize = 200;
    let report = match done {
        Ok(report) => report,
        Err(Error::Exists(name)) => return Err(format!("{name} is already there; nothing was copied. Use --replace or --keep-both")),
        // Only the server answers "not found"; a local error comes as `Error::Local`.
        Err(Error::NotFound) => {
            return Err(match way {
                Way::Down { dir, name, .. } => format!("remote {} does not exist", crate::sftp_transfer::join(dir, name)),
                Way::Up { to, .. } => format!("remote folder {to} does not exist"),
            });
        }
        Err(e) => return Err(error_text(e)),
    };
    // Only what the user chose was left out, so nothing was copied.
    if report.files == 0 && report.name.is_empty()
        && let Some((name, why)) = report.skipped.first()
    {
        return Err(format!("{} was not copied: {}", one_line(name, 200), why_text(why)));
    }
    let path = match way {
        Way::Down { to, .. } => to.join(&report.name).display().to_string(),
        Way::Up { to, .. } => crate::sftp_transfer::join(to, &report.name),
    };
    let skip = |(name, why): &(String, Why)| json!({ "name": name, "why": why_text(why) });
    Ok(json!({
        "path": path,
        "files": report.files,
        "bytes": report.bytes,
        "skipped": report.skipped.iter().take(MAX_LISTED).map(skip).collect::<Vec<_>>(),
        "skipped_count": report.skipped.len(),
    }))
}

impl Render for FilesView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_on = self.is_connected();
        let body = match self.render_state(cx) {
            Some(state) => state.into_any_element(),
            None => self.render_list(cx),
        };
        let jobs = self.render_jobs(cx);
        let error = self.error.clone().filter(|_| is_on && !self.path.is_empty());
        div()
            .track_focus(&self.focus)
            .key_context("FilesView")
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if this.is_connected() {
                    this.key(event, cx);
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::background())
            .text_color(theme::text())
            .child(self.render_bar(cx))
            .children(error.map(|error| {
                div()
                    .flex_none()
                    .px(px(12.))
                    .pb(px(8.))
                    .text_size(px(theme::TEXT_SMALL))
                    .text_color(theme::deleted())
                    .child(error)
            }))
            .child(
                div()
                    .id("files-drop")
                    .flex_1()
                    .min_h(px(0.))
                    .border_2()
                    .border_color(theme::background())
                    .when(is_on, |d| {
                        d.drag_over::<ExternalPaths>(|style, _, _, _| style.border_color(theme::accent()))
                            .on_drop(cx.listener(|this, files: &ExternalPaths, _, cx| this.upload(files.paths(), cx)))
                    })
                    .child(body),
            )
            .children(jobs)
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use core::prelude::v1::test;
    use crate::app::test_ui;
    use crate::sftp::test_server;
    use crate::ssh_auth::Files;

    struct Tab {
        dir: PathBuf,
        window: AnyWindowHandle,
        view: Entity<FilesView>,
    }

    impl Drop for Tab {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    impl Tab {
        /// A Files tab on the system's own `sftp-server`, in the folder `there`.
        fn open(name: &str, cx: &mut TestAppContext) -> Option<Self> {
            let program = test_server::program()?;
            let dir = std::env::temp_dir().join(format!("cozzle-files-view-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            for folder in ["here", "there/Sub", "there/a"] {
                std::fs::create_dir_all(dir.join(folder)).unwrap();
            }
            let dir = dir.canonicalize().unwrap();
            std::fs::write(dir.join("there/B.txt"), "old").unwrap();
            std::fs::write(dir.join("there/c.txt"), "c").unwrap();
            std::fs::write(dir.join("here/B.txt"), "new").unwrap();
            cx.executor().allow_parking();
            let first = dir.join("there").to_str().unwrap().to_owned();
            let dial = move || -> Start { Box::new(move || Files::Go(crate::background::command(program).into(), None)) };
            let (window, view) = test_ui::open(cx, move |window, cx| FilesView::new(crate::sftp_session::test_tab(), Box::new(dial), first, window, cx));
            let tab = Self { dir, window, view };
            tab.act(cx, |v, _, cx| v.connect(cx));
            tab.wait(cx, |v| !v.list.is_empty());
            Some(tab)
        }

        fn act(&self, cx: &mut TestAppContext, f: impl FnOnce(&mut FilesView, &mut Window, &mut Context<FilesView>)) {
            test_ui::act(cx, self.window, &self.view, f);
        }

        fn wait(&self, cx: &mut TestAppContext, done: impl Fn(&FilesView) -> bool) {
            test_ui::wait_until(cx, self.window, |cx| cx.read(|cx| done(self.view.read(cx))));
        }

        fn names(&self, cx: &mut TestAppContext) -> Vec<String> {
            cx.read(|cx| self.view.read(cx).list.iter().map(|e| e.name.clone()).collect())
        }

        fn text(&self, path: &str) -> String {
            std::fs::read_to_string(self.dir.join(path)).unwrap_or_default()
        }

        fn key(&self, cx: &mut TestAppContext, key: &str) {
            cx.simulate_keystrokes(self.window, key);
            test_ui::settle(cx, self.window);
        }
    }

    fn all_ended(view: &FilesView) -> bool {
        !view.jobs.is_empty() && !view.is_busy() && !view.is_loading
    }

    #[gpui_kit::test]
    fn the_keyboard_walks_through_folders(cx: &mut TestAppContext) {
        let Some(tab) = Tab::open("keys", cx) else { return };
        assert_eq!(tab.names(cx), ["a", "Sub", "B.txt", "c.txt"], "folders first");
        tab.act(cx, |v, window, cx| v.focus.focus(window, cx));
        tab.key(cx, "down");
        tab.key(cx, "enter");
        tab.wait(cx, |v| v.path.ends_with("/a"));
        assert!(tab.names(cx).is_empty() && cx.read(|cx| tab.view.read(cx).selected.is_empty()));
        tab.key(cx, "backspace");
        tab.wait(cx, |v| v.path.ends_with("/there"));
        tab.key(cx, "end");
        tab.key(cx, "enter");
        assert!(cx.read(|cx| !tab.view.read(cx).is_loading), "a file does not open");
        // A folder that went away keeps the list and says why.
        std::fs::remove_dir(tab.dir.join("there/Sub")).unwrap();
        tab.act(cx, |v, _, cx| v.enter(1, cx));
        tab.wait(cx, |v| v.error.is_some());
        assert_eq!(tab.names(cx).len(), 4);
        tab.act(cx, |v, _, cx| v.refresh(cx));
        tab.wait(cx, |v| v.error.is_none() && v.list.len() == 3);
    }

    #[gpui_kit::test]
    fn an_upload_asks_before_it_replaces_and_for_all_lasts_for_the_queue(cx: &mut TestAppContext) {
        let Some(tab) = Tab::open("upload", cx) else { return };
        std::fs::write(tab.dir.join("here/c.txt"), "new").unwrap();
        let files = [tab.dir.join("here/B.txt"), tab.dir.join("here/c.txt")];
        tab.act(cx, |v, _, cx| v.upload(&files, cx));
        tab.wait(cx, |v| v.clash.is_some());
        assert_eq!(tab.text("there/B.txt"), "old");
        tab.act(cx, |v, _, cx| {
            v.for_all = true;
            v.resolve_clash(Clash::Replace, cx);
        });
        tab.wait(cx, all_ended);
        assert_eq!((tab.text("there/B.txt"), tab.text("there/c.txt")), ("new".into(), "new".into()));
        // The next queue asks again.
        tab.act(cx, |v, _, cx| v.upload(&files[..1], cx));
        tab.wait(cx, |v| v.clash.is_some());
        tab.act(cx, |v, _, cx| v.resolve_clash(Clash::KeepBoth, cx));
        tab.wait(cx, |v| all_ended(v) && v.list.len() == 5);
        tab.act(cx, |v, _, cx| v.clear_ended(cx));
        assert!(cx.read(|cx| tab.view.read(cx).jobs.is_empty()));
    }

    #[gpui_kit::test]
    fn downloads_what_is_selected(cx: &mut TestAppContext) {
        let Some(tab) = Tab::open("download", cx) else { return };
        let to = tab.dir.join("here/in");
        std::fs::create_dir(&to).unwrap();
        tab.act(cx, |v, _, cx| {
            v.select(1, Modifiers::default(), cx);
            v.select(3, Modifiers { shift: true, ..Default::default() }, cx);
            v.download(&to, cx);
        });
        tab.wait(cx, all_ended);
        let mut names: Vec<_> = std::fs::read_dir(&to).unwrap().flatten().map(|e| e.file_name()).collect();
        names.sort();
        assert_eq!(names, ["B.txt", "Sub", "c.txt"]);
    }

    #[gpui_kit::test]
    fn cancel_stops_the_copy_and_the_rest_waits_for_nothing(cx: &mut TestAppContext) {
        let Some(tab) = Tab::open("cancel", cx) else { return };
        let big = tab.dir.join("here/big");
        std::fs::File::create(&big).unwrap().set_len(1 << 40).unwrap();
        tab.act(cx, |v, _, cx| v.upload(&[big.clone(), big.clone()], cx));
        tab.wait(cx, |v| matches!(v.jobs[0].state, JobState::Running(p) if p.bytes > 0));
        tab.act(cx, |v, _, cx| v.cancel_all(cx));
        tab.wait(cx, all_ended);
        cx.read(|cx| {
            let jobs = &tab.view.read(cx).jobs;
            assert!(jobs.len() == 1 && matches!(jobs[0].state, JobState::Failed(Error::Cancelled)));
        });
        assert_eq!(std::fs::read_dir(tab.dir.join("there")).unwrap().count(), 4, "nothing is left behind");
    }

    #[gpui_kit::test]
    fn a_lost_connection_fails_the_copy_and_try_again_connects(cx: &mut TestAppContext) {
        let Some(tab) = Tab::open("lost", cx) else { return };
        let big = tab.dir.join("here/big");
        std::fs::File::create(&big).unwrap().set_len(1 << 40).unwrap();
        tab.act(cx, |v, _, cx| v.upload(&[big.clone(), tab.dir.join("here/B.txt")], cx));
        tab.wait(cx, |v| matches!(v.jobs[0].state, JobState::Running(p) if p.bytes > 0));
        tab.act(cx, |v, _, _| v.session.as_ref().unwrap().kill());
        tab.wait(cx, |v| v.needs_sign_in());
        assert_eq!(std::fs::read_dir(tab.dir.join("there")).unwrap().count(), 5);
        std::fs::write(&big, "small").unwrap();
        let id = cx.read(|cx| tab.view.read(cx).jobs[0].id);
        tab.act(cx, |v, _, cx| v.retry(id, cx));
        tab.wait(cx, |v| v.clash.is_some());
        tab.act(cx, |v, _, cx| v.resolve_clash(Clash::Skip, cx));
        tab.wait(cx, all_ended);
        assert_eq!((tab.text("there/big"), tab.text("there/B.txt")), ("small".into(), "old".into()));
        assert_eq!(std::fs::read_dir(tab.dir.join("there")).unwrap().count(), 5, "the unfinished file is gone");
    }

    #[gpui_kit::test]
    fn a_command_gets_an_answer_and_never_replaces_unasked(cx: &mut TestAppContext) {
        let Some(tab) = Tab::open("command", cx) else { return };
        let there = tab.dir.join("there").to_str().unwrap().to_owned();
        let up = |name: &str| Way::Up { from: tab.dir.join("here").join(name), to: there.clone() };
        let ask = |cx: &mut TestAppContext, way: Way, clash: Clash| {
            let (reply, answer) = smol::channel::bounded(1);
            tab.act(cx, |v, _, cx| v.copy_for(way, clash, reply, None, cx));
            tab.wait(cx, all_ended);
            answer.try_recv().unwrap()
        };
        assert!(ask(cx, up("B.txt"), Clash::Fail).unwrap_err().contains("--replace"));
        assert_eq!(tab.text("there/B.txt"), "old");
        assert!(ask(cx, up("none"), Clash::Fail).is_err());
        let gone = Way::Down { dir: there.clone(), name: "none".into(), to: tab.dir.join("here") };
        let error = ask(cx, gone, Clash::Fail).unwrap_err();
        assert!(error.starts_with("remote ") && error.contains(&format!("{there}/none")), "{error}");
        let done = ask(cx, up("B.txt"), Clash::Replace).unwrap();
        assert_eq!((done["files"].as_u64(), done["bytes"].as_u64()), (Some(1), Some(3)));
        assert_eq!(done["path"].as_str(), Some(format!("{there}/B.txt").as_str()));
        // "Try again" of what a card allowed for one way to the server does not run on another.
        tab.act(cx, |v, _, cx| {
            let id = v.jobs.last().unwrap().id;
            v.jobs.last_mut().unwrap().route = Some(crate::ssh_auth::test_route(Default::default(), ""));
            v.session.as_ref().unwrap().kill();
            v.closed(None, cx);
            v.retry(id, cx);
        });
        std::fs::write(tab.dir.join("there/B.txt"), "old").unwrap();
        for _ in 0..2 {
            tab.wait(cx, |v| v.is_connected() && all_ended(v));
            let failed = cx.read(|cx| matches!(tab.view.read(cx).jobs.last().unwrap().state, JobState::Failed(_)));
            assert!(failed && tab.text("there/B.txt") == "old");
            // Once more, now that the tab is connected.
            tab.act(cx, |v, _, cx| v.retry(v.jobs.last().unwrap().id, cx));
        }
        // One that waits for a connection that does not come back is told.
        tab.act(cx, |v, _, _| v.session.as_ref().unwrap().kill());
        tab.wait(cx, |v| v.needs_sign_in());
        let (reply, answer) = smol::channel::bounded(1);
        tab.act(cx, |v, _, cx| {
            v.list_for(".".into(), reply, None, cx);
            v.declined(cx);
        });
        assert_eq!(answer.try_recv().unwrap().unwrap_err(), tr("ssh.note.declined"));
    }

    #[test]
    fn a_missing_remote_path_is_named_as_remote() {
        let down = Way::Down { dir: "/srv".into(), name: "a.log".into(), to: "/w".into() };
        let error = answer_json(&down, &Err(Error::NotFound)).unwrap_err();
        assert_eq!(error, "remote /srv/a.log does not exist");
        let up = Way::Up { from: "/w/a".into(), to: "/srv/none".into() };
        let error = answer_json(&up, &Err(Error::NotFound)).unwrap_err();
        assert_eq!(error, "remote folder /srv/none does not exist");
    }

    #[gpui_kit::test]
    fn the_window_asks_what_the_sign_in_asks(cx: &mut TestAppContext) {
        let Some(tab) = Tab::open("asks", cx) else { return };
        let (reply, answer) = smol::channel::bounded(1);
        let ask = |v: &mut FilesView, text: &str, window: &mut Window, cx: &mut Context<FilesView>| {
            v.ask(text, reply.clone(), window, cx);
        };
        tab.act(cx, |v, window, cx| ask(v, "late", window, cx));
        assert!(cx.read(|cx| tab.view.read(cx).is_connected()), "only while it connects");
        tab.act(cx, |v, window, cx| {
            v.state = State::Connecting;
            ask(v, "(me@box) Code:\n\u{202e}", window, cx);
            let focus = v.focus_target(cx);
            focus.focus(window, cx);
        });
        assert!(cx.read(|cx| matches!(&tab.view.read(cx).state, State::Asked { text, .. } if !text.contains('\n'))));
        for key in ["1", "2", "enter"] {
            tab.key(cx, key);
        }
        assert_eq!(answer.try_recv().unwrap().as_str(), "12");
        assert!(cx.read(|cx| tab.view.read(cx).answer.read(cx).value().is_empty()));
        // Cancel ends the attempt.
        tab.act(cx, |v, _, cx| v.stop_connecting(cx));
        assert!(cx.read(|cx| tab.view.read(cx).needs_sign_in()));
    }
}
