//! 파일 패널 아래 "AI 편집 중" 묶음. 무엇을 읽는지는 `ai_edits.rs`.

use std::time::Duration;

use super::*;
use crate::ai_edits::{Edit, Edits, Tails, Target};

/// 에이전트가 돌거나 목록에 줄이 있는 동안 기록을 읽는 간격.
const POLL: Duration = Duration::from_millis(500);
/// 아무것도 없을 때 에이전트가 켜졌는지 보는 간격.
const IDLE: Duration = Duration::from_secs(2);
/// 묶음이 길어져도 파일 나무를 가리지 않게 이만큼까지만 키운다.
const MAX_HEIGHT: f32 = 200.;

#[derive(Default)]
pub(super) struct AiEdits {
    pub(super) edits: Edits,
    folded: bool,
}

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
                let Ok(live) = this.update(cx, |this, cx| {
                    let now = std::time::Instant::now();
                    let mut changed = !found.is_empty();
                    for edit in found {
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
                })
            })
            .collect()
    }

    /// 파일 나무 아래 묶음. 보고 있는 워크스페이스에 줄이 없으면 그리지 않는다.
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
        let rows = div()
            .id("ai-edits-rows")
            .max_h(px(MAX_HEIGHT))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(1.))
            .children(edits.iter().map(|edit| self.ai_edit_row(edit, root, cx)));
        let section = div()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .px(px(8.))
            .pt(px(4.))
            .pb(px(8.))
            .border_t_1()
            .border_color(theme::border())
            .child(header)
            .when(!folded, |d| d.child(rows));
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
        let dot = div().size(px(6.)).rounded_full().bg(color);
        let dot = if edit.leaving {
            dot.into_any_element()
        } else {
            // 새로 고친 동안 점이 은은하게 숨 쉰다. "동작 줄이기"면 멈춘 채 그린다.
            dot.with_animation(
                ("ai-edit-pulse", key),
                Animation::new(crate::motion::PULSE)
                    .repeat()
                    .with_easing(crate::motion::ease_in_out),
                |d, t| d.opacity(1. - 0.55 * (t * std::f32::consts::PI).sin()),
            )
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
            .when(!deleted, |r| {
                r.child(crate::motion::hover_fill(theme::row_hover(), 6.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Err(error) = this.open_file(&path, None, true, window, cx) {
                            this.alert(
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
            .and_then(|p| p.strip_prefix(root.canonicalize().ok()?).ok())
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        deleted: !edit.path.exists(),
        label,
        color,
    }
}

#[cfg(debug_assertions)]
impl CozzleApp {
    /// `COZZLE_TEST_INPUT`의 `dump`: 화면을 찍지 않고 "AI 편집 중" 묶음을 확인하려고 그리는 값을 JSON으로 낸다.
    pub(crate) fn test_dump(&self, cx: &App) -> serde_json::Value {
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
            "panel_files": files,
            "ai_edits": {
                "visible": shown.is_some(),
                "title": tr("app.files.ai_edits"),
                "count": rows.iter().filter(|r| r["leaving"] == false).count(),
                "folded": self.ai.folded,
                "rows": rows,
            },
            "status_bar": self.dump_status_bar(cx),
            "workspace": self.workspaces.get(self.active_workspace).map(|w| w.root.display().to_string()),
            "agents": self.ai_edit_targets(cx).iter().map(|t| serde_json::json!({
                "agent": t.agent.label(),
                "pid": t.pid,
                "cwd": t.cwd.display().to_string(),
            })).collect::<Vec<_>>(),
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
