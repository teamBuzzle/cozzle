//! What computer use never does, whoever asks and whatever the person allowed. Pure rules, no system calls.

use std::time::{Duration, Instant};

use super::engine::Rect;
use super::linux_rules;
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
    /// Offers the system passwords to fill in: a password manager, whatever its name.
    pub fills_passwords: bool,
    /// A part of the system or from its store: somebody else than its maker looked at it.
    pub is_vouched: bool,
    /// The team that signed it, ten letters. All zero: none.
    pub team: [u8; 10],
    /// Another of its names is one of a refused app (`names_a_refused_app`).
    pub is_refused: bool,
}

/// Apps that hold secrets, change protections, or can run commands and drive other apps. A `*` at the end takes every
/// id that starts so. Lowercase.
const REFUSED: &[&str] = &[
    // cozzle and its helper.
    "tools.buzzle.*", "test.cozzle.*",
    // Password managers and key stores.
    "com.apple.keychainaccess", "com.apple.passwords*", "com.1password.*", "com.agilebits.*", "com.bitwarden.*",
    "com.lastpass.*", "com.dashlane.*", "org.keepassxc.*", "com.keepersecurity.*", "me.proton.pass*", "in.sinew.enpass*",
    "com.hicknhacksoftware.macpass*", "com.keepassium*", "com.nordpass.*", "com.callpod.*", "com.markmcguill.strongbox*", "com.authy.*", "com.yubico.*",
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
    "com.macromates.textmate*", "com.barebones.bbedit*", "dev.commandline.waveterm*", "com.termius*",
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
    "com.carriez.rustdesk", "com.p5sys.jump*", "com.edovia.screens*",
];

/// The same on Windows, where an id is the name a program was built with, or the package it was installed from.
const REFUSED_ON_WINDOWS: &[&str] = &[
    "cozzle*",
    // Password managers and key stores.
    "keepass*", "1password*", "agilebits.1password*", "bitwarden*", "8bitsolutionsllc.bitwarden*", "lastpass*", "dashlane*",
    "enpass*", "nordpass*", "proton pass*", "protonpass*", "keeper*", "roboform*", "authy*", "yubi*", "gpa.exe", "kleopatra*",
    // System settings, sign-in and permission windows, system screens.
    "systemsettings*", "windows.immersivecontrolpanel_*", "control.exe", "regedit*", "mmc.exe", "msconfig*", "msiexec*",
    "rundll32*", "credentialuibroker*", "credwiz*", "consent.exe", "logonui*", "lockapp*", "microsoft.lockapp_*",
    "microsoft.sechealthui_*", "securityhealth*", "microsoft.windows.shellexperiencehost_*", "shellexperiencehost*",
    "microsoft.windows.startmenuexperiencehost_*", "startmenuexperiencehost*", "microsoftwindows.client.*", "searchhost*",
    "searchapp*", "textinputhost*", "microsoft.windows.search_*", "useraccountcontrolsettings*", "netplwiz*", "optionalfeatures*",
    // Terminals, code editors and anything else with a shell inside.
    "cmd.exe", "powershell*", "pwsh*", "wt.exe", "windowsterminal*", "microsoft.windowsterminal*", "conhost*", "openconsole*",
    "wsl*", "bash.exe", "mintty*", "alacritty*", "wezterm*", "hyper*", "tabby*", "putty*", "kitty*", "mobaxterm*", "termius*",
    "warp*", "code.exe", "code - *", "electron.exe", "vscodium*", "cursor*", "windsurf*", "zed*", "devenv*", "idea*", "rider*",
    "pycharm*", "webstorm*", "goland*", "clion*", "phpstorm*", "rubymine*", "rustrover*", "datagrip*", "studio64*",
    "sublime_text*", "notepad++*", "gvim*", "emacs*", "eclipse*", "claude*", "codex*", "docker desktop*", "winscp*",
    // Script hosts and automation tools.
    "wscript*", "cscript*", "mshta*", "autohotkey*", "autoit*", "pad.*", "microsoft.powerautomatedesktop_*", "powertoys*",
    "microsoft.powertoys*", "raycast*", "flow.launcher*", "listary*", "taskschd*", "python*", "node.exe",
    // Browsers.
    "chrome*", "chromium*", "msedge*", "firefox*", "mozilla.*", "brave*", "opera*", "vivaldi*", "arc.exe", "iexplore*",
    "duckduckgo*", "zen.exe", "librewolf*", "waterfox*",
    // Other computers.
    "mstsc*", "microsoft.remotedesktop*", "msrdc*", "teamviewer*", "anydesk*", "rustdesk*", "vmware*", "virtualbox*",
    "vmconnect*", "vncviewer*", "tvnviewer*", "parsec*", "windowssandbox*",
];

/// Apps an agent may look at but not use: they start other apps, buy, or end programs.
const SEE_ONLY: &[&str] =
    &["com.apple.finder", "com.apple.appstore*", "com.apple.wallet*", "com.apple.passkit*", "com.apple.activitymonitor"];
const SEE_ONLY_ON_WINDOWS: &[&str] = &["explorer.exe", "taskmgr*", "microsoft.windowsstore_*"];

pub fn is_listed(id: &str, list: &[&str]) -> bool {
    let id = id.to_lowercase();
    list.iter().any(|entry| match entry.strip_suffix('*') {
        Some(start) => id.starts_with(start),
        None => id == *entry,
    })
}

/// Whether any name a program goes by on Windows is one of a refused app: its file, its package, or a text its maker
/// wrote into it, such as "Example Password Manager". Long names count at the start of a word, short ones as a whole
/// word: "operating system" is no browser.
pub fn names_a_refused_app(name: &str) -> bool {
    const LONG: usize = 6;
    let low = name.to_lowercase();
    let says = |word: &str, entry: &&str| {
        entry.strip_suffix('*').is_some_and(|start| word == start || (start.len() >= LONG && word.starts_with(start)))
    };
    is_listed(&low, REFUSED_ON_WINDOWS) || words(&low).any(|word| REFUSED_ON_WINDOWS.iter().any(|entry| says(word, entry)))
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
            Refusal::Unidentified if cfg!(windows) => format!(
                "{name} has no signature of a publisher that Windows trusts, so cozzle cannot tell which app it is; ask the user to do this step"
            ),
            Refusal::Unidentified if cfg!(target_os = "linux") => format!(
                "cozzle cannot tell for sure which app {name} is: it is not a program that only an administrator can change, or it runs through another one (a script, a sandbox); ask the user to do this step"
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
    let is_refused = app.traits.is_refused || [REFUSED, REFUSED_ON_WINDOWS].iter().any(|list| is_listed(&app.id, list)) || linux_rules::is_refused(&app.id);
    if is_refused || app.traits.is_browser || app.traits.runs_scripts || app.traits.fills_passwords {
        return Err(Refusal::Never);
    }
    if !app.traits.is_identified {
        return Err(Refusal::Unidentified);
    }
    let is_see_only = [SEE_ONLY, SEE_ONLY_ON_WINDOWS].iter().any(|list| is_listed(&app.id, list)) || linux_rules::is_see_only(&app.id);
    if level == Level::Control && is_see_only {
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
    // Two words in English, of which neither says it alone.
    "log out", "log off", "shut down",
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

/// An identifier as words: `deleteButton` and `btn_delete` both say "delete".
fn spaced(id: &str) -> String {
    let mut out = String::new();
    let mut was_small = false;
    for c in id.chars() {
        if was_small && c.is_uppercase() {
            out.push(' ');
        }
        was_small = c.is_lowercase();
        out.push(c);
    }
    out
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// Whether using a control with these texts needs a confirmation of its own. `in_dialog`: it belongs to a question
/// the app asks, where even "OK" can delete. `ids` are names for programs: the person never sees them, so they can only
/// add a reason to ask, never stand for a name that is missing.
pub fn is_grave(texts: &[&str], ids: &[&str], in_dialog: bool) -> bool {
    let is_blank = texts.iter().all(|t| t.trim().is_empty());
    let is_said = |text: &str| {
        let low = text.to_lowercase();
        words(&low).any(|w| GRAVE_WORDS.contains(&w)) || GRAVE_PARTS.iter().any(|part| low.contains(part))
    };
    let says_grave = texts.iter().any(|text| is_said(text)) || ids.iter().any(|id| is_said(&spaced(id)));
    let is_way_out = || texts.iter().any(|t| WAY_OUT.contains(&t.trim().to_lowercase().as_str()));
    // Without a name nobody can say what it does.
    is_blank || says_grave || (in_dialog && !is_way_out())
}

/// A running process, as far as it tells where a terminal is.
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub pid: i32,
    pub parent: i32,
    /// The app the system holds responsible for it. It stays when the process leaves its parent, as terminal hosts do.
    pub responsible: i32,
    /// The terminal that controls it. 0: none, or it belongs to another user, whose terminal the system does not tell.
    pub terminal: u32,
    /// How long it runs. None: not known.
    pub age: Option<Duration>,
    /// Its program's file name. None: the system tells nothing about it.
    pub name: Option<String>,
}

/// Programs that run commands somebody types or sends.
const SHELLS: &[&str] =
    &["sh", "bash", "zsh", "dash", "ksh", "csh", "tcsh", "fish", "nu", "elvish", "xonsh", "pwsh", "login", "tmux", "screen", "cmd", "powershell", "wsl", "openconsole"];

/// More of them on Windows, where a process does not tell which terminal it is in: programs that run a script, or a shell
/// on another computer.
const SHELLS_ON_WINDOWS: &[&str] = &[
    "bash", "python", "python3", "pythonw", "py", "node", "deno", "bun", "ruby", "perl", "wscript", "cscript", "mshta",
    "ssh", "plink", "telnet", "wslhost", "wslrelay", "winrs", "psexec",
];

fn is_shell(name: &str, on_windows: bool) -> bool {
    let name = name.trim_start_matches('-');
    SHELLS.contains(&name) || (on_windows && SHELLS_ON_WINDOWS.contains(&name))
}

/// Whether a shell, or anything else in a terminal of its own, runs inside the app. Whoever uses such an app can run
/// any command, so nothing else that is refused would hold. A list without the app itself says nothing: then it does.
pub fn runs_terminal(app: i32, all: &[Process]) -> bool {
    /// Many apps run a short script now and then.
    const STAYS: Duration = Duration::from_secs(1);
    let Some(own) = all.iter().find(|p| p.pid == app).map(|p| p.terminal) else { return true };
    let mut inside = vec![app];
    let mut at = 0;
    while let Some(parent) = inside.get(at).copied() {
        let is_new = |p: &&Process| (p.parent == parent || p.responsible == parent) && !inside.contains(&p.pid);
        let more: Vec<i32> = all.iter().filter(is_new).map(|p| p.pid).collect();
        inside.extend(more);
        at += 1;
    }
    // An app that somebody started in a terminal shares that one with its parts.
    let has_terminal = |p: &Process| p.terminal != 0 && p.terminal != own;
    let counts = |p: &Process| match &p.name {
        None => true,
        Some(name) => has_terminal(p) || (is_shell(name, cfg!(windows)) && p.age.is_none_or(|age| age >= STAYS)),
    };
    all.iter().filter(|p| p.pid != app && inside.contains(&p.pid)).any(counts)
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

/// Whether a question has been in plain view long enough to take a yes. A program can lay a window of its own over it
/// that lets clicks through, and so borrow a click meant for something else.
#[derive(Debug)]
pub struct Settled {
    since: Option<Instant>,
    needs: Duration,
}

impl Settled {
    pub fn new(needs: Duration) -> Self {
        Self { since: None, needs }
    }

    /// What was seen just now. Covered, or not on the screen, starts the time again.
    pub fn look(&mut self, is_covered: bool, now: Instant) {
        if is_covered {
            self.since = None;
        } else {
            self.since.get_or_insert(now);
        }
    }

    /// Whether a press at `now` counts. One that comes too early was meant for something else, and more of them may
    /// follow, so it starts the time again too.
    pub fn takes(&mut self, now: Instant) -> bool {
        let is_ready = self.since.is_some_and(|since| now.duration_since(since) >= self.needs);
        if !is_ready && self.since.is_some() {
            self.since = Some(now);
        }
        is_ready
    }
}

/// How long the pointer rests on a button before a click on it says yes. Any program can put the pointer elsewhere, and so
/// borrow a click that the person was about to make at another place. Longer than it takes to notice that and to stop.
pub const POINTER_RESTS: Duration = Duration::from_millis(300);

/// Whether a place on the screen lies in `part` of a window, which counts from the top left of the window.
pub fn is_over(window: &Rect, part: &Rect, x: f64, y: f64) -> bool {
    let (x, y) = (x - window.x - part.x, y - window.y - part.y);
    0. <= x && x < part.w && 0. <= y && y < part.h
}

/// `Settled` for each plain window of a program, by its number.
#[derive(Debug, Default)]
pub struct InView {
    windows: std::collections::HashMap<u32, Settled>,
    looked: Option<Instant>,
}

impl InView {
    /// What was seen just now: each window that is there, and whether something covers it.
    pub fn look(&mut self, windows: &[(u32, bool)], needs: Duration, now: Instant) {
        self.looked = Some(now);
        self.windows.retain(|number, _| windows.iter().any(|(n, _)| n == number));
        for (number, is_covered) in windows {
            self.windows.entry(*number).or_insert_with(|| Settled::new(needs)).look(*is_covered, now);
        }
    }

    /// `Settled::takes` for window `number`. One that was never looked at takes nothing, nor does any when nobody
    /// looked for a while: what happened meanwhile is not known.
    pub fn takes(&mut self, number: u32, now: Instant) -> bool {
        /// A few looks (ten a second).
        const FRESH: Duration = Duration::from_millis(500);
        if self.looked.is_none_or(|looked| now.duration_since(looked) > FRESH) {
            *self = Self::default();
        }
        self.windows.get_mut(&number).is_some_and(|settled| settled.takes(now))
    }
}

/// A window on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OnScreen {
    pub pid: i32,
    pub number: u32,
    pub frame: Rect,
    /// Nothing of it can be seen.
    pub is_clear: bool,
}

/// The process whose window covers window `number`, also in part; 0 when `number` is not on the screen at all. `windows`
/// come front first. Windows of `own` and those `is_system` names, such as the pointer, do not count.
pub fn covering(windows: &[OnScreen], number: u32, own: i32, is_system: impl Fn(i32) -> bool) -> Option<i32> {
    let Some(at) = windows.iter().position(|w| w.number == number) else { return Some(0) };
    let card = windows[at].frame;
    let is_over = |w: &&OnScreen| w.pid != own && !w.is_clear && w.frame.touches(&card) && !is_system(w.pid);
    windows[..at].iter().find(is_over).map(|w| w.pid)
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
            "com.apple.dock", "com.apple.loginwindow", "com.macromates.TextMate.preview", "com.barebones.bbedit",
            "com.hicknhacksoftware.MacPass", "com.termius-dmg.mac",
            "KeePassXC.exe", "cmd.exe", "Microsoft.WindowsTerminal_8wekyb3d8bbwe", "regedit.exe", "SystemSettings.exe",
            "chrome.exe", "AutoHotkey64.exe", "mstsc.exe", "Code - Insiders.exe", "cozzle.exe",
            "keepassxc", "gnome-terminal-server",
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
        let all = [REFUSED, REFUSED_ON_WINDOWS, SEE_ONLY, SEE_ONLY_ON_WINDOWS, GRAVE_WORDS, GRAVE_PARTS, WAY_OUT];
        for entry in all.iter().flat_map(|list| list.iter()) {
            assert_eq!(*entry, entry.to_lowercase(), "would never match");
        }
    }

    #[test]
    fn what_an_app_can_do_counts_when_it_is_not_on_the_list() {
        let with = |traits: Traits| check(&App { traits, ..app("com.example.new") }, Level::See);
        assert_eq!(with(Traits { is_identified: true, is_browser: true, ..Traits::default() }), Err(Refusal::Never));
        assert_eq!(with(Traits { is_identified: true, runs_scripts: true, ..Traits::default() }), Err(Refusal::Never));
        assert_eq!(with(Traits { is_identified: true, fills_passwords: true, ..Traits::default() }), Err(Refusal::Never));
        assert_eq!(with(Traits { is_identified: true, is_refused: true, ..Traits::default() }), Err(Refusal::Never));
        assert_eq!(with(Traits::default()), Err(Refusal::Unidentified));
    }

    #[test]
    fn an_app_with_a_shell_inside_runs_a_terminal() {
        let process = |pid: i32, parent: i32, terminal: u32, name: &str| Process { pid, parent, responsible: pid, terminal, age: Some(Duration::from_secs(5)), name: Some(name.into()) };
        let plain = vec![process(1, 0, 0, "launchd"), process(7, 1, 0, "App"), process(8, 7, 0, "App Helper"), process(30, 1, 5, "zsh")];
        assert!(!runs_terminal(7, &plain), "a shell of somebody else");
        let with = |more: Process| runs_terminal(7, &[plain.clone(), vec![more]].concat());
        assert!(with(process(9, 8, 0, "bash")), "a shell of a part");
        assert!(with(process(9, 8, 6, "vim")), "any program in a terminal of its own");
        assert!(!with(process(9, 8, 0, "worker")));
        assert!(with(Process { responsible: 7, ..process(9, 1, 0, "zsh") }), "one that left its parent");
        assert!(with(Process { responsible: 7, ..process(9, 1, 6, "host") }));
        // Started from a terminal, which it shares with its parts.
        let started = [process(7, 30, 5, "App"), process(8, 7, 5, "App Helper"), process(30, 1, 5, "zsh")];
        assert!(!runs_terminal(7, &started));
        // A broken list can report a circle.
        assert!(!runs_terminal(7, &[process(7, 8, 0, "App"), process(8, 7, 0, "Part")]));
        // A script that just started is no terminal yet, but a program in one is at once.
        let young = |p: Process| Process { age: Some(Duration::from_millis(100)), ..p };
        assert!(!with(young(process(9, 8, 0, "sh"))) && with(young(process(9, 8, 6, "sh"))));
        // One of another user, such as `login`, and one that tells nothing.
        assert!(with(Process { age: None, ..process(9, 8, 0, "login") }));
        assert!(with(Process { name: None, ..process(9, 8, 0, "") }));
        // Without the app in it the list is no answer.
        assert!(runs_terminal(7, &[]) && runs_terminal(7, &[process(1, 0, 0, "launchd")]));
    }

    #[test]
    fn every_name_of_a_program_counts() {
        for name in ["KeePassXC.exe", "KeePassXC Password Manager", "8bitSolutionsLLC.bitwardendesktop_h4e712dmw3xyy", "bitwardendesktop",
            "Opera Internet Browser", "Windows PowerShell", "cozzle"] {
            assert!(names_a_refused_app(name), "{name}");
        }
        for name in ["Microsoft® Windows® Operating System", "Notepad", "NOTEPAD.EXE", "Microsoft.WindowsNotepad_8wekyb3d8bbwe", "Paint", "Calculator"] {
            assert!(!names_a_refused_app(name), "{name}");
        }
        let app = App { traits: Traits { is_identified: true, is_refused: true, ..Traits::default() }, ..app("harmless.exe") };
        assert_eq!(check(&app, Level::See), Err(Refusal::Never));
    }

    #[test]
    fn some_apps_can_only_be_looked_at() {
        for id in ["com.apple.finder", "com.apple.AppStore", "com.apple.ActivityMonitor", "explorer.exe", "Taskmgr.exe", "nautilus"] {
            assert_eq!(check(&app(id), Level::See), Ok(()), "{id}");
            assert_eq!(check(&app(id), Level::Control), Err(Refusal::SeeOnly), "{id}");
        }
    }

    #[test]
    fn grave_controls_are_told_by_their_words_in_every_language() {
        for label in [
            "Send", "Send Message…", "Move to Trash", "Buy now", "Place Order", "보내기", "휴지통으로 이동", "결제하기", "削除",
            "送信する", "发送", "Eliminar", "Excluir", "Löschen", "Envoyer", "Sign Out", "Log Out…", "Log Out “Jo”",
        ] {
            assert!(is_grave(&[label], &[], false), "{label}");
        }
        for label in ["Bold", "New Document", "Show Log", "Zoom Out", "Sender name", "Next", "굵게", "Schrift", "Suivant"] {
            assert!(!is_grave(&[label], &[], false), "{label}");
        }
        assert!(is_grave(&["", "  "], &[], false), "no name says nothing");
        assert!(is_grave(&["Icon", "Delete the note"], &[], false), "any of its texts counts");
    }

    #[test]
    fn a_name_for_programs_is_no_name_but_can_warn() {
        for id in ["_NS:42", "1024", "toolbarButton"] {
            assert!(is_grave(&["", ""], &[id], false), "nobody can say what it does: {id}");
            assert!(!is_grave(&["Bold"], &[id], false), "{id}");
        }
        for id in ["deleteButton", "btn_send", "SubmitOrder", "account.remove"] {
            assert!(is_grave(&["Go"], &[id], false), "{id}");
        }
        assert!(is_grave(&["OK"], &["cancel"], true), "nor is it the way out of a dialog");
    }

    #[test]
    fn a_dialog_asks_for_everything_but_the_way_out() {
        assert!(is_grave(&["OK"], &[], true) && !is_grave(&["OK"], &[], false));
        assert!(!is_grave(&["Cancel"], &[], true) && !is_grave(&["취소"], &[], true));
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
    fn a_card_takes_a_yes_only_after_a_while_in_plain_view() {
        let (needs, start) = (Duration::from_secs(1), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut card = Settled::new(needs);
        assert!(!card.takes(at(5000)), "never seen");
        card.look(false, at(0));
        card.look(false, at(900));
        assert!(!card.takes(at(999)), "a press too early");
        assert!(!card.takes(at(1500)), "starts the time again");
        assert!(card.takes(at(2500)));
        // Something lies over it for a moment.
        card.look(true, at(3000));
        assert!(!card.takes(at(9000)));
        card.look(false, at(9000));
        assert!(!card.takes(at(9500)) && card.takes(at(10_500)));
    }

    #[test]
    fn a_window_of_the_settings_takes_a_press_only_after_a_while_in_plain_view() {
        let (needs, start) = (Duration::from_secs(1), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut view = InView::default();
        assert!(!view.takes(1, at(0)), "nobody looked");
        let watch = |view: &mut InView, windows: &[(u32, bool)], from: u64, to: u64| {
            (from..=to).step_by(100).for_each(|ms| view.look(windows, needs, at(ms)));
        };
        watch(&mut view, &[(1, false), (2, true)], 0, 500);
        assert!(!view.takes(1, at(500)));
        watch(&mut view, &[(1, false), (2, true)], 600, 1500);
        assert!(view.takes(1, at(1500)));
        assert!(!view.takes(2, at(1500)), "covered all the time");
        // Covered until right before the press.
        view.look(&[(1, true)], needs, at(2000));
        view.look(&[(1, false)], needs, at(2100));
        assert!(!view.takes(1, at(2200)));
        // Gone for a moment.
        view.look(&[], needs, at(5000));
        watch(&mut view, &[(1, false)], 5100, 6300);
        assert!(view.takes(1, at(6300)));
        view.look(&[], needs, at(6400));
        view.look(&[(1, false)], needs, at(6500));
        assert!(!view.takes(1, at(6600)));
        // Nobody looked for a while, so the second before that does not count.
        watch(&mut view, &[(1, false)], 7000, 8500);
        assert!(!view.takes(1, at(9100)));
        view.look(&[(1, false)], needs, at(9200));
        assert!(!view.takes(1, at(9300)), "and starts again");
    }

    #[test]
    fn a_window_over_the_card_is_seen() {
        const ME: i32 = 7;
        const SYSTEM: i32 = 1;
        let card = OnScreen { pid: ME, number: 70, frame: Rect { x: 100., y: 100., w: 400., h: 200. }, is_clear: false };
        let over = OnScreen { pid: 9, number: 90, frame: Rect { x: 450., y: 250., w: 300., h: 300. }, is_clear: false };
        let covered = |windows: &[OnScreen]| covering(windows, 70, ME, |pid| pid == SYSTEM);
        assert_eq!(covered(&[over, card]), Some(9), "a corner is enough");
        assert_eq!((covered(&[]), covered(&[over])), (Some(0), Some(0)), "a card that is not on the screen");
        for fine in [
            vec![card, over],
            vec![OnScreen { frame: Rect { x: 600., ..over.frame }, ..over }, card],
            vec![OnScreen { pid: ME, ..over }, card],
            vec![OnScreen { pid: SYSTEM, ..over }, card],
            vec![OnScreen { is_clear: true, ..over }, card],
        ] {
            assert_eq!(covered(&fine), None, "{fine:?}");
        }
    }

    #[test]
    fn levels_have_names() {
        for level in Level::ALL {
            assert_eq!(Level::parse(level.name()), Some(level));
        }
        assert_eq!(Level::parse("always"), None);
        assert!(Level::See < Level::Control);
    }

    #[test]
    fn windows_knows_more_names_that_run_commands() {
        assert!(is_shell("-zsh", false) && is_shell("cmd", true));
        for name in ["python", "node", "ssh", "wscript"] {
            assert!(is_shell(name, true) && !is_shell(name, false), "{name}");
        }
    }

    /// The pointer lands on the button just before a click: that click was meant for another place.
    #[test]
    fn a_click_right_after_the_pointer_came_does_not_count() {
        let (window, button) = (Rect { x: 100., y: 50., w: 400., h: 200. }, Rect { x: 300., y: 150., w: 80., h: 30. });
        assert!(is_over(&window, &button, 400., 200.) && is_over(&window, &button, 479., 229.));
        for (x, y) in [(399., 210.), (480., 210.), (410., 199.), (410., 230.), (310., 160.)] {
            assert!(!is_over(&window, &button, x, y), "{x} {y}");
        }
        let start = Instant::now();
        let after = |ms: u64| start + Duration::from_millis(ms);
        let mut rest = Settled::new(POINTER_RESTS);
        rest.look(true, start);
        assert!(!rest.takes(after(10)), "never there");
        rest.look(false, after(100));
        assert!(!rest.takes(after(250)) && !rest.takes(after(500)), "too early, twice");
        assert!(rest.takes(after(800)));
        rest.look(true, after(900));
        rest.look(false, after(950));
        assert!(!rest.takes(after(1000)), "it went away and came back");
    }
}
