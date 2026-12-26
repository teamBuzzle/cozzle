//! 파일 패널 아래 "AI 편집 중" 묶음. 무엇을 읽는지는 `ai_edits.rs`.

use std::time::Duration;

use super::*;
use crate::ai_edits::{Edit, Edits, Tails, Target};

/// 에이전트가 돌거나 목록에 줄이 있는 동안 기록을 읽는 간격.
const POLL: Duration = Duration::from_millis(500);
/// 아무것도 없을 때 에이전트가 켜졌는지 보는 간격.
const IDLE: Duration = Duration::from_secs(2);
/// 높이를 정하기 전에는 줄 수만큼 키우되 이만큼까지만.
const MAX_HEIGHT: f32 = 200.;
/// 끌어서 줄일 수 있는 가장 낮은 높이(머리 줄과 한두 줄).
const MIN_HEIGHT: f32 = 60.;
/// 끌어 올려도 파일 나무에 남기는 높이.
const TREE_MIN: f32 = 120.;
/// 나무와 묶음 사이 끌기 손잡이의 높이.
const DIVIDER: f32 = 5.;

#[derive(Default)]
pub(super) struct AiEdits {
    pub(super) edits: Edits,
    /// File → terminal tab that last edited it. Kept after the row fades so diff comments can
    /// go back to that agent.
    pub(super) owners: std::collections::HashMap<PathBuf, usize>,
    folded: bool,
    /// 끌어서 정한 묶음 높이. 없으면 줄 수만큼.
    pub(super) height: Option<f32>,
    /// 지난번에 읽은 기록 파일. 화면 상태 덤프가 쓴다.
    watched: Vec<(Option<u32>, PathBuf, u64)>,
    /// 지난번에 그린 묶음의 아래 끝(창 안 y). 끌 때 높이를 이 자리에서 잰다.
    bottom: std::rc::Rc<std::cell::Cell<f32>>,
    /// 디버그 빌드에서 그린 자리(머리 줄·손잡이·줄). 화면 상태 덤프가 누를 자리를 알려 준다.
    #[cfg(debug_assertions)]
    probes: Probes,
}

impl AiEdits {
    /// 부모(`relative`)를 꽉 채워 그려진 자리를 적는 조각. 릴리스 빌드에서는 아무것도 하지 않는다.
    fn probe(&self, name: String) -> AnyElement {
        #[cfg(debug_assertions)]
        {
            let probes = self.probes.clone();
            canvas(
                move |bounds, _, _| probes.borrow_mut().push((name, bounds)),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0()
            .into_any_element()
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = name;
            div().into_any_element()
        }
    }
}

/// 그린 자리를 이름과 함께 모은다.
#[cfg(debug_assertions)]
type Probes = std::rc::Rc<std::cell::RefCell<Vec<(String, Bounds<Pixels>)>>>;

/// 나무와 "AI 편집 중" 사이 손잡이를 끄는 중.
pub(super) struct AiResize;

impl CozzleApp {
    pub(super) fn watch_ai_edits(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let mut tails = Tails::default();
            loop {
                let Ok(targets) = this.update(cx, |this, cx| this.ai_edit_targets(cx)) else {
                    break;
                };
                let busy = !targets.is_empty();
                let (back, found) = cx
                    .background_spawn(async move {
                        let found = tails.poll(&targets);
                        (tails, found)
                    })
                    .await;
                tails = back;
                let watched = tails.watched.clone();
                let Ok(live) = this.update(cx, |this, cx| {
                    this.ai.watched = watched;
                    let now = std::time::Instant::now();
                    let mut changed = !found.is_empty();
                    for edit in found {
                        this.ai.owners.insert(edit.path.clone(), edit.tab);
                        this.ai.edits.record(edit, now);
                    }
                    changed |= this.ai.edits.expire(now, !cx.reduce_motion());
                    if changed {
                        cx.notify();
                    }
                    !this.ai.edits.list.is_empty()
                }) else {
                    break;
                };
                let wait = if busy || live { POLL } else { IDLE };
                cx.background_executor().timer(wait).await;
            }
        })
        .detach();
    }

    /// 에이전트가 앞에서 도는 터미널 탭마다 하나.
    fn ai_edit_targets(&self, cx: &App) -> Vec<Target> {
        self.workspaces
            .iter()
            .flat_map(|ws| ws.tabs.iter().map(move |tab| (ws, tab)))
            .filter_map(|(ws, tab)| {
                let terminal = tab.terminal.as_ref()?;
                let agent = Self::terminal_agent(terminal, cx)?;
                let state = terminal.read(cx);
                Some(Target {
                    agent,
                    root: ws.root.clone(),
                    cwd: state
                        .cwd()
                        .map_or_else(|| tab.cwd.clone(), Path::to_path_buf),
                    pid: state.foreground().map(|p| p.pid()),
                    tab: tab.id,
                })
            })
            .collect()
    }

    /// 손잡이를 끄는 동안 묶음 높이를 포인터에 맞춘다. 창 전체에 걸려 있다.
    pub(super) fn drag_ai_edits(
        &mut self,
        event: &DragMoveEvent<AiResize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let bottom = self.ai.bottom.get();
        let top = f32::from(event.bounds.origin.y) + BAR_HEIGHT * 2. + TREE_MIN;
        let y = f32::from(event.event.position.y);
        self.ai.height = Some(ai_height(bottom - y, bottom - top));
        cx.notify();
    }

    /// 보고 있는 워크스페이스의 줄. 비면 묶음을 그리지 않는다.
    fn shown_ai_edits(&self) -> Option<(&Path, Vec<&Edit>)> {
        let root = &self.workspaces.get(self.active_workspace)?.root;
        let edits: Vec<&Edit> = self
            .ai
            .edits
            .list
            .iter()
            .filter(|e| &e.root == root)
            .collect();
        (!edits.is_empty()).then_some((root.as_path(), edits))
    }

    pub(super) fn render_ai_edits(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let (root, edits) = self.shown_ai_edits()?;
        #[cfg(debug_assertions)]
        self.ai.probes.borrow_mut().clear();
        let live = edits.iter().filter(|e| !e.leaving).count();
        let folded = self.ai.folded;
        let header = div()
            .id("ai-edits-head")
            .h(px(26.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(6.))
            .rounded(px(6.))
            .relative()
            .child(crate::motion::hover_fill(theme::row_hover(), 6.))
            .child(self.ai.probe("header".into()))
            .on_click(cx.listener(|this, _, _, cx| {
                this.ai.folded = !this.ai.folded;
                cx.notify();
            }))
            .child(icon(
                if folded {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                10.,
                theme::text_muted(),
            ))
            .child(
                div()
                    .flex_1()
                    .text_size(px(theme::TEXT_CAPTION))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text_muted())
                    .child(tr("app.files.ai_edits")),
            )
            .child(
                div()
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_muted())
                    .child(live.to_string()),
            );
        let height = self.ai.height.filter(|_| !folded);
        let rows = div()
            .id("ai-edits-rows")
            .map(|d| match height {
                Some(_) => d.flex_1().min_h(px(0.)),
                None => d.max_h(px(MAX_HEIGHT)),
            })
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(1.))
            .children(edits.iter().map(|edit| self.ai_edit_row(edit, root, cx)));
        // 손잡이: 올리면 강조선, 끌면 높이, 두 번 누르면 줄 수만큼으로 돌아간다.
        let divider = div()
            .id("ai-edits-resize")
            .group("ai-edits-resize")
            .absolute()
            .top(px(-DIVIDER / 2.))
            .left_0()
            .right_0()
            .h(px(DIVIDER))
            .flex()
            .items_center()
            .cursor_row_resize()
            .child(self.ai.probe("divider".into()))
            .child(
                div()
                    .w_full()
                    .h(px(2.))
                    .group_hover("ai-edits-resize", |s| s.bg(theme::accent())),
            )
            .on_drag(AiResize, |_, _, _, cx| cx.new(|_| NoPreview))
            .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                if event.click_count() == 2 {
                    this.ai.height = None;
                    cx.notify();
                }
            }));
        let section = div()
            .relative()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .when_some(height, |d, h| d.h(px(h)))
            .px(px(8.))
            .pt(px(4.))
            .pb(px(8.))
            .border_t_1()
            .border_color(theme::border())
            .child(header)
            .when(!folded, |d| d.child(rows))
            .child(divider)
            .child({
                let bottom = self.ai.bottom.clone();
                canvas(
                    move |b, _, _| bottom.set(f32::from(b.origin.y + b.size.height)),
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0()
            });
        // 마지막 줄까지 흐려지면 묶음도 함께 흐려진다.
        Some(if live == 0 {
            crate::motion::fade_out(section, "ai-edits-out").into_any_element()
        } else {
            crate::motion::appear(section, "ai-edits", crate::motion::ENTER).into_any_element()
        })
    }

    fn ai_edit_row(&self, edit: &Edit, root: &Path, cx: &Context<Self>) -> AnyElement {
        let RowText {
            name,
            dir,
            deleted,
            label,
            color,
        } = row_text(edit, root);
        let (icon_name, tint) = icons::file(&name);
        // 줄마다 움직임 상태를 따로 두려고 경로로 번호를 만든다.
        let key = {
            use std::hash::{Hash, Hasher};
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            edit.path.hash(&mut hasher);
            hasher.finish() as usize
        };
        // 상태 줄·탭과 같은 프로그램 아이콘으로 누가 고쳤는지 보인다.
        let dot = div().flex_none().child(icon(
            crate::icons::program(&label.to_ascii_lowercase()).map_or("terminal", |i| i.0),
            11.,
            color,
        ));
        let dot = if edit.leaving {
            dot.into_any_element()
        } else {
            // 새로 고친 동안 아이콘이 은은하게 숨 쉰다. "동작 줄이기"면 멈춘 채 그린다.
            dot.with_animation(("ai-edit-pulse", key), crate::motion::breathe(), |d, t| {
                d.opacity(1. - 0.55 * (t * std::f32::consts::PI).sin())
            })
            .into_any_element()
        };
        let path = edit.path.clone();
        let row = div()
            .id(("ai-edit", key))
            .h(px(24.))
            .flex_shrink_0()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(20.))
            .pr(px(6.))
            .rounded(px(6.))
            .relative()
            .child(self.ai.probe(format!("row:{name}")))
            .when(!deleted, |r| {
                r.child(crate::motion::hover_fill(theme::row_hover(), 6.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Err(error) = this.open_file(&path, None, true, window, cx) {
                            this.alert_at(
                                Some(crate::notify::Target::File(path.clone())),
                                tr("common.open_file_failed"),
                                format!("{} · {error}", display_path(&path)),
                                true,
                            );
                        }
                        cx.notify();
                    }))
            })
            .when(deleted, |r| r.tooltip(tip(tr("app.files.ai_edit_deleted"))))
            .child(icon(icon_name, 14., rgb(tint)))
            .child(
                div()
                    .flex_shrink_0()
                    .max_w(relative(0.6))
                    .truncate()
                    .text_size(px(theme::TEXT_SMALL))
                    .text_color(if deleted {
                        theme::text_muted()
                    } else {
                        theme::text()
                    })
                    .when(deleted, |d| d.line_through())
                    .child(name),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .truncate()
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(theme::text_muted())
                    .child(dir),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(theme::TEXT_CAPTION))
                    .text_color(color)
                    .child(dot)
                    .child(label),
            );
        if edit.leaving {
            crate::motion::fade_out(row, ("ai-edit-out", key)).into_any_element()
        } else {
            crate::motion::appear(row, ("ai-edit-in", key), crate::motion::ENTER).into_any_element()
        }
    }
}

/// 끌어서 정한 높이를 `room`(나무에 남길 높이를 뺀 자리) 안으로 맞춘다.
fn ai_height(raw: f32, room: f32) -> f32 {
    raw.clamp(MIN_HEIGHT, room.max(MIN_HEIGHT))
}

/// 한 줄에 적는 것. 그리기와 화면 상태 덤프가 함께 쓴다.
struct RowText {
    name: String,
    /// 워크스페이스 안의 폴더. 맨 위면 빈 글.
    dir: String,
    deleted: bool,
    label: &'static str,
    color: Rgba,
}

fn row_text(edit: &Edit, root: &Path) -> RowText {
    let (label, color) = match edit.agent {
        Agent::Claude => ("Claude", theme::claude()),
        Agent::Codex => ("Codex", theme::codex()),
    };
    RowText {
        name: edit
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        dir: edit
            .path
            .parent()
            .and_then(|p| p.strip_prefix(dunce::canonicalize(root).ok()?).ok())
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        deleted: !edit.path.exists(),
        label,
        color,
    }
}

/// How many pages the Chromium engine holds. One without a tab would run on out of sight.
#[cfg(debug_assertions)]
fn engine_pages() -> Option<usize> {
    #[cfg(chromium)]
    return Some(crate::browser::chromium_pages(|_| true));
    #[cfg(not(chromium))]
    None
}

/// How many layers are ready for the next pages of the Chromium engine.
#[cfg(debug_assertions)]
fn engine_spare_layers() -> Option<usize> {
    #[cfg(chromium)]
    return Some(crate::browser::spare_chromium_layers());
    #[cfg(not(chromium))]
    None
}

/// 앱 창의 운영체제 키 입력 자리(first responder) 클래스 이름. 웹뷰가 키 입력을 가져갔는지 본다.
#[cfg(debug_assertions)]
fn first_responder() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let mtm = objc2::MainThreadMarker::new()?;
        let app = objc2_app_kit::NSApplication::sharedApplication(mtm);
        let window = app.windows().iter().find(|w| w.isVisible())?;
        let responder = window.firstResponder()?;
        Some(responder.class().name().to_string_lossy().into_owned())
    }
    #[cfg(not(target_os = "macos"))]
    None
}

#[cfg(debug_assertions)]
impl CozzleApp {
    /// `COZZLE_TEST_INPUT`의 `dump`: 화면을 찍지 않고 "AI 편집 중" 묶음을 확인하려고 그리는 값을 JSON으로 낸다.
    pub(crate) fn test_dump(&self, window: &Window, cx: &App) -> serde_json::Value {
        let size = window.viewport_size();
        let tabs: Vec<serde_json::Value> = self
            .workspaces
            .get(self.active_workspace)
            .map(|ws| {
                ws.tabs
                    .iter()
                    .enumerate()
                    .map(|(t, tab)| {
                        let focused = tab
                            .terminal
                            .as_ref()
                            .is_some_and(|term| term.read(cx).focus_handle().is_focused(window));
                        serde_json::json!({
                            "id": tab.id,
                            "kind": super::commands::kind_name(tab.kind),
                            "active": t == self.active_tab,
                            "shown": self.is_shown(self.active_workspace, t),
                            "focused": focused,
                            "file": tab.file.as_ref().map(|f| f.display().to_string()),
                            "preview": tab.preview,
                            // 운영체제 웹뷰가 보이는지·자리·키 입력(메뉴가 열려도 페이지가 남는지 본다).
                            "page": tab.browser.as_ref().map(|b| b.read(cx).page_state(window, cx)),
                            // Agent in front, its state badge and the yellow waiting border.
                            "label": super::tab_label(tab, cx).to_string(),
                            "agent": tab.terminal.as_ref().and_then(|t| Self::terminal_cli(t, cx)).map(|c| c.id),
                            "agent_state": self.agent_states.get(&tab.id).map(|t| match &t.state {
                                crate::agent_state::State::Busy => serde_json::json!("busy"),
                                crate::agent_state::State::Background => serde_json::json!("background"),
                                crate::agent_state::State::Waiting { what, .. } => serde_json::json!({ "waiting": what }),
                            }),
                            "unread": self.tab_unread(tab.id),
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        let files = self.panel == Panel::Files;
        let shown = self.shown_ai_edits().filter(|_| files);
        let rows: Vec<serde_json::Value> = shown
            .iter()
            .flat_map(|(root, edits)| edits.iter().map(move |e| (root, e)))
            .map(|(root, edit)| {
                let text = row_text(edit, root);
                let c = text.color;
                serde_json::json!({
                    "name": text.name,
                    "dir": text.dir,
                    "agent": text.label,
                    "color": format!("#{:02X}{:02X}{:02X}", (c.r * 255.).round() as u8, (c.g * 255.).round() as u8, (c.b * 255.).round() as u8),
                    "deleted": text.deleted,
                    "leaving": edit.leaving,
                    "age_ms": edit.at.elapsed().as_millis() as u64,
                })
            })
            .collect();
        serde_json::json!({
            "remote": self.workspaces.get(self.active_workspace).map(|ws| serde_json::json!({
                "target": ws.remote.as_ref().map(crate::remote::Target::spec),
                "error": ws.remote_error,
                "name": ws.name,
                "files_error": ws.remote_files.error,
                "locked": ws.remote_files.locked,
                "repos": ws.repos.iter().map(|r| serde_json::json!({
                    "branch": r.branch,
                    "changes": r.changes.iter().map(|c| c.path.clone()).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })),
            "remote_ask": self.remote_ask.map(|e| e.map(tr)),
            "settings_focus": self.settings_focused(window),
            "panel_files": files,
            "ai_edits": {
                "visible": shown.is_some(),
                "title": tr("app.files.ai_edits"),
                "count": rows.iter().filter(|r| r["leaving"] == false).count(),
                "folded": self.ai.folded,
                "height": self.ai.height,
                "bounds": self.ai.probes.borrow().iter().map(|(name, b)| serde_json::json!({
                    "name": name,
                    "x": f32::from(b.origin.x),
                    "y": f32::from(b.origin.y),
                    "w": f32::from(b.size.width),
                    "h": f32::from(b.size.height),
                })).collect::<Vec<_>>(),
                "rows": rows,
            },
            "status_bar": self.dump_status_bar(cx),
            "asks": self.asks_dump(window),
            "inbox": self.inbox().iter().map(|(tab, label)| serde_json::json!({ "tab": tab, "label": label })).collect::<Vec<_>>(),
            "unread": self.unread_count(),
            "update": self.updater.read(cx).debug_stage(),
            "active_tab_id": self.active_tab_id(),
            "active_workspace": self.active_workspace,
            "window": { "width": f32::from(size.width), "height": f32::from(size.height) },
            "inspector_width": self.inspector_width,
            "watched": self.ai.watched.iter().map(|(pid, path, offset)| serde_json::json!({
                "pid": pid,
                "file": path.file_name().map(|n| n.to_string_lossy().into_owned()),
                "offset": offset,
            })).collect::<Vec<_>>(),
            "status_height": STATUS_HEIGHT,
            // 보는 편집 탭의 글·스크롤·입력 받음(편집이 되는지 화면을 찍지 않고 본다).
            "editor": self.workspaces.get(self.active_workspace)
                .and_then(|w| w.tabs.get(self.active_tab))
                .and_then(|t| t.editor.as_ref().map(|e| (t, e)))
                .map(|(tab, e)| {
                    let state = e.read(cx);
                    let p = state.cursor_position();
                    let scroll = state.scroll_offset();
                    serde_json::json!({
                        "value": state.value().to_string(),
                        "dirty": tab.dirty,
                        "cursor": [p.line, p.character],
                        "scroll_y": f32::from(scroll.y),
                        "focused": state.focus_handle(cx).is_focused(window),
                        // Hover card text and diagnostics, to check language features without a screenshot.
                        "hover": crate::lsp::overlay_state(e, cx).2,
                        "problems": [crate::lsp::overlay_state(e, cx).0, crate::lsp::overlay_state(e, cx).1],
                        "completions": state.completion_menu_state().items.len(),
                        "lsp": format!("{:?}", crate::lsp::status(e)),
                        "vim": crate::vim::status(e).map(|(m, typed)| format!("{m:?}{typed}")),
                        "read_only": !state.is_editable(),
                    })
                }),
            "tabs": tabs,
            "debug": self.debug_dump(),
            "alerts": self.alerts.iter().map(|a| serde_json::json!({
                "title": a.title,
                "body": a.body,
                "tab": match a.target { Some(crate::notify::Target::Tab(id)) => Some(id), _ => None },
                "ask": a.ask,
                "wait": a.wait,
                "read": a.read,
            })).collect::<Vec<_>>(),
            "menu_open": self.menu.is_some(),
            "first_responder": first_responder(),
            "engine_pages": engine_pages(),
            "engine_spare_layers": engine_spare_layers(),
            "input_method": crate::input_method::state(window, false),
            // 나눠 보기 몫과 방향(경계를 끈 결과를 화면을 찍지 않고 본다).
            "split": self.split_dump(),
            "workspace": self.workspaces.get(self.active_workspace).map(|w| w.root.display().to_string()),
            "agents": self.ai_edit_targets(cx).iter().map(|t| serde_json::json!({
                "agent": t.agent.label(),
                "pid": t.pid,
                "cwd": t.cwd.display().to_string(),
            })).collect::<Vec<_>>(),
            // 탭마다 터미널 스크롤 자리(offset은 보이는 첫 줄, 휠로 위로 가면 줄어든다)와 모드.
            "terminals": self.workspaces.get(self.active_workspace)
                .map(|w| w.tabs.iter().enumerate()
                    .filter_map(|(t, tab)| tab.terminal.as_ref().map(|term| (t, term)))
                    .map(|(t, term)| {
                        let frame = term.read(cx).frame();
                        let (s, m) = (frame.scroll, frame.modes);
                        serde_json::json!({
                            "tab": t,
                            "shown": self.is_shown(self.active_workspace, t),
                            "offset": s.offset,
                            "total": s.total_rows,
                            "rows": s.viewport_rows,
                            "at_bottom": s.at_bottom(),
                            "mouse_reporting": m.mouse_reporting,
                            "alternate_screen": m.alternate_screen,
                            "grid": self.term_links.grid(term.entity_id()),
                        })
                    })
                    .collect::<Vec<_>>()),
            "terminal": self.workspaces.get(self.active_workspace)
                .and_then(|w| w.tabs.get(self.active_tab))
                .and_then(|t| t.terminal.as_ref())
                .map(|t| {
                    let text = t.read(cx).frame().text();
                    let lines: Vec<&str> = text.trim_end().lines().collect();
                    lines[lines.len().saturating_sub(5)..].join("\n")
                }),
        })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn clamps_divider_height() {
        assert_eq!(super::ai_height(10., 500.), super::MIN_HEIGHT);
        assert_eq!(super::ai_height(180., 500.), 180.);
        assert_eq!(super::ai_height(900., 500.), 500.);
        // 창이 너무 낮아도 최소 높이는 지킨다.
        assert_eq!(super::ai_height(100., 20.), super::MIN_HEIGHT);
    }
}

#[cfg(test)]
mod ui_tests {
    use std::time::{Duration, Instant};

    use gpui_kit::TestAppContext;

    use super::super::test_ui::{self, AppWindow};
    use super::{Agent, row_text};
    use crate::ai_edits::Found;

    fn found(root: &std::path::Path, file: &str, tab: usize) -> Found {
        Found {
            agent: Agent::Claude,
            root: root.to_path_buf(),
            path: root.join(file),
            tab,
        }
    }

    fn shown(app: &AppWindow, cx: &mut TestAppContext) -> Vec<String> {
        app.read(cx, |a, _| {
            a.shown_ai_edits()
                .map(|(root, edits)| edits.iter().map(|e| row_text(e, root).name).collect())
                .unwrap_or_default()
        })
    }

    #[gpui_kit::test]
    fn edits_in_the_viewed_workspace_are_listed_newest_first(cx: &mut TestAppContext) {
        let one = test_ui::Repo::new("ai-edits-one");
        let two = test_ui::Repo::new("ai-edits-two");
        std::fs::write(one.work.join("a.rs"), "").unwrap();
        std::fs::write(one.work.join("b.rs"), "").unwrap();
        let app = test_ui::open_app(cx, &[&one.work, &two.work]);
        app.dispatch(cx, crate::shortcuts::ShowFiles);
        let (root, other) = (one.work.clone(), two.work.clone());
        app.act(cx, move |a, _, cx| {
            let now = Instant::now();
            for edit in [found(&root, "a.rs", 7), found(&root, "b.rs", 7), found(&other, "c.rs", 8)] {
                a.ai.owners.insert(edit.path.clone(), edit.tab);
                a.ai.edits.record(edit, now);
            }
            cx.notify();
        });
        assert_eq!(shown(&app, cx), ["b.rs", "a.rs"]);
        assert_eq!(app.read(cx, |a, _| a.ai.owners.get(&one.work.join("a.rs")).copied()), Some(7));
    }

    #[gpui_kit::test]
    fn a_deleted_file_stays_listed_as_deleted(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("ai-edits-gone");
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, crate::shortcuts::ShowFiles);
        let root = repo.work.clone();
        app.act(cx, move |a, _, cx| {
            a.ai.edits.record(found(&root, "gone.rs", 1), Instant::now());
            cx.notify();
        });
        let deleted = app.read(cx, |a, _| {
            let (root, edits) = a.shown_ai_edits().expect("listed");
            row_text(edits[0], root).deleted
        });
        assert!(deleted);
    }

    #[gpui_kit::test]
    fn old_edits_fade_out_of_the_list(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("ai-edits-old");
        std::fs::write(repo.work.join("a.rs"), "").unwrap();
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, crate::shortcuts::ShowFiles);
        let root = repo.work.clone();
        let then = Instant::now();
        app.act(cx, move |a, _, cx| {
            a.ai.edits.record(found(&root, "a.rs", 1), then);
            cx.notify();
        });
        let later = then + Duration::from_secs(3600);
        app.act(cx, move |a, _, _| {
            a.ai.edits.expire(later, true);
        });
        assert_eq!(shown(&app, cx), ["a.rs"], "a fading row is still drawn");
        app.act(cx, move |a, _, _| {
            a.ai.edits.expire(later, true);
        });
        assert!(shown(&app, cx).is_empty());
    }

    #[gpui_kit::test]
    fn folding_and_a_set_height_change_the_section(cx: &mut TestAppContext) {
        let repo = test_ui::Repo::new("ai-edits-fold");
        std::fs::write(repo.work.join("a.rs"), "").unwrap();
        let app = test_ui::open_app(cx, &[&repo.work]);
        app.dispatch(cx, crate::shortcuts::ShowFiles);
        let root = repo.work.clone();
        app.act(cx, move |a, _, cx| {
            a.ai.edits.record(found(&root, "a.rs", 1), Instant::now());
            a.ai.folded = true;
            a.ai.height = Some(super::ai_height(10., 500.));
            cx.notify();
        });
        assert_eq!(app.read(cx, |a, _| a.ai.height), Some(super::MIN_HEIGHT));
        assert_eq!(shown(&app, cx), ["a.rs"], "folding hides rows, not the edit");
    }
}
