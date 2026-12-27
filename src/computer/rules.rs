//! What computer use never does, whoever asks and whatever the person allowed. Pure rules, no system calls.

pub use crate::marks_rules::{asks_for_secret, plain_line};

/// How far a confirmation goes. Each level includes the ones before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// Reads what the app shows, and marks it.
    See,
    /// Clicks, types and uses menus.
    Control,
}

impl Level {
    const ALL: [Level; 2] = [Level::See, Level::Control];

    pub fn name(self) -> &'static str {
        match self {
            Level::See => "see",
            Level::Control => "control",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.name() == name)
    }
}

/// An app by what its signature proves, never by its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct App {
    pub pid: i32,
    /// When the process started, so that another one with its number is not taken for it.
    pub started: u64,
    /// The bundle id, which the signature confirmed.
    pub id: String,
    /// What the user reads on the confirmation.
    pub name: String,
    pub traits: Traits,
}

/// What the signature and the bundle say about an app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traits {
    /// Signed with a certificate that Apple issued, and the signed identifier is the bundle id.
    pub is_identified: bool,
    /// Opens web addresses.
    pub is_browser: bool,
    /// Runs shell scripts or programs as its documents.
    pub runs_scripts: bool,
}

/// Apps that hold secrets, change protections, or can run commands and drive other apps. A `*` at the end takes every
/// id that starts so. Lowercase.
const REFUSED: &[&str] = &[
    // cozzle and its helper.
    "tools.buzzle.*", "test.cozzle.*",
    // Password managers and key stores.
    "com.apple.keychainaccess", "com.apple.passwords*", "com.1password.*", "com.agilebits.*", "com.bitwarden.*",
    "com.lastpass.*", "com.dashlane.*", "org.keepassxc.*", "com.keepersecurity.*", "me.proton.pass*", "in.sinew.enpass*",
    "com.nordpass.*", "com.callpod.*", "com.markmcguill.strongbox*", "com.authy.*", "com.yubico.*",
    // System settings, sign-in and permission windows, system screens.
    "com.apple.systempreferences*", "com.apple.systemsettings*", "com.apple.securityagent*", "com.apple.loginwindow",
    "com.apple.coreservices.uiagent", "com.apple.usernotificationcenter", "com.apple.notificationcenterui",
    "com.apple.accessibility.*", "com.apple.universalaccess*", "com.apple.installer*", "com.apple.dock*",
    "com.apple.spotlight*", "com.apple.launchpad*", "com.apple.apps.launcher*", "com.apple.controlcenter*",
    "com.apple.systemuiserver", "com.apple.archiveutility", "com.apple.diskutility", "com.apple.migrateassistant*",
    "com.apple.bootcampassistant", "com.apple.directoryutility", "com.apple.siri*",
    // Terminals, code editors and anything else with a shell inside.
    "com.apple.terminal", "com.googlecode.iterm2*", "com.mitchellh.ghostty*", "dev.warp.*", "net.kovidgoyal.kitty",
    "org.alacritty*", "io.alacritty*", "com.github.wez.wezterm*", "co.zeit.hyper*", "org.tabby*", "com.microsoft.vscode*",
    "com.vscodium*", "com.todesktop.*", "com.jetbrains.*", "com.google.android.studio*", "com.apple.dt.*", "dev.zed.*",
    "com.sublimetext.*", "com.panic.nova*", "com.exafunction.*", "org.vim.*", "org.gnu.emacs*", "com.openai.codex*",
    "com.anthropic.*", "com.docker.*", "dev.orbstack.*", "dev.kdrag0n.*", "com.apple.console",
    // Script editors and automation tools.
    "com.apple.scripteditor*", "com.apple.automator*", "com.apple.shortcuts*", "com.stairways.keyboardmaestro*",
    "com.hegenberg.bettertouchtool*", "org.hammerspoon.*", "com.runningwithcrayons.alfred*", "com.raycast.*",
    "com.blacktree.quicksilver", "org.pqrs.*", "com.smileonmymac.textexpander*",
    // Browsers: `cozzle browser` is the way to use a page.
    "com.apple.safari*", "com.google.chrome*", "org.chromium.*", "org.mozilla.*", "com.microsoft.edgemac*",
    "com.brave.browser*", "company.thebrowser.*", "com.operasoftware.*", "com.vivaldi.*", "app.zen-browser.*",
    "com.kagi.*", "com.duckduckgo.*", "org.torproject.*",
    // Other computers.
    "com.apple.screensharing*", "com.apple.remotedesktop*", "com.microsoft.rdc*", "com.teamviewer.*",
    "com.philandro.anydesk", "com.vmware.*", "com.parallels.*", "com.utmapp.*", "org.virtualbox.*", "com.realvnc.*",
    "com.carriez.rustdesk",
];

/// Apps an agent may look at but not use: they start other apps, buy, or end programs.
const SEE_ONLY: &[&str] =
    &["com.apple.finder", "com.apple.appstore*", "com.apple.wallet*", "com.apple.passkit*", "com.apple.activitymonitor"];

fn is_listed(id: &str, list: &[&str]) -> bool {
    let id = id.to_lowercase();
    list.iter().any(|entry| match entry.strip_suffix('*') {
        Some(start) => id.starts_with(start),
        None => id == *entry,
    })
}

/// Why an app stays out of reach. The person is not even asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// On the list, or it can do what the list is about.
    Never,
    /// Nothing proves which app it is.
    Unidentified,
    /// Allowed to look at, not to use.
    SeeOnly,
}

impl Refusal {
    /// For the agent.
    pub fn text(self, name: &str) -> String {
        match self {
            Refusal::Never => format!(
                "{name} is never available to computer use: it holds secrets, changes protections, or can run commands or other apps. Do not look for another way; ask the user to do this step"
            ),
            Refusal::Unidentified => format!(
                "{name} is not signed with a certificate issued by Apple, so cozzle cannot tell which app it is; ask the user to do this step"
            ),
            Refusal::SeeOnly => {
                format!("{name} can only be looked at; ask again without --control, or ask the user to do this step")
            }
        }
    }
}

/// Whether `app` may be used up to `level`, once a person confirms it.
pub fn check(app: &App, level: Level) -> Result<(), Refusal> {
    if is_listed(&app.id, REFUSED) || app.traits.is_browser || app.traits.runs_scripts {
        return Err(Refusal::Never);
    }
    if !app.traits.is_identified {
        return Err(Refusal::Unidentified);
    }
    if level == Level::Control && is_listed(&app.id, SEE_ONLY) {
        return Err(Refusal::SeeOnly);
    }
    Ok(())
}

/// Words on a control that sends, publishes, buys, deletes, shares, installs, signs out or agrees, in the languages of
/// cozzle. These count as whole words; `GRAVE_PARTS` anywhere, for scripts without spaces. A control may do such a
/// thing under another name: nothing can tell then.
const GRAVE_WORDS: &[&str] = &[
    "send", "reply", "forward", "post", "publish", "submit", "buy", "purchase", "pay", "order", "checkout",
    "subscribe", "unsubscribe", "transfer", "donate", "bid", "book", "reserve", "delete", "remove", "erase", "trash",
    "discard", "destroy", "clear", "reset", "revert", "overwrite", "replace", "share", "invite", "upload", "call", "join",
    "install", "uninstall", "update", "sign", "logout", "agree", "accept", "allow", "authorize", "approve", "confirm",
    "grant", "unlock", "deactivate", "print", "move",
    "enviar", "responder", "publicar", "comprar", "pagar", "pedir", "suscribirse", "transferir", "eliminar", "borrar",
    "descartar", "vaciar", "compartir", "invitar", "instalar", "aceptar", "permitir", "autorizar", "aprobar", "confirmar",
    "excluir", "apagar", "remover", "esvaziar", "compartilhar", "convidar", "aceitar", "aprovar", "assinar",
    "senden", "antworten", "veröffentlichen", "absenden", "kaufen", "bezahlen", "zahlen", "bestellen", "abonnieren",
    "überweisen", "löschen", "entfernen", "verwerfen", "leeren", "teilen", "freigeben", "einladen", "installieren",
    "abmelden", "akzeptieren", "zustimmen", "erlauben", "genehmigen", "bestätigen",
    "envoyer", "répondre", "publier", "soumettre", "acheter", "payer", "commander", "abonner", "transférer", "supprimer",
    "effacer", "vider", "partager", "inviter", "installer", "déconnecter", "accepter", "autoriser", "approuver", "confirmer",
];
const GRAVE_PARTS: &[&str] = &[
    "보내", "전송", "발송", "답장", "게시", "발행", "제출", "구매", "결제", "주문", "구독", "이체", "송금", "예약", "삭제",
    "제거", "지우", "비우", "휴지통", "버리", "초기화", "공유", "초대", "업로드", "설치", "로그아웃", "동의", "수락",
    "허용", "승인", "확인", "인쇄", "이동",
    "送信", "返信", "投稿", "公開", "提出", "購入", "支払", "注文", "登録", "振込", "削除", "消去", "ゴミ箱", "破棄", "空に",
    "共有", "招待", "インストール", "ログアウト", "サインアウト", "同意", "承認", "許可", "確認",
    "发送", "回复", "发布", "提交", "购买", "支付", "付款", "订阅", "转账", "删除", "移除", "清空", "废纸篓", "放弃",
    "共享", "分享", "邀请", "安装", "退出登录", "注销", "接受", "允许", "批准", "确认", "确定",
];

/// Words on the way out of a dialog.
const WAY_OUT: &[&str] = &[
    "cancel", "close", "back", "취소", "닫기", "キャンセル", "閉じる", "取消", "关闭", "cancelar", "cerrar", "fechar",
    "abbrechen", "schließen", "annuler", "fermer",
];

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// Whether using a control with these texts needs a confirmation of its own. `in_dialog`: it belongs to a question
/// the app asks, where even "OK" can delete.
pub fn is_grave(texts: &[&str], in_dialog: bool) -> bool {
    let is_blank = texts.iter().all(|t| t.trim().is_empty());
    let says_grave = texts.iter().any(|text| {
        let low = text.to_lowercase();
        words(&low).any(|w| GRAVE_WORDS.contains(&w)) || GRAVE_PARTS.iter().any(|part| low.contains(part))
    });
    let is_way_out = || texts.iter().any(|t| WAY_OUT.contains(&t.trim().to_lowercase().as_str()));
    // Without a name nobody can say what it does.
    is_blank || says_grave || (in_dialog && !is_way_out())
}

/// What an input event says about where it came from.
#[derive(Clone, Copy, Debug)]
pub struct Press {
    /// Mouse button up or key down: what presses a button.
    pub is_press: bool,
    /// The process that made it. 0: a device.
    pub source_pid: i64,
    /// Seconds since the event.
    pub age: f64,
}

/// Whether a person pressed just now, with a real mouse, trackpad or keyboard. A program can press a control without
/// any event, so the last event also has to be recent.
pub fn is_by_person(press: Option<Press>) -> bool {
    /// A control runs right with its event. Older, and the event belongs to something else.
    const FRESH: f64 = 0.5;
    press.is_some_and(|p| p.is_press && p.source_pid == 0 && (0. ..FRESH).contains(&p.age))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str) -> App {
        let traits = Traits { is_identified: true, ..Traits::default() };
        App { pid: 7, started: 1, id: id.into(), name: "An app".into(), traits }
    }

    #[test]
    fn apps_that_hold_secrets_or_can_act_elsewhere_are_refused_at_every_level() {
        for id in [
            "tools.buzzle.cozzle", "tools.buzzle.cozzle.computer", "test.cozzle.x", "com.apple.keychainaccess",
            "com.apple.Passwords", "com.1password.1password", "com.bitwarden.desktop", "com.apple.systempreferences",
            "com.apple.SecurityAgent", "com.apple.Terminal", "com.googlecode.iterm2", "com.apple.ScriptEditor2",
            "com.apple.Automator", "com.apple.shortcuts", "com.apple.Safari", "com.google.Chrome.canary",
            "com.microsoft.VSCode", "com.jetbrains.intellij", "com.apple.dt.Xcode", "com.apple.ScreenSharing",
            "com.apple.dock", "com.apple.loginwindow",
        ] {
            for level in Level::ALL {
                assert_eq!(check(&app(id), level), Err(Refusal::Never), "{id}");
            }
        }
        assert_eq!(check(&app("com.apple.TextEdit"), Level::Control), Ok(()));
        assert_eq!(check(&app("com.kagiration"), Level::See), Ok(()), "only a whole part of an id counts");
    }

    #[test]
    fn the_lists_are_lowercase() {
        let all = [REFUSED, SEE_ONLY, GRAVE_WORDS, GRAVE_PARTS, WAY_OUT];
        for entry in all.iter().flat_map(|list| list.iter()) {
            assert_eq!(*entry, entry.to_lowercase(), "would never match");
        }
    }

    #[test]
    fn what_an_app_can_do_counts_when_it_is_not_on_the_list() {
        let with = |traits: Traits| check(&App { traits, ..app("com.example.new") }, Level::See);
        assert_eq!(with(Traits { is_identified: true, is_browser: true, runs_scripts: false }), Err(Refusal::Never));
        assert_eq!(with(Traits { is_identified: true, is_browser: false, runs_scripts: true }), Err(Refusal::Never));
        assert_eq!(with(Traits::default()), Err(Refusal::Unidentified));
    }

    #[test]
    fn some_apps_can_only_be_looked_at() {
        for id in ["com.apple.finder", "com.apple.AppStore", "com.apple.ActivityMonitor"] {
            assert_eq!(check(&app(id), Level::See), Ok(()), "{id}");
            assert_eq!(check(&app(id), Level::Control), Err(Refusal::SeeOnly), "{id}");
        }
    }

    #[test]
    fn grave_controls_are_told_by_their_words_in_every_language() {
        for label in [
            "Send", "Send Message…", "Move to Trash", "Buy now", "Place Order", "보내기", "휴지통으로 이동", "결제하기", "削除",
            "送信する", "发送", "Eliminar", "Excluir", "Löschen", "Envoyer", "Sign Out",
        ] {
            assert!(is_grave(&[label], false), "{label}");
        }
        for label in ["Bold", "New Document", "Sender name", "Next", "굵게", "Schrift", "Suivant"] {
            assert!(!is_grave(&[label], false), "{label}");
        }
        assert!(is_grave(&["", "  "], false), "no name says nothing");
        assert!(is_grave(&["Icon", "Delete the note"], false), "any of its texts counts");
    }

    #[test]
    fn a_dialog_asks_for_everything_but_the_way_out() {
        assert!(is_grave(&["OK"], true) && !is_grave(&["OK"], false));
        assert!(!is_grave(&["Cancel"], true) && !is_grave(&["취소"], true));
    }

    #[test]
    fn only_a_fresh_press_on_a_device_is_a_person() {
        let real = Press { is_press: true, source_pid: 0, age: 0.01 };
        assert!(is_by_person(Some(real)));
        assert!(!is_by_person(Some(Press { source_pid: 4711, ..real })), "another program made it");
        assert!(!is_by_person(Some(Press { is_press: false, ..real })), "the pointer only moved");
        for age in [0.5, 60., -1., f64::NAN] {
            assert!(!is_by_person(Some(Press { age, ..real })), "{age}");
        }
        assert!(!is_by_person(None), "pressed without an event");
    }

    #[test]
    fn levels_have_names() {
        for level in Level::ALL {
            assert_eq!(Level::parse(level.name()), Some(level));
        }
        assert_eq!(Level::parse("always"), None);
        assert!(Level::See < Level::Control);
    }
}
