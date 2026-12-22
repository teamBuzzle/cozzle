//! 브라우저 탭의 사이트별 로그인 정보.
//!
//! 목록(사이트 origin·아이디·메모·2단계 인증 여부)만 `~/.config/cozzle/logins.json`에 평문으로 둔다.
//! Passwords and two-factor (TOTP) secrets go to the macOS Keychain (generic password, service
//! "Cozzle Browser Login", account "origin username"), and on Linux and Windows to the encrypted
//! vault (`login_vault`), never to the system password store. 비밀값은 파일·로그·CLI 출력에 남기지 않는다.
//! 채우기는 origin이 정확히 같을 때만 한다(하위 도메인·http/https가 다르면 다른 사이트다).

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::ext_consent as consent;

/// Service name of the Keychain items. A debug build has its own, so that no test can reach the user's.
fn service() -> String {
    #[cfg(debug_assertions)]
    if let Ok(name) = std::env::var("COZZLE_KEYCHAIN_SERVICE") {
        return name;
    }
    if cfg!(debug_assertions) { "Cozzle Browser Login (debug)" } else { "Cozzle Browser Login" }.into()
}

/// 저장한 로그인 한 건. 비밀값은 담지 않는다.
#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    pub origin: String,
    pub username: String,
    pub note: String,
    /// 2단계 인증 비밀값도 키체인에 있는지.
    pub totp: bool,
}

/// 키체인에 넣는 비밀값.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Secret {
    pub password: String,
    pub totp: String,
    /// Key of the ledger of consents to extensions that this login goes by (`ext_consent::Ledger`). Empty in a
    /// form and in a login an older version saved.
    pub seal: String,
}

impl Secret {
    /// Overwrites the secret in memory. Dropping it does the same.
    pub fn wipe(&mut self) {
        use zeroize::Zeroize as _;
        self.password.zeroize();
        self.totp.zeroize();
        self.seal.zeroize();
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.wipe();
    }
}

/// Runs `work` on the thread that owns the secret store. The store can wait for as long as the system asks
/// the user for keychain access, so nothing here may run on the UI thread. One thread keeps writes in order.
/// A `read` nobody waits for any more is skipped, and an answer nobody waits for is dropped (and wiped).
pub fn in_store<T: Send + 'static>(
    read: bool,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> impl Future<Output = Result<T, String>> + Send + 'static {
    type Job = Box<dyn FnOnce() + Send>;
    #[cfg(not(test))]
    static JOBS: std::sync::OnceLock<std::sync::mpsc::Sender<Job>> = std::sync::OnceLock::new();
    let (sender, receiver) = smol::channel::bounded(1);
    let job: Job = Box::new(move || {
        if !(read && sender.is_closed()) {
            sender.try_send(work()).ok();
        }
    });
    // Tests run side by side, and one of them holds the store back.
    #[cfg(test)]
    {
        let dir = crate::settings::test_dir();
        std::thread::spawn(move || {
            fake_store::DIR.set(Some(dir));
            job();
        });
    }
    #[cfg(not(test))]
    {
        let jobs = JOBS.get_or_init(|| {
            let (jobs, queue) = std::sync::mpsc::channel::<Job>();
            let run = move || {
                for job in queue {
                    // A panic must not take the store away from later jobs. Its caller gets an error.
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).ok();
                }
            };
            std::thread::Builder::new().name("cozzle-logins".into()).spawn(run).ok();
            jobs
        });
        jobs.send(job).ok();
    }
    async move { receiver.recv().await.unwrap_or_else(|_| Err(crate::i18n::tr("logins.waiting").into())) }
}

fn path() -> Option<PathBuf> {
    // Tests never read or write the user's list. A store thread uses the folder of the test that asked.
    #[cfg(test)]
    if let Some(dir) = fake_store::DIR.with_borrow(Clone::clone).or_else(|| Some(crate::settings::test_dir())) {
        return Some(dir.join("logins.json"));
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config/cozzle/logins.json"))
}

/// 사이트 주소를 origin(`scheme://host[:port]`)으로 바꾼다. 스킴이 없으면 https다.
/// 기본 포트는 지우고 호스트는 소문자로 둔다. http·https가 아니거나 호스트가 없으면 None.
pub fn origin_of(url: &str) -> Option<String> {
    let url = url.trim();
    let (scheme, rest) = match url.split_once("://") {
        Some((scheme, rest)) => (scheme.to_ascii_lowercase(), rest),
        None => ("https".to_owned(), url),
    };
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?.to_ascii_lowercase();
    // `user@host`는 받지 않는다. 보이는 이름과 실제 호스트가 달라 속기 쉽다.
    if host.is_empty() || host.contains('@') || host.contains(char::is_whitespace) {
        return None;
    }
    let host = match host.rsplit_once(':') {
        // 포트 없는 IPv6 `[::1]`
        _ if host.starts_with('[') && host.ends_with(']') => host,
        Some((name, port)) => {
            if name.is_empty() || port.is_empty() || !port.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            let default =
                (scheme == "https" && port == "443") || (scheme == "http" && port == "80");
            if default { name.to_owned() } else { host }
        }
        None => host,
    };
    Some(format!("{scheme}://{host}"))
}

/// Saved logins, or none when the organization turned them off.
pub fn load() -> Vec<Login> {
    if !crate::policy::current().saved_logins() {
        return Vec::new();
    }
    load_file()
}

fn load_file() -> Vec<Login> {
    path()
        .and_then(|p| fs::read_to_string(p).ok())
        .map_or_else(Vec::new, |text| parse(&text))
}

/// 목록 파일을 읽는다. 아는 칸만 받는다(에이전트 허락 같은 값이 적혀 있어도 버린다).
fn parse(text: &str) -> Vec<Login> {
    let value: Value = serde_json::from_str(text).unwrap_or_default();
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            Some(Login {
                origin: origin_of(item["origin"].as_str()?)?,
                username: item["username"].as_str()?.to_owned(),
                note: item["note"].as_str().unwrap_or_default().to_owned(),
                totp: item["totp"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

fn save(list: &[Login]) -> Result<(), String> {
    let path = path().ok_or(crate::i18n::tr("logins.error.no_home"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let items: Vec<Value> = list
        .iter()
        .map(|l| {
            json!({
                "origin": l.origin,
                "username": l.username,
                "note": l.note,
                "totp": l.totp,
            })
        })
        .collect();
    let text = serde_json::to_string_pretty(&items).map_err(|e| e.to_string())?;
    if !path.exists() {
        fs::write(&path, "[]").map_err(|e| e.to_string())?;
    }
    // The UI reads the list while the store thread writes it. A linked file stays a link.
    let file = dunce::canonicalize(&path).map_err(|e| e.to_string())?;
    crate::search::write_atomic(&file, &text)
}

/// 그 origin에 정확히 맞는 로그인들.
pub fn for_origin(origin: &str) -> Vec<Login> {
    load().into_iter().filter(|l| l.origin == origin).collect()
}

/// One saved login.
pub fn find(origin: &str, username: &str) -> Option<Login> {
    for_origin(origin).into_iter().find(|l| l.username == username)
}

fn account(origin: &str, username: &str) -> String {
    format!("{origin} {username}")
}

/// 로그인을 더하거나 고친다. `old`는 고치기 전 (origin, 아이디)이다.
/// `secret`이 None이면 키체인의 비밀값을 그대로 둔다(사이트·아이디가 바뀌면 옮긴다).
pub fn upsert(
    old: Option<(String, String)>,
    login: Login,
    secret: Option<Secret>,
) -> impl Future<Output = Result<(), String>> + Send + 'static {
    in_store(false, move || upsert_now(old.as_ref().map(|(o, u)| (o.as_str(), u.as_str())), login, secret))
}

/// Save or Update on the save bar. An update keeps the note and the two-factor secret.
pub fn save_offered(
    origin: String,
    username: String,
    mut secret: Secret,
    update: bool,
) -> impl Future<Output = Result<(), String>> + Send + 'static {
    in_store(false, move || {
        let saved = for_origin(&origin).into_iter().find(|l| update && l.username == username);
        let Some(login) = saved else {
            return upsert_now(None, Login { origin, username, note: String::new(), totp: false }, Some(secret));
        };
        secret.totp = std::mem::take(&mut secret_now(&origin, &username)?.totp);
        upsert_now(Some((&origin, &username)), login, Some(secret))
    })
}

/// What `cozzle browser login edit` changes. What is None stays.
pub struct Change {
    pub username: Option<String>,
    pub note: Option<String>,
    /// Without a two-factor secret the saved one stays.
    pub secret: Option<Secret>,
}

impl Change {
    pub fn is_empty(&self) -> bool {
        self.username.is_none() && self.note.is_none() && self.secret.is_none()
    }

    /// Whether the login exists and can take the change. An error never holds a secret.
    pub fn check(&self, origin: &str, username: &str) -> Result<(), String> {
        let saved = for_origin(origin);
        if !saved.iter().any(|l| l.username == username) {
            return Err("no such login; see `cozzle browser logins`".into());
        }
        if let Some(new) = &self.username {
            if new.is_empty() {
                return Err(crate::i18n::tr("logins.error.need_username").into());
            }
            if new != username && saved.iter().any(|l| l.username == *new) {
                return Err(crate::i18n::tr("logins.error.duplicate").into());
            }
        }
        if let Some(secret) = &self.secret {
            if secret.password.is_empty() {
                return Err(crate::i18n::tr("logins.error.need_password").into());
            }
            if !secret.totp.is_empty() {
                totp_now(&secret.totp)?;
            }
        }
        Ok(())
    }
}

/// Changes a saved login on its own site, unless a login changed after `changes()` gave `since`.
pub fn edit(
    origin: String,
    username: String,
    mut change: Change,
    since: u64,
) -> impl Future<Output = Result<(), String>> + Send + 'static {
    in_store(false, move || {
        unchanged(since)?;
        change.check(&origin, &username)?;
        let mut login = for_origin(&origin)
            .into_iter()
            .find(|l| l.username == username)
            .ok_or("the login is gone")?;
        if let Some(secret) = &mut change.secret
            && secret.totp.is_empty()
            && login.totp
        {
            secret.totp = std::mem::take(&mut secret_now(&origin, &username)?.totp);
        }
        login.username = change.username.take().unwrap_or(login.username);
        login.note = change.note.take().unwrap_or(login.note);
        upsert_now(Some((&origin, &username)), login, change.secret.take())
    })
}

static CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub const CHANGED: &str = "the login changed while the user was asked; try again";

/// Goes up with every change of a login. `Login` does not tell that only the password changed.
pub fn changes() -> u64 {
    CHANGES.load(std::sync::atomic::Ordering::SeqCst)
}

/// Counts a change when it ends, so who read the number before that sees another one later.
struct Counted;

impl Drop for Counted {
    fn drop(&mut self) {
        CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Only on the store thread: there no other change can come between this and the write.
fn unchanged(since: u64) -> Result<(), String> {
    if changes() == since { Ok(()) } else { Err(CHANGED.into()) }
}

fn upsert_now(old: Option<(&str, &str)>, login: Login, secret: Option<Secret>) -> Result<(), String> {
    let _counted = Counted;
    if !crate::policy::current().saved_logins() {
        return Err(crate::i18n::tr("policy.off").into());
    }
    let mut list = load_file();
    if clashes(&list, &login, old) {
        return Err(crate::i18n::tr("logins.error.duplicate").into());
    }
    let moved = old.filter(|(o, u)| (*o, *u) != (login.origin.as_str(), login.username.as_str()));
    let secret = match (secret, old) {
        (Some(secret), _) => Some(secret),
        (None, Some((o, u))) if moved.is_some() => Some(store::get(&service(), &account(o, u))?),
        _ => None,
    };
    // A card was about the login as it was, also when the write below fails.
    if secret.is_some() {
        for (o, u) in old.into_iter().chain([(login.origin.as_str(), login.username.as_str())]) {
            revoke_agent(o, u);
        }
    }
    let mut login = login;
    if let Some(mut secret) = secret {
        login.totp = !secret.totp.trim().is_empty();
        if secret.seal.is_empty() {
            // Without a key the login only asks for the consents once more.
            secret.seal = settle(None).map(|ledger| ledger.key.to_string()).unwrap_or_default();
        }
        let saved = store::replace(&service(), &account(&login.origin, &login.username), &secret);
        secret.wipe();
        saved?;
    }
    match old.and_then(|(o, u)| list.iter().position(|l| l.origin == o && l.username == u)) {
        Some(i) => list[i] = login,
        None => list.push(login),
    }
    save(&list)?;
    // Last, so that an error here leaves no new login without its row.
    moved.map_or(Ok(()), |(o, u)| store::delete(&service(), &account(o, u)))
}

/// The store's account of the ledger. Never equal to a login's.
const LEDGER: &str = "extension consents";

/// Not for a `None` from the list, which says nothing: then the ledger counts as absent too.
fn read_ledger() -> Option<consent::Ledger> {
    let is_there = store::accounts(&service())?.iter().any(|a| a == LEDGER);
    let text = is_there.then(|| store::get(&service(), LEDGER).ok())??;
    consent::Ledger::parse(&text.password)
}

/// Writes the consents of this run into the ledger, and with `keep` ends all that are not in it. All logins must
/// go by the ledger that is there. If one does not, or cannot be read, the ledger does not count.
/// Then a new one with only the consents of this run takes its place, and the logins get its
/// key. A login that cannot be written keeps the old key, goes by no ledger and asks for the consents again.
/// The system may not ask the user here. The limits are in the wiki (Security and privacy).
// ponytail: another running cozzle that saves a password between the read and the write of `link` loses it. A lock
// file would close that.
fn settle(keep: Option<&std::collections::BTreeSet<String>>) -> Result<consent::Ledger, String> {
    let unreadable = || crate::i18n::tr_args("logins.error.keychain_read", &[("error", &"")]);
    let _quiet = store::quietly().ok_or_else(unreadable)?;
    let accounts = store::accounts(&service()).ok_or_else(unreadable)?;
    // SSH logins are in the same vault. No page gets one.
    let logins: Vec<(&String, Result<Secret, String>)> = accounts
        .iter()
        .filter(|account| account.starts_with("http"))
        .map(|account| (account, store::get(&service(), account)))
        .collect();
    let go_by = |key: &str| logins.iter().all(|(_, login)| login.as_ref().is_ok_and(|login| login.seal == key));
    let found = read_ledger().filter(|ledger| !logins.is_empty() && go_by(&ledger.key));
    let is_new = found.is_none();
    let before = found.clone();
    let mut ledger = found.map_or_else(consent::Ledger::new, Ok)?;
    ledger.agreed.extend(consent::fresh());
    let was_agreed = ledger.agreed.clone();
    if let Some(keep) = keep {
        ledger.agreed.retain(|of| keep.contains(of));
    }
    if before.as_ref() != Some(&ledger) {
        let text = Secret { password: ledger.to_text(), totp: String::new(), seal: String::new() };
        store::replace(&service(), LEDGER, &text)?;
    }
    if is_new {
        for (account, login) in logins {
            if let Ok(mut login) = login {
                link(account, &mut login, &ledger).ok();
            }
        }
    }
    if let Some(keep) = keep {
        consent::end_all_but(keep, &ledger, &was_agreed)?;
    }
    consent::settled(&ledger.agreed);
    Ok(ledger)
}

/// Lets a login go by `ledger`, in an item of cozzle's own (`store::replace`). When that cannot be stored, the
/// login stays as it was.
fn link(account: &str, secret: &mut Secret, ledger: &consent::Ledger) -> Result<(), String> {
    let old = zeroize::Zeroizing::new(std::mem::replace(&mut secret.seal, ledger.key.to_string()));
    store::replace(&service(), account, secret).inspect_err(|_| secret.seal.clone_from(&old))
}

/// Writes the consents the user gave in this run into the ledger. With a locked vault that waits until it is open.
pub fn keep_consents() {
    drop(in_store(false, || {
        keep_consents_now();
        Ok(())
    }));
}

fn keep_consents_now() {
    if consent::is_pending() && unlocked() && crate::policy::current().saved_logins() && !load_file().is_empty() {
        settle(None).ok();
    }
}

/// Ends every consent but those in `keep`, before the user's removal or replacement of an item. An error means
/// that nothing ended, so the item has to stay.
pub fn end_consents(
    keep: std::collections::BTreeSet<String>,
) -> impl Future<Output = Result<(), String>> + Send + 'static {
    in_store(false, move || {
        if locked() {
            return Err(crate::i18n::tr("logins.vault.locked").into());
        }
        let is_empty = !unlocked() || store::accounts(&service()).is_some_and(|all| all.is_empty());
        if is_empty {
            // Nothing in the store goes by a consent.
            return consent::end_all_but(&keep, &consent::Ledger::new()?, &Default::default());
        }
        settle(Some(&keep)).map(|_| ())
    })
}

/// 같은 사이트·아이디가 이미 있는지. `old`(고치는 항목 자신)는 빼고 본다.
fn clashes(list: &[Login], login: &Login, old: Option<(&str, &str)>) -> bool {
    list.iter().any(|l| {
        l.origin == login.origin
            && l.username == login.username
            && old != Some((l.origin.as_str(), l.username.as_str()))
    })
}

/// 에이전트가 저장하려는 새 로그인을 검사한다. 설정 화면과 같이 사이트를 origin으로 바꾸고,
/// 같은 사이트·아이디가 있으면 거절한다(에이전트는 있는 로그인을 바꾸지 못한다).
/// 오류 글에는 비밀값을 넣지 않는다.
pub fn check_new(
    site: &str,
    username: &str,
    secret: &Secret,
    existing: &[Login],
) -> Result<Login, String> {
    let origin = origin_of(site).ok_or(crate::i18n::tr("logins.error.bad_site"))?;
    let username = username.trim();
    if username.is_empty() {
        return Err(crate::i18n::tr("logins.error.need_username").into());
    }
    if secret.password.is_empty() {
        return Err(crate::i18n::tr("logins.error.need_password").into());
    }
    if !secret.totp.trim().is_empty() {
        totp_now(&secret.totp)?;
    }
    let login = Login {
        origin,
        username: username.to_owned(),
        note: String::new(),
        totp: !secret.totp.trim().is_empty(),
    };
    if clashes(existing, &login, None) {
        return Err(crate::i18n::tr("logins.error.duplicate").into());
    }
    Ok(login)
}

/// 에이전트가 준 새 로그인을 저장한다. 묻는 사이 같은 항목이 생겼으면 `upsert`가 다시 거절한다.
pub fn add_new(login: Login, secret: Secret) -> impl Future<Output = Result<(), String>> + Send + 'static {
    upsert(None, login, Some(secret))
}

pub fn remove(origin: String, username: String) -> impl Future<Output = Result<(), String>> + Send + 'static {
    in_store(false, move || remove_now(&origin, &username))
}

/// Removes a login, unless a login changed after `changes()` gave `since`.
pub fn remove_unchanged(
    origin: String,
    username: String,
    since: u64,
) -> impl Future<Output = Result<(), String>> + Send + 'static {
    in_store(false, move || {
        unchanged(since)?;
        remove_now(&origin, &username)
    })
}

fn remove_now(origin: &str, username: &str) -> Result<(), String> {
    let _counted = Counted;
    // A locked vault would keep the secret after the row is gone.
    if !unlocked() {
        return Err(crate::i18n::tr("logins.vault.locked").into());
    }
    revoke_agent(origin, username);
    let mut list = load_file();
    list.retain(|l| !(l.origin == origin && l.username == username));
    store::delete(&service(), &account(origin, username))?;
    save(&list)
}

/// 이번 실행 동안 사용자가 에이전트에게 쓰도록 허락한 (origin, 아이디).
/// 파일에 두지 않는다. 목록 파일은 에이전트도 고칠 수 있어 허락을 꾸며 넣을 수 있기 때문이다.
/// So only approvals clicked on the app's card live in memory; nothing written in the file is read.
static AGENT_ALLOWED: std::sync::Mutex<Vec<(String, String)>> = std::sync::Mutex::new(Vec::new());

/// Called only when the user clicked Allow on the app's request card.
pub fn allow_agent(origin: &str, username: &str) {
    let mut allowed = AGENT_ALLOWED.lock().unwrap_or_else(|e| e.into_inner());
    allowed.push((origin.to_owned(), username.to_owned()));
}

/// Takes an approval back: the login was renamed, deleted or got another secret.
fn revoke_agent(origin: &str, username: &str) {
    let mut allowed = AGENT_ALLOWED.lock().unwrap_or_else(|e| e.into_inner());
    allowed.retain(|(o, u)| !(o == origin && u == username));
}

pub fn agent_allowed(origin: &str, username: &str) -> bool {
    AGENT_ALLOWED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .any(|(o, u)| o == origin && u == username)
}

/// 키체인에서 비밀값을 읽는다. 처음 읽을 때 macOS가 허락을 물을 수 있다.
/// Dropping the future gives up on the answer. Only for cozzle's own form and comparisons: what goes to a
/// page comes from `secret_for_page`.
pub fn secret(origin: &str, username: &str) -> impl Future<Output = Result<Secret, String>> + Send + 'static {
    let (origin, username) = (origin.to_owned(), username.to_owned());
    in_store(true, move || secret_now(&origin, &username))
}

/// `secret` for a page. Refused while an extension or user script that the user did not agree to may run in
/// the pages (`ext_consent::Basis::check`). Each fill checks the basis again.
pub fn secret_for_page(
    origin: &str,
    username: &str,
) -> impl Future<Output = Result<(Secret, consent::Basis), String>> + Send + 'static {
    let (origin, username) = (origin.to_owned(), username.to_owned());
    in_store(true, move || {
        let mut secret = secret_now(&origin, &username)?;
        let basis = consent::Basis::new(read_ledger(), &secret.seal);
        basis.check()?;
        if (secret.seal.is_empty() || consent::is_pending())
            && let Ok(ledger) = settle(None)
            && secret.seal.is_empty()
        {
            // The user may have let cozzle read this one only once, so `settle` could not.
            link(&account(&origin, &username), &mut secret, &ledger).ok();
        }
        Ok((secret, basis))
    })
}

fn secret_now(origin: &str, username: &str) -> Result<Secret, String> {
    if !crate::policy::current().saved_logins() {
        return Err(crate::i18n::tr("policy.off").into());
    }
    store::get(&service(), &account(origin, username))
}

/// 에이전트에게 보여 줄 목록. 비밀값과 메모는 넣지 않는다.
pub fn list_json(current: Option<&str>) -> Value {
    Value::Array(
        load()
            .iter()
            .map(|l| {
                json!({
                    "origin": l.origin,
                    "username": l.username,
                    "totp": l.totp,
                    "matchesTab": current == Some(l.origin.as_str()),
                })
            })
            .collect(),
    )
}

/// Sites the user answered "Never for this site" for. A file of its own so the login list keeps its shape.
fn never_path() -> Option<PathBuf> {
    path().map(|p| p.with_file_name("logins-never.json"))
}

/// Origins never offered a save bar.
pub fn never_list() -> Vec<String> {
    let text = never_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .unwrap_or_default();
    let value: Value = serde_json::from_str(&text).unwrap_or_default();
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| origin_of(v.as_str()?))
        .collect()
}

/// Adds the origin to the never list, or takes it off.
pub fn set_never(origin: &str, never: bool) -> Result<(), String> {
    let path = never_path().ok_or(crate::i18n::tr("logins.error.no_home"))?;
    let mut list = never_list();
    list.retain(|o| o != origin);
    if never {
        list.push(origin.to_owned());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    fs::write(&path, Value::from(list).to_string()).map_err(|e| e.to_string())
}

/// What the fields of a submitted form were for, from `login_capture.js`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Form {
    /// A new password: a sign-up, a change or a reset.
    pub is_new: bool,
    /// The form asked for the current password too.
    pub is_change: bool,
    /// Only passwords on the form, no other text.
    pub bare: bool,
}

/// The account a submitted password belongs to. `on_form` is the username on the form, `earlier` the one
/// the user typed on a step before. Empty: unclear, so the user fills it in on the bar. None: offer nothing.
pub fn account_of(origin: &str, on_form: &str, earlier: Option<&str>, form: Form, saved: &[Login]) -> Option<String> {
    if !on_form.is_empty() {
        return Some(on_form.to_owned());
    }
    let site: Vec<&str> = saved.iter().filter(|l| l.origin == origin).map(|l| l.username.as_str()).collect();
    // An address typed on an account page may be someone else's, so a change takes only a saved one.
    if let Some(earlier) = earlier.filter(|e| !form.is_change || site.contains(e)) {
        return Some(earlier.to_owned());
    }
    match site[..] {
        [only] if form.is_new && form.bare => Some(only.to_owned()),
        // The site asks for the password again in the middle of a session.
        [_, ..] if !form.is_new => None,
        _ => Some(String::new()),
    }
}

/// What the save bar offers after the user signed in by hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Offer {
    Save,
    Update,
    /// The site has saved logins, but not this username.
    AddAccount,
}

impl Offer {
    /// The offer for `username` on a site whose saved usernames are `saved`.
    pub fn of(username: &str, saved: &[String]) -> Self {
        if saved.iter().any(|s| s == username) {
            Offer::Update
        } else if saved.is_empty() {
            Offer::Save
        } else {
            Offer::AddAccount
        }
    }
}

/// Usernames saved for exactly this origin.
pub fn usernames(origin: &str, saved: &[Login]) -> Vec<String> {
    saved.iter().filter(|l| l.origin == origin).map(|l| l.username.clone()).collect()
}

/// Decides the save bar for a sign-in submitted on `origin`. An empty `username` is one the user fills in. `agent`: an agent acted on or scripted
/// the document, so the submit is not trusted as the user's.
/// `same_password` reads the saved password of an exact match; None (unreadable) offers nothing.
pub fn offer(
    origin: &str,
    username: &str,
    agent: bool,
    saved: &[Login],
    never: &[String],
    same_password: impl FnOnce(&Login) -> Option<bool>,
) -> Option<Offer> {
    if agent || !origin.starts_with("https://") || never.iter().any(|o| o == origin) {
        return None;
    }
    match saved.iter().find(|l| l.origin == origin && l.username == username) {
        Some(login) => (!same_password(login)?).then_some(Offer::Update),
        None => Some(Offer::of(username, &usernames(origin, saved))),
    }
}

/// The store in tests: never the user's. An account in `HELD` answers only once it is taken out, like a
/// keychain that asks the user first.
#[cfg(test)]
pub(crate) mod fake_store {
    use super::Secret;
    use std::sync::Mutex;

    thread_local! {
        /// The test folder a store thread works for.
        pub static DIR: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
    }
    static ITEMS: Mutex<Vec<(String, Secret)>> = Mutex::new(Vec::new());
    static HELD: Mutex<Vec<String>> = Mutex::new(Vec::new());
    /// Accounts that cannot be written.
    pub static FULL: Mutex<Vec<String>> = Mutex::new(Vec::new());

    thread_local! {
        static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        /// As a vault the user has not unlocked: `unlocked` says no on this thread.
        pub static LOCKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    pub struct Quiet;

    impl Drop for Quiet {
        fn drop(&mut self) {
            QUIET.set(false);
        }
    }

    /// As on macOS: what would ask the user fails at once while this lives.
    pub fn quietly() -> Option<Quiet> {
        QUIET.set(true);
        Some(Quiet)
    }

    fn asks(account: &str) -> bool {
        QUIET.get() && HELD.lock().unwrap().iter().any(|a| a == account)
    }

    pub fn hold(account: &str, held: bool) {
        let mut all = HELD.lock().unwrap();
        all.retain(|a| a != account);
        if held {
            all.push(account.to_owned());
        }
    }

    fn wait(account: &str) {
        while HELD.lock().unwrap().iter().any(|a| a == account) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    pub fn set(_: &str, account: &str, secret: &Secret) -> Result<(), String> {
        if asks(account) || FULL.lock().unwrap().iter().any(|a| a == account) {
            return Err("not written".into());
        }
        wait(account);
        let mut items = ITEMS.lock().unwrap();
        items.retain(|(a, _)| a != account);
        items.push((account.to_owned(), secret.clone()));
        Ok(())
    }

    pub fn get(_: &str, account: &str) -> Result<Secret, String> {
        if asks(account) {
            return Err("would ask".into());
        }
        wait(account);
        let items = ITEMS.lock().unwrap();
        items.iter().find(|(a, _)| a == account).map(|(_, s)| s.clone()).ok_or("no such item".into())
    }

    pub fn replace(service: &str, account: &str, secret: &Secret) -> Result<(), String> {
        set(service, account, secret)
    }

    pub fn accounts(_: &str) -> Option<Vec<String>> {
        Some(ITEMS.lock().unwrap().iter().map(|(a, _)| a.clone()).collect())
    }

    pub fn delete(_: &str, account: &str) -> Result<(), String> {
        wait(account);
        ITEMS.lock().unwrap().retain(|(a, _)| a != account);
        Ok(())
    }
}

#[cfg(not(test))]
use keychain as store;
#[cfg(test)]
use fake_store as store;

#[cfg(target_os = "macos")]
#[cfg_attr(test, allow(dead_code))]
mod keychain {
    use super::Secret;
    use security_framework::base::Error;
    use security_framework::item::{ItemClass, ItemSearchOptions, ItemUpdateOptions, Limit, update_item};
    #[cfg(test)]
    use security_framework::os::macos::keychain::CreateOptions;
    use security_framework::os::macos::keychain::{KeychainUserInteractionLock, SecKeychain};
    use security_framework::passwords;

    /// While this lives, macOS shows no Keychain question: what would ask fails instead.
    pub fn quietly() -> Option<KeychainUserInteractionLock> {
        SecKeychain::disable_user_interaction().ok()
    }

    fn encode(secret: &Secret) -> Vec<u8> {
        serde_json::json!({ "password": secret.password, "totp": secret.totp, "seal": secret.seal })
            .to_string()
            .into_bytes()
    }

    /// 디버그 빌드 시험용: 사용자 로그인 키체인 대신 이 파일 키체인만 쓴다.
    #[cfg(debug_assertions)]
    fn test_keychain() -> Option<security_framework::os::macos::keychain::SecKeychain> {
        let path = std::env::var_os("COZZLE_KEYCHAIN_FILE")?;
        security_framework::os::macos::keychain::SecKeychain::open(path).ok()
    }
    #[cfg(not(debug_assertions))]
    fn test_keychain() -> Option<security_framework::os::macos::keychain::SecKeychain> {
        None
    }

    /// Debug builds only: with `COZZLE_MEMORY_LOGINS` set, secrets stay in this process and no keychain is
    /// touched. Release builds do not contain it.
    #[cfg(debug_assertions)]
    mod memory {
        use super::Secret;
        use std::sync::Mutex;

        static ITEMS: Mutex<Vec<(String, Secret)>> = Mutex::new(Vec::new());

        pub fn is_on() -> bool {
            std::env::var_os("COZZLE_MEMORY_LOGINS").is_some()
        }

        fn with<T>(work: impl FnOnce(&mut Vec<(String, Secret)>) -> T) -> T {
            work(&mut ITEMS.lock().unwrap_or_else(|e| e.into_inner()))
        }

        pub fn set(account: &str, secret: &Secret) -> Result<(), String> {
            with(|items| {
                items.retain(|(a, _)| a != account);
                items.push((account.to_owned(), secret.clone()));
            });
            Ok(())
        }

        pub fn get(account: &str) -> Result<Secret, String> {
            let found = with(|items| items.iter().find(|(a, _)| a == account).map(|(_, s)| s.clone()));
            found.ok_or_else(|| "no such item".into())
        }

        pub fn delete(account: &str) -> Result<(), String> {
            with(|items| items.retain(|(a, _)| a != account));
            Ok(())
        }

        pub fn accounts() -> Vec<String> {
            with(|items| items.iter().map(|(a, _)| a.clone()).collect())
        }
    }

    /// errSecItemNotFound
    const NOT_FOUND: i32 = -25300;
    /// errSecDuplicateItem
    const DUPLICATE: i32 = -25299;

    /// The accounts of every item of `service`. Reads no secret, so macOS does not ask.
    pub fn accounts(service: &str) -> Option<Vec<String>> {
        #[cfg(debug_assertions)]
        if memory::is_on() {
            return Some(memory::accounts());
        }
        let mut search = ItemSearchOptions::new();
        search.class(ItemClass::generic_password()).service(service).load_attributes(true).limit(Limit::All);
        if let Some(keychain) = test_keychain() {
            search.keychains(&[keychain]);
        }
        match search.search() {
            // One without an account is not cozzle's.
            Ok(found) => Some(found.iter().filter_map(|item| item.simplify_dict()?.remove("acct")).collect()),
            Err(e) => (e.code() == NOT_FOUND).then(Vec::new),
        }
    }

    /// `set` in a new item, so that the item is always one that cozzle made.
    pub fn replace(service: &str, account: &str, secret: &Secret) -> Result<(), String> {
        #[cfg(debug_assertions)]
        if memory::is_on() {
            return memory::set(account, secret);
        }
        let failed = |e: Error| crate::i18n::tr_args("logins.error.keychain_save", &[("error", &e)]);
        let test = test_keychain();
        let mut keychain = test.clone().map_or_else(SecKeychain::default, Ok).map_err(failed)?;
        // Asks only when it is locked. When the user cancels, nothing has changed yet.
        keychain.unlock(None).map_err(failed)?;
        let bytes = zeroize::Zeroizing::new(encode(secret));
        // Adds only: fails when there is an item.
        let place = Place::new(test.as_ref(), service, account);
        place.swap(|| keychain.add_generic_password(service, account, &bytes)).map_err(failed)
    }

    /// The item of an account and the one it replaces, which waits under the service "<service> (old)".
    struct Place<'a> {
        within: Option<&'a SecKeychain>,
        service: &'a str,
        aside: String,
        account: &'a str,
    }

    impl<'a> Place<'a> {
        fn new(within: Option<&'a SecKeychain>, service: &'a str, account: &'a str) -> Self {
            Self { within, service, aside: format!("{service} (old)"), account }
        }

        fn item(&self, service: &str) -> ItemSearchOptions {
            let mut item = ItemSearchOptions::new();
            item.class(ItemClass::generic_password()).service(service).account(self.account);
            if let Some(keychain) = self.within {
                item.keychains(std::slice::from_ref(keychain));
            }
            item
        }

        /// Needs no access to the secret, so macOS does not ask.
        fn rename(&self, from: &str, to: &str) -> Result<(), Error> {
            let mut name = ItemUpdateOptions::new();
            name.set_service(to);
            update_item(&self.item(from), &name)
        }

        /// Puts the old item back that a crash in `swap` left without a new one. Fails when there is none, or
        /// when the new one is there.
        fn restore(&self) -> Result<(), Error> {
            self.rename(&self.aside, self.service)
        }

        /// Leaves at most the item itself.
        fn tidy(&self) -> Result<(), Error> {
            match self.restore() {
                Err(e) if e.code() == DUPLICATE => self.item(&self.aside).delete(),
                Err(e) if e.code() != NOT_FOUND => Err(e),
                _ => Ok(()),
            }
        }

        /// Puts what `add` adds in the place of the item. The old one waits meanwhile, so it is not lost when
        /// `add` fails, also when cozzle may not read it.
        fn swap(&self, add: impl FnOnce() -> Result<(), Error>) -> Result<(), Error> {
            self.tidy()?;
            let is_aside = match self.rename(self.service, &self.aside) {
                Ok(()) => true,
                Err(e) if e.code() == NOT_FOUND => false,
                Err(e) => return Err(e),
            };
            let added = add();
            if is_aside && added.is_ok() {
                self.item(&self.aside).delete().ok();
            } else if is_aside {
                self.restore().ok();
            }
            added
        }

        fn read(&self) -> Result<Vec<u8>, Error> {
            let read = || match self.within {
                Some(keychain) => {
                    keychain.find_generic_password(self.service, self.account).map(|(password, _)| password.to_vec())
                }
                None => passwords::get_generic_password(self.service, self.account),
            };
            read().or_else(|e| if e.code() == NOT_FOUND && self.restore().is_ok() { read() } else { Err(e) })
        }
    }

    /// In a keychain file of its own, which is not among those the system searches.
    #[test]
    fn a_new_item_takes_the_place_of_the_old_one_or_leaves_it() {
        let _quiet = quietly();
        let dir = crate::settings::test_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("swap.keychain");
        let keychain = CreateOptions::new().password("test").create(&file).unwrap();
        let place = Place::new(Some(&keychain), "svc", "a");
        let aside = Place::new(Some(&keychain), "svc (old)", "a");
        let read = |place: &Place| place.read().ok();
        let add = |text: &'static [u8]| keychain.add_generic_password("svc", "a", text);
        place.swap(|| add(b"one")).unwrap();
        assert_eq!(read(&place).as_deref(), Some(&b"one"[..]), "none before");
        assert_eq!(place.swap(|| Err(Error::from_code(-61))).unwrap_err().code(), -61);
        assert_eq!(read(&place).as_deref(), Some(&b"one"[..]), "a failed write keeps the old login");
        place.swap(|| add(b"two")).unwrap();
        assert_eq!(read(&place).as_deref(), Some(&b"two"[..]));
        assert!(read(&aside).is_none());

        // cozzle ends between the two steps: the next read finds the login, and so does the next change.
        let crash = || {
            let swap = || place.swap(|| panic!("cozzle ends"));
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(swap)).unwrap_err();
            assert!(place.item("svc").search().is_err());
        };
        crash();
        assert_eq!(read(&place).as_deref(), Some(&b"two"[..]));
        crash();
        place.swap(|| Err(Error::from_code(-61))).unwrap_err();
        assert_eq!(read(&place).as_deref(), Some(&b"two"[..]), "also when that change fails");

        // Or after them, before the old one is deleted: it never takes the place of the new one or of a deleted one.
        keychain.add_generic_password("svc (old)", "a", b"one").unwrap();
        assert_eq!(read(&place).as_deref(), Some(&b"two"[..]));
        place.tidy().unwrap();
        place.item("svc").delete().unwrap();
        assert!(read(&place).is_none());
        std::fs::remove_file(file).ok();
    }

    // 항목은 cozzle이 만들므로 키체인 접근 목록(ACL)에 cozzle이 들어가 이후 읽을 때 묻지 않는다.
    // 서명이 바뀐 실행 파일(새로 빌드한 것)은 macOS가 다른 앱으로 보아 한 번 다시 묻는다.
    pub fn set(service: &str, account: &str, secret: &Secret) -> Result<(), String> {
        #[cfg(debug_assertions)]
        if memory::is_on() {
            return memory::set(account, secret);
        }
        let mut bytes = encode(secret);
        let result = match test_keychain() {
            Some(keychain) => keychain.set_generic_password(service, account, &bytes),
            None => passwords::set_generic_password(service, account, &bytes),
        };
        zeroize::Zeroize::zeroize(&mut bytes);
        result.map_err(|e| crate::i18n::tr_args("logins.error.keychain_save", &[("error", &e)]))
    }

    pub fn get(service: &str, account: &str) -> Result<Secret, String> {
        #[cfg(debug_assertions)]
        if memory::is_on() {
            return memory::get(account);
        }
        let bytes = Place::new(test_keychain().as_ref(), service, account).read().map_err(|e| crate::i18n::tr_args("logins.error.keychain_read", &[("error", &e)]))?;
        let bytes = zeroize::Zeroizing::new(bytes);
        let value: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| crate::i18n::tr("logins.error.keychain_shape"))?;
        let text = |k: &str| value[k].as_str().unwrap_or_default().to_owned();
        Ok(Secret {
            password: text("password"),
            totp: text("totp"),
            seal: text("seal"),
        })
    }

    pub fn delete(service: &str, account: &str) -> Result<(), String> {
        #[cfg(debug_assertions)]
        if memory::is_on() {
            return memory::delete(account);
        }
        // Else the old item would come back with the next `get`.
        Place::new(test_keychain().as_ref(), service, account).tidy().map_err(|e| e.to_string())?;
        let deleted = match test_keychain() {
            Some(keychain) => keychain
                .find_generic_password(service, account)
                .map(|(_, item)| item.delete()),
            None => passwords::delete_generic_password(service, account),
        };
        deleted.or_else(|e| if e.code() == NOT_FOUND { Ok(()) } else { Err(e.to_string()) })
    }

    /// 실제 키체인에 시험용 service 이름으로 넣고 읽고 지운다. 사용자 키체인을 쓰므로 직접 돌릴 때만:
    /// `cargo test keychain_round_trip -- --ignored`
    #[test]
    #[ignore]
    fn keychain_round_trip() {
        let (service, account) = (
            "Cozzle Browser Login TEST-unit",
            "https://example.test unit",
        );
        let secret = Secret {
            password: crate::login_vault::tests::new_password(),
            totp: "JBSWY3DPEHPK3PXP".into(),
            seal: "key".into(),
        };
        set(service, account, &secret).unwrap();
        assert_eq!(get(service, account).unwrap(), secret);
        delete(service, account).unwrap();
        assert!(get(service, account).is_err());
    }
}

/// Linux and Windows: the encrypted vault, which must be unlocked with the master password first.
#[cfg(not(target_os = "macos"))]
#[cfg_attr(test, allow(dead_code))]
mod keychain {
    use super::Secret;
    use crate::login_vault::shared;

    pub struct Quiet;

    /// The vault never asks: it is open or locked.
    pub fn quietly() -> Option<Quiet> {
        Some(Quiet)
    }

    pub fn set(_: &str, account: &str, secret: &Secret) -> Result<(), String> {
        shared().set(account, secret)
    }

    pub fn get(_: &str, account: &str) -> Result<Secret, String> {
        shared().get(account)
    }

    pub fn delete(_: &str, account: &str) -> Result<(), String> {
        shared().delete(account)
    }

    /// The vault has no items to replace.
    pub fn replace(service: &str, account: &str, secret: &Secret) -> Result<(), String> {
        set(service, account, secret)
    }

    pub fn accounts(_: &str) -> Option<Vec<String>> {
        shared().accounts().ok()
    }
}

/// Keychain service of the SSH logins (`ssh_logins`), apart from the browser's.
fn ssh_service() -> String {
    match service().as_str() {
        "Cozzle Browser Login" => "Cozzle SSH Login".into(),
        test => format!("{test} SSH"),
    }
}

/// The SSH logins' secrets share this storage: the Keychain on macOS, the vault elsewhere. Vault
/// entries are keyed by account alone, and an SSH account (`ssh://...`) is never a web origin.
pub fn ssh_secret_set(account: &str, secret: &Secret) -> Result<(), String> {
    store::set(&ssh_service(), account, secret)
}

/// `ssh_secret_set` for a secret the user just gave.
pub fn ssh_secret_replace(account: &str, secret: &Secret) -> Result<(), String> {
    store::replace(&ssh_service(), account, secret)
}

pub fn ssh_secret_get(account: &str) -> Result<Secret, String> {
    store::get(&ssh_service(), account)
}

/// `ssh_secret_get` for commands that cozzle repeats by itself: they do not keep the vault open.
pub fn ssh_secret_peek(account: &str) -> Result<Secret, String> {
    if cfg!(test) || cfg!(target_os = "macos") {
        return ssh_secret_get(account);
    }
    crate::login_vault::shared().peek(account)
}

pub fn ssh_secret_delete(account: &str) -> Result<(), String> {
    store::delete(&ssh_service(), account)
}

/// Whether saved logins wait in a locked vault.
pub fn locked() -> bool {
    !unlocked() && crate::login_vault::shared().exists()
}

/// Whether secrets can be read or written now: always on macOS, while the vault is open elsewhere.
pub fn unlocked() -> bool {
    #[cfg(test)]
    if fake_store::LOCKED.get() {
        return false;
    }
    cfg!(test) || cfg!(target_os = "macos") || crate::login_vault::shared().is_unlocked()
}

/// 2단계 인증 비밀값(base32, 또는 `otpauth://` 주소)으로 지금 코드를 만든다(RFC 6238, HMAC-SHA1).
pub fn totp_now(secret: &str) -> Result<String, String> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    totp_at(secret, now)
}

fn totp_at(secret: &str, unix: u64) -> Result<String, String> {
    let secret = secret.trim();
    let (mut key, mut digits, mut period) = (secret.to_owned(), 6u32, 30u64);
    if let Some(query) = secret
        .strip_prefix("otpauth://")
        .and_then(|rest| rest.split_once('?'))
        .map(|(_, q)| q)
    {
        key.clear();
        for pair in query.split('&') {
            match pair.split_once('=') {
                Some(("secret", v)) => key = v.to_owned(),
                Some(("digits", v)) => digits = v.parse().unwrap_or(6),
                Some(("period", v)) => period = v.parse().unwrap_or(30),
                _ => {}
            }
        }
    }
    if !(6..=8).contains(&digits) || period == 0 {
        return Err(crate::i18n::tr("logins.error.totp_settings").into());
    }
    let key = base32_decode(&key).ok_or(crate::i18n::tr("logins.error.totp_base32"))?;
    // RFC 6238 asks for SHA-1 here, which is safe inside HMAC.
    let key = ring::hmac::Key::new(ring::hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY, &key);
    let mac = ring::hmac::sign(&key, &(unix / period).to_be_bytes());
    let mac = mac.as_ref();
    let at = (mac[19] & 0x0f) as usize;
    let number = u32::from_be_bytes([mac[at] & 0x7f, mac[at + 1], mac[at + 2], mac[at + 3]]);
    Ok(format!(
        "{:0width$}",
        number % 10u32.pow(digits),
        width = digits as usize
    ))
}

/// RFC 4648 base32. 공백·하이픈·`=`은 건너뛰고 소문자도 받는다.
fn base32_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let (mut buffer, mut bits) = (0u64, 0);
    for c in text.bytes().filter(|c| !matches!(c, b' ' | b'-' | b'=')) {
        let value = match c.to_ascii_uppercase() {
            c @ b'A'..=b'Z' => c - b'A',
            c @ b'2'..=b'7' => c - b'2' + 26,
            _ => return None,
        };
        buffer = (buffer << 5) | u64::from(value);
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::{
        Change, Login, Secret, add_new, agent_allowed, allow_agent, base32_decode, check_new, edit, origin_of,
        parse, remove, totp_at,
    };

    #[test]
    fn agent_save_checks_site_and_refuses_overwrite() {
        let secret = |password: &str, totp: &str| Secret {
            password: password.into(),
            totp: totp.into(),
            seal: String::new(),
        };
        let existing = vec![Login {
            origin: "https://bank.test".into(),
            username: "me".into(),
            note: String::new(),
            totp: false,
        }];
        let password = crate::login_vault::tests::new_password();
        // 설정 화면처럼 origin으로 바꾼다.
        let login =
            check_new("Bank.test:443/login", " you ", &secret(&password, ""), &existing).unwrap();
        assert_eq!(login.origin, "https://bank.test");
        assert_eq!(login.username, "you");
        assert!(!login.totp);
        let login = check_new("http://localhost:3000", "me", &secret(&password, ""), &existing).unwrap();
        assert_eq!(login.origin, "http://localhost:3000");
        // 이상한 사이트·빈 아이디·빈 비밀번호는 받지 않는다.
        for site in [
            "ftp://bank.test",
            "https://evil.test@bank.test",
            "https://",
            "",
        ] {
            assert!(check_new(site, "me", &secret(&password, ""), &existing).is_err());
        }
        assert!(check_new("https://a.test", "  ", &secret(&password, ""), &existing).is_err());
        assert!(check_new("https://a.test", "me", &secret("", ""), &existing).is_err());
        // 있는 로그인은 덮어쓰지 못한다. 하위 도메인·http는 다른 사이트다.
        assert!(check_new("https://bank.test/", "me", &secret(&crate::login_vault::tests::new_password(), ""), &existing).is_err());
        assert!(check_new("https://www.bank.test", "me", &secret(&password, ""), &existing).is_ok());
        // 2단계 인증 비밀값은 저장 전에 검사하고, 오류에 비밀값이 나오지 않는다.
        let bad = check_new(
            "https://a.test",
            "me",
            &secret(&password, "not base32!"),
            &existing,
        );
        let error = bad.unwrap_err();
        assert!(!error.contains(&password) && !error.contains("not base32"));
        let ok = check_new(
            "https://a.test",
            "me",
            &secret(&password, "JBSWY3DPEHPK3PXP"),
            &existing,
        );
        assert!(ok.unwrap().totp);
    }

    #[test]
    fn file_cannot_forge_agent_consent() {
        // 목록 파일에 허락을 적어 넣어도(에이전트가 고칠 수 있는 파일) 허락으로 보지 않는다.
        let forged = r#"[{"origin":"https://forge.test","username":"u","agentAllowed":true}]"#;
        let list = parse(forged);
        assert_eq!(list.len(), 1);
        assert!(!agent_allowed("https://forge.test", "u"));
        // 앱 시트에서 허락했을 때만 허락이다.
        allow_agent("https://forge.test", "u");
        assert!(agent_allowed("https://forge.test", "u"));
        assert!(!agent_allowed("https://forge.test", "other"));
    }

    #[test]
    fn a_changed_login_needs_a_new_approval() {
        let site = "https://revoke.test".to_owned();
        let secret = |password: &str| Secret { password: password.into(), totp: String::new(), seal: String::new() };
        let login = |name: &str| Login { origin: site.clone(), username: name.into(), note: String::new(), totp: false };
        let change = |name: Option<&str>, note: Option<&str>, password: Option<&str>| Change {
            username: name.map(str::to_owned),
            note: note.map(str::to_owned),
            secret: password.map(secret),
        };
        smol::block_on(add_new(login("old"), secret(&crate::login_vault::tests::new_password()))).expect("saves");
        // A note is not what the user agreed to.
        allow_agent(&site, "old");
        smol::block_on(edit(site.clone(), "old".into(), change(None, Some("work"), None), super::changes())).expect("edits");
        assert!(agent_allowed(&site, "old"));
        smol::block_on(edit(site.clone(), "old".into(), change(None, None, Some(&crate::login_vault::tests::new_password())), super::changes())).expect("edits");
        assert!(!agent_allowed(&site, "old"), "another password");
        // An approval for a name that was free must not pass to the login that takes it.
        allow_agent(&site, "old");
        allow_agent(&site, "new");
        smol::block_on(edit(site.clone(), "old".into(), change(Some("new"), None, None), super::changes())).expect("renames");
        assert!(!agent_allowed(&site, "old") && !agent_allowed(&site, "new"), "renamed");
        allow_agent(&site, "new");
        // Only the password changed while a card waited.
        let before = super::changes();
        smol::block_on(edit(site.clone(), "new".into(), change(None, None, Some(&crate::login_vault::tests::new_password())), before)).expect("edits");
        let late = change(None, Some("late"), None);
        assert_eq!(smol::block_on(edit(site.clone(), "new".into(), late, before)).unwrap_err(), super::CHANGED);
        assert_eq!(smol::block_on(super::remove_unchanged(site.clone(), "new".into(), before)).unwrap_err(), super::CHANGED);
        allow_agent(&site, "new");
        smol::block_on(remove(site.clone(), "new".into())).expect("deletes");
        assert!(!agent_allowed(&site, "new"), "deleted");
    }

    #[test]
    fn decides_the_save_bar() {
        use super::{Offer, offer};
        let login = |origin: &str, username: &str| Login {
            origin: origin.into(),
            username: username.into(),
            note: String::new(),
            totp: false,
        };
        let saved = vec![login("https://bank.test", "me")];
        let never = vec!["https://never.test".to_owned()];
        let same = |_: &Login| Some(true);
        let differs = |_: &Login| Some(false);
        let site = "https://bank.test";
        // A new site: save. A new username on a saved site: add an account.
        assert_eq!(offer("https://new.test", "me", false, &saved, &never, same), Some(Offer::Save));
        assert_eq!(offer(site, "you", false, &saved, &never, same), Some(Offer::AddAccount));
        // The saved login with another password: update. The same password: nothing.
        assert_eq!(offer(site, "me", false, &saved, &never, differs), Some(Offer::Update));
        assert_eq!(offer(site, "me", false, &saved, &never, same), None);
        // A password that cannot be read is not offered for update.
        assert_eq!(offer(site, "me", false, &saved, &never, |_| None), None);
        // Never for this site, an agent's or a scripted submit, http: nothing.
        assert_eq!(offer("https://never.test", "me", false, &saved, &never, same), None);
        for (origin, username) in [(site, "you"), ("https://new.test", "me"), (site, "me")] {
            assert_eq!(offer(origin, username, true, &saved, &never, differs), None);
        }
        assert_eq!(offer("http://new.test", "me", false, &saved, &never, same), None);
        // An unclear username is left to the user.
        assert_eq!(offer("https://new.test", "", false, &saved, &never, same), Some(Offer::Save));
        assert_eq!(offer(site, "", false, &saved, &never, same), Some(Offer::AddAccount));
        // The exact origin is the key: another port or subdomain is a new site.
        assert_eq!(offer("https://bank.test:8443", "me", false, &saved, &never, same), Some(Offer::Save));
        assert_eq!(offer("https://www.bank.test", "me", false, &saved, &never, same), Some(Offer::Save));
    }

    #[test]
    fn finds_the_account_of_a_password_without_guessing() {
        use super::{Form, account_of};
        let login = |origin: &str, username: &str| Login {
            origin: origin.into(),
            username: username.into(),
            note: String::new(),
            totp: false,
        };
        let one = vec![login("https://one.test", "me"), login("https://two.test", "a"), login("https://two.test", "b")];
        let find = |site: &str, on_form: &str, earlier, form| account_of(site, on_form, earlier, form, &one);
        let (new, one_site, two) = ("https://new.test", "https://one.test", "https://two.test");
        let sign_in = Form::default();
        let sign_up = Form { is_new: true, ..Form::default() };
        let reset = Form { bare: true, ..sign_up };
        let change = Form { is_change: true, ..reset };
        let some = |s: &str| Some(s.to_owned());
        // The form's own username first, then the one typed on the step before.
        assert_eq!(find(new, "id", Some("typed"), sign_up), some("id"));
        assert_eq!(find(new, "", Some("typed"), reset), some("typed"));
        // Unclear: the user fills it in. Not for a site that only asks for the password again.
        assert_eq!(find(new, "", None, sign_up), some(""));
        assert_eq!(find(new, "", None, sign_in), some(""));
        assert_eq!(find(one_site, "", None, sign_in), None);
        // A reset or change names an account only when exactly one is saved for this origin.
        assert_eq!(find(one_site, "", None, reset), some("me"));
        assert_eq!(find(one_site, "", None, change), some("me"));
        assert_eq!(find(two, "", None, reset), some(""));
        assert_eq!(find("https://www.one.test", "", None, reset), some(""));
        // A sign-up whose account was not found is not the saved one's.
        assert_eq!(find(one_site, "", None, sign_up), some(""));
        // A change ignores an address that is not saved, such as an invited person's.
        assert_eq!(find(two, "", Some("b"), change), some("b"));
        assert_eq!(find(one_site, "", Some("friend"), change), some("me"));
    }

    #[test]
    fn normalizes_origins() {
        assert_eq!(
            origin_of("https://Example.com/login?x").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            origin_of("example.com").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            origin_of("https://a.b:443/").as_deref(),
            Some("https://a.b")
        );
        assert_eq!(
            origin_of("http://127.0.0.1:8080/x").as_deref(),
            Some("http://127.0.0.1:8080")
        );
        assert!(origin_of("ftp://a.b").is_none());
        assert!(origin_of("https://evil.com@bank.com").is_none());
        assert!(origin_of("https://").is_none());
        assert_ne!(origin_of("http://a.b"), origin_of("https://a.b"));
        assert_ne!(origin_of("https://x.a.b"), origin_of("https://a.b"));
    }

    #[test]
    fn makes_rfc6238_codes() {
        // RFC 6238 부록 B의 SHA1 시험값(비밀값 "12345678901234567890", 8자리).
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        assert_eq!(
            base32_decode(secret).unwrap(),
            b"12345678901234567890".to_vec()
        );
        let uri = |t| format!("otpauth://totp/x?secret={secret}&digits=8&period=30&t={t}");
        assert_eq!(totp_at(&uri(0), 59).unwrap(), "94287082");
        assert_eq!(totp_at(&uri(0), 1111111109).unwrap(), "07081804");
        assert_eq!(totp_at(&uri(0), 20000000000).unwrap(), "65353130");
        assert_eq!(totp_at(secret, 59).unwrap(), "287082");
        assert!(totp_at("not base32!", 0).is_err());
    }
}

/// What the user feels of the consents to extensions when a saved login is used.
#[cfg(test)]
mod consent_tests {
    use super::{Login, Secret, add_new, consent, end_consents, fake_store, keep_consents, secret, secret_for_page};

    fn save(user: &str) {
        let login = Login { origin: "https://a.test".into(), username: user.into(), note: String::new(), totp: false };
        let secret = Secret { password: user.into(), totp: String::new(), seal: String::new() };
        smol::block_on(add_new(login, secret)).unwrap();
    }

    /// As a fill reads it.
    fn fill(user: &str) -> Result<String, String> {
        smol::block_on(secret_for_page("https://a.test", user)).map(|(s, _)| s.password.clone())
    }

    fn stored(user: &str) -> Secret {
        fake_store::get("", &super::account("https://a.test", user)).unwrap()
    }

    /// Saved by a version without keys.
    fn age(user: &str) {
        let mut old = stored(user);
        old.seal.clear();
        fake_store::set("", &super::account("https://a.test", user), &old).unwrap();
    }

    /// `keep_consents`, and waits for it.
    fn agree(of: &str) {
        consent::give(of).unwrap();
        smol::block_on(super::in_store(false, || {
            super::keep_consents_now();
            Ok(())
        }))
        .unwrap();
    }

    fn restart_with(of: &str) {
        consent::restart();
        consent::ran(of, "Dark", None);
    }

    #[test]
    fn one_consent_is_enough_for_every_login() {
        let test = concat!(module_path!(), "::one_consent_is_enough_for_every_login");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let of = consent::of_script("dark");
        // Two from before, one of them without a key yet.
        save("before");
        save("old");
        age("old");
        agree(&of);
        restart_with(&of);
        assert_eq!(fill("before").unwrap(), "before");
        assert_eq!(fill("old").unwrap(), "old", "moved over, password and all");
        // Saved after a restart (`login save` and the save bar take this way, too), and used after one more.
        save("after");
        assert_eq!(fill("after").unwrap(), "after");
        restart_with(&of);
        for user in ["before", "old", "after"] {
            assert_eq!(fill(user).unwrap(), user);
        }
    }

    #[test]
    fn the_first_login_after_a_consent_of_the_same_run_needs_no_second_one() {
        let test = concat!(module_path!(), "::the_first_login_after_a_consent_of_the_same_run_needs_no_second_one");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let of = consent::of_script("dark");
        agree(&of);
        save("first");
        restart_with(&of);
        assert_eq!(fill("first").unwrap(), "first");
    }

    /// A login of an older version moves to an item of its own at the first fill, without any extension.
    #[test]
    fn an_older_login_gets_its_key_at_the_first_fill() {
        let test = concat!(module_path!(), "::an_older_login_gets_its_key_at_the_first_fill");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        save("old");
        age("old");
        let account = super::account("https://a.test", "old");
        fake_store::FULL.lock().unwrap().push(account);
        assert_eq!(fill("old").unwrap(), "old");
        assert!(stored("old").seal.is_empty(), "left as it was");
        fake_store::FULL.lock().unwrap().clear();
        assert_eq!(fill("old").unwrap(), "old");
        let key = stored("old").seal.clone();
        assert!(!key.is_empty() && stored("old").password == "old");
        assert_eq!(fill("old").unwrap(), "old");
        assert_eq!(stored("old").seal, key, "once");
    }

    #[test]
    fn a_login_that_cannot_be_written_stays_as_it_was() {
        let test = concat!(module_path!(), "::a_login_that_cannot_be_written_stays_as_it_was");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let of = consent::of_script("dark");
        save("old");
        age("old");
        let account = super::account("https://a.test", "old");
        fake_store::FULL.lock().unwrap().push(account.clone());
        agree(&of);
        assert_eq!((stored("old").password.as_str(), stored("old").seal.as_str()), ("old", ""));
        consent::ran(&of, "Dark", None);
        assert_eq!(fill("old").unwrap(), "old", "clicked in this run");
        // The next use that can write makes up for it.
        fake_store::FULL.lock().unwrap().clear();
        assert_eq!(fill("old").unwrap(), "old");
        restart_with(&of);
        assert_eq!(fill("old").unwrap(), "old");
    }

    /// A keychain item macOS would ask about is left alone: no question, and no wait for an answer.
    #[test]
    fn a_consent_never_makes_the_system_ask() {
        let test = concat!(module_path!(), "::a_consent_never_makes_the_system_ask");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let of = consent::of_script("dark");
        save("quiet");
        save("asks");
        let account = super::account("https://a.test", "asks");
        fake_store::hold(&account, true);
        agree(&of);
        save("new");
        fake_store::hold(&account, false);
        restart_with(&of);
        assert_eq!(fill("quiet").unwrap(), "quiet");
    }

    fn end_all_but(keep: &[&String]) -> Result<(), String> {
        smol::block_on(end_consents(keep.iter().map(|of| (*of).clone()).collect()))
    }

    /// Another program keeps the files and the list of an item that the user removed, and puts both back.
    #[test]
    fn a_removed_item_does_not_come_back_with_its_old_consent() {
        let test = concat!(module_path!(), "::a_removed_item_does_not_come_back_with_its_old_consent");
        let Some(home) = crate::test_home::isolated(test) else { return };
        let list = home.join(".config/cozzle/extension-consents.json");
        let (dark, good) = (consent::of_script("dark"), consent::of_script("good"));
        save("me");
        agree(&dark);
        agree(&good);
        let old_list = std::fs::read_to_string(&list).unwrap();
        restart_with(&dark);
        consent::ran(&good, "Good", None);
        fill("me").unwrap();
        // One that cannot be written down does not end.
        fake_store::FULL.lock().unwrap().push(super::LEDGER.into());
        assert!(end_all_but(&[&good]).is_err());
        assert!(consent::given().contains(&dark));
        fake_store::FULL.lock().unwrap().clear();
        end_all_but(&[&good]).unwrap();
        assert_eq!(fill("me").unwrap(), "me", "it had a consent when it ran");
        restart_with(&good);
        assert_eq!(fill("me").unwrap(), "me", "what stays allowed needs no second consent");
        std::fs::write(&list, old_list).unwrap();
        restart_with(&dark);
        assert!(fill("me").is_err());
    }

    /// No ledger, and one with another key, let nothing out.
    #[test]
    fn without_its_ledger_a_login_asks_again() {
        let test = concat!(module_path!(), "::without_its_ledger_a_login_asks_again");
        if crate::test_home::isolated(test).is_none() {
            return;
        }
        let (dark, forged) = (consent::of_script("dark"), consent::of_script("forged"));
        save("me");
        agree(&dark);
        restart_with(&dark);
        fill("me").unwrap();
        let real = fake_store::get("", super::LEDGER).unwrap();
        fake_store::delete("", super::LEDGER).unwrap();
        assert!(fill("me").is_err());
        // A ledger with another key does not count.
        let mut ledger = consent::Ledger::new().unwrap();
        ledger.agreed.extend([dark.clone(), forged.clone()]);
        let text = Secret { password: ledger.to_text(), totp: String::new(), seal: String::new() };
        fake_store::set("", super::LEDGER, &text).unwrap();
        let planted = Secret { password: crate::login_vault::tests::new_password(), totp: String::new(), seal: ledger.key.to_string() };
        fake_store::set("", &super::account("https://a.test", "planted"), &planted).unwrap();
        assert!(fill("me").is_err());
        // Neither a new login nor a new consent takes the forged one over, whatever the list of logins says.
        let list = r#"[{"origin":"https://a.test","username":"planted"}]"#;
        std::fs::write(super::path().unwrap(), list).unwrap();
        save("new");
        agree(&dark);
        assert_eq!(fill("me").unwrap(), "me");
        restart_with(&dark);
        assert_eq!((fill("me").unwrap(), fill("new").unwrap()), ("me".into(), "new".into()));
        consent::ran(&forged, "Forged", None);
        assert!(fill("me").is_err() && fill("new").is_err());
        // The real ledger from before the new one has another key than the logins now.
        restart_with(&dark);
        fake_store::set("", super::LEDGER, &real).unwrap();
        assert!(fill("me").is_err());
    }

    #[test]
    fn a_forged_list_names_the_item_and_the_way_out() {
        let test = concat!(module_path!(), "::a_forged_list_names_the_item_and_the_way_out");
        let Some(home) = crate::test_home::isolated(test) else { return };
        save("me");
        let of = consent::of_script("forged");
        let list = home.join(".config/cozzle/extension-consents.json");
        std::fs::write(list, format!(r#"{{"{of}":{{"on":true,"marks":["x"]}}}}"#)).unwrap();
        restart_with(&of);
        let error = fill("me").unwrap_err();
        assert_eq!(error, crate::i18n::tr_args("logins.error.extension", &[("name", &"Dark")]));
        assert!(error.contains("Dark"));
        assert!(consent::is_refused(&of), "Settings shows Review for it");
        // The user's own form in Settings still opens: nothing goes to a page there.
        assert!(smol::block_on(secret("https://a.test", "me")).is_ok());
        // The way out: the user allows it there.
        consent::give(&of).unwrap();
        keep_consents();
        assert_eq!(fill("me").unwrap(), "me");
    }
}
