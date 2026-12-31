//! 새 버전 알림. GitHub Releases의 최신 릴리스를 확인해 지금보다 새 버전이면 우측 위 카드로 알린다.
//! 켜고 10초 뒤 한 번, 그 뒤 6시간마다 확인한다(설정의 "업데이트 자동 확인"). 설정에서 시각(`updateHour`)을 고르면 그 시(hour)에만 확인한다. 메뉴의 "업데이트 확인…"은 언제든 바로 확인한다.
//! tr("update.button.update_now")는 설치 방식(Homebrew·winget·설치 스크립트·직접 받은 앱)을 알아내 그 방식대로 설치하고 다시 켠다(`install`).
//!
//! 보안: 릴리스 응답은 믿지 않는 입력이다. 주소는 정해 둔 GitHub 호스트의 HTTPS만, 리다이렉트도 한 단계씩 확인해 따라가고,
//! 파일 이름·크기를 검사한다. 릴리스 노트는 글자로만 그린다(링크를 열지 않는다).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};

use crate::i18n::{tr, tr_args};
use crate::theme;

mod install;
pub use install::finish_cut_off_update;
#[cfg(all(not(test), target_os = "macos"))]
pub use install::succeeds_within;

actions!(cozzle, [CheckForUpdates]);

const API: &str = "https://api.github.com/repos/teamBuzzle/cozzle/releases/latest";
const RELEASES: &str = "https://github.com/teamBuzzle/cozzle/releases";
/// README의 설치 명령과 같은 스크립트.
const INSTALL_SCRIPT: &str =
    "https://raw.githubusercontent.com/teamBuzzle/cozzle/main/scripts/install.sh";
/// 켠 뒤 첫 확인까지 기다리는 시간. 켜는 동안 일을 늘리지 않으려고.
const FIRST_DELAY: Duration = Duration::from_secs(10);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How often the loop looks at the clock. Short, so a computer that slept still lands in the chosen hour.
const TICK: Duration = Duration::from_secs(10 * 60);

/// Whether an automatic check is due. With an hour set (`updateHour`): once while the local clock
/// shows that hour. Without one: at launch and every 6 hours.
fn due(hour: Option<u8>, now_hour: Option<u8>, since_last: Option<Duration>) -> bool {
    match hour {
        Some(h) => now_hour == Some(h) && since_last.is_none_or(|d| d >= Duration::from_secs(3600)),
        None => since_last.is_none_or(|d| d >= EVERY),
    }
}

/// The hour (0-23) on this computer's clock, in its time zone.
#[cfg(unix)]
fn local_hour() -> Option<u8> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs() as libc::time_t;
    // SAFETY: `tm` is plain data that `localtime_r` fills; both pointers live for the call.
    let tm = unsafe {
        let mut tm: libc::tm = std::mem::zeroed();
        if libc::localtime_r(&now, &mut tm).is_null() {
            return None;
        }
        tm
    };
    u8::try_from(tm.tm_hour).ok()
}

#[cfg(windows)]
fn local_hour() -> Option<u8> {
    // SAFETY: `now` is plain data that the call fills; the pointer lives for the call.
    let now = unsafe {
        let mut now: windows_sys::Win32::Foundation::SYSTEMTIME = std::mem::zeroed();
        windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut now);
        now
    };
    u8::try_from(now.wHour).ok()
}

#[cfg(not(any(unix, windows)))]
fn local_hour() -> Option<u8> {
    None
}
/// 내려받는 zip의 크기 상한.
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;
/// API 응답·SHA256SUMS.txt의 크기 상한.
const MAX_SMALL: u64 = 1024 * 1024;
/// 카드에 보이는 릴리스 노트 글자 수 상한.
const MAX_NOTES: usize = 20_000;
/// Raw ed25519 public key that signs every release's SHA256SUMS.txt (`SHA256SUMS.txt.sig`).
/// The private half lives only in the release workflow secret `COZZLE_UPDATE_SIGNING_KEY`.
const UPDATE_KEY: [u8; 32] = [
    0xde, 0x37, 0xc6, 0x50, 0xd0, 0x3a, 0x6c, 0x2a, 0x15, 0x21, 0x19, 0x8c, 0xdc, 0x1c, 0xd2, 0xc7,
    0xe6, 0xbb, 0x67, 0xa4, 0xed, 0xcf, 0x19, 0xb5, 0x73, 0x21, 0x20, 0xde, 0x67, 0x44, 0x9b, 0x39,
];
/// 릴리스 파일을 내려주는 호스트. github.com이 아래 호스트로 리다이렉트한다.
const HOSTS: &[&str] = &[
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
];

/// 이 운영체제·아키텍처용 릴리스 파일 이름의 끝. macOS는 이미 나간 판(v0.1.0·v0.2.0)과 같은 이름을 고른다.
/// macOS 업데이트는 `arch_suffix`의 파일을 먼저 찾고, 그것이 없는 옛 릴리스에서만 이 유니버설 zip을 받는다.
const ASSET_SUFFIX: &str = if cfg!(target_os = "macos") {
    "-macos-universal.zip"
} else if cfg!(windows) {
    "-windows-x86_64.zip"
} else if cfg!(target_arch = "aarch64") {
    "-linux-aarch64.tar.gz"
} else {
    "-linux-x86_64.tar.gz"
};

/// 이 아키텍처만 든 macOS 업데이트 zip 이름의 끝. 두 아키텍처를 합친 유니버설 zip의 절반 크기다.
/// `os`·`arch`는 `std::env::consts`의 값이다. macOS 밖이거나 모르는 아키텍처면 None.
fn arch_suffix(os: &str, arch: &str) -> Option<&'static str> {
    match (os, arch) {
        ("macos", "aarch64") => Some("-macos-arm64.zip"),
        ("macos", "x86_64") => Some("-macos-x86_64.zip"),
        _ => None,
    }
}

/// (주, 부, 수) 버전.
pub type Version = (u64, u64, u64);

/// `v1.2.3`·`1.2.3`을 읽는다. `-rc.1`처럼 꼬리가 붙은 사전 릴리스와 모양이 다른 태그는 버린다.
pub fn parse_version(tag: &str) -> Option<Version> {
    let mut parts = tag.strip_prefix('v').unwrap_or(tag).split('.');
    let mut next = || parts.next()?.parse::<u64>().ok();
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

pub fn current() -> Version {
    parse_version(env!("CARGO_PKG_VERSION")).unwrap_or_default()
}

fn show(v: Version) -> String {
    format!("{}.{}.{}", v.0, v.1, v.2)
}

#[derive(Clone, Debug, PartialEq)]
struct Asset {
    name: String,
    url: String,
    size: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    tag: String,
    version: Version,
    notes: String,
    page: String,
    /// 이 운영체제용 파일. macOS는 이 아키텍처용 zip(`arch_suffix`), 없으면 유니버설 앱 zip(`ASSET_SUFFIX`)이다.
    zip: Option<Asset>,
    sums: Option<Asset>,
    sig: Option<Asset>,
}

/// A local server standing in for the release API and downloads, with the key its sums are
/// signed with. Set only by tests, each in its own process (`test_home::isolated`).
#[cfg(test)]
static TEST_SERVER: std::sync::Mutex<Option<(String, [u8; 32])>> = std::sync::Mutex::new(None);

/// The key release sums must be signed with.
fn update_key() -> [u8; 32] {
    #[cfg(test)]
    if let Some((_, key)) = TEST_SERVER.lock().expect("never poisoned").clone() {
        return key;
    }
    UPDATE_KEY
}

/// 테스트용 API 주소. 디버그 빌드에서만 읽는다(릴리스 빌드는 늘 GitHub API).
fn override_url() -> Option<String> {
    #[cfg(test)]
    if let Some((url, _)) = TEST_SERVER.lock().expect("never poisoned").clone() {
        return Some(url);
    }
    #[cfg(debug_assertions)]
    {
        std::env::var("COZZLE_UPDATE_URL")
            .ok()
            .filter(|u| !u.is_empty())
    }
    #[cfg(not(debug_assertions))]
    None
}

/// 화면 확인용으로 단추를 누른 것처럼 한다(`install`·`restart`·`later`). 디버그 빌드에서만 읽는다.
/// `restart`는 설치한 뒤 멈출 프로그램을 모두 다시 돌리기로 하고 다시 켠다.
fn test_input() -> Option<String> {
    #[cfg(debug_assertions)]
    {
        std::env::var("COZZLE_TEST_UPDATE").ok()
    }
    #[cfg(not(debug_assertions))]
    None
}

/// 자동 확인을 할지. 개발 빌드(디버그)는 테스트 주소를 줄 때만 한다.
fn auto_allowed() -> bool {
    // Tests never reach the network.
    !cfg!(test) && (!cfg!(debug_assertions) || override_url().is_some())
}

/// 받아도 되는 주소인지. 정해 둔 호스트의 HTTPS만. 디버그 빌드에서 테스트 주소를 주면 이 컴퓨터(127.0.0.1)의 HTTP도 받는다.
fn allowed_url(url: &str) -> bool {
    allowed_on(HOSTS, url)
}

fn allowed_on(hosts: &[&str], url: &str) -> bool {
    if let Some(rest) = url.strip_prefix("https://") {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        return hosts.contains(&host);
    }
    if override_url().is_some()
        && let Some(rest) = url.strip_prefix("http://")
    {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        return host.split(':').next() == Some("127.0.0.1") && !host.contains('@');
    }
    false
}

/// 내려받는 파일 이름으로 써도 되는지. 경로를 벗어나는 이름을 막는다.
fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name.len() <= 128
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
}

/// 릴리스 응답을 읽는다. 초안·사전 릴리스, 버전 모양이 아닌 태그는 버린다.
fn parse_release(value: &Value) -> Option<Release> {
    if value["draft"].as_bool() != Some(false) || value["prerelease"].as_bool() == Some(true) {
        return None;
    }
    let tag = value["tag_name"].as_str()?.to_owned();
    let version = parse_version(&tag)?;
    let page = value["html_url"]
        .as_str()
        .filter(|u| u.starts_with("https://github.com/teamBuzzle/cozzle/"))
        .unwrap_or(RELEASES)
        .to_owned();
    let assets: Vec<Asset> = value["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let name = a["name"].as_str().filter(|n| safe_name(n))?.to_owned();
            let url = a["browser_download_url"]
                .as_str()
                .filter(|u| allowed_url(u))?
                .to_owned();
            Some(Asset {
                name,
                url,
                size: a["size"].as_u64().unwrap_or(0),
            })
        })
        .collect();
    let find = |f: &dyn Fn(&str) -> bool| assets.iter().find(|a| f(&a.name)).cloned();
    Some(Release {
        notes: clean_notes(value["body"].as_str().unwrap_or("")),
        zip: arch_suffix(std::env::consts::OS, std::env::consts::ARCH)
            .and_then(|suffix| find(&|n| n.ends_with(suffix)))
            .or_else(|| find(&|n| n.ends_with(ASSET_SUFFIX))),
        sums: find(&|n| n == "SHA256SUMS.txt"),
        sig: find(&|n| n == "SHA256SUMS.txt.sig"),
        tag,
        version,
        page,
    })
}

/// 제어 문자를 지우고 길이를 줄인다.
fn clean_notes(body: &str) -> String {
    body.chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(MAX_NOTES)
        .collect()
}

/// 마크다운 한 줄을 글자로. 제목이면 `true`. `[글](주소)`는 글만, 굵게·코드 표시는 지운다.
fn plain_line(line: &str) -> (String, bool) {
    let trimmed = line.trim();
    let heading = trimmed.starts_with('#');
    let mut text = trimmed.trim_start_matches('#').trim_start().to_owned();
    if let Some(rest) = text.strip_prefix("- ").or_else(|| text.strip_prefix("* ")) {
        text = format!("• {rest}");
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(start) = rest.find('[') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        // 주소 안의 괄호(`alert(1)`)까지 짝을 맞춰 닫는 괄호를 찾는다.
        let close = |mid: usize| {
            let mut depth = 0;
            after[mid + 1..].char_indices().find_map(|(i, c)| {
                match c {
                    '(' => depth += 1,
                    ')' if depth == 1 => return Some(mid + 1 + i),
                    ')' => depth -= 1,
                    _ => {}
                }
                None
            })
        };
        match after.find("](").and_then(|mid| Some((mid, close(mid)?))) {
            Some((mid, end)) => {
                out.push_str(&after[..mid]);
                rest = &after[end + 1..];
            }
            None => {
                out.push('[');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    let out = out.replace("**", "").replace('`', "");
    (out.trim_end().to_owned(), heading)
}

/// 받은 상태 코드. 200이 아니어도(404 등) 실패가 아니라 코드로 돌려준다.
/// 리다이렉트는 따라가기 전에 주소를 확인해 한 단계씩 따라간다. `progress`는 받는 동안 받은 바이트 수를 받는다.
fn fetch_to(
    url: &str,
    dest: &Path,
    max: u64,
    slow_ok: bool,
    progress: &dyn Fn(u64),
) -> Result<u16, String> {
    fetch_from(HOSTS, url, dest, max, slow_ok, progress)
}

/// `fetch_to` for a file that only `hosts` may serve, redirects included.
pub(crate) fn fetch_from(
    hosts: &[&str],
    url: &str,
    dest: &Path,
    max: u64,
    slow_ok: bool,
    progress: &dyn Fn(u64),
) -> Result<u16, String> {
    let agent = format!("User-Agent: cozzle/{}", env!("CARGO_PKG_VERSION"));
    let proto = if override_url().is_some() {
        "=http,https"
    } else {
        "=https"
    };
    let mut url = url.to_owned();
    fresh_file(dest)?;
    for _ in 0..5 {
        if !allowed_on(hosts, &url) {
            return Err(tr_args("update.error.blocked_url", &[("url", &url)]));
        }
        let mut command = crate::background::command("curl");
        command
            .args(crate::proxy::curl_args())
            .args(["-sS", "--proto", proto, "--max-filesize"])
            .arg(max.to_string())
            .args(["-H", &agent, "-H", "Accept: application/vnd.github+json"])
            .args(["-w", "%{http_code} %{redirect_url}", "-o"])
            .arg(dest);
        if slow_ok {
            // 큰 파일은 전체 시간 대신 30초 동안 1KB/s 아래로 떨어지면 끊는다.
            command.args([
                "--connect-timeout",
                "10",
                "--speed-time",
                "30",
                "--speed-limit",
                "1024",
            ]);
        } else {
            command.args(["--max-time", "10"]);
        }
        let mut child = command
            .arg(&url)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| tr_args("update.error.curl_failed", &[("error", &e)]))?;
        loop {
            if child.try_wait().map_err(|e| e.to_string())?.is_some() {
                break;
            }
            let got = std::fs::metadata(dest).map_or(0, |m| m.len());
            if got > max {
                let _ = child.kill();
                let _ = child.wait();
                return Err(tr("update.error.too_large").into());
            }
            progress(got);
            std::thread::sleep(Duration::from_millis(150));
        }
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(err.trim().trim_start_matches("curl: ").to_owned());
        }
        let written = String::from_utf8_lossy(&out.stdout);
        let (code, next) = written.split_once(' ').unwrap_or((&written, ""));
        let code: u16 = code.trim().parse().unwrap_or(0);
        if (300..400).contains(&code) && !next.trim().is_empty() {
            url = next.trim().to_owned();
            continue;
        }
        return Ok(code);
    }
    Err(tr("update.error.too_many_redirects").into())
}

/// Where downloads go. On unix a private per-user cache folder: a fixed name in a shared temp
/// folder could be pre-created by another local user with links that make `curl -o` overwrite
/// the victim's files.
pub(crate) fn work_dir() -> Result<PathBuf, String> {
    #[cfg(unix)]
    {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .ok_or("no cache folder")?;
        private_dir(&base.join("cozzle/update"))
    }
    #[cfg(not(unix))]
    {
        // The Windows temp folder is already per user.
        let dir = std::env::temp_dir().join("cozzle-update");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(dir)
    }
}

/// Creates `dir` as 0700 and refuses it unless it is a real folder of ours nobody else can open.
#[cfg(unix)]
fn private_dir(dir: &Path) -> Result<PathBuf, String> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| e.to_string())?;
    crate::pty_proto::check_dir(dir, crate::pty_proto::my_uid()).map_err(|e| e.to_string())?;
    Ok(dir.to_path_buf())
}

/// Replaces whatever is at `path` with a new empty file of ours, so `curl -o` never writes through a link.
fn fresh_file(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e.to_string()),
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path).map(drop).map_err(|e| e.to_string())
}

/// 최신 릴리스. 아직 릴리스가 없으면(404) `None`.
fn fetch_latest() -> Result<Option<Release>, String> {
    let file = work_dir()?.join(format!("latest-{}.json", std::process::id()));
    let url = override_url().unwrap_or_else(|| API.to_owned());
    let code = fetch_to(&url, &file, MAX_SMALL, false, &|_| {});
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let _ = std::fs::remove_file(&file);
    match code? {
        200 => {}
        404 => return Ok(None),
        code => return Err(tr_args("update.error.github_status", &[("code", &code)])),
    }
    let value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    Ok(parse_release(&value))
}

/// SHA256SUMS.txt에서 `name`의 해시.
fn expected_sum(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        let file = file.trim().trim_start_matches('*');
        (file == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

/// The hash of `name` from SHA256SUMS.txt, only when `sig` is `key`'s signature over the whole file.
/// Release files are named `cozzle-v<version>-…`, so requiring that prefix ties the signed hash to
/// `version`; with `version > current` an older, validly signed release served as latest is refused.
fn signed_sum(
    sums: &[u8],
    sig: &[u8],
    key: &[u8],
    name: &str,
    version: Version,
    current: Version,
) -> Result<String, String> {
    use ring::signature::{ED25519, UnparsedPublicKey};
    let bad = || tr("update.error.bad_signature").to_owned();
    if version <= current || !name.starts_with(&format!("cozzle-v{}-", show(version))) {
        return Err(bad());
    }
    UnparsedPublicKey::new(&ED25519, key)
        .verify(sums, sig)
        .map_err(|_| bad())?;
    let text = std::str::from_utf8(sums).map_err(|_| bad())?;
    expected_sum(text, name).ok_or_else(|| tr("update.error.no_hash").into())
}

pub(crate) fn sha256(path: &Path) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let failed = |_| tr("update.error.hash_failed").to_owned();
    let mut file = std::fs::File::open(path).map_err(failed)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0; 1 << 16];
    loop {
        let n = std::io::Read::read(&mut file, &mut buf).map_err(failed)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// What `cozzle update` can press on the card.
#[derive(Clone, Copy, Debug)]
pub enum Step {
    Install,
    Restart,
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Stage {
    #[default]
    Hidden,
    /// 새 버전을 찾았다.
    Available,
    /// 설치하는 중. 단계 이름과 (받은 바이트, 전체 바이트).
    Working(String, Option<(u64, u64)>),
    /// 새 앱을 디스크에 바꿔 넣었다. 지금 다시 켜거나 다음에 끌 때 적용한다.
    Ready,
    /// 다시 켜면 멈출 프로그램을 보이고 확인을 받는다.
    Confirm(Vec<Interrupted>),
    /// 소스에서 빌드한 cozzle이라 자동으로 바꾸지 않는다.
    Source,
    /// A Linux system package: its package manager updates it, from a terminal tab.
    Package(install::Package),
    Failed(String),
    /// 메뉴에서 확인했는데 새 버전이 없다.
    UpToDate,
    /// 메뉴에서 확인했는데 실패했다.
    CheckFailed(String),
}

/// 다시 켜면 멈추는 터미널 프로그램 하나. 앱이 채운다.
#[derive(Clone, Debug, PartialEq)]
pub struct Interrupted {
    pub tab: usize,
    /// 탭 이름.
    pub place: String,
    /// 프로그램 이름.
    pub program: String,
    /// 다시 켠 뒤 같은 탭에서 다시 돌릴 명령. 에이전트는 None(세션을 이어서 연다).
    pub rerun: Option<String>,
    pub checked: bool,
}

/// 업데이트 카드의 상태 흐름. 화면과 떼어 시험한다.
#[derive(Debug, Default)]
struct Flow {
    stage: Stage,
    /// 새 앱을 디스크에 넣었다. 다음에 켜면 새 버전이다.
    staged: bool,
}

impl Flow {
    /// 확인해도 되는지. 바꿔 넣은 뒤에는 자동 확인을 하지 않는다(다시 설치하지 않게).
    fn may_check(&self, manual: bool) -> bool {
        !matches!(
            self.stage,
            Stage::Working(..) | Stage::Ready | Stage::Confirm(_)
        ) && (manual || !self.staged)
    }

    fn installed(&mut self) {
        self.stage = Stage::Ready;
        self.staged = true;
    }

    /// 다음에 끌 때 적용한다. 새 앱은 이미 디스크에 있으니 카드만 닫는다.
    fn defer(&mut self) {
        self.stage = Stage::Hidden;
    }

    /// 다시 켜기를 부탁받았다. 멈출 프로그램이 없으면 바로 다시 켤 명령 목록(빈 것)을 돌려준다.
    fn ask(&mut self, items: Vec<Interrupted>) -> Option<Vec<(usize, String)>> {
        if items.is_empty() {
            return Some(Vec::new());
        }
        self.stage = Stage::Confirm(items);
        None
    }

    fn toggle(&mut self, index: usize) {
        if let Stage::Confirm(items) = &mut self.stage
            && let Some(item) = items.get_mut(index)
            && item.rerun.is_some()
        {
            item.checked = !item.checked;
        }
    }

    /// 확인했다. 고른 명령을 돌려주고, 끝내기가 취소돼도 다시 시작 단추가 남게 Ready로 둔다.
    fn confirm(&mut self) -> Vec<(usize, String)> {
        let Stage::Confirm(items) = std::mem::replace(&mut self.stage, Stage::Ready) else {
            return Vec::new();
        };
        items
            .into_iter()
            .filter(|i| i.checked)
            .filter_map(|i| Some((i.tab, i.rerun?)))
            .collect()
    }

    fn cancel(&mut self) {
        if matches!(self.stage, Stage::Confirm(_)) {
            self.stage = Stage::Ready;
        }
    }
}

/// 앱에 맡기는 일. 알림 목록·운영체제 알림과 사용자 설정 쓰기는 앱이 한다.
pub enum UpdateEvent {
    Alert {
        title: String,
        body: String,
        failed: bool,
    },
    /// "나중에"를 누른 버전 태그를 사용자 설정에 쓴다. 더 새 버전이 나올 때까지 자동으로 띄우지 않는다.
    Later(String),
    /// 다시 켜기를 눌렀다. 앱은 멈출 프로그램을 모아 `Updater::ask`로 돌려준다.
    Restart,
    /// 확인을 마쳤으니 상태를 저장하고 새 앱으로 다시 켠다. (탭, 다시 돌릴 명령)
    RestartNow(Vec<(usize, String)>),
    /// 터미널 탭을 열어 이 명령을 돌린다(소스 빌드에서 설치하기).
    RunInTerminal(String),
}

pub struct Updater {
    release: Option<Release>,
    flow: Flow,
    /// 운영체제 알림까지 띄운 버전. 같은 버전을 6시간마다 다시 알리지 않는다.
    announced: Option<String>,
    checking: bool,
    /// When the last automatic check ran. Wall clock, because it must keep counting while the computer sleeps.
    last_auto: Option<std::time::SystemTime>,
    /// 끝날 때 새 앱을 띄울지.
    relaunch: Option<install::Relaunch>,
    /// 상태가 바뀔 때마다 올린다. 늦게 끝난 "최신 버전" 카드 닫기 타이머가 새 카드를 닫지 않게.
    generation: u64,
    /// 소스 빌드일 때 열 수 있는 설치된 앱.
    installed_copy: Option<PathBuf>,
}

impl EventEmitter<UpdateEvent> for Updater {}

impl Updater {
    pub fn new(cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FIRST_DELAY).await;
            loop {
                if this.update(cx, |this, cx| this.tick(cx)).is_err() {
                    break;
                }
                cx.background_executor().timer(TICK).await;
            }
        })
        .detach();
        cx.on_app_quit(|this, _| {
            if let Some(relaunch) = this.relaunch.as_ref().filter(|r| r.fresh()) {
                relaunch.spawn();
            }
            async {}
        })
        .detach();
        Self {
            relaunch: None,
            release: None,
            flow: Flow::default(),
            installed_copy: None,
            announced: None,
            last_auto: None,
            checking: false,
            generation: 0,
        }
    }

    fn set_stage(&mut self, stage: Stage, cx: &mut Context<Self>) {
        self.flow.stage = stage;
        self.generation += 1;
        cx.notify();
    }

    /// Runs the automatic check when it is due (`due`).
    fn tick(&mut self, cx: &mut Context<Self>) {
        let hour = crate::settings::Settings::load().managed().update_hour;
        let since = self.last_auto.and_then(|at| at.elapsed().ok());
        if due(hour, local_hour(), since) {
            self.last_auto = Some(std::time::SystemTime::now());
            self.check(false, cx);
        }
    }

    /// 최신 릴리스를 확인한다. `manual`(메뉴)이면 설정·"나중에" 누른 버전과 상관없이 확인하고 결과를 늘 보인다.
    /// 자동 확인은 실패를 기록만 한다.
    pub fn check(&mut self, manual: bool, cx: &mut Context<Self>) {
        let settings = crate::settings::Settings::load().managed();
        // The organization turned updates off: no automatic or manual check.
        if crate::policy::current().locks("updateCheck") {
            if manual {
                self.set_stage(Stage::CheckFailed(tr("policy.off").into()), cx);
            }
            return;
        }
        if manual && self.flow.staged && self.flow.stage == Stage::Hidden {
            return self.set_stage(Stage::Ready, cx);
        }
        if self.checking
            || !self.flow.may_check(manual)
            || (!manual && !(settings.update_check && auto_allowed()))
        {
            return;
        }
        self.checking = true;
        cx.spawn(async move |this, cx| {
            let found = cx.background_spawn(async { fetch_latest() }).await;
            this.update(cx, |this, cx| {
                this.checking = false;
                this.found(found, manual, settings.update_later, cx)
            })
            .ok();
        })
        .detach();
    }

    fn found(
        &mut self,
        found: Result<Option<Release>, String>,
        manual: bool,
        later: Option<String>,
        cx: &mut Context<Self>,
    ) {
        // An installation began while the check ran. Its card must not offer the update again.
        if !self.flow.may_check(manual) {
            return;
        }
        let release = match found {
            Ok(release) => release.filter(|r| r.version > current()),
            Err(error) => {
                eprintln!("cozzle: 업데이트를 확인하지 못했습니다: {error}");
                if manual {
                    self.set_stage(Stage::CheckFailed(error), cx);
                }
                return;
            }
        };
        let Some(release) = release else {
            if manual {
                self.set_stage(Stage::UpToDate, cx);
                let generation = self.generation;
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                    this.update(cx, |this, cx| {
                        if this.generation == generation {
                            this.set_stage(Stage::Hidden, cx);
                        }
                    })
                    .ok();
                })
                .detach();
            }
            return;
        };
        if !manual && later.as_deref() == Some(release.tag.as_str()) {
            return;
        }
        if self.announced.as_deref() != Some(release.tag.as_str()) {
            self.announced = Some(release.tag.clone());
            cx.emit(UpdateEvent::Alert {
                title: tr_args(
                    "update.alert.available",
                    &[("version", &show(release.version))],
                ),
                body: tr("update.alert.available_body").into(),
                failed: false,
            });
        }
        self.release = Some(release);
        self.set_stage(Stage::Available, cx);
        // 화면 확인용: 디버그 빌드에서 앱을 앞으로 띄우지 않고 단추를 누른 것처럼 한다.
        match test_input().as_deref() {
            Some("install" | "restart") => self.install(cx),
            Some("later") => self.later(cx),
            _ => {}
        }
    }

    /// Installs the new version the way this copy was installed. A copy that cannot be replaced
    /// here gets a card saying how to update it, or the release page.
    fn install(&mut self, cx: &mut Context<Self>) {
        self.install_as(install::detect, cx);
    }

    /// `detect` can wait for other programs, so it runs in the background while the card says that it works.
    fn install_as(&mut self, detect: impl FnOnce() -> install::Method + Send + 'static, cx: &mut Context<Self>) {
        let Some(release) = self.release.clone() else {
            return;
        };
        if matches!(self.flow.stage, Stage::Working(..)) {
            return;
        }
        self.set_stage(Stage::Working(tr("update.step.preparing").into(), None), cx);
        cx.spawn(async move |this, cx| {
            let method = cx.background_spawn(async move { detect() }).await;
            this.update(cx, |this, cx| this.install_by(method, release, cx)).ok();
        })
        .detach();
    }

    fn install_by(&mut self, method: install::Method, release: Release, cx: &mut Context<Self>) {
        eprintln!("cozzle: 업데이트 설치 방식: {method:?}");
        match method {
            install::Method::Source => {
                self.installed_copy = install::installed_copy();
                return self.set_stage(Stage::Source, cx);
            }
            install::Method::Package(package) if package.has_repository() => {
                return self.set_stage(Stage::Package(package), cx);
            }
            // Installed from a downloaded package: the release page has the new one.
            install::Method::Package(_) => return self.download_by_hand(&release.page, cx),
            // Outside macOS, a folder we cannot write to: open this system's release file to download.
            install::Method::Unknown if !cfg!(target_os = "macos") => {
                return self.download_by_hand(release.zip.as_ref().map_or(&release.page, |a| &a.url), cx);
            }
            install::Method::Unknown => return self.download_by_hand(&release.page, cx),
            _ => {}
        }
        let (tx, rx) = smol::channel::unbounded();
        std::thread::spawn(move || {
            let done = install::run(&method, &release, &tx);
            let _ = tx.send_blocking(install::Progress::Done(done));
        });
        cx.spawn(async move |this, cx| {
            while let Ok(message) = rx.recv().await {
                let alive = this.update(cx, |this, cx| this.progress(message, cx));
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// This copy can't be replaced here: opens `url` and leaves the card as it was before.
    fn download_by_hand(&mut self, url: &str, cx: &mut Context<Self>) {
        self.set_stage(Stage::Available, cx);
        cx.open_url(url);
    }

    fn progress(&mut self, message: install::Progress, cx: &mut Context<Self>) {
        use install::Progress;
        match message {
            Progress::Step(step) => {
                let bytes = match &self.flow.stage {
                    Stage::Working(_, bytes) => *bytes,
                    _ => None,
                };
                self.flow.stage = Stage::Working(step, bytes);
                cx.notify();
            }
            Progress::Bytes(got, total) => {
                if let Stage::Working(_, bytes) = &mut self.flow.stage {
                    *bytes = Some((got, total));
                }
                cx.notify();
            }
            Progress::Done(Ok(installed)) => {
                if installed.moved {
                    cx.emit(UpdateEvent::Alert {
                        title: tr("update.alert.moved_title").into(),
                        body: tr("update.alert.moved_body").into(),
                        failed: false,
                    });
                }
                self.relaunch = Some(install::Relaunch {
                    at: std::time::Instant::now(),
                    app: installed.app,
                });
                self.flow.installed();
                self.set_stage(Stage::Ready, cx);
                if test_input().as_deref() == Some("restart") {
                    self.restart(cx);
                }
            }
            Progress::Done(Err(error)) => {
                cx.emit(UpdateEvent::Alert {
                    title: tr("update.alert.failed").into(),
                    body: error.clone(),
                    failed: true,
                });
                self.set_stage(Stage::Failed(error), cx);
            }
        }
    }

    /// 화면 확인용(디버그 `dump`): 카드 상태.
    #[cfg(debug_assertions)]
    pub fn debug_stage(&self) -> String {
        format!("{:?} staged={}", self.flow.stage, self.flow.staged)
    }

    /// 다시 켜기를 부탁한다. 앱이 멈출 프로그램을 모아 `ask`를 부른다.
    fn restart(&mut self, cx: &mut Context<Self>) {
        if self.relaunch.is_some() {
            cx.emit(UpdateEvent::Restart);
        }
    }

    /// 앱이 모은 멈출 프로그램. 없으면 바로 다시 켜고, 있으면 카드에서 확인을 받는다.
    pub fn ask(&mut self, items: Vec<Interrupted>, cx: &mut Context<Self>) {
        match self.flow.ask(items) {
            Some(rerun) => self.restart_now(rerun, cx),
            None => {
                self.generation += 1;
                cx.notify();
                if test_input().as_deref() == Some("restart") {
                    let rerun = self.flow.confirm();
                    self.restart_now(rerun, cx);
                }
            }
        }
    }

    fn restart_now(&mut self, rerun: Vec<(usize, String)>, cx: &mut Context<Self>) {
        if let Some(relaunch) = &mut self.relaunch {
            relaunch.at = std::time::Instant::now();
            cx.emit(UpdateEvent::RestartNow(rerun));
        }
    }

    /// 다음에 끌 때 적용한다. 새 앱은 이미 바꿔 넣었으니 끄고 켜면 새 버전이다.
    fn defer(&mut self, cx: &mut Context<Self>) {
        self.flow.defer();
        self.generation += 1;
        cx.notify();
    }

    /// 소스 빌드에서: 설치된 앱을 연다. 지금 앱은 끄지 않는다.
    fn open_installed(&mut self, cx: &mut Context<Self>) {
        if let Some(app) = &self.installed_copy {
            let _ = crate::background::command("/usr/bin/open")
                .arg("-n")
                .arg(app)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
        }
        self.set_stage(Stage::Hidden, cx);
    }

    /// From a source build: runs the install script in a visible terminal tab.
    fn install_in_terminal(&mut self, cx: &mut Context<Self>) {
        cx.emit(UpdateEvent::RunInTerminal(format!(
            "curl -fsSL {INSTALL_SCRIPT} | sh\n"
        )));
        self.set_stage(Stage::Hidden, cx);
    }

    /// From a system package: types the upgrade command into a visible terminal tab, where the
    /// user sees it and answers the sudo prompt.
    fn upgrade_in_terminal(&mut self, package: install::Package, cx: &mut Context<Self>) {
        cx.emit(UpdateEvent::RunInTerminal(format!(
            "{}\n",
            package.upgrade_command()
        )));
        self.set_stage(Stage::Hidden, cx);
    }

    fn open_page(&mut self, cx: &mut Context<Self>) {
        let page = self
            .release
            .as_ref()
            .map_or(RELEASES.to_owned(), |r| r.page.clone());
        cx.open_url(&page);
    }

    /// `cozzle update status`.
    pub fn status_json(&self) -> Value {
        let state = match &self.flow.stage {
            Stage::Working(..) => "installing",
            Stage::Failed(_) => "failed",
            _ if self.flow.staged => "installed",
            _ if self.release.is_some() => "available",
            _ => "none",
        };
        let error = match &self.flow.stage {
            Stage::Failed(error) | Stage::CheckFailed(error) => Some(error),
            _ => None,
        };
        json!({ "state": state, "version": self.release.as_ref().map(|r| &r.tag), "error": error })
    }

    /// Whether a button of the card works now.
    pub fn may(&self, step: Step) -> Result<(), String> {
        let busy = matches!(self.flow.stage, Stage::Working(..));
        match step {
            _ if busy => Err("an update is installing".into()),
            Step::Install if self.release.is_none() => {
                Err("no new version known; `cozzle action run check-for-updates` looks for one".into())
            }
            Step::Install if self.flow.staged => Err("already installed; `cozzle update restart` applies it".into()),
            Step::Restart if self.relaunch.is_none() => Err("no installed update waits for a restart".into()),
            _ => Ok(()),
        }
    }

    pub fn take(&mut self, step: Step, cx: &mut Context<Self>) {
        match step {
            Step::Install => self.install(cx),
            Step::Restart => self.restart(cx),
        }
    }

    /// Whether the card is up.
    pub fn shown(&self) -> bool {
        self.flow.stage != Stage::Hidden
    }

    /// The notification was clicked: shows the closed card again, or checks like the menu when no version is known.
    pub fn reveal(&mut self, cx: &mut Context<Self>) {
        if self.flow.stage != Stage::Hidden {
            return;
        }
        if self.release.is_some() && !self.flow.staged {
            return self.set_stage(Stage::Available, cx);
        }
        self.check(true, cx);
    }

    /// 이 버전은 더 새 버전이 나올 때까지 자동으로 띄우지 않는다. 메뉴의 "업데이트 확인…"으로는 다시 볼 수 있다.
    fn later(&mut self, cx: &mut Context<Self>) {
        if let Some(release) = &self.release {
            cx.emit(UpdateEvent::Later(release.tag.clone()));
        }
        self.set_stage(Stage::Hidden, cx);
    }

    /// 다시 켜면 멈출 프로그램 목록. 다시 돌릴 수 있는 명령은 고를 수 있다.
    fn render_interrupted(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let Stage::Confirm(items) = &self.flow.stage else {
            return None;
        };
        Some(
            div()
                .id("update-interrupted")
                .max_h(px(220.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(4.))
                .text_size(px(12.))
                .children(items.iter().enumerate().map(|(i, item)| {
                    let note = match &item.rerun {
                        Some(command) => {
                            tr_args("update.interrupted.rerun", &[("command", command)])
                        }
                        None => tr("update.interrupted.resume").to_owned(),
                    };
                    div()
                        .id(("update-item", i))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .p(px(6.))
                        .rounded(px(6.))
                        .bg(theme::background())
                        .when(item.rerun.is_some(), |d| {
                            d.cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.flow.toggle(i);
                                    cx.notify();
                                }))
                        })
                        .child(
                            div()
                                .size(px(14.))
                                .flex_shrink_0()
                                .rounded(px(3.))
                                .border_1()
                                .border_color(theme::border())
                                .when(item.rerun.is_none(), |d| d.invisible())
                                .when(item.checked, |d| {
                                    d.bg(theme::accent()).border_color(theme::accent())
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .min_w(px(0.))
                                .child(
                                    div()
                                        .truncate()
                                        .text_color(theme::text())
                                        .child(format!("{} · {}", item.program, item.place)),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_color(theme::text_secondary())
                                        .child(note),
                                ),
                        )
                }))
                .into_any_element(),
        )
    }

    /// 릴리스 노트. 길면 카드 안에서 스크롤한다.
    fn render_notes(notes: &str) -> Option<AnyElement> {
        let lines: Vec<(String, bool)> = notes
            .lines()
            .map(plain_line)
            .filter(|(text, _)| !text.is_empty())
            .collect();
        if lines.is_empty() {
            return None;
        }
        Some(
            div()
                .id("update-notes")
                .max_h(px(220.))
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(2.))
                .p(px(8.))
                .rounded(px(6.))
                .bg(theme::background())
                .text_size(px(12.))
                .text_color(theme::text_secondary())
                .children(lines.into_iter().map(|(text, heading)| {
                    div()
                        .when(heading, |d| {
                            d.mt(px(4.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(theme::text())
                        })
                        .child(text)
                }))
                .into_any_element(),
        )
    }
}

fn button(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(26.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(6.))
        .text_size(px(12.))
        .cursor_pointer()
        .when(primary, |d| {
            d.bg(theme::accent())
                .text_color(rgb(0xFFFFFF))
                .font_weight(FontWeight::SEMIBOLD)
        })
        .when(!primary, |d| {
            d.bg(theme::selection())
                .hover(|s| s.bg(theme::segment_on()))
        })
        .child(label)
}

/// 단추 줄 순서: 보조 단추들 뒤에 주 단추. 같은 쪽끼리는 적은 순서 그대로다.
fn primary_last<T>(mut buttons: Vec<(bool, T)>) -> Vec<T> {
    buttons.sort_by_key(|(primary, _)| *primary);
    buttons.into_iter().map(|(_, b)| b).collect()
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1}MB", bytes as f64 / 1_048_576.)
}

/// The card title for `stage`. `now` and `new` are the running and the found version.
fn stage_title(stage: &Stage, now: &str, new: &str) -> String {
    match stage {
        Stage::UpToDate => tr_args("update.title.up_to_date", &[("version", &now)]),
        Stage::CheckFailed(_) => tr("update.title.check_failed").to_owned(),
        Stage::Working(..) => tr_args("update.title.installing", &[("version", &new)]),
        Stage::Ready => tr("update.title.ready").to_owned(),
        Stage::Confirm(_) => tr("update.title.confirm").to_owned(),
        Stage::Failed(_) => tr_args("update.title.install_failed", &[("version", &new)]),
        _ => tr_args(
            "update.title.available",
            &[("version", &new), ("current", &now)],
        ),
    }
}

/// The line under the title and whether it reports a failure.
fn stage_detail(stage: &Stage, new: &str, installed_copy: bool) -> Option<(String, bool)> {
    match stage {
        Stage::CheckFailed(e) | Stage::Failed(e) => Some((e.clone(), true)),
        Stage::Working(step, Some((got, total))) if *total > 0 => Some((
            format!(
                "{step} {} / {} ({:.0}%)",
                megabytes(*got),
                megabytes(*total),
                (*got as f64 / *total as f64 * 100.).min(100.)
            ),
            false,
        )),
        Stage::Working(step, _) => Some((step.clone(), false)),
        Stage::Ready => Some((tr_args("update.detail.ready", &[("version", &new)]), false)),
        Stage::Confirm(_) => Some((tr("update.detail.confirm").into(), false)),
        Stage::Source => Some((
            tr(if installed_copy {
                "update.detail.source_installed"
            } else {
                "update.detail.source"
            })
            .into(),
            false,
        )),
        Stage::Package(_) => Some((tr("update.detail.package").into(), false)),
        _ => None,
    }
}

/// How much of the download has arrived, from 0 to 1, once its size is known.
fn download_share(stage: &Stage) -> Option<f32> {
    match stage {
        Stage::Working(_, Some((got, total))) if *total > 0 => {
            Some((*got as f32 / *total as f32).clamp(0., 1.))
        }
        _ => None,
    }
}

impl Render for Updater {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.flow.stage == Stage::Hidden {
            return div().absolute().into_any_element();
        }
        let now = show(current());
        let release = self.release.clone();
        let new = release
            .as_ref()
            .map(|r| show(r.version))
            .unwrap_or_default();
        let title = stage_title(&self.flow.stage, &now, &new);
        let detail = stage_detail(&self.flow.stage, &new, self.installed_copy.is_some());
        let progress = download_share(&self.flow.stage);
        let notes = match (&self.flow.stage, &release) {
            (Stage::Available, Some(r)) => Self::render_notes(&r.notes),
            _ => None,
        };
        let actions = match &self.flow.stage {
            Stage::Available => vec![
                (
                    true,
                    button("update-now", tr("update.button.update_now"), true)
                    .on_click(cx.listener(|this, _, _, cx| this.install(cx))),
                ),
                (
                    false,
                    button("update-page", tr("update.button.view_release"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.open_page(cx))),
                ),
                (
                    false,
                    button("update-later", tr("update.button.later"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.later(cx))),
                ),
            ],
            Stage::Failed(_) => vec![
                (
                    true,
                    button("update-retry", tr("update.button.retry"), true)
                        .on_click(cx.listener(|this, _, _, cx| this.install(cx))),
                ),
                (
                    false,
                    button("update-page", tr("update.button.release_page"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.open_page(cx))),
                ),
            ],
            Stage::Working(..) => Vec::new(),
            Stage::Ready => vec![
                (
                    true,
                    button("update-restart", tr("update.button.restart"), true)
                        .on_click(cx.listener(|this, _, _, cx| this.restart(cx))),
                ),
                (
                    false,
                    button("update-on-quit", tr("update.button.on_quit"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.defer(cx))),
                ),
            ],
            Stage::Confirm(_) => vec![
                (
                    true,
                    button("update-confirm", tr("update.button.restart"), true).on_click(
                        cx.listener(|this, _, _, cx| {
                            let rerun = this.flow.confirm();
                            this.restart_now(rerun, cx);
                            cx.notify();
                        }),
                    ),
                ),
                (
                    false,
                    button("update-cancel", tr("common.cancel"), false).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.flow.cancel();
                            cx.notify();
                        },
                    )),
                ),
            ],
            Stage::Source => vec![
                if self.installed_copy.is_some() {
                    (
                        true,
                        button(
                            "update-open-installed",
                            tr("update.button.open_installed"),
                            true,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.open_installed(cx))),
                    )
                } else {
                    (
                        true,
                        button("update-install-script", tr("update.button.install"), true)
                            .on_click(cx.listener(|this, _, _, cx| this.install_in_terminal(cx))),
                    )
                },
                (
                    false,
                    button("update-page", tr("update.button.view_release"), false)
                        .on_click(cx.listener(|this, _, _, cx| this.open_page(cx))),
                ),
            ],
            Stage::Package(package) => {
                let package = *package;
                vec![
                    (
                        true,
                        button("update-in-terminal", tr("update.button.in_terminal"), true)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.upgrade_in_terminal(package, cx);
                            })),
                    ),
                    (
                        false,
                        button("update-page", tr("update.button.view_release"), false)
                            .on_click(cx.listener(|this, _, _, cx| this.open_page(cx))),
                    ),
                ]
            }
            _ => vec![(
                false,
                button("update-ok", tr("common.ok"), false)
                    .on_click(cx.listener(|this, _, _, cx| this.set_stage(Stage::Hidden, cx))),
            )],
        };
        // 모든 단계에서 단추는 카드 오른쪽 아래, 주 단추가 맨 오른쪽이다.
        let buttons = div()
            .flex()
            .flex_wrap()
            .justify_end()
            .gap(px(6.))
            .children(primary_last(actions));
        let card = div()
            .id("update-card")
            .occlude()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(14.))
            .rounded(px(10.))
            .bg(theme::sidebar())
            .border_1()
            .border_color(theme::border())
            .shadow_lg()
            .text_size(px(13.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::text())
                    .child(title),
            )
            .children(detail.map(|(text, failed)| {
                div()
                    .text_size(px(12.))
                    .text_color(if failed {
                        theme::deleted()
                    } else {
                        theme::text_secondary()
                    })
                    .child(text)
            }))
            .children(progress.map(|amount| {
                div()
                    .h(px(4.))
                    .w_full()
                    .rounded(px(2.))
                    .bg(theme::selection())
                    .child(
                        div()
                            .h_full()
                            .w(relative(amount))
                            .rounded(px(2.))
                            .bg(theme::accent()),
                    )
            }))
            .children(notes)
            .children(self.render_interrupted(cx))
            .child(buttons);
        // The app gives it its place and width (`render_corner`).
        crate::motion::rise_in(card, "update-in").into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // `super::*`는 gpui의 `test` 속성까지 가져와 표준 `#[test]`를 가린다.
    use super::{
        ASSET_SUFFIX, Flow, Interrupted, RELEASES, Stage, Value, allowed_url, arch_suffix, current,
        MAX_NOTES, UPDATE_KEY, clean_notes, expected_sum, fetch_latest, fetch_to, parse_release,
        parse_version, plain_line, primary_last, safe_name, sha256, signed_sum,
    };
    use serde_json::json;

    #[test]
    fn automatic_check_follows_the_chosen_hour() {
        use super::{EVERY, due};
        use std::time::Duration;
        let ago = |hours: u64| Some(Duration::from_secs(hours * 3600));
        // No hour: at launch, then every 6 hours.
        assert!(due(None, Some(10), None) && !due(None, Some(10), ago(5)) && due(None, None, Some(EVERY)));
        // An hour: only while the clock shows it, and once in that hour.
        assert!(!due(Some(3), Some(10), None) && due(Some(3), Some(3), None));
        assert!(!due(Some(3), Some(3), Some(Duration::from_secs(600))) && due(Some(3), Some(3), ago(24)));
        // An unreadable clock never checks at an hour.
        assert!(!due(Some(3), None, None));
        assert!(super::local_hour().is_some_and(|h| h < 24));
    }

    #[test]
    fn staging_flow() {
        let mut flow = Flow::default();
        assert!(flow.may_check(false));
        flow.stage = Stage::Working("받는 중".into(), None);
        assert!(!flow.may_check(true));
        flow.installed();
        assert_eq!(flow.stage, Stage::Ready);
        assert!(!flow.may_check(false) && !flow.may_check(true));
        // 끌 때 적용: 카드만 닫고 자동 확인은 다시 하지 않는다(같은 버전을 또 받지 않게).
        flow.defer();
        assert_eq!(flow.stage, Stage::Hidden);
        assert!(flow.staged && !flow.may_check(false) && flow.may_check(true));
        // 멈출 프로그램이 없으면 바로 다시 켠다.
        flow.stage = Stage::Ready;
        assert_eq!(flow.ask(Vec::new()), Some(Vec::new()));
        let item = |tab, rerun: Option<&str>| Interrupted {
            tab,
            place: "w · t".into(),
            program: "npm".into(),
            rerun: rerun.map(str::to_owned),
            checked: rerun.is_some(),
        };
        let items = vec![
            item(1, Some("npm run dev")),
            item(2, None),
            item(3, Some("make")),
        ];
        assert_eq!(flow.ask(items), None);
        assert!(matches!(flow.stage, Stage::Confirm(_)));
        flow.toggle(2);
        flow.toggle(1); // 에이전트(다시 돌릴 명령 없음)는 고를 수 없다.
        flow.toggle(9);
        flow.cancel();
        assert_eq!(flow.stage, Stage::Ready);
        flow.ask(vec![item(1, Some("npm run dev")), item(3, Some("make"))]);
        flow.toggle(1);
        assert_eq!(flow.confirm(), vec![(1, "npm run dev".to_owned())]);
        // 끝내기가 취소돼도 다시 시작 단추가 남는다.
        assert_eq!(flow.stage, Stage::Ready);
        assert_eq!(flow.confirm(), Vec::new());
    }

    #[test]
    fn primary_button_goes_right() {
        let row = primary_last(vec![(true, "update"), (false, "page"), (false, "later")]);
        assert_eq!(row, vec!["page", "later", "update"]);
        assert_eq!(primary_last(vec![(false, "ok")]), vec!["ok"]);
    }

    #[test]
    fn versions_compare() {
        assert_eq!(parse_version("v0.2.10"), Some((0, 2, 10)));
        assert_eq!(parse_version("1.0.0"), Some((1, 0, 0)));
        assert!(parse_version("v1.0.0-rc.1").is_none());
        assert!(parse_version("v1.0").is_none() && parse_version("v1.0.0.1").is_none());
        assert!(parse_version("v0.10.0") > parse_version("v0.9.9"));
        assert_eq!(current(), parse_version(env!("CARGO_PKG_VERSION")).unwrap());
    }

    #[test]
    fn release_is_checked() {
        let good: Value = serde_json::from_str(r###"{
            "tag_name": "v9.0.0", "draft": false, "prerelease": false,
            "html_url": "https://github.com/teamBuzzle/cozzle/releases/tag/v9.0.0",
            "body": "## Features\n- **ui**: 새 [카드](https://x.example) ([abc](https://github.com/x))\u0007",
            "assets": [
                {"name": "../evil.dmg", "size": 1, "browser_download_url": "https://github.com/a"},
                {"name": "other.dmg", "size": 1, "browser_download_url": "http://github.com/a"},
                {"name": "cozzle-v9.0.0-macos-universal.zip", "size": 10,
                 "browser_download_url": "https://github.com/teamBuzzle/cozzle/releases/download/v9.0.0/cozzle-v9.0.0-macos-universal.zip"},
                {"name": "cozzle-v9.0.0-linux-x86_64.tar.gz", "size": 11,
                 "browser_download_url": "https://github.com/teamBuzzle/cozzle/releases/download/v9.0.0/cozzle-v9.0.0-linux-x86_64.tar.gz"},
                {"name": "cozzle-v9.0.0-linux-aarch64.tar.gz", "size": 12,
                 "browser_download_url": "https://github.com/teamBuzzle/cozzle/releases/download/v9.0.0/cozzle-v9.0.0-linux-aarch64.tar.gz"},
                {"name": "cozzle-v9.0.0-windows-x86_64.zip", "size": 13,
                 "browser_download_url": "https://github.com/teamBuzzle/cozzle/releases/download/v9.0.0/cozzle-v9.0.0-windows-x86_64.zip"},
                {"name": "SHA256SUMS.txt", "size": 1,
                 "browser_download_url": "https://github.com/teamBuzzle/cozzle/releases/download/v9.0.0/SHA256SUMS.txt"},
                {"name": "SHA256SUMS.txt.sig", "size": 64,
                 "browser_download_url": "https://github.com/teamBuzzle/cozzle/releases/download/v9.0.0/SHA256SUMS.txt.sig"}
            ]
        }"###)
        .unwrap();
        let r = parse_release(&good).unwrap();
        assert_eq!(r.version, (9, 0, 0));
        // 운영체제마다 제 파일을 고른다. macOS는 옛 판도 쓰는 `-macos-universal.zip`이다.
        let zip = r.zip.unwrap();
        assert!(zip.name.ends_with(ASSET_SUFFIX));
        if cfg!(target_os = "macos") {
            assert_eq!(zip.name, "cozzle-v9.0.0-macos-universal.zip");
        }
        assert!(r.sums.is_some() && r.sig.is_some() && !r.notes.contains('\u{7}'));
        for (key, value) in [
            ("draft", json!(true)),
            ("prerelease", json!(true)),
            ("tag_name", json!("nightly")),
        ] {
            let mut bad = good.clone();
            bad[key] = value;
            assert!(parse_release(&bad).is_none(), "{key}");
        }
        // 다른 저장소의 페이지 주소는 기본 릴리스 페이지로 바꾼다.
        let mut odd = good.clone();
        odd["html_url"] = json!("https://evil.example/");
        assert_eq!(parse_release(&odd).unwrap().page, RELEASES);
    }

    #[test]
    fn macos_prefers_arch_zip() {
        assert_eq!(arch_suffix("macos", "aarch64"), Some("-macos-arm64.zip"));
        assert_eq!(arch_suffix("macos", "x86_64"), Some("-macos-x86_64.zip"));
        assert_eq!(arch_suffix("macos", "powerpc"), None);
        assert_eq!(arch_suffix("linux", "aarch64"), None);
        assert_eq!(arch_suffix("windows", "x86_64"), None);
        let asset = |name: &str, size: u64| {
            json!({"name": name, "size": size,
                   "browser_download_url": format!("https://github.com/teamBuzzle/cozzle/releases/download/v9.0.0/{name}")})
        };
        let release = |assets: Vec<Value>| {
            parse_release(&json!({
                "draft": false, "prerelease": false, "tag_name": "v9.0.0",
                "html_url": "https://github.com/teamBuzzle/cozzle/releases/tag/v9.0.0",
                "assets": assets,
            }))
            .unwrap()
        };
        let universal = asset("cozzle-v9.0.0-macos-universal.zip", 40);
        let arm = asset("cozzle-v9.0.0-macos-arm64.zip", 16);
        let intel = asset("cozzle-v9.0.0-macos-x86_64.zip", 18);
        // 아키텍처용 zip이 있으면 그것을 고르고, 카드의 크기도 그 파일의 것이다.
        let both = release(vec![universal.clone(), arm, intel]);
        // 아키텍처용 zip이 없는 옛 릴리스는 유니버설 zip을 받는다.
        let old = release(vec![universal]);
        if cfg!(target_os = "macos") {
            let want = arch_suffix("macos", std::env::consts::ARCH).unwrap();
            let zip = both.zip.unwrap();
            assert!(zip.name.ends_with(want), "{}", zip.name);
            assert_eq!(zip.size, if want.contains("arm64") { 16 } else { 18 });
            assert_eq!(old.zip.unwrap().name, "cozzle-v9.0.0-macos-universal.zip");
        } else {
            assert!(both.zip.is_none() && old.zip.is_none());
        }
    }

    #[test]
    fn urls_and_sums() {
        assert!(allowed_url("https://objects.githubusercontent.com/x?sig=1"));
        assert!(!allowed_url("https://github.com.evil.example/x"));
        assert!(!allowed_url("https://user@github.com/x"));
        assert!(!allowed_url("https://github.com:8443/x"));
        assert!(!allowed_url("http://github.com/x"));
        assert!(!allowed_url("file:///etc/passwd"));
        let hash = "a".repeat(64);
        let sums = format!(
            "{hash}  cozzle-v1.0.0-macos-universal.dmg\n{}  x.zip\n",
            "b".repeat(64)
        );
        assert_eq!(
            expected_sum(&sums, "cozzle-v1.0.0-macos-universal.dmg"),
            Some(hash)
        );
        assert_eq!(expected_sum(&sums, "nope.dmg"), None);
        assert_eq!(expected_sum("zz  a.dmg", "a.dmg"), None);
    }

    #[test]
    fn sums_need_a_good_signature() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let key = pair.public_key().as_ref();
        let dir = std::env::temp_dir().join(format!("cozzle-sig-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("a.zip");
        std::fs::write(&file, b"cozzle app bytes").unwrap();
        let hash = sha256(&file).unwrap();
        let (cur, new, old) = ((1, 4, 0), (1, 5, 0), (1, 3, 0));
        let name = "cozzle-v1.5.0-macos-arm64.zip";
        let old_name = "cozzle-v1.3.0-macos-arm64.zip";
        let sums = format!("{hash}  {name}\n");
        let sig = pair.sign(sums.as_bytes());
        let sig = sig.as_ref();
        let check = |sums: &str, sig: &[u8], key: &[u8], name: &str, version| {
            signed_sum(sums.as_bytes(), sig, key, name, version, cur)
        };

        let good = check(&sums, sig, key, name, new).unwrap();
        assert_eq!(good, hash);
        // A tampered asset no longer matches the signed hash.
        std::fs::write(&file, b"cozzle app bytes!").unwrap();
        assert_ne!(good, sha256(&file).unwrap());
        // A tampered sums file, a wrong key or a cut signature fails.
        let tampered = format!("{}  {name}\n", "0".repeat(64));
        assert!(check(&tampered, sig, key, name, new).is_err());
        assert!(check(&sums, sig, &UPDATE_KEY, name, new).is_err());
        assert!(check(&sums, &sig[..63], key, name, new).is_err());
        // Rollback: an older release's validly signed sums, served as latest, is refused,
        // whether it is advertised under its own version or under a newer one.
        let old_sums = format!("{hash}  {old_name}\n");
        let old_sig = pair.sign(old_sums.as_bytes());
        assert!(check(&old_sums, old_sig.as_ref(), key, old_name, old).is_err());
        assert!(check(&old_sums, old_sig.as_ref(), key, old_name, new).is_err());
        assert!(check(&old_sums, old_sig.as_ref(), key, name, new).is_err());
        // Version mismatch: the signed file name says 1.5.0 but the release says 1.6.0.
        assert!(check(&sums, sig, key, name, (1, 6, 0)).is_err());
        // The same version as the running app is not an update.
        assert!(signed_sum(sums.as_bytes(), sig, key, name, new, new).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hashes_files() {
        let path = std::env::temp_dir().join(format!("cozzle-sha-{}", std::process::id()));
        std::fs::write(&path, "abc").unwrap();
        assert_eq!(
            super::sha256(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        std::fs::remove_file(&path).unwrap();
        assert!(super::sha256(&path).is_err());
    }

    #[test]
    fn notes_become_plain_text() {
        assert_eq!(plain_line("### Bug Fixes"), ("Bug Fixes".into(), true));
        assert_eq!(
            plain_line("- *(app)* **고침** [링크](https://a.b) ([abc1234](https://github.com/c))"),
            ("• *(app)* 고침 링크 (abc1234)".into(), false)
        );
        assert_eq!(plain_line("[열린 괄호"), ("[열린 괄호".into(), false));
        assert_eq!(
            plain_line("- 고침 [링크](javascript:alert(1)) 끝"),
            ("• 고침 링크 끝".into(), false)
        );
    }

    #[test]
    fn notes_lose_control_characters_and_stop_at_the_cap() {
        assert_eq!(clean_notes("a\u{7}b\tc\nd\u{1b}[0m"), "abc\nd[0m");
        assert_eq!(clean_notes(&"가".repeat(MAX_NOTES + 5)).chars().count(), MAX_NOTES);
    }

    #[test]
    fn download_names_stay_inside_the_folder() {
        for good in ["cozzle-v1.2.3-macos-arm64.zip", "SHA256SUMS.txt", "a_b"] {
            assert!(safe_name(good), "{good}");
        }
        for bad in ["", ".hidden", "../x.zip", "a/b.zip", "a\\b", "x y.zip", "가.zip"] {
            assert!(!safe_name(bad), "{bad}");
        }
        assert!(safe_name(&"a".repeat(128)) && !safe_name(&"a".repeat(129)));
    }

    #[test]
    fn release_without_optional_fields_falls_back() {
        let r = parse_release(&json!({
            "draft": false, "tag_name": "v2.0.0",
            "assets": [
                // No size: unknown size, not a failure.
                {"name": "SHA256SUMS.txt",
                 "browser_download_url": "https://github.com/teamBuzzle/cozzle/releases/download/v2.0.0/SHA256SUMS.txt"},
                // A signature served from another host is dropped.
                {"name": "SHA256SUMS.txt.sig", "size": 64,
                 "browser_download_url": "https://evil.example/SHA256SUMS.txt.sig"},
            ],
        }))
        .unwrap();
        assert_eq!(r.tag, "v2.0.0");
        assert_eq!(r.notes, "");
        assert_eq!(r.page, RELEASES);
        assert_eq!(r.sums.unwrap().size, 0);
        assert!(r.sig.is_none() && r.zip.is_none());
        // `draft` must be present and false.
        assert!(parse_release(&json!({"tag_name": "v2.0.0"})).is_none());
    }

    #[test]
    fn blocked_address_fails_before_any_download() {
        let root = std::env::temp_dir().join(format!("cozzle-fetch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let dest = root.join("x.part");
        std::fs::write(&dest, "old bytes").unwrap();
        let progressed = std::cell::Cell::new(false);
        let error = fetch_to("https://evil.example/x", &dest, 10, false, &|_| {
            progressed.set(true)
        })
        .unwrap_err();
        assert!(error.contains("https://evil.example/x"), "{error}");
        assert!(!progressed.get());
        // The target was still replaced by an empty file of ours.
        assert_eq!(std::fs::read(&dest).unwrap(), b"");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn card_text_follows_the_stage() {
        use super::{stage_detail, stage_title, tr};
        assert_eq!(
            stage_title(&Stage::Available, "1.0.0", "1.1.0"),
            super::tr_args(
                "update.title.available",
                &[("version", &"1.1.0"), ("current", &"1.0.0")]
            )
        );
        assert_eq!(stage_title(&Stage::Ready, "1.0.0", "1.1.0"), tr("update.title.ready"));
        assert_eq!(
            stage_detail(&Stage::Failed("disk full".into()), "1.1.0", false),
            Some(("disk full".into(), true))
        );
        assert_eq!(stage_detail(&Stage::Hidden, "1.1.0", false), None);
        assert_eq!(
            stage_detail(&Stage::Source, "1.1.0", true).unwrap().0,
            tr("update.detail.source_installed")
        );
        assert_eq!(
            stage_detail(&Stage::Source, "1.1.0", false).unwrap().0,
            tr("update.detail.source")
        );
        // A system package keeps the "available" title and says who updates it.
        let package = Stage::Package(super::install::Package::Apt);
        assert_eq!(
            stage_title(&package, "1.0.0", "1.1.0"),
            stage_title(&Stage::Available, "1.0.0", "1.1.0")
        );
        assert_eq!(
            stage_detail(&package, "1.1.0", false),
            Some((tr("update.detail.package").into(), false))
        );
    }

    #[test]
    fn download_progress_is_shown_once_the_size_is_known() {
        use super::{download_share, stage_detail};
        let mb = 1_048_576;
        let half = Stage::Working("get".into(), Some((mb / 2, mb)));
        assert_eq!(
            stage_detail(&half, "", false),
            Some(("get 0.5MB / 1.0MB (50%)".into(), false))
        );
        assert_eq!(download_share(&half), Some(0.5));
        // A server sending more than it announced never shows more than 100%.
        let over = Stage::Working("get".into(), Some((3 * mb, mb)));
        assert!(stage_detail(&over, "", false).unwrap().0.ends_with("(100%)"));
        assert_eq!(download_share(&over), Some(1.0));
        // Unknown size: only the step.
        for unknown in [
            Stage::Working("get".into(), Some((5, 0))),
            Stage::Working("get".into(), None),
        ] {
            assert_eq!(stage_detail(&unknown, "", false), Some(("get".into(), false)));
            assert_eq!(download_share(&unknown), None);
        }
    }

    #[cfg(unix)]
    #[test]
    fn download_target_never_follows_links() {
        let root = std::env::temp_dir().join(format!("cozzle-upd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let victim = root.join("victim");
        std::fs::write(&victim, "keep").unwrap();
        let dest = root.join("x.part");
        std::os::unix::fs::symlink(&victim, &dest).unwrap();
        super::fresh_file(&dest).unwrap();
        assert!(!std::fs::symlink_metadata(&dest).unwrap().is_symlink());
        assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
        // A shared folder (not 0700) is refused.
        let shared = root.join("shared");
        std::fs::create_dir(&shared).unwrap();
        std::fs::set_permissions(
            &shared,
            std::os::unix::fs::PermissionsExt::from_mode(0o777),
        )
        .unwrap();
        assert!(super::private_dir(&shared).is_err());
        assert!(super::private_dir(&root.join("own")).is_ok());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// 실제 GitHub API를 부른다(네트워크). 첫 릴리스 전에는 404를 오류 없이 "새 버전 없음"으로 넘긴다.
    /// `cargo test -- --ignored real_api`
    #[test]
    #[ignore]
    fn real_api_without_releases_is_quiet() {
        let latest = fetch_latest().expect("확인 실패");
        eprintln!("최신 릴리스: {:?}", latest.as_ref().map(|r| &r.tag));
        assert!(latest.is_none_or(|r| r.tag.starts_with('v')));
    }
}

/// The update check and download against a local HTTP server (`TEST_SERVER`): redirects, sizes,
/// statuses, the signed sums and the swap of the downloaded app. Each test runs in its own process
/// with a temporary home, because the server and the download folder are per process.
#[cfg(test)]
mod server_tests {
    use std::collections::HashMap;
    use std::io::{Read as _, Write as _};
    #[cfg(target_os = "macos")]
    use std::path::{Path, PathBuf};
    use std::sync::{Arc, Mutex};

    use ring::signature::{Ed25519KeyPair, KeyPair as _};
    use serde_json::json;

    use super::install::Progress;
    #[cfg(unix)]
    use super::install::{self, Method};
    use super::{Release, current, fetch_latest, fetch_to, sha256, show, tr};

    /// Path → (status, extra header lines, body).
    type Routes = Arc<Mutex<HashMap<String, (u16, String, Vec<u8>)>>>;

    struct Server {
        base: String,
        routes: Routes,
        pair: Ed25519KeyPair,
    }

    impl Server {
        /// Starts the server and points the updater at its `/latest`.
        fn start() -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a free local port");
            let base = format!("http://{}", listener.local_addr().expect("bound"));
            let routes = Routes::default();
            let served = routes.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    answer(stream, &served);
                }
            });
            let pair = Ed25519KeyPair::from_seed_unchecked(&[9; 32]).expect("a valid seed");
            let key: [u8; 32] = pair.public_key().as_ref().try_into().expect("32 bytes");
            *super::TEST_SERVER.lock().expect("never poisoned") = Some((format!("{base}/latest"), key));
            Self { base, routes, pair }
        }

        fn route(&self, path: &str, status: u16, header: &str, body: impl Into<Vec<u8>>) {
            self.routes
                .lock()
                .expect("never poisoned")
                .insert(path.to_owned(), (status, header.to_owned(), body.into()));
        }

        fn url(&self, path: &str) -> String {
            format!("{}{path}", self.base)
        }

        /// Serves `file` as the next release's archive `name` with a sums file signed by `signer`.
        fn release(&self, name: &str, file: &[u8], signer: &Ed25519KeyPair) -> Release {
            let dir = std::env::temp_dir().join(format!("cozzle-srv-{}", std::process::id()));
            std::fs::create_dir_all(&dir).expect("temp dir is writable");
            let local = dir.join("asset");
            std::fs::write(&local, file).expect("temp dir is writable");
            let sums = format!("{}  {name}\n", sha256(&local).expect("readable"));
            let sig = signer.sign(sums.as_bytes());
            self.route("/sums", 200, "", sums);
            self.route("/sig", 200, "", sig.as_ref());
            self.route("/asset", 200, "", file);
            let value = json!({
                "draft": false,
                "tag_name": format!("v{}", show(next())),
                "html_url": "https://github.com/teamBuzzle/cozzle/releases/tag/next",
                "body": "notes",
                "assets": [
                    {"name": name, "browser_download_url": self.url("/asset"), "size": file.len()},
                    {"name": "SHA256SUMS.txt", "browser_download_url": self.url("/sums"), "size": 1},
                    {"name": "SHA256SUMS.txt.sig", "browser_download_url": self.url("/sig"), "size": 1},
                ],
            });
            self.route("/latest", 200, "", value.to_string());
            fetch_latest().expect("the server answers").expect("a newer release")
        }
    }

    fn answer(mut stream: std::net::TcpStream, routes: &Routes) {
        let mut request = Vec::new();
        let mut buf = [0; 1024];
        while !request.windows(4).any(|w| w == b"\r\n\r\n") {
            match stream.read(&mut buf) {
                Ok(0) | Err(_) => return,
                Ok(n) => request.extend_from_slice(&buf[..n]),
            }
        }
        let text = String::from_utf8_lossy(&request);
        let path = text.split_whitespace().nth(1).unwrap_or("/").to_owned();
        let (status, header, body) = routes
            .lock()
            .expect("never poisoned")
            .get(&path)
            .cloned()
            .unwrap_or((404, String::new(), b"missing".to_vec()));
        let head = format!(
            "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n{header}Connection: close\r\n\r\n",
            body.len()
        );
        let _ = stream.write_all(head.as_bytes());
        let _ = stream.write_all(&body);
    }

    fn next() -> super::Version {
        (current().0 + 1, 0, 0)
    }

    fn archive_name(suffix: &str) -> String {
        format!("cozzle-v{}{suffix}", show(next()))
    }

    fn steps(rx: &smol::channel::Receiver<Progress>) -> (Vec<String>, bool) {
        let (mut steps, mut bytes) = (Vec::new(), false);
        while let Ok(message) = rx.try_recv() {
            match message {
                Progress::Step(step) => steps.push(step),
                Progress::Bytes(..) => bytes = true,
                Progress::Done(_) => {}
            }
        }
        (steps, bytes)
    }

    #[test]
    fn the_latest_release_follows_redirects_and_statuses() {
        if crate::test_home::isolated(concat!(
            module_path!(),
            "::the_latest_release_follows_redirects_and_statuses"
        ))
        .is_none()
        {
            return;
        }
        let server = Server::start();
        // No release yet.
        assert_eq!(fetch_latest(), Ok(None));
        let release = server.release(&archive_name(super::ASSET_SUFFIX), b"app", &Ed25519KeyPair::from_seed_unchecked(&[9; 32]).unwrap());
        assert_eq!(release.version, next());
        assert!(release.zip.is_some() && release.sums.is_some() && release.sig.is_some());
        let dir = std::env::temp_dir().join(format!("cozzle-fetch-srv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("out");
        // A redirect is followed one step at a time, each address checked.
        server.route("/moved", 302, &format!("Location: {}\r\n", server.url("/sums")), "");
        assert_eq!(fetch_to(&server.url("/moved"), &dest, 1024, false, &|_| {}), Ok(200));
        server.route("/away", 302, "Location: https://evil.example/x\r\n", "");
        let blocked = fetch_to(&server.url("/away"), &dest, 1024, false, &|_| {}).unwrap_err();
        assert!(blocked.contains("evil.example"), "{blocked}");
        server.route("/loop", 302, &format!("Location: {}\r\n", server.url("/loop")), "");
        assert_eq!(
            fetch_to(&server.url("/loop"), &dest, 1024, true, &|_| {}),
            Err(tr("update.error.too_many_redirects").into())
        );
        // A body over the cap fails instead of filling the disk.
        server.route("/big", 200, "", vec![b'x'; 4096]);
        assert!(fetch_to(&server.url("/big"), &dest, 100, false, &|_| {}).is_err());
        // Any other status is an error of the check.
        server.route("/latest", 500, "", "down");
        let error = fetch_latest().unwrap_err();
        assert!(error.contains("500"), "{error}");
        server.route("/latest", 200, "", "not json");
        assert!(fetch_latest().is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn downloaded_binaries_are_checked_and_swapped_in() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::downloaded_binaries_are_checked_and_swapped_in"
        )) else {
            return;
        };
        let server = Server::start();
        let pack = home.join("pack/cozzle-next");
        std::fs::create_dir_all(&pack).unwrap();
        std::fs::write(pack.join("cozzle"), "new app").unwrap();
        std::fs::write(pack.join("cozzle-cli"), "new cli").unwrap();
        let archive = home.join("next.tar.gz");
        let packed = std::process::Command::new("tar")
            .arg("-czf")
            .arg(&archive)
            .arg("-C")
            .arg(home.join("pack"))
            .arg("cozzle-next")
            .status()
            .unwrap();
        assert!(packed.success());
        let bytes = std::fs::read(&archive).unwrap();
        let install_dir = home.join("bin");
        std::fs::create_dir_all(&install_dir).unwrap();
        std::fs::write(install_dir.join("cozzle"), "old app").unwrap();
        std::fs::write(install_dir.join("cozzle-cli"), "old cli").unwrap();
        let method = Method::Binaries { dir: install_dir.clone() };
        let (tx, rx) = smol::channel::unbounded();

        // A sums file signed by another key is refused before the archive is fetched.
        let stranger = Ed25519KeyPair::from_seed_unchecked(&[3; 32]).unwrap();
        let release = server.release(&archive_name(super::ASSET_SUFFIX), &bytes, &stranger);
        let refused = install::run(&method, &release, &tx).err();
        assert_eq!(refused.as_deref(), Some(tr("update.error.bad_signature")));
        assert_eq!(std::fs::read_to_string(install_dir.join("cozzle")).unwrap(), "old app");

        // The right key, but the archive changed after signing.
        let release = server.release(&archive_name(super::ASSET_SUFFIX), &bytes, &server.pair);
        server.route("/asset", 200, "", "tampered");
        let mismatch = install::run(&method, &release, &tx).err();
        assert_eq!(mismatch.as_deref(), Some(tr("update.error.checksum_mismatch")));
        server.route("/asset", 404, "", "");
        assert!(install::run(&method, &release, &tx).err().unwrap_or_default().contains("404"));
        server.route("/sums", 404, "", "");
        assert_eq!(install::run(&method, &release, &tx).err().as_deref(), Some(tr("update.error.sums_failed")));

        // Signed and intact: both binaries are replaced.
        let release = server.release(&archive_name(super::ASSET_SUFFIX), &bytes, &server.pair);
        let _ = steps(&rx);
        let installed = install::run(&method, &release, &tx).expect("the install succeeds");
        assert_eq!(installed.app, install_dir.join("cozzle"));
        assert_eq!(std::fs::read_to_string(install_dir.join("cozzle")).unwrap(), "new app");
        assert_eq!(std::fs::read_to_string(install_dir.join("cozzle-cli")).unwrap(), "new cli");
        let (said, counted) = steps(&rx);
        assert!(said.iter().any(|s| s == tr("update.step.replacing")), "{said:?}");
        assert!(counted, "the download reports its bytes");

        // An archive without the binaries changes nothing.
        let empty_dir = home.join("empty");
        std::fs::create_dir_all(empty_dir.join("x")).unwrap();
        let empty = home.join("empty.tar.gz");
        std::process::Command::new("tar").arg("-czf").arg(&empty).arg("-C").arg(&empty_dir).arg("x").status().unwrap();
        let release = server.release(&archive_name(super::ASSET_SUFFIX), &std::fs::read(&empty).unwrap(), &server.pair);
        assert_eq!(install::run(&method, &release, &tx).err().as_deref(), Some(tr("update.error.no_app_in_zip")));
        // Not an archive at all.
        let release = server.release(&archive_name(super::ASSET_SUFFIX), b"plain text", &server.pair);
        assert_eq!(install::run(&method, &release, &tx).err().as_deref(), Some(tr("update.error.unzip_failed")));
        assert_eq!(std::fs::read_to_string(install_dir.join("cozzle")).unwrap(), "new app");
        // Too big to download.
        let mut huge = release.clone();
        huge.zip.as_mut().unwrap().size = super::MAX_DOWNLOAD + 1;
        assert_eq!(install::run(&method, &huge, &tx).err().as_deref(), Some(tr("update.error.too_large")));
    }

    /// An app bundle with `id` as its identifier (unsigned, as a local build is).
    #[cfg(target_os = "macos")]
    fn bundle(dir: &Path, id: &str, text: &str) -> PathBuf {
        let app = dir.join("cozzle.app");
        std::fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        let plist = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>{id}</string></dict></plist>\n"
        );
        std::fs::write(app.join("Contents/Info.plist"), plist).unwrap();
        std::fs::write(app.join("Contents/MacOS/cozzle"), text).unwrap();
        app
    }

    #[cfg(target_os = "macos")]
    fn zip_of(app: &Path, zip: &Path) -> Vec<u8> {
        let ok = std::process::Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(app)
            .arg(zip)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        std::fs::read(zip).unwrap()
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_downloaded_app_of_the_same_origin_replaces_the_installed_one() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::a_downloaded_app_of_the_same_origin_replaces_the_installed_one"
        )) else {
            return;
        };
        let server = Server::start();
        let installed = bundle(&home.join("Applications"), "tools.buzzle.cozzle", "old");
        let name = archive_name(super::ASSET_SUFFIX);
        // Another app's bundle is refused.
        let other = bundle(&home.join("other"), "com.example.other", "evil");
        let release = server.release(&name, &zip_of(&other, &home.join("other.zip")), &server.pair);
        let (tx, _rx) = smol::channel::unbounded();
        let refused = install::run(&Method::App { app: installed.clone() }, &release, &tx).err().unwrap_or_default();
        assert!(refused.contains("com.example.other"), "{refused}");
        assert_eq!(std::fs::read_to_string(installed.join("Contents/MacOS/cozzle")).unwrap(), "old");
        // A zip without an app inside.
        std::fs::create_dir_all(home.join("noapp/stuff")).unwrap();
        let release = server.release(&name, &zip_of(&home.join("noapp/stuff"), &home.join("noapp.zip")), &server.pair);
        assert_eq!(
            install::run(&Method::App { app: installed.clone() }, &release, &tx).err().as_deref(),
            Some(tr("update.error.no_app_in_zip"))
        );
        // A broken zip.
        let release = server.release(&name, b"PK\x03\x04broken", &server.pair);
        assert_eq!(
            install::run(&Method::App { app: installed.clone() }, &release, &tx).err().as_deref(),
            Some(tr("update.error.unzip_failed"))
        );
        // The same identifier: swapped in, and the install script's marker follows it.
        let new = bundle(&home.join("new"), "tools.buzzle.cozzle", "new");
        let release = server.release(&name, &zip_of(&new, &home.join("new.zip")), &server.pair);
        std::fs::create_dir_all(home.join(".config/cozzle")).unwrap();
        let done = install::run(&Method::Script { app: installed.clone() }, &release, &tx).expect("installed");
        assert_eq!(done.app, installed);
        assert!(!done.moved);
        assert_eq!(std::fs::read_to_string(installed.join("Contents/MacOS/cozzle")).unwrap(), "new");
        let marker = std::fs::read_to_string(install::install_json()).unwrap();
        assert!(marker.contains("script"), "{marker}");
    }

    #[gpui_kit::test]
    fn the_menu_check_finds_the_release_on_the_server(cx: &mut gpui_kit::TestAppContext) {
        if crate::test_home::isolated(concat!(
            module_path!(),
            "::the_menu_check_finds_the_release_on_the_server"
        ))
        .is_none()
        {
            return;
        }
        let server = Server::start();
        let (window, view) = crate::app::test_ui::open(cx, |_, cx| super::Updater::new(cx));
        crate::app::test_ui::act(cx, window, &view, |u, _, cx| u.check(true, cx));
        let stage = cx.update(|cx| view.read(cx).flow.stage.clone());
        assert_eq!(stage, super::Stage::UpToDate);
        server.release(&archive_name(super::ASSET_SUFFIX), b"app", &server.pair);
        crate::app::test_ui::act(cx, window, &view, |u, _, cx| u.check(true, cx));
        let (stage, tag) = cx.update(|cx| {
            let u = view.read(cx);
            (u.flow.stage.clone(), u.release.as_ref().map(|r| r.tag.clone()))
        });
        assert_eq!(stage, super::Stage::Available);
        assert_eq!(tag, Some(format!("v{}", show(next()))));
        // An automatic check never reaches the server in tests; the card stays as it was.
        server.route("/latest", 500, "", "");
        crate::app::test_ui::act(cx, window, &view, |u, _, cx| u.check(false, cx));
        assert_eq!(cx.update(|cx| view.read(cx).flow.stage.clone()), super::Stage::Available);
        crate::app::test_ui::act(cx, window, &view, |u, _, cx| u.check(true, cx));
        let stage = cx.update(|cx| view.read(cx).flow.stage.clone());
        assert!(matches!(stage, super::Stage::CheckFailed(ref e) if e.contains("500")), "{stage:?}");
    }
}

#[cfg(test)]
mod prop_tests {
    use super::{parse_version, plain_line};
    use proptest::prelude::*;

    proptest! {
        /// Release notes and tags come from the network.
        #[test]
        fn release_text_never_panics(line in "[a가#*`\\-\\[\\]() ]{0,40}", tag in "v?[0-9.가]{0,12}") {
            plain_line(&line);
            parse_version(&tag);
        }

        #[test]
        fn versions_round_trip(a in 0u64..1000, b in 0u64..1000, c in 0u64..1000) {
            prop_assert_eq!(parse_version(&format!("v{a}.{b}.{c}")), Some((a, b, c)));
        }
    }
}

/// The update card as the app drives it, in a headless window. Nothing here checks the network,
/// reads user settings or starts an install: the tests hand the card a release directly.
#[cfg(test)]
mod card_tests {
    use std::cell::RefCell;
    use std::path::PathBuf;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use gpui_kit::{AnyWindowHandle, Entity, TestAppContext};

    use super::install::{Installed, Progress, Relaunch};
    use super::{Interrupted, RELEASES, Release, Stage, UpdateEvent, Updater, current, show};
    use crate::app::test_ui;
    use crate::i18n::{tr, tr_args};

    type Log = Rc<RefCell<Vec<String>>>;

    fn describe(event: &UpdateEvent) -> String {
        match event {
            UpdateEvent::Alert { title, failed, .. } => format!("alert failed={failed} {title}"),
            UpdateEvent::Later(tag) => format!("later {tag}"),
            UpdateEvent::Restart => "restart".into(),
            UpdateEvent::RestartNow(rerun) => format!("restart-now {rerun:?}"),
            UpdateEvent::RunInTerminal(command) => format!("run {command}"),
        }
    }

    fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Updater>, Log) {
        let (window, view) = test_ui::open(cx, |_, cx| Updater::new(cx));
        let log = Log::default();
        let sink = log.clone();
        cx.update(|cx| {
            cx.subscribe(&view, move |_, event: &UpdateEvent, _| {
                sink.borrow_mut().push(describe(event))
            })
            .detach()
        });
        test_ui::settle(cx, window);
        (window, view, log)
    }

    fn release(version: super::Version) -> Release {
        Release {
            tag: format!("v{}", show(version)),
            version,
            notes: "## Fixes\n- **ui**: [card](https://example.invalid)\n\n".into(),
            page: "https://github.com/teamBuzzle/cozzle/releases/tag/next".into(),
            zip: None,
            sums: None,
            sig: None,
        }
    }

    fn newer() -> Release {
        release((current().0 + 1, 0, 0))
    }

    fn stage(cx: &mut TestAppContext, view: &Entity<Updater>) -> Stage {
        cx.update(|cx| view.read(cx).flow.stage.clone())
    }

    fn found(
        cx: &mut TestAppContext,
        (window, view): (AnyWindowHandle, &Entity<Updater>),
        result: Result<Option<Release>, String>,
        manual: bool,
        later: Option<&str>,
    ) {
        test_ui::act(cx, window, view, |u, _, cx| {
            u.found(result, manual, later.map(str::to_owned), cx)
        });
    }

    /// Puts the card into Ready with a relaunch target that cannot start anything.
    fn ready(cx: &mut TestAppContext, window: AnyWindowHandle, view: &Entity<Updater>) {
        test_ui::act(cx, window, view, |u, _, cx| {
            u.release = Some(newer());
            u.progress(
                Progress::Done(Ok(Installed {
                    app: PathBuf::from("/nonexistent/cozzle-test.app"),
                    moved: false,
                })),
                cx,
            );
        });
    }

    /// The quit handler relaunches a fresh install; a test never leaves one behind.
    fn forget_relaunch(cx: &mut TestAppContext, view: &Entity<Updater>) {
        cx.update(|cx| view.update(cx, |u, _| u.relaunch = None));
    }

    fn interrupted(tab: usize, rerun: Option<&str>) -> Interrupted {
        Interrupted {
            tab,
            place: format!("tab {tab}"),
            program: "npm".into(),
            rerun: rerun.map(str::to_owned),
            checked: rerun.is_some(),
        }
    }

    #[gpui_kit::test]
    fn newer_release_shows_the_card_and_alerts_once(cx: &mut TestAppContext) {
        let (window, view, log) = open(cx);
        assert!(!cx.update(|cx| view.read(cx).shown()));
        found(cx, (window, &view), Ok(Some(newer())), false, None);
        assert_eq!(stage(cx, &view), Stage::Available);
        assert!(cx.update(|cx| view.read(cx).shown()));
        let title = tr_args(
            "update.alert.available",
            &[("version", &show(newer().version))],
        );
        assert_eq!(*log.borrow(), [format!("alert failed=false {title}")]);
        // The six-hourly check finds the same version again: no second alert.
        found(cx, (window, &view), Ok(Some(newer())), false, None);
        assert_eq!(log.borrow().len(), 1);
    }

    #[gpui_kit::test]
    fn automatic_check_skips_the_version_put_off_with_later(cx: &mut TestAppContext) {
        let (window, view, log) = open(cx);
        let tag = newer().tag;
        found(cx, (window, &view), Ok(Some(newer())), false, Some(&tag));
        assert_eq!(stage(cx, &view), Stage::Hidden);
        assert!(log.borrow().is_empty());
        // The menu check shows it anyway.
        found(cx, (window, &view), Ok(Some(newer())), true, Some(&tag));
        assert_eq!(stage(cx, &view), Stage::Available);
    }

    #[gpui_kit::test]
    fn same_version_is_up_to_date_only_for_the_menu_check_and_closes_itself(
        cx: &mut TestAppContext,
    ) {
        let (window, view, log) = open(cx);
        found(cx, (window, &view), Ok(Some(release(current()))), false, None);
        found(cx, (window, &view), Ok(None), false, None);
        assert_eq!(stage(cx, &view), Stage::Hidden);
        found(cx, (window, &view), Ok(Some(release(current()))), true, None);
        assert_eq!(stage(cx, &view), Stage::UpToDate);
        cx.executor().advance_clock(Duration::from_secs(6));
        cx.run_until_parked();
        assert_eq!(stage(cx, &view), Stage::Hidden);
        assert!(log.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn up_to_date_timer_never_closes_a_newer_card(cx: &mut TestAppContext) {
        let (window, view, _) = open(cx);
        found(cx, (window, &view), Ok(None), true, None);
        found(cx, (window, &view), Err("offline".into()), true, None);
        cx.executor().advance_clock(Duration::from_secs(6));
        cx.run_until_parked();
        assert_eq!(stage(cx, &view), Stage::CheckFailed("offline".into()));
    }

    #[gpui_kit::test]
    fn failed_check_shows_only_for_the_menu_check(cx: &mut TestAppContext) {
        let (window, view, log) = open(cx);
        found(cx, (window, &view), Err("offline".into()), false, None);
        assert_eq!(stage(cx, &view), Stage::Hidden);
        found(cx, (window, &view), Err("offline".into()), true, None);
        assert_eq!(stage(cx, &view), Stage::CheckFailed("offline".into()));
        assert!(log.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn later_closes_the_card_and_remembers_the_tag(cx: &mut TestAppContext) {
        let (window, view, log) = open(cx);
        found(cx, (window, &view), Ok(Some(newer())), false, None);
        test_ui::act(cx, window, &view, |u, _, cx| u.later(cx));
        assert_eq!(stage(cx, &view), Stage::Hidden);
        assert_eq!(log.borrow().last().unwrap(), &format!("later {}", newer().tag));
    }

    #[gpui_kit::test]
    fn release_page_opens_the_found_release_or_the_list(cx: &mut TestAppContext) {
        let (window, view, _) = open(cx);
        test_ui::act(cx, window, &view, |u, _, cx| u.open_page(cx));
        assert_eq!(cx.opened_url().as_deref(), Some(RELEASES));
        found(cx, (window, &view), Ok(Some(newer())), false, None);
        test_ui::act(cx, window, &view, |u, _, cx| u.open_page(cx));
        assert_eq!(cx.opened_url(), Some(newer().page));
    }

    /// Finding out how cozzle was installed can take long, so the click only starts it.
    #[gpui_kit::test]
    fn the_click_on_update_waits_for_nothing(cx: &mut TestAppContext) {
        use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};
        let (window, view, _) = open(cx);
        found(cx, (window, &view), Ok(Some(newer())), false, None);
        let asked = Arc::new(AtomicUsize::new(0));
        let detect = |method: super::install::Method| {
            let asked = asked.clone();
            move || {
                asked.fetch_add(1, Ordering::SeqCst);
                method
            }
        };
        let (first, second) = (detect(super::install::Method::Unknown), detect(super::install::Method::Unknown));
        let seen = asked.clone();
        test_ui::act(cx, window, &view, move |u, _, cx| {
            u.install_as(first, cx);
            assert_eq!(seen.load(Ordering::SeqCst), 0, "asked during the click");
            assert_eq!(u.flow.stage, Stage::Working(tr("update.step.preparing").into(), None));
            // A second click meanwhile starts nothing.
            u.install_as(second, cx);
        });
        cx.run_until_parked();
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        // This copy can't be replaced: the download opens, and the card offers the update again.
        assert_eq!(stage(cx, &view), Stage::Available);
        assert!(cx.opened_url().is_some());
        test_ui::act(cx, window, &view, |u, _, cx| u.install_as(|| super::install::Method::Source, cx));
        cx.run_until_parked();
        assert_eq!(stage(cx, &view), Stage::Source);
    }

    /// A check that began before the click can answer after it.
    #[gpui_kit::test]
    fn a_late_check_leaves_an_installation_alone(cx: &mut TestAppContext) {
        let (window, view, _) = open(cx);
        found(cx, (window, &view), Ok(Some(newer())), false, None);
        test_ui::act(cx, window, &view, |u, _, cx| {
            u.install_as(|| super::install::Method::Source, cx);
            let working = u.flow.stage.clone();
            for manual in [false, true] {
                for answer in [Ok(Some(newer())), Ok(None), Err("offline".to_owned())] {
                    u.found(answer, manual, None, cx);
                    assert_eq!(u.flow.stage, working);
                }
            }
        });
        cx.run_until_parked();
        assert_eq!(stage(cx, &view), Stage::Source);
    }

    #[gpui_kit::test]
    fn install_progress_keeps_the_step_and_byte_count(cx: &mut TestAppContext) {
        let (window, view, _) = open(cx);
        found(cx, (window, &view), Ok(Some(newer())), false, None);
        // Bytes before any step has no stage to land in.
        test_ui::act(cx, window, &view, |u, _, cx| u.progress(Progress::Bytes(1, 2), cx));
        assert_eq!(stage(cx, &view), Stage::Available);
        test_ui::act(cx, window, &view, |u, _, cx| {
            u.set_stage(Stage::Working("prepare".into(), None), cx);
            u.progress(Progress::Bytes(512, 1024), cx);
            u.progress(Progress::Step("download".into()), cx);
        });
        assert_eq!(
            stage(cx, &view),
            Stage::Working("download".into(), Some((512, 1024)))
        );
    }

    #[gpui_kit::test]
    fn finished_install_is_ready_and_reports_a_move(cx: &mut TestAppContext) {
        let (window, view, log) = open(cx);
        test_ui::act(cx, window, &view, |u, _, cx| {
            u.release = Some(newer());
            u.progress(
                Progress::Done(Ok(Installed {
                    app: PathBuf::from("/nonexistent/cozzle-test.app"),
                    moved: true,
                })),
                cx,
            );
        });
        assert_eq!(stage(cx, &view), Stage::Ready);
        let (staged, app) = cx.update(|cx| {
            let u = view.read(cx);
            (u.flow.staged, u.relaunch.as_ref().map(|r| r.app.clone()))
        });
        assert!(staged);
        assert_eq!(app, Some(PathBuf::from("/nonexistent/cozzle-test.app")));
        assert_eq!(
            *log.borrow(),
            [format!("alert failed=false {}", tr("update.alert.moved_title"))]
        );
        forget_relaunch(cx, &view);
    }

    #[gpui_kit::test]
    fn failed_install_alerts_and_offers_retry(cx: &mut TestAppContext) {
        let (window, view, log) = open(cx);
        test_ui::act(cx, window, &view, |u, _, cx| {
            u.progress(Progress::Done(Err("disk full".into())), cx)
        });
        assert_eq!(stage(cx, &view), Stage::Failed("disk full".into()));
        assert_eq!(
            *log.borrow(),
            [format!("alert failed=true {}", tr("update.alert.failed"))]
        );
    }

    #[gpui_kit::test]
    fn restart_asks_the_app_only_after_an_install(cx: &mut TestAppContext) {
        let (window, view, log) = open(cx);
        test_ui::act(cx, window, &view, |u, _, cx| u.restart(cx));
        assert!(log.borrow().is_empty());
        ready(cx, window, &view);
        test_ui::act(cx, window, &view, |u, _, cx| u.restart(cx));
        assert_eq!(*log.borrow(), ["restart"]);
        // Nothing to stop: restart straight away.
        test_ui::act(cx, window, &view, |u, _, cx| u.ask(Vec::new(), cx));
        assert_eq!(log.borrow().last().unwrap(), "restart-now []");
        forget_relaunch(cx, &view);
    }

    #[gpui_kit::test]
    fn programs_to_stop_are_confirmed_on_the_card(cx: &mut TestAppContext) {
        let (window, view, log) = open(cx);
        ready(cx, window, &view);
        let items = vec![interrupted(1, Some("npm run dev")), interrupted(2, None)];
        test_ui::act(cx, window, &view, |u, _, cx| u.ask(items.clone(), cx));
        assert_eq!(stage(cx, &view), Stage::Confirm(items));
        assert!(log.borrow().is_empty());
        let rerun = test_ui::act(cx, window, &view, |u, _, cx| {
            let rerun = u.flow.confirm();
            u.restart_now(rerun.clone(), cx);
            rerun
        });
        assert_eq!(rerun, [(1, "npm run dev".to_owned())]);
        assert_eq!(*log.borrow(), [format!("restart-now {rerun:?}")]);
        assert_eq!(stage(cx, &view), Stage::Ready);
        forget_relaunch(cx, &view);
    }

    #[gpui_kit::test]
    fn restart_now_without_an_install_does_nothing(cx: &mut TestAppContext) {
        let (window, view, log) = open(cx);
        test_ui::act(cx, window, &view, |u, _, cx| u.restart_now(Vec::new(), cx));
        assert!(log.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn restart_now_refreshes_the_relaunch_time(cx: &mut TestAppContext) {
        let (window, view, _) = open(cx);
        ready(cx, window, &view);
        let stale = Instant::now()
            .checked_sub(Duration::from_secs(600))
            .unwrap_or_else(Instant::now);
        cx.update(|cx| {
            view.update(cx, |u, _| {
                if let Some(r) = &mut u.relaunch {
                    r.at = stale;
                }
            })
        });
        test_ui::act(cx, window, &view, |u, _, cx| u.restart_now(Vec::new(), cx));
        assert!(cx.update(|cx| view.read(cx).relaunch.as_ref().is_some_and(Relaunch::fresh)));
        forget_relaunch(cx, &view);
    }

    #[gpui_kit::test]
    fn apply_on_quit_closes_the_card_and_reveal_brings_it_back(cx: &mut TestAppContext) {
        let (window, view, _) = open(cx);
        found(cx, (window, &view), Ok(Some(newer())), false, None);
        test_ui::act(cx, window, &view, |u, _, cx| u.defer(cx));
        assert_eq!(stage(cx, &view), Stage::Hidden);
        // A found but not installed release comes back as available.
        test_ui::act(cx, window, &view, |u, _, cx| u.reveal(cx));
        assert_eq!(stage(cx, &view), Stage::Available);
        // Revealing a card that is up changes nothing.
        test_ui::act(cx, window, &view, |u, _, cx| u.reveal(cx));
        assert_eq!(stage(cx, &view), Stage::Available);
    }

    #[gpui_kit::test]
    fn source_build_installs_in_a_visible_terminal(cx: &mut TestAppContext) {
        let (window, view, log) = open(cx);
        test_ui::act(cx, window, &view, |u, _, cx| {
            u.installed_copy = None;
            u.set_stage(Stage::Source, cx);
        });
        test_ui::act(cx, window, &view, |u, _, cx| u.install_in_terminal(cx));
        assert_eq!(stage(cx, &view), Stage::Hidden);
        assert_eq!(
            *log.borrow(),
            [format!("run curl -fsSL {} | sh\n", super::INSTALL_SCRIPT)]
        );
        // Without an installed copy, "open installed" only closes the card.
        test_ui::act(cx, window, &view, |u, _, cx| {
            u.set_stage(Stage::Source, cx);
            u.open_installed(cx);
        });
        assert_eq!(stage(cx, &view), Stage::Hidden);
    }

    #[gpui_kit::test]
    fn system_package_upgrades_in_a_visible_terminal(cx: &mut TestAppContext) {
        use super::install::Package;
        let (window, view, log) = open(cx);
        for package in [Package::Apt, Package::Rpm] {
            test_ui::act(cx, window, &view, |u, _, cx| {
                u.set_stage(Stage::Package(package), cx);
                u.upgrade_in_terminal(package, cx);
            });
            assert_eq!(stage(cx, &view), Stage::Hidden);
        }
        assert_eq!(
            *log.borrow(),
            [
                "run sudo apt update && sudo apt install --only-upgrade cozzle\n",
                "run sudo dnf upgrade --refresh cozzle\n"
            ]
        );
    }

    #[gpui_kit::test]
    fn install_without_a_release_does_nothing(cx: &mut TestAppContext) {
        let (window, view, _) = open(cx);
        test_ui::act(cx, window, &view, |u, _, cx| u.install(cx));
        assert_eq!(stage(cx, &view), Stage::Hidden);
    }

    #[gpui_kit::test]
    fn every_stage_draws_its_card(cx: &mut TestAppContext) {
        let (window, view, _) = open(cx);
        let stages = [
            Stage::Available,
            Stage::Working("download".into(), Some((1, 2))),
            Stage::Ready,
            Stage::Confirm(vec![interrupted(1, Some("make")), interrupted(2, None)]),
            Stage::Source,
            Stage::Package(super::install::Package::Apt),
            Stage::Failed("x".into()),
            Stage::UpToDate,
            Stage::CheckFailed("y".into()),
        ];
        for s in stages {
            test_ui::act(cx, window, &view, |u, _, cx| {
                u.release = Some(newer());
                u.set_stage(s.clone(), cx);
            });
            // Drawing keeps the stage: rendering has no side effects on the flow.
            assert_eq!(stage(cx, &view), s);
        }
        let generation = cx.update(|cx| view.read(cx).generation);
        assert_eq!(generation, 9);
    }
}
