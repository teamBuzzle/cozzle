//! The "SSH logins" group in Settings > Terminal: add, edit, delete, test and open saved SSH logins.
//! It follows the browser logins' panel. Typed secrets stay in the fields until saved; saved ones are
//! never read back.

use std::collections::HashMap;

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::tr;
use crate::logins;
use crate::logins_view::{Unlock, UsesStore, chip, muted};
use crate::ssh_kind;
use crate::ssh_logins::{self, Method, SshLogin};
use crate::theme;

/// The window opens tabs; the panel only says which.
pub enum SshAction {
    Connect(SshLogin),
    /// A Files tab.
    Files(SshLogin),
}

struct Form {
    /// The login being edited.
    old: Option<SshLogin>,
    method: Method,
    name: Entity<InputState>,
    host: Entity<InputState>,
    port: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    key: Entity<InputState>,
    passphrase: Entity<InputState>,
    jump: Entity<InputState>,
    /// Hosts of the ssh config, shown while choosing one.
    hosts: Option<Vec<String>>,
    /// Offer Forget host key; off once it was forgotten.
    can_forget: bool,
    /// The host key was just forgotten.
    forgot: bool,
}

enum TestState {
    Running,
    /// What to add to "Sign-in works", if anything, or why it failed. What the server allows is in `ssh_kind`,
    /// where a terminal can correct it.
    Done(Result<Option<&'static str>, String>),
}

#[derive(Default)]
pub struct SshPanel {
    form: Option<Form>,
    unlock: Option<Unlock>,
    /// Name of the login whose Delete was pressed once.
    confirm_delete: Option<String>,
    /// The last test of each login, by name.
    tests: HashMap<String, TestState>,
    error: Option<String>,
    waiting: Option<Task<()>>,
}

impl UsesStore for SshPanel {
    fn waiting(&mut self) -> &mut Option<Task<()>> {
        &mut self.waiting
    }

    fn error(&mut self) -> &mut Option<String> {
        &mut self.error
    }
}

impl EventEmitter<SshAction> for SshPanel {}

/// A row's action without its name in view, so that all of them stay on one line in every language.
fn icon_chip(id: impl Into<ElementId>, name: &str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .hover(|s| s.bg(theme::segment_on()))
        .aria_label(label)
        .tooltip(crate::app::tip(label))
        .child(crate::app::icon(name, 14., theme::text_secondary()))
}

impl SshPanel {
    fn open_form(&mut self, login: Option<&SshLogin>, window: &mut Window, cx: &mut Context<Self>) {
        let keep = |had: bool, empty: &'static str| if had { tr("ssh.placeholder.keep") } else { empty };
        let mut input = |placeholder: &'static str, masked: bool| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).masked(masked))
        };
        let had = |method: Method| login.is_some_and(|l| l.method == method && l.has_secret());
        let optional = tr("ssh.optional");
        let form = Form {
            old: login.cloned(),
            method: login.map_or_else(Method::default, |l| l.method),
            name: input(optional, false),
            host: input("example.com", false),
            port: input("22", false),
            user: input("", false),
            password: input(keep(had(Method::Password), ""), true),
            key: input("~/.ssh/id_ed25519", false),
            passphrase: input(keep(had(Method::Key), optional), true),
            jump: input("user@host:22", false),
            hosts: None,
            can_forget: login.is_some_and(SshLogin::has_secret),
            forgot: false,
        };
        self.error = None;
        // An answer for another form must not close this one.
        self.waiting = None;
        self.form = Some(form);
        if let Some(login) = login {
            self.fill(login, window, cx);
        }
        cx.notify();
    }

    fn fill(&mut self, login: &SshLogin, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &mut self.form else {
            return;
        };
        form.method = login.method;
        for (field, value) in [
            (&form.name, login.name.clone()),
            (&form.host, login.host.clone()),
            (&form.port, login.port.to_string()),
            (&form.user, login.user.clone()),
            (&form.key, login.key.clone()),
            (&form.jump, login.jump.clone()),
        ] {
            field.update(cx, |s, cx| s.set_value(value, window, cx));
        }
    }

    fn set_method(&mut self, method: Method, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.form {
            form.method = method;
        }
        cx.notify();
    }

    /// Shows or hides the ssh config's hosts.
    fn toggle_hosts(&mut self, cx: &mut Context<Self>) {
        if let Some(form) = &mut self.form {
            form.hosts = match form.hosts {
                Some(_) => None,
                None => Some(ssh_logins::config_hosts()),
            };
        }
        cx.notify();
    }

    /// Fills the form in from a config host, once `ssh -G` read the config in the background.
    fn pick_host(&mut self, host: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(name) = self.form.as_ref().map(|f| f.name.entity_id()) else {
            return;
        };
        let host = host.to_owned();
        let found = cx.background_spawn(async move { ssh_logins::from_config(&host) });
        cx.spawn_in(window, async move |this, cx| {
            let found = found.await;
            this.update_in(cx, |this, window, cx| {
                // Not a form that was opened since.
                if this.form.as_ref().is_some_and(|f| f.name.entity_id() == name && f.hosts.is_some()) {
                    this.picked_host(found, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn picked_host(&mut self, found: Option<SshLogin>, window: &mut Window, cx: &mut Context<Self>) {
        match found {
            Some(login) => {
                self.fill(&login, window, cx);
                self.error = None;
            }
            None => self.error = Some(tr("remote.error.host").into()),
        }
        if let Some(form) = &mut self.form {
            form.hosts = None;
        }
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.refuses_while_waiting(cx) {
            return;
        }
        let Some(form) = &self.form else {
            return;
        };
        let value = |state: &Entity<InputState>| state.read(cx).value().trim().to_owned();
        let port = value(&form.port);
        let login = SshLogin {
            name: value(&form.name),
            host: value(&form.host),
            // An unreadable port becomes 0, which `checked` refuses.
            port: if port.is_empty() { 22 } else { port.parse().unwrap_or(0) },
            user: value(&form.user),
            method: form.method,
            key: value(&form.key),
            passphrase: false,
            jump: value(&form.jump),
        };
        let field = match form.method {
            Method::Key => &form.passphrase,
            _ => &form.password,
        };
        let secret = zeroize::Zeroizing::new(field.read(cx).value().to_string());
        let old = form.old.clone();
        let saving = ssh_logins::upsert(old.clone(), login, Some(secret));
        self.wait(saving, window, cx, |this, (), _, _| {
            this.form = None;
            this.tests.remove(&old.unwrap_or_default().name);
        });
    }

    fn delete(&mut self, login: &SshLogin, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_delete = None;
        if !self.refuses_while_waiting(cx) {
            self.tests.remove(&login.name);
            self.wait(ssh_logins::remove(login.clone()), window, cx, |_, (), _, _| {});
        }
        cx.notify();
    }

    fn forget_host_key(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let dest = self.form.as_ref().and_then(|f| f.old.as_ref()).map(SshLogin::dest);
        let Some(dest) = dest.filter(|_| !self.refuses_while_waiting(cx)) else {
            return;
        };
        self.wait(ssh_logins::pin_host_key(&dest, ""), window, cx, |this, (), _, _| {
            if let Some(form) = &mut this.form {
                (form.can_forget, form.forgot) = (false, true);
            }
        });
    }

    /// Signs in in the background, finds out what the server allows and shows the result in the row.
    fn test(&mut self, login: SshLogin, cx: &mut Context<Self>) {
        if matches!(self.tests.get(&login.name), Some(TestState::Running)) {
            return;
        }
        let name = login.name.clone();
        self.tests.insert(name.clone(), TestState::Running);
        cx.spawn(async move |this, cx| {
            let result = cx.background_spawn(async move { crate::ssh_auth::test(&login) }).await;
            this.update(cx, |this, cx| {
                this.tests.insert(name, TestState::Done(result.map(|tested| tested.warning)));
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Presses `test` or `connect` in the row of the login `name` (`test_input`).
    #[cfg(debug_assertions)]
    pub fn debug_press(&mut self, action: &str, name: &str, cx: &mut Context<Self>) {
        let login = ssh_logins::load().into_iter().find(|l| l.name == name);
        match (action, login) {
            ("test", Some(login)) => self.test(login, cx),
            ("connect", Some(login)) => cx.emit(SshAction::Connect(login)),
            _ => eprintln!("ssh-row: no {action} {name}"),
        }
    }

    /// The result each row shows, by login name: "running", "ok" or the error. What the server allows is in
    /// `cozzle ssh list`.
    #[cfg(debug_assertions)]
    pub fn debug_tests(&self) -> serde_json::Value {
        let text = |state: &TestState| match state {
            TestState::Running => "running".to_owned(),
            TestState::Done(Ok(None)) => "ok".to_owned(),
            TestState::Done(Ok(Some(warning))) => format!("ok, {warning}"),
            TestState::Done(Err(error)) => format!("error: {error}"),
        };
        self.tests.iter().map(|(name, state)| (name.clone(), text(state).into())).collect::<serde_json::Map<_, _>>().into()
    }

    fn row_actions(&self, i: usize, login: &SshLogin, cx: &Context<Self>) -> Div {
        let row = div().flex().items_center().gap(px(2.));
        let name = login.name.clone();
        if self.confirm_delete.as_ref() == Some(&name) {
            let gone = login.clone();
            return row
                .child(
                    chip(("ssh-delete-confirm", i), tr("logins.delete"))
                        .bg(theme::deleted())
                        .on_click(cx.listener(move |this, _, window, cx| this.delete(&gone, window, cx))),
                )
                .child(chip(("ssh-delete-cancel", i), tr("common.cancel")).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.confirm_delete = None;
                        cx.notify();
                    },
                )));
        }
        let (connect, files, test, edit) = (login.clone(), login.clone(), login.clone(), login.clone());
        row.when(crate::policy::current().remote_workspaces(), |d| {
            d.child(chip(("ssh-connect", i), tr("ssh.connect")).on_click(cx.listener(
                move |_, _, _, cx| cx.emit(SshAction::Connect(connect.clone())),
            )))
            .child(icon_chip(("ssh-sftp", i), "folder-sync", "SFTP").on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(SshAction::Files(files.clone()))
            })))
            .child(icon_chip(("ssh-test", i), "plug-zap", tr("ssh.test")).on_click(cx.listener(
                move |this, _, _, cx| this.test(test.clone(), cx),
            )))
        })
        .child(icon_chip(("ssh-edit", i), "pencil", tr("logins.edit")).on_click(cx.listener(
            move |this, _, window, cx| this.open_form(Some(&edit), window, cx),
        )))
        .child(icon_chip(("ssh-delete", i), "trash", tr("logins.delete")).on_click(cx.listener(
            move |this, _, _, cx| {
                this.confirm_delete = Some(name.clone());
                cx.notify();
            },
        )))
    }

    fn row(&self, i: usize, login: &SshLogin, cx: &Context<Self>) -> Div {
        let mut detail = vec![login.dest(), tr(method_label(login.method)).to_owned()];
        if !login.jump.is_empty() {
            detail.push(crate::i18n::tr_args("ssh.via", &[("host", &login.jump)]));
        }
        let works = |kind: Option<ssh_kind::Kind>, warning: Option<&'static str>| {
            let words = [Some(tr("ssh.test_ok")), kind.map(ssh_kind::Kind::label), warning];
            let color = if warning.is_some() { theme::modified() } else { theme::added() };
            muted(words.into_iter().flatten().collect::<Vec<_>>().join(" · ")).text_color(color)
        };
        let kind = ssh_kind::known(login);
        let test = match self.tests.get(&login.name) {
            Some(TestState::Running) => Some(muted(tr("ssh.testing"))),
            Some(TestState::Done(Ok(warning))) => Some(works(kind, *warning)),
            Some(TestState::Done(Err(error))) => {
                let text = if error.is_empty() { tr("remote.error.connect").into() } else { error.clone() };
                Some(muted(text).text_color(theme::deleted()))
            }
            // A terminal that ended at once found it out.
            None => kind.map(|kind| works(Some(kind), None)),
        };
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(160.))
                    .flex()
                    .flex_col()
                    .child(div().truncate().text_size(px(12.)).child(crate::app::one_line(&login.name, 200)))
                    .child(muted(detail.join(" · ")))
                    .children(test),
            )
            .child(self.row_actions(i, login, cx))
    }

    fn error_line(&self) -> Option<Div> {
        let error = self.error.clone()?;
        Some(div().text_size(px(12.)).text_color(theme::deleted()).child(error))
    }

    fn form_card(&self, form: &Form, cx: &Context<Self>) -> Div {
        let field = |label: &'static str, state: &Entity<InputState>, masked: bool| {
            let input = Input::new(state);
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(muted(tr(label)))
                .child(if masked { input.mask_toggle() } else { input })
        };
        let segment = |method: Method| {
            let on = form.method == method;
            chip(method.id(), tr(method_label(method)))
                .h(px(22.))
                .px(px(6.))
                .bg(if on { theme::segment_on() } else { theme::segment_track() })
                .on_click(cx.listener(move |this, _, _, cx| this.set_method(method, cx)))
        };
        let has_secret = form.method != Method::Agent;
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(10.))
            .rounded(px(8.))
            .bg(theme::selection())
            .when(form.old.is_none(), |d| {
                d.child(div().flex().child(
                    chip("ssh-pick", tr("ssh.pick"))
                        .bg(theme::control())
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_hosts(cx))),
                ))
            })
            .children(form.hosts.as_ref().map(|hosts| self.host_list(hosts, cx)))
            .child(field("ssh.field.name", &form.name, false))
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(field("ssh.field.host", &form.host, false))
                    .child(field("ssh.field.port", &form.port, false).flex_none().w(px(68.))),
            )
            .child(field("ssh.field.user", &form.user, false))
            .child(
                div().flex().flex_col().gap(px(4.)).child(muted(tr("ssh.field.method"))).child(
                    div().flex().child(
                        div()
                            .flex()
                            .flex_wrap()
                            .min_w(px(0.))
                            .p(px(2.))
                            .gap(px(2.))
                            .rounded(px(theme::RADIUS_CONTROL))
                            .bg(theme::segment_track())
                            .child(segment(Method::Password))
                            .child(segment(Method::Key))
                            .child(segment(Method::Agent)),
                    ),
                ),
            )
            .when(form.method == Method::Password, |d| {
                d.child(field("logins.field.password", &form.password, true))
            })
            .when(form.method == Method::Key, |d| {
                d.child(field("ssh.field.key", &form.key, false))
                    .child(field("ssh.field.passphrase", &form.passphrase, true))
            })
            .child(field("ssh.field.jump", &form.jump, false))
            .children(self.error_line())
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(4.))
                    .child(
                        chip("ssh-save", tr("common.save"))
                            .bg(theme::accent())
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                    )
                    .child(chip("ssh-cancel", tr("common.cancel")).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.form = None;
                            this.error = None;
                            cx.notify();
                        },
                    )))
                    .when(form.can_forget, |d| {
                        d.child(div().flex_1()).child(
                            chip("ssh-forget-key", tr("ssh.forget_key"))
                                .on_click(cx.listener(|this, _, window, cx| this.forget_host_key(window, cx))),
                        )
                    })
                    .when(form.forgot, |d| d.child(div().flex_1()).child(muted(tr("ssh.forgot_key")))),
            )
            .when(has_secret, |d| {
                d.child(muted(tr(if cfg!(target_os = "macos") {
                    "ssh.keychain_note"
                } else {
                    "ssh.vault_note"
                })))
            })
    }

    fn host_list(&self, hosts: &[String], cx: &Context<Self>) -> Div {
        if hosts.is_empty() {
            return muted(tr("ssh.no_hosts"));
        }
        div().child(
            div()
                .id("ssh-hosts")
                .max_h(px(120.))
                .overflow_y_scroll()
                .flex()
                .flex_wrap()
                .gap(px(4.))
                .children(hosts.iter().enumerate().map(|(i, host)| {
                    let name = host.clone();
                    chip(("ssh-host", i), "").child(host.clone()).on_click(cx.listener(
                        move |this, _, window, cx| this.pick_host(&name, window, cx),
                    ))
                })),
        )
    }
}

pub fn method_label(method: Method) -> &'static str {
    match method {
        Method::Password => "logins.field.password",
        Method::Key => "ssh.field.key",
        Method::Agent => "ssh.method.agent",
    }
}

impl Render for SshPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().px(px(10.)).py(px(6.)).flex().flex_col().gap(px(8.));
        if !crate::policy::current().saved_logins() {
            return root.child(div().child(tr("ssh.title"))).child(muted(tr("policy.managed")));
        }
        let locked = !logins::unlocked();
        let header = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(div().flex_1().min_w(px(0.)).truncate().child(tr("ssh.title")))
            .when(!locked && self.form.is_none(), |d| {
                d.child(chip("ssh-add", tr("logins.add")).flex_shrink_0().on_click(
                    cx.listener(|this, _, window, cx| this.open_form(None, window, cx)),
                ))
            });
        if locked {
            let unlock = self.unlock.get_or_insert_with(|| Unlock::new(window, cx));
            let open = cx.listener(|this, _: &ClickEvent, window, cx| {
                match this.unlock.as_ref().map(|u| u.open(window, cx)) {
                    Some(Ok(work)) => this.wait(work, window, cx, |_, (), _, _| {}),
                    Some(Err(error)) => this.error = Some(error),
                    None => {}
                }
                cx.notify();
            });
            return unlock.render(root.child(header), open).children(self.error_line());
        }
        let list = ssh_logins::load();
        root.child(header)
            .children(list.iter().enumerate().map(|(i, login)| self.row(i, login, cx)))
            .children(self.form.as_ref().map(|form| self.form_card(form, cx)))
            // With a form open, the error is above its Save button.
            .children(self.form.is_none().then(|| self.error_line()).flatten())
    }
}
