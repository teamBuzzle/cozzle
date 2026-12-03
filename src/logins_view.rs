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

/// Master password fields for the vault (Linux, Windows): one to unlock, two to create.
struct Unlock {
    password: Entity<InputState>,
    confirm: Entity<InputState>,
}

#[derive(Default)]
pub struct LoginsPanel {
    form: Option<Form>,
    unlock: Option<Unlock>,
    /// 지우기를 한 번 눌러 확인을 기다리는 항목 (origin, 아이디).
    confirm_delete: Option<(String, String)>,
    error: Option<String>,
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
        if let Some(login) = login {
            let mut set = |state: &Entity<InputState>, value: String, cx: &mut Context<Self>| {
                state.update(cx, |s, cx| s.set_value(value, window, cx));
            };
            set(&form.site, login.origin.clone(), cx);
            set(&form.username, login.username.clone(), cx);
            set(&form.note, login.note.clone(), cx);
            // 고칠 때만 키체인에서 읽는다. 처음이면 macOS가 허락을 물을 수 있다.
            match logins::secret(&login.origin, &login.username) {
                Ok(secret) => {
                    set(&form.password, secret.password, cx);
                    set(&form.totp, secret.totp, cx);
                    let mut form = form;
                    form.loaded = true;
                    self.form = Some(form);
                    cx.notify();
                    return;
                }
                Err(error) => self.error = Some(error),
            }
        }
        self.form = Some(form);
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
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
            if !totp.is_empty() {
                logins::totp_now(&totp)?;
            }
            // 고치는데 비밀값을 못 읽었고 칸도 비었으면 키체인 값을 그대로 둔다.
            let keep = form.old.is_some() && !form.loaded && password.is_empty() && totp.is_empty();
            let secret = (!keep).then(|| Secret {
                password: password.clone(),
                totp: totp.clone(),
            });
            let login = Login {
                origin,
                username,
                note,
                totp: !totp.is_empty(),
            };
            let old = form.old.as_ref().map(|(o, u)| (o.as_str(), u.as_str()));
            logins::upsert(old, login, secret)
        })();
        match result {
            Ok(()) => {
                self.form = None;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
        cx.notify();
    }

    /// Creates the vault (both fields must match) or unlocks it, then clears the fields.
    fn open_vault(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(unlock) = &self.unlock else {
            return;
        };
        let vault = crate::login_vault::shared();
        let password = zeroize::Zeroizing::new(unlock.password.read(cx).value().to_string());
        let result = if vault.exists() {
            vault.unlock(&password)
        } else if unlock.confirm.read(cx).value().as_ref() != password.as_str() {
            Err(tr("logins.vault.mismatch").to_owned())
        } else {
            vault.create(&password)
        };
        for field in [&unlock.password, &unlock.confirm] {
            field.update(cx, |s, cx| s.set_value("", window, cx));
        }
        self.error = result.err();
        cx.notify();
    }

    fn delete(&mut self, origin: &str, username: &str, cx: &mut Context<Self>) {
        self.confirm_delete = None;
        self.error = logins::remove(origin, username).err();
        cx.notify();
    }
}

fn chip(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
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

fn muted(text: impl Into<SharedString>) -> Div {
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
                                this.form = None;
                                this.error = None;
                                cx.notify();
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
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.delete(&origin, &username, cx)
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
                                    .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                            )
                            .child(chip("login-cancel", tr("common.cancel")).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.form = None;
                                    this.error = None;
                                    cx.notify();
                                }),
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
        let creating = !crate::login_vault::shared().exists();
        if self.unlock.is_none() {
            let mut field = |placeholder: &'static str| {
                cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).masked(true))
            };
            let password = field(tr("logins.vault.password"));
            let confirm = field(tr("logins.vault.confirm"));
            self.unlock = Some(Unlock { password, confirm });
        }
        let Some(unlock) = &self.unlock else {
            return root;
        };
        let (password, confirm) = (unlock.password.clone(), unlock.confirm.clone());
        root.child(muted(if creating {
            tr("logins.vault.create_hint")
        } else {
            tr("logins.vault.locked")
        }))
        .child(Input::new(&password).mask_toggle())
        .when(creating, |d| d.child(Input::new(&confirm).mask_toggle()))
        .child(
            div().flex().child(
                chip(
                    "login-unlock",
                    if creating {
                        tr("logins.vault.create")
                    } else {
                        tr("logins.vault.unlock")
                    },
                )
                .bg(theme::accent())
                .on_click(cx.listener(|this, _, window, cx| this.open_vault(window, cx))),
            ),
        )
        .children(self.error.clone().map(|e| {
            div()
                .text_size(px(12.))
                .text_color(theme::deleted())
                .child(e)
        }))
    }
}
