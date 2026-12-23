//! The Debug panel, its run controls and the breakpoint and paused-line marks in the editor.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui_kit::component::input::{EditorState, Input, InputEvent, InputState, RopeExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::approval::{Approval, Decision};
use super::asks::DEBUG_EVAL_KEY;
use super::commands::{Answer, Args};
use super::{CozzleApp, Panel, ROW_HEIGHT, icon, section_label, tip};
use crate::dap::breakpoints::Breakpoints;
use crate::dap::config::{self, Launch};
use crate::dap::session::{Control, Output, Phase, Session};
use crate::goto::Place;
use crate::i18n::{tr, tr_args};
use crate::theme;

/// A configuration waiting for the user's first approval.
struct Pending {
    root: PathBuf,
    launch: Launch,
    command: Vec<String>,
}

pub(super) struct DebugUi {
    pub(super) breakpoints: Arc<Mutex<Breakpoints>>,
    pub(super) session: Option<Arc<Session>>,
    /// The last approved start, for Restart.
    last: Option<(PathBuf, Launch, Vec<String>)>,
    pending: Option<Pending>,
    /// Looks for the adapter of the next start. Stop and Restart drop it.
    finding: Option<Task<()>>,
    /// Why the last start did not happen (no configuration, no adapter).
    pub(super) notice: Option<String>,
    configs: Vec<Launch>,
    picked: usize,
    pub(super) watches: Vec<String>,
    expanded: HashSet<i64>,
    /// The breakpoint whose condition the condition field edits.
    selected: Option<(PathBuf, u32)>,
    shown_stop: u64,
    console: Entity<InputState>,
    watch: Entity<InputState>,
    condition: Entity<InputState>,
    wake: smol::channel::Sender<()>,
    /// Agent tabs the user let evaluate expressions.
    pub(super) eval_grants: HashSet<usize>,
    /// Debug builds: where Run was drawn, so a test can press it.
    run_probe: std::rc::Rc<std::cell::Cell<Option<Bounds<Pixels>>>>,
}

impl DebugUi {
    pub(super) fn new(window: &mut Window, cx: &mut Context<CozzleApp>) -> Self {
        let input = |key: &'static str, window: &mut Window, cx: &mut Context<CozzleApp>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(tr(key)))
        };
        let console = input("debug.console_placeholder", window, cx);
        let watch = input("debug.watch_placeholder", window, cx);
        let condition = input("debug.condition_placeholder", window, cx);
        cx.subscribe_in(&console, window, |this, field, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let text = field.read(cx).value().trim().to_owned();
                if let (false, Some(session)) = (text.is_empty(), this.debug.session.clone()) {
                    session.console(text);
                    field.update(cx, |f, cx| f.set_value("", window, cx));
                }
            }
        })
        .detach();
        cx.subscribe_in(&watch, window, |this, field, event: &InputEvent, window, cx| {
            if let InputEvent::PressEnter { .. } = event {
                let text = field.read(cx).value().trim().to_owned();
                if !text.is_empty() {
                    this.debug.watches.push(text);
                    this.sync_watches();
                    field.update(cx, |f, cx| f.set_value("", window, cx));
                }
            }
        })
        .detach();
        cx.subscribe_in(&condition, window, |this, field, event: &InputEvent, _, cx| {
            if let (InputEvent::PressEnter { .. }, Some((file, line))) = (event, this.debug.selected.clone()) {
                let text = field.read(cx).value().to_string();
                this.debug.breakpoints.lock().unwrap().set_condition(&file, line, &text);
                this.sync_breakpoints(&file);
                cx.notify();
            }
        })
        .detach();
        let (wake, woke) = smol::channel::bounded::<()>(1);
        cx.spawn_in(window, async move |this, cx| {
            while woke.recv().await.is_ok() {
                if this.update_in(cx, |this, window, cx| this.debug_woke(window, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        DebugUi {
            breakpoints: Arc::default(),
            session: None,
            last: None,
            pending: None,
            finding: None,
            notice: None,
            configs: Vec::new(),
            picked: 0,
            watches: Vec::new(),
            expanded: HashSet::new(),
            selected: None,
            shown_stop: 0,
            console,
            watch,
            condition,
            wake,
            eval_grants: HashSet::new(),
            run_probe: Default::default(),
        }
    }

    fn live(&self) -> Option<&Arc<Session>> {
        self.session.as_ref().filter(|s| !s.is_over())
    }

    pub(super) fn phase(&self) -> Option<Phase> {
        self.session.as_ref().map(|s| s.state().phase)
    }
}

impl CozzleApp {
    fn debug_woke(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let stop = self.debug.session.as_ref().and_then(|s| {
            let state = s.state();
            (state.phase == Phase::Stopped && state.stops > self.debug.shown_stop)
                .then(|| (state.stops, state.top().cloned()))
        });
        if let Some((stops, top)) = stop {
            self.debug.shown_stop = stops;
            if let Some(frame) = top
                && let Some(path) = frame.path
            {
                self.go_to_place(&Place { path, line: frame.line, column: 0 }, window, cx);
            }
            if self.panel != Panel::Debug {
                self.jump_panel(Panel::Debug, cx);
            }
        }
        cx.notify();
    }

    fn debug_root(&self) -> Result<PathBuf, String> {
        let ws = self.workspaces.get(self.active_workspace).ok_or_else(|| tr("debug.no_config").to_owned())?;
        if ws.remote.is_some() {
            return Err(tr("debug.remote").into());
        }
        Ok(ws.root.clone())
    }

    fn active_file(&self) -> Option<PathBuf> {
        self.workspaces.get(self.active_workspace)?.tabs.get(self.active_tab)?.file.clone()
    }

    /// Reads `.cozzle/launch.json`, or offers the open Python file.
    pub(super) fn reload_debug_configs(&mut self) {
        let Ok(root) = self.debug_root() else { return };
        let file = self.active_file();
        let path = config::launch_file(&root);
        self.debug.configs = match std::fs::metadata(&path) {
            Ok(meta) if meta.len() > 1024 * 1024 => {
                self.debug.notice = Some("launch.json: too large".into());
                Vec::new()
            }
            Ok(_) => match std::fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|t| config::parse(&t, &root, file.as_deref()))
            {
                Ok(configs) => configs,
                Err(error) => {
                    self.debug.notice = Some(error);
                    Vec::new()
                }
            },
            Err(_) => file.and_then(|f| config::current_file(&f, &root)).into_iter().collect(),
        };
        self.debug.picked = self.debug.picked.min(self.debug.configs.len().saturating_sub(1));
    }

    /// What F5, a restart or a stop is about now: lines for a card, and everything that decides it.
    pub(super) fn debug_next(&self, action: &str) -> Result<(Vec<String>, String), String> {
        let last = self.debug.last.as_ref().map(|(root, launch, _)| (root.clone(), launch.clone()));
        let (root, launch) = match (action, self.debug.live().is_some()) {
            // Continues or ends what runs already.
            ("debug-start" | "debug-stop", true) | ("debug-restart", _) => last.ok_or_else(|| tr("debug.no_config").to_owned())?,
            ("debug-start", false) => {
                let (root, file) = (self.debug_root()?, self.active_file());
                let path = config::launch_file(&root);
                let configs = match std::fs::metadata(&path) {
                    Ok(meta) if meta.len() > 1024 * 1024 => return Err("launch.json: too large".into()),
                    Ok(_) => {
                        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                        config::parse(&text, &root, file.as_deref())?
                    }
                    Err(_) => file.and_then(|f| config::current_file(&f, &root)).into_iter().collect(),
                };
                let picked = self.debug.picked.min(configs.len().saturating_sub(1));
                (root, configs.into_iter().nth(picked).ok_or_else(|| tr("debug.no_config").to_owned())?)
            }
            _ => return Err(tr("debug.no_config").into()),
        };
        let mut lines = vec![launch.name.clone()];
        match &launch.target {
            config::Target::Launch { program, args, cwd, env, .. } => {
                lines.extend([format!("{program} {args:?}"), format!("cd {cwd}")]);
                // Values can be secrets.
                lines.extend((!env.is_empty()).then(|| format!("env {}", env.keys().cloned().collect::<Vec<_>>().join(" "))));
            }
            config::Target::Attach { .. } => lines.push(launch.summary()),
        }
        Ok((lines, launch.fingerprint(&root)))
    }

    /// F5: continues a paused session, or starts the picked configuration.
    pub(super) fn debug_start(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.debug.live().cloned() {
            if session.state().phase == Phase::Stopped {
                session.control(Control::Continue);
            }
            return;
        }
        if self.debug.finding.is_some() {
            return;
        }
        self.debug.notice = None;
        self.debug.pending = None;
        let root = match self.debug_root() {
            Ok(root) => root,
            Err(error) => return self.debug_notice(error, cx),
        };
        self.reload_debug_configs();
        if self.debug.notice.is_some() {
            return self.jump_panel(Panel::Debug, cx);
        }
        let Some(launch) = self.debug.configs.get(self.debug.picked).cloned() else {
            return self.debug_notice(tr("debug.no_config").into(), cx);
        };
        // The panel tells how far it is.
        self.jump_panel(Panel::Debug, cx);
        let (adapter, at) = (launch.adapter, root.clone());
        let find = cx.background_spawn(async move { config::adapter_command(adapter, Some(&at)) });
        self.debug.finding = Some(cx.spawn(async move |this, cx| {
            let command = find.await;
            this.update(cx, |this, cx| this.debug_found(root, launch, command, cx)).ok();
        }));
        cx.notify();
    }

    /// The adapter for `launch` was looked for: starts it, or asks first.
    fn debug_found(&mut self, root: PathBuf, launch: Launch, command: Option<Vec<String>>, cx: &mut Context<Self>) {
        self.debug.finding = None;
        cx.notify();
        if self.ws_index(&root).is_none() {
            return;
        }
        let Some(command) = command else {
            return self.debug_notice(tr(config::install_hint(launch.adapter)).into(), cx);
        };
        if config::store().approved.contains(&launch.fingerprint(&root)) {
            self.debug_launch(root, launch, command, cx);
        } else {
            self.debug.pending = Some(Pending { root, launch, command });
            self.jump_panel(Panel::Debug, cx);
        }
    }

    /// Opening the panel clears an old notice (`show_panel`), so the new one is set after it.
    fn debug_notice(&mut self, notice: String, cx: &mut Context<Self>) {
        self.jump_panel(Panel::Debug, cx);
        self.debug.notice = Some(notice);
    }

    fn debug_approve(&mut self, cx: &mut Context<Self>) {
        let Some(Pending { root, launch, command }) = self.debug.pending.take() else { return };
        let saved = config::approve(launch.fingerprint(&root));
        self.debug_launch(root, launch, command, cx);
        if let Err(error) = saved
            && self.debug.notice.is_none()
        {
            self.debug.notice = Some(error);
        }
    }

    fn debug_launch(&mut self, root: PathBuf, launch: Launch, command: Vec<String>, cx: &mut Context<Self>) {
        self.debug.finding = None;
        // Before a failed start's notice: opening the panel clears notices.
        self.jump_panel(Panel::Debug, cx);
        if let Some(old) = self.debug.session.take() {
            old.stop();
        }
        let wake = self.debug.wake.clone();
        let path = std::env::join_paths(config::search_dirs(Some(&root)))
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        match Session::start(
            &command,
            &config::neutral_dir(),
            &path,
            &launch,
            self.debug.breakpoints.clone(),
            self.debug.watches.clone(),
            Arc::new(move || {
                let _ = wake.try_send(());
            }),
        ) {
            Ok(session) => {
                self.debug.session = Some(session);
                // Grants were for the last program; a new one asks again.
                self.debug.eval_grants.clear();
                self.debug.shown_stop = 0;
                self.debug.expanded.clear();
                self.debug.last = Some((root, launch, command));
            }
            Err(error) => self.debug.notice = Some(error),
        }
        cx.notify();
    }

    pub(super) fn debug_control(&mut self, control: Control) {
        if let Some(session) = self.debug.live() {
            session.control(control);
        }
    }

    pub(super) fn debug_stop(&mut self, cx: &mut Context<Self>) {
        if let Some(session) = self.debug.live() {
            session.stop();
        }
        self.debug.pending = None;
        self.debug.finding = None;
        cx.notify();
    }

    pub(super) fn debug_restart(&mut self, cx: &mut Context<Self>) {
        if let Some((root, launch, command)) = self.debug.last.clone() {
            self.debug_launch(root, launch, command, cx);
        }
    }

    /// F9 on the cursor's line.
    pub(super) fn toggle_breakpoint(&mut self, cx: &mut Context<Self>) {
        let (Some(editor), Some(file)) = (self.active_editor(), self.active_file()) else { return };
        let line = editor.read(cx).cursor_position().line;
        let added = self.debug.breakpoints.lock().unwrap().toggle(&file, line);
        self.debug.selected = added.then(|| (file.clone(), line));
        self.sync_breakpoints(&file);
        cx.notify();
    }

    pub(super) fn sync_breakpoints(&self, file: &Path) {
        if let Some(session) = self.debug.live() {
            session.sync_breakpoints(file);
        }
    }

    pub(super) fn sync_watches(&self) {
        if let Some(session) = self.debug.live() {
            session.set_watches(self.debug.watches.clone());
        }
    }

    /// Breakpoint dots and the paused line over an editor showing `file`.
    pub(super) fn debug_marks(&self, file: &Path, editor: &Entity<EditorState>) -> Option<AnyElement> {
        let dots: Vec<(u32, bool)> = {
            let bps = self.debug.breakpoints.lock().unwrap();
            bps.lines(file).map(|(l, b)| (l, b.unverified)).collect()
        };
        let paused = self.debug.session.as_ref().and_then(|s| {
            let state = s.state();
            let top = state.top()?;
            (state.phase == Phase::Stopped && top.path.as_deref() == Some(file)).then_some(top.line)
        });
        if dots.is_empty() && paused.is_none() {
            return None;
        }
        let editor = editor.clone();
        let paint = canvas(
            |_, _, _| {},
            move |bounds, _, window, cx| {
                // The editor painted just before this, so its layout is this frame's.
                let state = editor.read(cx);
                let Some(visible) = state.text_bounds() else { return };
                let text = state.text();
                let line_box = |row: u32| {
                    let row = row as usize;
                    if row >= text.lines_len() {
                        return None;
                    }
                    let at = text.line_start_offset(row);
                    state
                        .range_to_bounds(&(at..at))
                        .filter(|b| b.bottom() >= visible.top() && b.top() <= visible.bottom())
                };
                if let Some(b) = paused.and_then(line_box) {
                    let band = Bounds::new(point(bounds.origin.x, b.top()), size(bounds.size.width, b.size.height));
                    window.paint_quad(fill(band, Rgba { a: 0.22, ..theme::modified() }));
                }
                // The round mark is the breakpoint itself, the common editor convention. Kept under
                // status-dots.md section 3: the user acts on it (1), a word per line would be noisier
                // (2), and the Debug panel lists each breakpoint by file and line (3). Grey for a line
                // the debugger could not use has no text yet, so (3) does not hold for that colour.
                for (row, unverified) in &dots {
                    if let Some(b) = line_box(*row) {
                        let d = px(9.);
                        let at = point(bounds.origin.x + px(3.), b.top() + (b.size.height - d) / 2.);
                        let color = if *unverified { theme::text_muted() } else { theme::deleted() };
                        window.paint_quad(fill(Bounds::new(at, size(d, d)), color).corner_radii(d / 2.));
                    }
                }
            },
        )
        .absolute()
        .size_full();
        Some(div().absolute().inset_0().overflow_hidden().child(paint).into_any_element())
    }

    pub(super) fn debug_status_text(&self) -> Option<String> {
        if self.debug.finding.is_some() {
            return Some(tr("debug.state.starting").into());
        }
        let session = self.debug.session.as_ref()?;
        let state = session.state();
        Some(match state.phase {
            Phase::Starting => tr("debug.state.starting").into(),
            Phase::Running => tr("debug.state.running").into(),
            Phase::Stopped => tr_args("debug.state.stopped", &[("reason", &state.reason)]),
            Phase::Ended => match state.exit_code {
                Some(code) => tr_args("debug.state.exited", &[("code", &code)]),
                None => tr("debug.state.ended").into(),
            },
        })
    }

    pub(super) fn render_debug(&self, cx: &Context<Self>) -> impl IntoElement {
        let ui = &self.debug;
        let phase = ui.phase().filter(|p| *p != Phase::Ended);
        let button = |id: &'static str, name: &'static str, label: &'static str, enabled: bool| {
            div()
                .id(id)
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .tooltip(tip(label))
                .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(theme::row_hover())))
                .when(!enabled, |d| d.opacity(0.35))
                .child(icon(name, 14., theme::text_secondary()))
        };
        let stopped = phase == Some(Phase::Stopped);
        let toolbar = div()
            .flex()
            .items_center()
            .gap(px(2.))
            .px(px(8.))
            .py(px(4.))
            .child(
                button("debug-start", "play", tr("shortcuts.debug_start"), ui.finding.is_none() && (phase.is_none() || stopped))
                    .on_click(cx.listener(|this, _, _, cx| this.debug_start(cx))),
            )
            .child(
                button("debug-pause", "pause", tr("shortcuts.debug_pause"), phase == Some(Phase::Running))
                    .on_click(cx.listener(|this, _, _, _| this.debug_control(Control::Pause))),
            )
            .child(
                button("debug-over", "redo-dot", tr("shortcuts.debug_step_over"), stopped)
                    .on_click(cx.listener(|this, _, _, _| this.debug_control(Control::StepOver))),
            )
            .child(
                button("debug-into", "arrow-down-to-dot", tr("shortcuts.debug_step_into"), stopped)
                    .on_click(cx.listener(|this, _, _, _| this.debug_control(Control::StepInto))),
            )
            .child(
                button("debug-out", "arrow-up-from-dot", tr("shortcuts.debug_step_out"), stopped)
                    .on_click(cx.listener(|this, _, _, _| this.debug_control(Control::StepOut))),
            )
            .child(
                button("debug-restart", "rotate-ccw", tr("shortcuts.debug_restart"), ui.last.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.debug_restart(cx))),
            )
            .child(
                button("debug-stop", "square", tr("shortcuts.debug_stop"), phase.is_some() || ui.finding.is_some())
                    .on_click(cx.listener(|this, _, _, cx| this.debug_stop(cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .pl(px(6.))
                    .text_size(px(12.))
                    .text_color(theme::text_secondary())
                    .truncate()
                    .children(self.debug_status_text()),
            );

        let mut body = div().flex().flex_col().pb(px(10.)).child(toolbar);

        if let Some(pending) = &ui.pending {
            body = body.child(
                div()
                    .mx(px(10.))
                    .my(px(6.))
                    .p(px(10.))
                    .rounded(px(6.))
                    .bg(theme::group())
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(tr("debug.approve_title")))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme::text_muted())
                            .child(tr_args("debug.approve_from", &[("name", &pending.launch.name)])),
                    )
                    .child(
                        div()
                            .font_family(theme::mono_font())
                            .text_size(px(11.))
                            .whitespace_normal()
                            .children(pending.launch.summary().lines().map(|l| div().child(l.to_owned()))),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(
                                text_button("debug-run", tr("debug.run"), true)
                                    .relative()
                                    .when(cfg!(debug_assertions), |d| {
                                        let probe = ui.run_probe.clone();
                                        d.child(
                                            canvas(move |b, _, _| probe.set(Some(b)), |_, _, _, _| {})
                                                .absolute()
                                                .inset_0(),
                                        )
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| this.debug_approve(cx))),
                            )
                            .child(text_button("debug-cancel", tr("common.cancel"), false).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.debug.pending = None;
                                    cx.notify();
                                }),
                            )),
                    ),
            );
        }

        let error = ui.session.as_ref().and_then(|s| s.state().error.clone());
        for text in ui.notice.iter().chain(error.iter()) {
            body = body.child(
                div()
                    .px(px(10.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .text_color(theme::deleted())
                    .whitespace_normal()
                    .child(text.clone()),
            );
        }

        // Configuration choice, before a session runs.
        if phase.is_none() && ui.configs.len() > 1 {
            body = body.child(section_label(tr("debug.configurations")));
            for (i, launch) in ui.configs.iter().enumerate() {
                body = body.child(
                    row(("debug-config", i), i == ui.picked)
                        .child(launch.name.clone())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.debug.picked = i;
                            cx.notify();
                        })),
                );
            }
        }

        if let Some(session) = &ui.session {
            let state = session.state();
            if !state.frames.is_empty() {
                body = body.child(section_label(tr("debug.call_stack")));
                for (i, frame) in state.frames.iter().enumerate() {
                    let place = frame
                        .path
                        .as_ref()
                        .map(|p| format!("{}:{}", p.file_name().unwrap_or_default().to_string_lossy(), frame.line + 1));
                    let target = frame.path.clone().map(|path| Place { path, line: frame.line, column: 0 });
                    body = body.child(
                        row(("debug-frame", i), i == state.frame)
                            .child(div().flex_1().min_w(px(0.)).truncate().child(frame.name.clone()))
                            .children(place.map(|p| div().pl(px(8.)).text_color(theme::text_muted()).child(p)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if let Some(session) = this.debug.session.clone() {
                                    session.select_frame(i);
                                }
                                if let Some(place) = &target {
                                    this.go_to_place(place, window, cx);
                                }
                            })),
                    );
                }
            }
            if !state.scopes.is_empty() {
                body = body.child(section_label(tr("debug.variables")));
                let mut rows = Vec::new();
                for scope in &state.scopes {
                    // A loaded scope is open unless the user closed it.
                    let open = state.children.contains_key(&scope.reference) && !ui.expanded.contains(&-scope.reference);
                    rows.push((0usize, scope.name.clone(), String::new(), scope.reference, open));
                    if open {
                        variable_rows(&state.children, &ui.expanded, scope.reference, 1, &mut rows);
                    }
                }
                for (i, (depth, name, value, reference, open)) in rows.into_iter().enumerate() {
                    let chevron = if reference > 0 {
                        icon(if open { "chevron-down" } else { "chevron-right" }, 12., theme::text_muted())
                    } else {
                        icon("dot", 12., theme::inspector())
                    };
                    body = body.child(
                        row(("debug-var", i), false)
                            .pl(px(6. + depth as f32 * 12.))
                            .gap(px(2.))
                            .child(chevron)
                            .child(div().flex_shrink_0().text_color(theme::text_secondary()).child(name))
                            .when(!value.is_empty(), |d| {
                                d.child(div().pl(px(6.)).flex_1().min_w(px(0.)).truncate().font_family(theme::mono_font()).child(value))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_variable(reference, depth == 0, open);
                                cx.notify();
                            })),
                    );
                }
            }
        }

        body = body.child(section_label(tr("debug.watch")));
        let values: Vec<Option<String>> = ui
            .session
            .as_ref()
            .map(|s| {
                s.state()
                    .watches
                    .iter()
                    .map(|(_, v)| {
                        v.as_ref().map(|r| match r {
                            Ok(v) => v.as_str().unwrap_or_default().to_owned(),
                            Err(e) => e.clone(),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        for (i, expression) in ui.watches.iter().enumerate() {
            let value = values.get(i).cloned().flatten().unwrap_or_default();
            body = body.child(
                row(("debug-watch", i), false)
                    .child(div().flex_shrink_0().text_color(theme::text_secondary()).child(expression.clone()))
                    .child(div().pl(px(6.)).flex_1().min_w(px(0.)).truncate().font_family(theme::mono_font()).child(value))
                    .child(
                        div()
                            .id(("debug-watch-remove", i))
                            .cursor_pointer()
                            .child(icon("x", 12., theme::text_muted()))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if i < this.debug.watches.len() {
                                    this.debug.watches.remove(i);
                                    this.sync_watches();
                                }
                                cx.notify();
                            })),
                    ),
            );
        }
        body = body.child(div().px(px(10.)).child(Input::new(&ui.watch)));

        let breakpoints: Vec<(PathBuf, u32, String, bool)> = ui
            .breakpoints
            .lock()
            .unwrap()
            .all()
            .map(|(f, l, b)| (f.to_path_buf(), l, b.condition.clone(), b.unverified))
            .collect();
        if !breakpoints.is_empty() {
            body = body.child(section_label(tr("debug.breakpoints")));
            for (i, (file, line, condition, unverified)) in breakpoints.into_iter().enumerate() {
                let picked = ui.selected.as_ref() == Some(&(file.clone(), line));
                let name = format!("{}:{}", file.file_name().unwrap_or_default().to_string_lossy(), line + 1);
                let (open, remove) = (file.clone(), file.clone());
                body = body.child(
                    row(("debug-bp", i), picked)
                        .gap(px(6.))
                        // The same breakpoint marker as the gutter, beside its file and line
                        // (status-dots.md section 3, with the same gap for grey).
                        .child(div().size(px(8.)).flex_shrink_0().rounded_full().bg(if unverified {
                            theme::text_muted()
                        } else {
                            theme::deleted()
                        }))
                        .child(div().flex_shrink_0().child(name))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .font_family(theme::mono_font())
                                .text_color(theme::text_muted())
                                .child(condition.clone()),
                        )
                        .child(
                            div()
                                .id(("debug-bp-remove", i))
                                .cursor_pointer()
                                .child(icon("x", 12., theme::text_muted()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.debug.breakpoints.lock().unwrap().toggle(&remove, line);
                                    this.sync_breakpoints(&remove);
                                    cx.notify();
                                })),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.debug.selected = Some((open.clone(), line));
                            this.debug.condition.update(cx, |f, cx| f.set_value(condition.clone(), window, cx));
                            this.go_to_place(&Place { path: open.clone(), line, column: 0 }, window, cx);
                        })),
                );
            }
            if ui.selected.is_some() {
                body = body.child(div().px(px(10.)).pt(px(4.)).child(Input::new(&ui.condition)));
            }
        }

        if let Some(session) = &ui.session {
            body = body.child(section_label(tr("debug.console")));
            let state = session.state();
            let start = state.console.len().saturating_sub(500);
            body = body.child(
                div()
                    .px(px(10.))
                    .font_family(theme::mono_font())
                    .text_size(px(11.))
                    .children(state.console[start..].iter().map(|(kind, line)| {
                        let color = match kind {
                            Output::Error => theme::deleted(),
                            Output::Input => theme::text_muted(),
                            Output::Info => theme::text_secondary(),
                            Output::Program => theme::text(),
                        };
                        div().text_color(color).whitespace_normal().child(line.clone())
                    })),
            );
            body = body.child(div().px(px(10.)).pt(px(4.)).child(Input::new(&ui.console)));
        } else if ui.pending.is_none() && ui.notice.is_none() {
            body = body.child(
                div()
                    .px(px(10.))
                    .py(px(8.))
                    .text_size(px(12.))
                    .text_color(theme::text_muted())
                    .child(tr("debug.start_hint")),
            );
        }
        body
    }

    /// `COZZLE_TEST_INPUT` `dump`: the debugger as the panel shows it.
    #[cfg(debug_assertions)]
    pub(crate) fn debug_dump(&self) -> serde_json::Value {
        let ui = &self.debug;
        let center = ui.run_probe.get().filter(|_| ui.pending.is_some()).map(|b| {
            [f32::from(b.origin.x + b.size.width / 2.), f32::from(b.origin.y + b.size.height / 2.)]
        });
        serde_json::json!({
            "pending": ui.pending.as_ref().map(|p| p.launch.summary()),
            "run_button": center,
            "notice": ui.notice,
            "configs": ui.configs.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
            "breakpoints": ui.breakpoints.lock().unwrap().all()
                .map(|(f, l, b)| serde_json::json!([f, l + 1, b.condition, !b.unverified])).collect::<Vec<_>>(),
            "status": ui.session.as_ref().map(|s| s.status_json()),
            "stack": ui.session.as_ref().map(|s| s.stack_json()),
            "vars": ui.session.as_ref().map(|s| s.vars_json()),
            "watches": ui.session.as_ref().map(|s| s.state().watches.iter()
                .map(|(w, v)| serde_json::json!([w, v.as_ref().map(|r| r.clone().unwrap_or_else(serde_json::Value::String))]))
                .collect::<Vec<_>>()),
            "console": ui.session.as_ref().map(|s| s.state().console.iter().map(|(_, l)| l.clone()).collect::<Vec<_>>()),
        })
    }

    /// Opens or closes a variable. Scopes start open once loaded, so closing one is recorded as `-ref`.
    fn toggle_variable(&mut self, reference: i64, scope: bool, open: bool) {
        if reference <= 0 {
            return;
        }
        let key = if scope { -reference } else { reference };
        let opening = !open;
        if opening == scope {
            self.debug.expanded.remove(&key);
        } else {
            self.debug.expanded.insert(key);
        }
        if opening && let Some(session) = self.debug.session.clone() {
            session.expand(reference);
        }
    }
}

impl CozzleApp {
    /// `cozzle debug status|stack|vars|eval <expression>`. Reading is free; an agent tab evaluates
    /// only after the user allows it, because an expression can change the program's state. `me` is
    /// the caller only when it proved its tab with the input key; grants are looked up and given for
    /// `me` alone, so a shell that merely names a tab always gets the card.
    pub(super) fn debug_command(
        &mut self,
        args: &Args,
        me: Option<(usize, usize)>,
        reply: &crate::ipc::Reply,
        cx: &mut Context<Self>,
    ) -> Answer {
        let Some(session) = self.debug.session.clone() else {
            return Answer::Now(Err("no debug session; the user starts one with F5".into()));
        };
        match args.word(1) {
            None | Some("status") => Answer::Now(Ok(session.status_json())),
            Some("stack") => Answer::Now(Ok(session.stack_json())),
            Some("vars") => Answer::Now(Ok(session.vars_json())),
            Some("eval") => {
                let expression = args.rest(2);
                if expression.trim().is_empty() {
                    return Answer::Now(Err("debug eval <expression>".into()));
                }
                let me_id = self.caller_id(me);
                // A grant ends when its tab closes; ids are not reused while the app runs.
                let alive: HashSet<usize> =
                    self.workspaces.iter().flat_map(|ws| ws.tabs.iter().map(|t| t.id)).collect();
                self.debug.eval_grants.retain(|c| alive.contains(c));
                let root = self.workspaces[me.map_or(self.active_workspace, |(w, _)| w)].root.clone();
                let by = super::approval::Caller::now(me_id);
                // The expression stays out of the log, like typed text for `tab.input`.
                let audit = move |decision: &str| {
                    let detail = serde_json::json!({ "session": session_name(&root), "decision": decision });
                    by.record(Some(&root), "debug.eval", detail);
                };
                if eval_granted(&self.debug.eval_grants, me_id) {
                    audit("granted");
                    run_eval(session, expression, reply.clone());
                } else {
                    self.ask_eval(session, me_id, expression, reply.clone(), audit, cx);
                }
                Answer::Later
            }
            _ => Answer::Now(Err("debug status|stack|vars|eval <expression>".into())),
        }
    }

    fn ask_eval(
        &mut self,
        session: Arc<Session>,
        caller_id: Option<usize>,
        expression: String,
        reply: crate::ipc::Reply,
        audit: impl Fn(&str) + 'static,
        cx: &mut Context<Self>,
    ) {
        let approval = Approval {
            kind: DEBUG_EVAL_KEY,
            title: tr_args("app.ask.card_debug_eval", &[("agent", &self.asker(caller_id, cx))]),
            lines: vec![expression.clone()],
            // Runs inside a program the user debugs, which a shell may not be allowed to attach to.
            shell: false,
        };
        let asking = reply.clone();
        let decision = self.ask_user(approval, caller_id, move || !asking.is_closed(), cx);
        cx.spawn(async move |this, cx| {
            let error = match decision.await {
                allowed @ (Decision::Allowed | Decision::AllowedForTab | Decision::AllowedByMode) => {
                    let for_tab = allowed == Decision::AllowedForTab;
                    if let Some(caller) = caller_id.filter(|_| for_tab) {
                        // The answer is about the program on the card, not one that started meanwhile.
                        this.update(cx, |this, _| {
                            if this.debug.session.as_ref().is_some_and(|now| Arc::ptr_eq(now, &session)) {
                                this.debug.eval_grants.insert(caller);
                            }
                        })
                        .ok();
                    }
                    audit(if for_tab { "allowed_tab" } else { "allowed_once" });
                    run_eval(session, expression, reply);
                    return;
                }
                Decision::Denied => {
                    audit("denied");
                    "the user declined the evaluation"
                }
                Decision::Unanswered => "not answered",
            };
            reply.try_send(Err(error.into())).ok();
        })
        .detach();
    }
}

/// Whether a verified caller tab may evaluate without asking.
fn eval_granted(grants: &HashSet<usize>, me: Option<usize>) -> bool {
    me.is_some_and(|c| grants.contains(&c))
}

/// The workspace folder name for the audit record.
fn session_name(root: &Path) -> String {
    root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Evaluates on a thread, shown in the debug console like the user's own lines.
fn run_eval(session: Arc<Session>, expression: String, reply: crate::ipc::Reply) {
    std::thread::spawn(move || {
        let answer = session.run_console(&expression).map(|v| serde_json::json!({ "result": v }));
        reply.try_send(answer).ok();
    });
}

/// Binds the debugger commands on the app root.
pub(super) fn with_actions(root: Div, cx: &Context<CozzleApp>) -> Div {
    use crate::shortcuts::*;
    type A = CozzleApp;
    root.on_action(cx.listener(|this: &mut A, _: &ShowDebug, _, cx| this.jump_panel(Panel::Debug, cx)))
        .on_action(cx.listener(|this: &mut A, _: &DebugStart, _, cx| this.debug_start(cx)))
        .on_action(cx.listener(|this: &mut A, _: &DebugStop, _, cx| this.debug_stop(cx)))
        .on_action(cx.listener(|this: &mut A, _: &DebugRestart, _, cx| this.debug_restart(cx)))
        .on_action(cx.listener(|this: &mut A, _: &DebugPause, _, _| this.debug_control(Control::Pause)))
        .on_action(cx.listener(|this: &mut A, _: &DebugStepOver, _, _| this.debug_control(Control::StepOver)))
        .on_action(cx.listener(|this: &mut A, _: &DebugStepInto, _, _| this.debug_control(Control::StepInto)))
        .on_action(cx.listener(|this: &mut A, _: &DebugStepOut, _, _| this.debug_control(Control::StepOut)))
        .on_action(cx.listener(|this: &mut A, _: &crate::code_editor::ToggleBreakpoint, _, cx| {
            this.toggle_breakpoint(cx)
        }))
}

/// Rows under `reference` that are loaded and open: (depth, name, value, reference, open).
fn variable_rows(
    children: &std::collections::HashMap<i64, Vec<crate::dap::session::Var>>,
    expanded: &HashSet<i64>,
    reference: i64,
    depth: usize,
    out: &mut Vec<(usize, String, String, i64, bool)>,
) {
    // Deep or cyclic structures stop here; the agent CLI and console still reach them.
    if depth > 8 || out.len() > 2000 {
        return;
    }
    for var in children.get(&reference).into_iter().flatten() {
        let open = var.reference > 0 && expanded.contains(&var.reference) && children.contains_key(&var.reference);
        out.push((depth, var.name.clone(), var.value.replace('\n', " "), var.reference, open));
        if open {
            variable_rows(children, expanded, var.reference, depth + 1, out);
        }
    }
}

fn row(id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(ROW_HEIGHT - 4.))
        .px(px(10.))
        .flex()
        .items_center()
        .text_size(px(12.))
        .cursor_pointer()
        .hover(|s| s.bg(theme::row_hover()))
        .when(selected, |d| d.bg(theme::selection()))
}

fn text_button(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(10.))
        .py(px(3.))
        .rounded(px(5.))
        .text_size(px(12.))
        .cursor_pointer()
        .when(primary, |d| d.bg(theme::accent()).text_color(gpui_kit::white()))
        .when(!primary, |d| d.bg(theme::control()).hover(|s| s.bg(theme::control_hover())))
        .child(label)
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use crate::dap::session::Var;

    fn var(name: &str, reference: i64) -> Var {
        Var { name: name.into(), value: "v".into(), reference }
    }

    #[test]
    fn eval_grants_need_a_verified_tab() {
        let grants = HashSet::from([3]);
        assert!(super::eval_granted(&grants, Some(3)));
        // A caller that did not prove its tab has no id here, so it is always asked.
        assert!(!super::eval_granted(&grants, None));
        assert!(!super::eval_granted(&grants, Some(4)));
        // The card shows hidden characters and line breaks escaped.
        let shown = crate::dap::config::shown("x\n= 1\u{202e}\u{2028}");
        assert_eq!(shown, "x\\u{a}= 1\\u{202e}\\u{2028}");
    }

    #[test]
    fn variable_rows_follow_what_is_open_and_loaded() {
        let children = HashMap::from([(1, vec![var("a", 0), var("list", 2)]), (2, vec![var("[0]", 0)])]);
        let mut rows = Vec::new();
        super::variable_rows(&children, &HashSet::new(), 1, 1, &mut rows);
        assert_eq!(rows.iter().map(|r| r.1.as_str()).collect::<Vec<_>>(), ["a", "list"]);
        let mut rows = Vec::new();
        super::variable_rows(&children, &HashSet::from([2]), 1, 1, &mut rows);
        assert_eq!(rows.iter().map(|r| (r.0, r.1.as_str())).collect::<Vec<_>>(), [(1, "a"), (1, "list"), (2, "[0]")]);
        // A reference that points back at itself stops at the depth limit.
        let cycle = HashMap::from([(5, vec![var("self", 5)])]);
        let mut rows = Vec::new();
        super::variable_rows(&cycle, &HashSet::from([5]), 5, 1, &mut rows);
        assert_eq!(rows.len(), 8);
    }
}

#[cfg(test)]
#[path = "debug_view_tests.rs"]
mod ui_tests;
