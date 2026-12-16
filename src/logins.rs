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

/// 키체인 항목의 service 이름. 디버그 빌드는 시험용 이름으로 바꿀 수 있다(사용자 키체인 항목을 건드리지 않게).
fn service() -> String {
    #[cfg(debug_assertions)]
    if let Ok(name) = std::env::var("COZZLE_KEYCHAIN_SERVICE") {
        return name;
    }
    "Cozzle Browser Login".into()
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
}

impl Secret {
    /// Overwrites the secret in memory. Dropping it does the same.
    pub fn wipe(&mut self) {
        use zeroize::Zeroize as _;
        self.password.zeroize();
        self.totp.zeroize();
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
fn in_store<T: Send + 'static>(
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
        let saved = store::set(
            &service(),
            &account(&login.origin, &login.username),
            &secret,
        );
        secret.wipe();
        saved?;
    }
    if let Some((o, u)) = moved {
        store::delete(&service(), &account(o, u)).ok();
    }
    match old.and_then(|(o, u)| list.iter().position(|l| l.origin == o && l.username == u)) {
        Some(i) => list[i] = login,
        None => list.push(login),
    }
    save(&list)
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
    store::delete(&service(), &account(origin, username)).ok();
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
/// Dropping the future gives up on the answer.
pub fn secret(origin: &str, username: &str) -> impl Future<Output = Result<Secret, String>> + Send + 'static {
    let (origin, username) = (origin.to_owned(), username.to_owned());
    in_store(true, move || secret_now(&origin, &username))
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
/// the document, or user or extension scripts run there, so the submit is not trusted as the user's.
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
        wait(account);
        let mut items = ITEMS.lock().unwrap();
        items.retain(|(a, _)| a != account);
        items.push((account.to_owned(), secret.clone()));
        Ok(())
    }

    pub fn get(_: &str, account: &str) -> Result<Secret, String> {
        wait(account);
        let items = ITEMS.lock().unwrap();
        items.iter().find(|(a, _)| a == account).map(|(_, s)| s.clone()).ok_or("no such item".into())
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
    use security_framework::passwords;

    fn encode(secret: &Secret) -> Vec<u8> {
        serde_json::json!({ "password": secret.password, "totp": secret.totp })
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
        let bytes = match test_keychain() {
            Some(keychain) => keychain
                .find_generic_password(service, account)
                .map(|(password, _)| password.to_vec()),
            None => passwords::get_generic_password(service, account),
        }
        .map_err(|e| crate::i18n::tr_args("logins.error.keychain_read", &[("error", &e)]))?;
        let value: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| crate::i18n::tr("logins.error.keychain_shape"))?;
        let text = |k: &str| value[k].as_str().unwrap_or_default().to_owned();
        Ok(Secret {
            password: text("password"),
            totp: text("totp"),
        })
    }

    pub fn delete(service: &str, account: &str) -> Result<(), String> {
        #[cfg(debug_assertions)]
        if memory::is_on() {
            return memory::delete(account);
        }
        match test_keychain() {
            Some(keychain) => keychain
                .find_generic_password(service, account)
                .map(|(_, item)| item.delete()),
            None => passwords::delete_generic_password(service, account),
        }
        .map_err(|e| e.to_string())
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
            password: "pw".into(),
            totp: "JBSWY3DPEHPK3PXP".into(),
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

    pub fn set(_: &str, account: &str, secret: &Secret) -> Result<(), String> {
        shared().set(account, secret)
    }

    pub fn get(_: &str, account: &str) -> Result<Secret, String> {
        shared().get(account)
    }

    pub fn delete(_: &str, account: &str) -> Result<(), String> {
        shared().delete(account)
    }
}

/// Whether secrets can be read or written now: always on macOS, while the vault is open elsewhere.
pub fn unlocked() -> bool {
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
    let mac = hmac_sha1(&key, &(unix / period).to_be_bytes());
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

fn hmac_sha1(key: &[u8], message: &[u8]) -> [u8; 20] {
    let mut block = [0u8; 64];
    if key.len() > 64 {
        block[..20].copy_from_slice(&sha1_smol::Sha1::from(key).digest().bytes());
    } else {
        block[..key.len()].copy_from_slice(key);
    }
    let pad = |byte: u8| block.iter().map(|b| b ^ byte).collect::<Vec<u8>>();
    let mut inner = sha1_smol::Sha1::new();
    inner.update(&pad(0x36));
    inner.update(message);
    let mut outer = sha1_smol::Sha1::new();
    outer.update(&pad(0x5c));
    outer.update(&inner.digest().bytes());
    outer.digest().bytes()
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
        };
        let existing = vec![Login {
            origin: "https://bank.test".into(),
            username: "me".into(),
            note: String::new(),
            totp: false,
        }];
        // 설정 화면처럼 origin으로 바꾼다.
        let login =
            check_new("Bank.test:443/login", " you ", &secret("pw", ""), &existing).unwrap();
        assert_eq!(login.origin, "https://bank.test");
        assert_eq!(login.username, "you");
        assert!(!login.totp);
        let login = check_new("http://localhost:3000", "me", &secret("pw", ""), &existing).unwrap();
        assert_eq!(login.origin, "http://localhost:3000");
        // 이상한 사이트·빈 아이디·빈 비밀번호는 받지 않는다.
        for site in [
            "ftp://bank.test",
            "https://evil.test@bank.test",
            "https://",
            "",
        ] {
            assert!(check_new(site, "me", &secret("pw", ""), &existing).is_err());
        }
        assert!(check_new("https://a.test", "  ", &secret("pw", ""), &existing).is_err());
        assert!(check_new("https://a.test", "me", &secret("", ""), &existing).is_err());
        // 있는 로그인은 덮어쓰지 못한다. 하위 도메인·http는 다른 사이트다.
        assert!(check_new("https://bank.test/", "me", &secret("new", ""), &existing).is_err());
        assert!(check_new("https://www.bank.test", "me", &secret("pw", ""), &existing).is_ok());
        // 2단계 인증 비밀값은 저장 전에 검사하고, 오류에 비밀값이 나오지 않는다.
        let bad = check_new(
            "https://a.test",
            "me",
            &secret("hunter2", "not base32!"),
            &existing,
        );
        let error = bad.unwrap_err();
        assert!(!error.contains("hunter2") && !error.contains("not base32"));
        let ok = check_new(
            "https://a.test",
            "me",
            &secret("pw", "JBSWY3DPEHPK3PXP"),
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
        let secret = |password: &str| Secret { password: password.into(), totp: String::new() };
        let login = |name: &str| Login { origin: site.clone(), username: name.into(), note: String::new(), totp: false };
        let change = |name: Option<&str>, note: Option<&str>, password: Option<&str>| Change {
            username: name.map(str::to_owned),
            note: note.map(str::to_owned),
            secret: password.map(secret),
        };
        smol::block_on(add_new(login("old"), secret("one"))).expect("saves");
        // A note is not what the user agreed to.
        allow_agent(&site, "old");
        smol::block_on(edit(site.clone(), "old".into(), change(None, Some("work"), None), super::changes())).expect("edits");
        assert!(agent_allowed(&site, "old"));
        smol::block_on(edit(site.clone(), "old".into(), change(None, None, Some("two")), super::changes())).expect("edits");
        assert!(!agent_allowed(&site, "old"), "another password");
        // An approval for a name that was free must not pass to the login that takes it.
        allow_agent(&site, "old");
        allow_agent(&site, "new");
        smol::block_on(edit(site.clone(), "old".into(), change(Some("new"), None, None), super::changes())).expect("renames");
        assert!(!agent_allowed(&site, "old") && !agent_allowed(&site, "new"), "renamed");
        allow_agent(&site, "new");
        // Only the password changed while a card waited.
        let before = super::changes();
        smol::block_on(edit(site.clone(), "new".into(), change(None, None, Some("three")), before)).expect("edits");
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
