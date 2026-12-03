//! Open Remote Folder: the address field at the top of the sidebar, the connection error row with Retry,
//! and the "local only" note in panels that read local files. The ssh side is in `crate::remote`.

use super::*;
use crate::remote::Target;

impl CozzleApp {
    /// Opens the address field (`user@host:/path`).
    pub(super) fn ask_remote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !crate::policy::current().remote_workspaces() {
            return self.alert(tr("policy.off"), String::new(), false);
        }
        self.remote_ask = Some(None);
        self.remote_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        let focus = self.remote_input.read(cx).focus_handle(cx);
        focus.focus(window, cx);
        cx.notify();
    }

    /// Enter in the address field: check the address with the local ssh, then open the workspace.
    /// A bad address keeps the field open with the reason under it.
    pub(super) fn commit_remote(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.remote_ask.is_none() {
            return;
        }
        if !crate::policy::current().remote_workspaces() {
            self.remote_ask = None;
            cx.notify();
            return self.alert(tr("policy.off"), String::new(), false);
        }
        let text = self.remote_input.read(cx).value().to_string();
        // ponytail: `ssh -G` runs on the UI thread; it reads only local config and returns at once.
        let opened = Target::parse(&text)
            .and_then(|t| crate::remote::check(&t).map(|_| t))
            .and_then(|t| self.open_remote(t).ok_or("remote.error.invalid"));
        match opened {
            Ok(()) => {
                self.remote_ask = None;
                self.focus_active(window, cx);
            }
            Err(key) => self.remote_ask = Some(Some(key)),
        }
        cx.notify();
    }

    /// Opens `target` as a workspace, or shows it if it is already open. None without a runtime folder.
    fn open_remote(&mut self, target: Target) -> Option<()> {
        let root = target.root()?;
        let w = match self.ws_index(&root) {
            Some(w) => w,
            None => {
                self.workspaces.push(Workspace::open_remote(target)?);
                self.workspaces.len() - 1
            }
        };
        self.workspaces[w].open = true;
        self.select_tab(w, 0);
        Some(())
    }

    /// Retry: a new terminal reconnects; the error goes until that one fails too.
    pub(super) fn retry_remote(&mut self, w: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.workspaces[w].remote_error = None;
        self.workspaces[w].open = true;
        self.open_tab(w, TabKind::Shell);
        self.ensure_terminal(window, cx);
        cx.notify();
    }

    /// The address field at the top of the workspace list, with the last error under it.
    pub(super) fn remote_input_row(&self) -> Option<AnyElement> {
        let error = self.remote_ask.as_ref()?;
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .px(px(6.))
                .py(px(4.))
                .child(
                    div()
                        .h(px(ROW_HEIGHT))
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(icon("server", 14., theme::text_muted()))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .child(Input::new(&self.remote_input)),
                        ),
                )
                .children(error.map(|key| {
                    div()
                        .pl(px(21.))
                        .text_size(px(theme::TEXT_SMALL))
                        .text_color(theme::deleted())
                        .child(tr(key))
                }))
                .into_any_element(),
        )
    }

    /// Under a remote workspace whose last terminal could not connect: the reason and Retry.
    pub(super) fn remote_error_row(
        &self,
        index: usize,
        ws: &Workspace,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let error = ws.remote_error.as_ref()?;
        Some(
            div()
                .h(px(ROW_HEIGHT))
                .flex()
                .items_center()
                .gap(px(6.))
                .pl(px(20.))
                .pr(px(6.))
                .text_size(px(theme::TEXT_SMALL))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .truncate()
                        .text_color(theme::deleted())
                        .child(error.clone()),
                )
                .child(
                    div()
                        .id(("remote-retry", index))
                        .h(px(theme::CONTROL_H))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .rounded(px(theme::RADIUS_CONTROL))
                        .bg(theme::control())
                        .cursor_pointer()
                        .hover(|s| s.bg(theme::control_hover()))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.retry_remote(index, window, cx)
                        }))
                        .child(tr("remote.retry")),
                )
                .into_any_element(),
        )
    }
}

/// Files, Source Control and Search read local files, so a remote workspace shows this instead.
pub(super) fn local_only() -> AnyElement {
    div()
        .p(px(16.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(div().text_color(theme::text_secondary()).child(tr("remote.local_only")))
        .into_any_element()
}
