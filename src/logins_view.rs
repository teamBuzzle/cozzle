//! 설정 > 브라우저의 "로그인 정보" 묶음. 사이트별 아이디·비밀번호를 더하고 고치고 지운다.
//! 비밀번호·2단계 인증 비밀값은 `logins`가 키체인에만 둔다. 이 화면은 입력 칸에만 잠깐 들고 있는다.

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

#[derive(Default)]
pub struct LoginsPanel {
    form: Option<Form>,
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = logins::load();
        let root = div().px(px(10.)).py(px(6.)).flex().flex_col().gap(px(8.));
        let header =
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(tr("logins.title"))
                .when(logins::SUPPORTED && self.form.is_none(), |d| {
                    d.child(chip("login-add", tr("logins.add")).on_click(
                        cx.listener(|this, _, window, cx| this.open_form(None, window, cx)),
                    ))
                });
        if !logins::SUPPORTED {
            return root.child(header).child(muted(tr("logins.unsupported")));
        }
        if !crate::policy::current().saved_logins() {
            return root.child(div().child(tr("logins.title"))).child(muted(tr("policy.managed")));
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
                    .child(muted(tr("logins.keychain_note")))
            });

        root.child(header)
            .children(rows)
            .children(form)
            .children(self.error.clone().map(|e| {
                div()
                    .text_size(px(12.))
                    .text_color(theme::deleted())
                    .child(e)
            }))
    }
}
