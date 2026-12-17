//! 설정 > 브라우저의 "로그인 정보" 묶음. 사이트별 아이디·비밀번호를 더하고 고치고 지운다.
//! 비밀번호·2단계 인증 비밀값은 `logins`가 키체인(macOS)이나 암호화한 보관함(Linux, Windows)에만 둔다.
//! 이 화면은 입력 칸에만 잠깐 들고 있는다. On Linux and Windows the vault must be unlocked here first.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::i18n::tr;
use crate::logins::{self, Login, Secret};
use crate::theme;

/// 더하기·고치기 칸.
struct Form {
    /// 고치는 중이면 고치기 전 (origin, 아이디).
    old: Option<(String, String)>,
    site: Entity<InputState>,
    username: Entity<InputState>,
    password: Entity<InputState>,
    totp: Entity<InputState>,
    note: Entity<InputState>,
    /// 고칠 때 키체인에서 비밀값을 읽어 칸에 채웠는지. 못 읽었으면 비워 둔 칸은 그대로 둔다는 뜻이다.
    loaded: bool,
}

/// Master password fields for the vault (Linux, Windows): one to unlock, two to create. The SSH logins
/// use them too.
pub struct Unlock {
    password: Entity<InputState>,
    confirm: Entity<InputState>,
}

impl Unlock {
    pub fn new(window: &mut Window, cx: &mut App) -> Self {
        let mut field = |placeholder: &'static str| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).masked(true))
        };
        Self {
            password: field(tr("logins.vault.password")),
            confirm: field(tr("logins.vault.confirm")),
        }
    }

    /// Creates the vault (both fields must match) or unlocks it, then clears the fields.
    pub fn open(&self, window: &mut Window, cx: &mut App) -> Result<Task<Result<(), String>>, String> {
        let vault = crate::login_vault::shared();
        let password = zeroize::Zeroizing::new(self.password.read(cx).value().to_string());
        let matches = self.confirm.read(cx).value().as_ref() == password.as_str();
        for field in [&self.password, &self.confirm] {
            field.update(cx, |s, cx| s.set_value("", window, cx));
        }
        if !vault.exists() && !matches {
            return Err(tr("logins.vault.mismatch").to_owned());
        }
        // Deriving the key is slow on purpose.
        Ok(cx.background_executor().spawn(async move {
            if vault.exists() { vault.unlock(&password) } else { vault.create(&password) }?;
            logins::keep_consents();
            Ok(())
        }))
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.password.read(cx).focus_handle(cx).focus(window, cx);
    }

    /// The fields and one button, which should call `open`.
    pub fn render(
        &self,
        root: Div,
        on_open: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Div {
        let creating = !crate::login_vault::shared().exists();
        let (hint, label) = match creating {
            true => ("logins.vault.create_hint", "logins.vault.create"),
            false => ("logins.vault.locked_here", "logins.vault.unlock"),
        };
        root.child(muted(tr(hint)))
            .child(Input::new(&self.password).mask_toggle())
            .when(creating, |d| d.child(Input::new(&self.confirm).mask_toggle()))
            .child(div().flex().child(
                chip("login-unlock", tr(label)).bg(theme::accent()).on_click(on_open),
            ))
    }
}

#[derive(Default)]
pub struct LoginsPanel {
    form: Option<Form>,
    unlock: Option<Unlock>,
    /// 지우기를 한 번 눌러 확인을 기다리는 항목 (origin, 아이디).
    confirm_delete: Option<(String, String)>,
    error: Option<String>,
    /// Work the secret store has not finished. One at a time: the store may be asking the user.
    waiting: Option<Task<()>>,
    /// What it waits for only fills the form, so closing the form ends the wait.
    reading: bool,
}

/// A settings panel that saves and reads secrets. The store can take long, so one thing at a time and never
/// on the UI thread.
pub trait UsesStore: Sized + 'static {
    /// Work the secret store has not finished.
    fn waiting(&mut self) -> &mut Option<Task<()>>;
    fn error(&mut self) -> &mut Option<String>;
    fn starts_waiting(&mut self) {}

    /// Waits for the store without blocking the window, then hands its answer to `done`.
    fn wait<T: 'static>(
        &mut self,
        work: impl Future<Output = Result<T, String>> + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
    ) {
        *self.error() = None;
        self.starts_waiting();
        let task = cx.spawn_in(window, async move |this, cx| {
            let mut work = Box::pin(work);
            let timer = cx.background_executor().timer(std::time::Duration::from_secs(2));
            let first = smol::future::or(async { Some((&mut work).await) }, async {
                timer.await;
                None
            });
            let result = match first.await {
                Some(result) => result,
                None => {
                    let note = |this: &mut Self, cx: &mut Context<Self>| {
                        *this.error() = Some(tr("logins.waiting").to_owned());
                        cx.notify();
                    };
                    this.update(cx, note).ok();
                    work.await
                }
            };
            this.update_in(cx, |this, window, cx| {
                *this.waiting() = None;
                *this.error() = None;
                match result {
                    Ok(value) => done(this, value, window, cx),
                    Err(error) => *this.error() = Some(error),
                }
                cx.notify();
            })
            .ok();
        });
        *self.waiting() = Some(task);
        cx.notify();
    }

    /// True while the store is busy with something else, which the panel then says.
    fn refuses_while_waiting(&mut self, cx: &mut Context<Self>) -> bool {
        let busy = self.waiting().is_some();
        if busy {
            *self.error() = Some(tr("logins.waiting").to_owned());
            cx.notify();
        }
        busy
    }
}

impl UsesStore for LoginsPanel {
    fn waiting(&mut self) -> &mut Option<Task<()>> {
        &mut self.waiting
    }

    fn error(&mut self) -> &mut Option<String> {
        &mut self.error
    }

    fn starts_waiting(&mut self) {
        self.reading = false;
    }
}

impl LoginsPanel {
    fn open_form(&mut self, login: Option<&Login>, window: &mut Window, cx: &mut Context<Self>) {
        let mut input = |placeholder: &str, masked: bool, cx: &mut Context<Self>| {
            let placeholder = placeholder.to_owned();
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .masked(masked)
            })
        };
        let editing = login.is_some();
        let keep = tr("logins.placeholder.keep");
        let form = Form {
            old: login.map(|l| (l.origin.clone(), l.username.clone())),
            site: input("https://example.com", false, cx),
            username: input(tr("logins.placeholder.username"), false, cx),
            password: input(
                if editing {
                    keep
                } else {
                    tr("logins.field.password")
                },
                true,
                cx,
            ),
            totp: input(tr("logins.placeholder.totp"), true, cx),
            note: input(tr("logins.placeholder.note"), false, cx),
            loaded: false,
        };
        self.error = None;
        // An answer for another form must not land in this one.
        self.waiting = None;
        if let Some(login) = login {
            let mut set = |state: &Entity<InputState>, value: String, cx: &mut Context<Self>| {
                state.update(cx, |s, cx| s.set_value(value, window, cx));
            };
            set(&form.site, login.origin.clone(), cx);
            set(&form.username, login.username.clone(), cx);
            set(&form.note, login.note.clone(), cx);
            // 고칠 때만 키체인에서 읽는다. 처음이면 macOS가 허락을 물을 수 있다.
            self.form = Some(form);
            let read = logins::secret(&login.origin, &login.username);
            self.wait(read, window, cx, |this, mut secret, window, cx| {
                let Some(form) = &mut this.form else {
                    return;
                };
                form.loaded = true;
                // What the user typed meanwhile stays.
                for (state, value) in [(&form.password, &mut secret.password), (&form.totp, &mut secret.totp)] {
                    if state.read(cx).value().is_empty() {
                        let value = std::mem::take(value);
                        state.update(cx, |s, cx| s.set_value(value, window, cx));
                    }
                }
            });
            self.reading = true;
            return;
        }
        self.form = Some(form);
        cx.notify();
    }

    fn close_form(&mut self, cx: &mut Context<Self>) {
        self.form = None;
        self.error = None;
        if self.reading {
            self.waiting = None;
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
        let (site, username, note) = (value(&form.site), value(&form.username), value(&form.note));
        let password = form.password.read(cx).value().to_string();
        let totp = value(&form.totp);
        let result = (|| {
            let origin = logins::origin_of(&site).ok_or(tr("logins.error.bad_site"))?;
            if username.is_empty() {
                return Err(tr("logins.error.need_username").to_owned());
            }
            if form.old.is_none() && password.is_empty() {
                return Err(tr("logins.error.need_password").to_owned());
            }
            // One value alone would erase the saved other one, which the form could not show.
            if form.old.is_some() && !form.loaded && password.is_empty() != totp.is_empty() {
                return Err(tr("logins.error.not_loaded").to_owned());
            }
            if !totp.is_empty() {
                logins::totp_now(&totp)?;
            }
            // 고치는데 비밀값을 못 읽었고 칸도 비었으면 키체인 값을 그대로 둔다.
            let keep = form.old.is_some() && !form.loaded && password.is_empty() && totp.is_empty();
            let secret = (!keep).then(|| Secret {
                password: password.clone(),
                totp: totp.clone(),
                seal: String::new(),
            });
            let login = Login {
                origin,
                username,
                note,
                totp: !totp.is_empty(),
            };
            Ok(logins::upsert(form.old.clone(), login, secret))
        })();
        match result {
            Ok(saving) => self.wait(saving, window, cx, |this, (), _, _| this.form = None),
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }

    fn open_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.unlock.as_ref().map(|u| u.open(window, cx)) {
            Some(Ok(work)) => self.wait(work, window, cx, |_, (), _, _| {}),
            Some(Err(error)) => self.error = Some(error),
            None => {}
        }
        cx.notify();
    }

    fn delete(&mut self, origin: &str, username: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.confirm_delete = None;
        if !self.refuses_while_waiting(cx) {
            self.wait(logins::remove(origin.into(), username.into()), window, cx, |_, (), _, _| {});
        }
        cx.notify();
    }
}

pub fn chip(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .text_size(px(12.))
        .bg(theme::selection())
        .hover(|s| s.bg(theme::segment_on()))
        .child(label)
}

pub fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .text_color(theme::text_muted())
        .child(text.into())
}

impl Render for LoginsPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = logins::load();
        let root = div().px(px(10.)).py(px(6.)).flex().flex_col().gap(px(8.));
        if !crate::policy::current().saved_logins() {
            return root.child(div().child(tr("logins.title"))).child(muted(tr("policy.managed")));
        }
        let unlocked = logins::unlocked();
        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .child(tr("logins.title"))
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .when(unlocked && self.form.is_none(), |d| {
                        d.child(chip("login-add", tr("logins.add")).on_click(
                            cx.listener(|this, _, window, cx| this.open_form(None, window, cx)),
                        ))
                    })
                    .when(unlocked && !cfg!(target_os = "macos"), |d| {
                        d.child(chip("login-lock", tr("logins.vault.lock")).on_click(
                            cx.listener(|this, _, _, cx| {
                                crate::login_vault::shared().lock();
                                this.close_form(cx);
                            }),
                        ))
                    }),
            );
        if !unlocked {
            return self.render_locked(root.child(header), window, cx);
        }

        let rows = list.iter().enumerate().map(|(i, login)| {
            let key = (login.origin.clone(), login.username.clone());
            let deleting = self.confirm_delete.as_ref() == Some(&key);
            let actions =
                if deleting {
                    let (origin, username) = key.clone();
                    div()
                        .flex()
                        .gap(px(4.))
                        .child(
                            chip(("login-delete-confirm", i), tr("logins.delete"))
                                .bg(theme::deleted())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.delete(&origin, &username, window, cx)
                                })),
                        )
                        .child(
                            chip(("login-delete-cancel", i), tr("common.cancel")).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.confirm_delete = None;
                                    cx.notify();
                                }),
                            ),
                        )
                } else {
                    let edit = login.clone();
                    div()
                        .flex()
                        .gap(px(4.))
                        .child(
                            chip(("login-edit", i), tr("logins.edit")).on_click(cx.listener(
                                move |this, _, window, cx| this.open_form(Some(&edit), window, cx),
                            )),
                        )
                        .child(chip(("login-delete", i), tr("logins.delete")).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.confirm_delete = Some(key.clone());
                                cx.notify();
                            }),
                        ))
                };
            let mut detail = vec![login.username.clone()];
            if login.totp {
                detail.push(tr("logins.two_factor").into());
            }
            if !login.note.is_empty() {
                detail.push(login.note.clone());
            }
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w(px(0.))
                        .flex()
                        .flex_col()
                        .child(div().text_size(px(12.)).child(login.origin.clone()))
                        .child(muted(detail.join(" · "))),
                )
                .child(actions)
        });

        let form =
            self.form.as_ref().map(|form| {
                let field = |label: &'static str, state: &Entity<InputState>, masked: bool| {
                    let input = Input::new(state);
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(muted(label))
                        .child(if masked { input.mask_toggle() } else { input })
                };
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(theme::selection())
                    .child(field(tr("logins.field.site"), &form.site, false))
                    .child(field(tr("logins.field.username"), &form.username, false))
                    .child(field(tr("logins.field.password"), &form.password, true))
                    .child(field(tr("logins.field.totp"), &form.totp, true))
                    .child(field(tr("logins.field.note"), &form.note, false))
                    .child(
                        div()
                            .flex()
                            .gap(px(4.))
                            .child(
                                chip("login-save", tr("common.save"))
                                    .bg(theme::accent())
                                    .on_click(cx.listener(|this, _, window, cx| this.save(window, cx))),
                            )
                            .child(chip("login-cancel", tr("common.cancel")).on_click(
                                cx.listener(|this, _, _, cx| this.close_form(cx)),
                            )),
                    )
                    .child(muted(if cfg!(target_os = "macos") {
                        tr("logins.keychain_note")
                    } else {
                        tr("logins.vault_note")
                    }))
            });

        // Sites answered "Never for this site" on the save bar.
        let never = logins::never_list();
        let never = (!never.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(muted(tr("logins.never.title")))
                .children(never.into_iter().enumerate().map(|(i, origin)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .truncate()
                                .text_size(px(12.))
                                .child(origin.clone()),
                        )
                        .child(chip(("login-never-remove", i), tr("logins.never.remove")).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.error = logins::set_never(&origin, false).err();
                                cx.notify();
                            }),
                        ))
                }))
        });

        root.child(header)
            .children(rows)
            .children(never)
            .children(form)
            .children(self.error.clone().map(|e| {
                div()
                    .text_size(px(12.))
                    .text_color(theme::deleted())
                    .child(e)
            }))
    }
}

impl LoginsPanel {
    /// The locked vault: master password (and its repeat when there is no vault yet) and one button.
    fn render_locked(&mut self, root: Div, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let unlock = self.unlock.get_or_insert_with(|| Unlock::new(window, cx));
        let open = cx.listener(|this, _: &ClickEvent, window, cx| this.open_vault(window, cx));
        unlock.render(root, open).children(self.error.clone().map(|e| {
            div()
                .text_size(px(12.))
                .text_color(theme::deleted())
                .child(e)
        }))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use super::{Login, LoginsPanel, Secret, tr};
    use crate::app::test_ui::{self, wait_until};
    use crate::logins::fake_store;

    #[gpui_kit::test]
    fn the_form_opens_while_the_password_store_asks_the_user(cx: &mut TestAppContext) {
        test_ui::init(cx);
        // The store answers from its own thread.
        cx.executor().allow_parking();
        let login =
            Login { origin: "https://form.test".into(), username: "a".into(), note: String::new(), totp: true };
        let account = "https://form.test a";
        let password = crate::login_vault::tests::new_password();
        fake_store::set("", account, &Secret { password: password.clone(), totp: "code".into(), seal: String::new() }).unwrap();
        fake_store::hold(account, true);
        let window = cx.add_window(|_, _| LoginsPanel::default());
        window.update(cx, |panel, window, cx| panel.open_form(Some(&login), window, cx)).unwrap();
        // The form is there and takes input while the store waits.
        window
            .update(cx, |panel, window, cx| {
                let form = panel.form.as_ref().expect("open");
                assert!(!form.loaded && panel.waiting.is_some());
                form.totp.clone().update(cx, |s, cx| s.set_value("typed", window, cx));
                panel.save(window, cx);
                assert!(panel.form.is_some(), "nothing is saved before the old secret is known");
            })
            .unwrap();
        cx.executor().advance_clock(std::time::Duration::from_secs(3));
        wait_until(cx, window.into(), |cx| {
            window.update(cx, |p, _, _| p.error.as_deref() == Some(tr("logins.waiting"))).unwrap()
        });
        fake_store::hold(account, false);
        wait_until(cx, window.into(), |cx| window.update(cx, |p, _, _| p.waiting.is_none()).unwrap());
        window
            .update(cx, |panel, _, cx| {
                let form = panel.form.as_ref().expect("still open");
                assert_eq!(form.password.read(cx).value().as_ref(), password);
                assert_eq!(form.totp.read(cx).value().as_ref(), "typed", "what the user typed stays");
                assert!(form.loaded && panel.error.is_none());
            })
            .unwrap();
    }
    fn login(site: &str) -> Login {
        Login { origin: site.into(), username: "a".into(), note: String::new(), totp: true }
    }

    #[gpui_kit::test]
    fn one_new_value_does_not_erase_the_other_unread_one(cx: &mut TestAppContext) {
        test_ui::init(cx);
        cx.executor().allow_parking();
        // Nothing in the store for this login: the read fails, as when the user denies access.
        let window = cx.add_window(|_, _| LoginsPanel::default());
        for new_password in [true, false] {
            window.update(cx, |p, window, cx| p.open_form(Some(&login("https://unread.test")), window, cx)).unwrap();
            wait_until(cx, window.into(), |cx| window.update(cx, |p, _, _| p.waiting.is_none()).unwrap());
            window
                .update(cx, |panel, window, cx| {
                    let form = panel.form.as_ref().expect("open");
                    assert!(!form.loaded && panel.error.is_some());
                    let (field, value) =
                        if new_password { (&form.password, "new") } else { (&form.totp, "JBSWY3DPEHPK3PXP") };
                    field.clone().update(cx, |s, cx| s.set_value(value, window, cx));
                    panel.save(window, cx);
                    assert_eq!(panel.error.as_deref(), Some(tr("logins.error.not_loaded")));
                    assert!(panel.waiting.is_none() && panel.form.is_some(), "nothing is written");
                })
                .unwrap();
        }
    }

    #[gpui_kit::test]
    fn cancel_ends_a_pending_read_and_a_refused_delete_says_why(cx: &mut TestAppContext) {
        test_ui::init(cx);
        cx.executor().allow_parking();
        let account = "https://cancel.test a";
        fake_store::set("", account, &Secret { password: crate::login_vault::tests::new_password(), totp: String::new(), seal: String::new() }).unwrap();
        fake_store::hold(account, true);
        let window = cx.add_window(|_, _| LoginsPanel::default());
        window
            .update(cx, |panel, window, cx| {
                panel.open_form(Some(&login("https://cancel.test")), window, cx);
                panel.delete("https://other.test", "a", window, cx);
                assert_eq!(panel.error.as_deref(), Some(tr("logins.waiting")));
                panel.close_form(cx);
                assert!(panel.waiting.is_none() && panel.form.is_none() && panel.error.is_none());
                // A started delete goes on when a form closes.
                panel.delete("https://cancel.test", "a", window, cx);
                panel.close_form(cx);
                assert!(panel.waiting.is_some());
            })
            .unwrap();
        fake_store::hold(account, false);
        wait_until(cx, window.into(), |cx| window.update(cx, |p, _, _| p.waiting.is_none()).unwrap());
        assert!(fake_store::get("", account).is_err(), "deleted");
    }
}
