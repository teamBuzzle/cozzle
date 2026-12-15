//! 커밋 작성자 프로필 이미지.
//!
//! 밖으로 묻는 곳과 보내는 것. HTTPS만 쓰고(넘겨주기도 HTTPS만), 토큰·쿠키·curl 설정 파일은 쓰지 않는다.
//! - GitHub noreply 주소(`<번호>+<로그인>@users.noreply.github.com`, `<로그인>@users.noreply.github.com`):
//!   주소에 이미 공개된 번호나 로그인으로 `avatars.githubusercontent.com`·`github.com`에서 이미지를 받는다.
//! - 저장소 origin이 github.com이면 `api.github.com`에 저장소 이름(소유자/이름)과 커밋 해시를 보내
//!   그 커밋 작성자의 GitHub 프로필 이미지 주소를 받는다. 이메일은 보내지 않는다.
//!   사용자가 로그인해 둔 `gh`가 있으면 그것으로 묻는다. 비공개 저장소도 보이고 요청 한도도 넉넉하다.
//!   cozzle은 토큰을 읽지 않는다. `gh`가 없거나 실패하면 로그인 없이 묻는다.
//! - 그 밖에는 이메일의 MD5 해시를 Gravatar에 보낸다.
//!
//! 받은 이미지는 `~/.cache/cozzle/avatars-v2/<이메일 MD5>`에 두고 7일이 지나면 다시 묻는다. 어디에도 없다는 답은 하루 동안 다시 묻지 않고,
//! 네트워크가 끊기거나 요청 한도에 걸린 실패는 파일에 남기지 않고, 이 프로세스에서 몇 분 동안만 다시 묻지 않는다.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use gpui_kit::ImageFormat;

use crate::workspace as ws_git;

/// 받는 이미지 한 변(픽셀). 화면에는 32 이하로 그린다.
const SIZE: u32 = 64;
const MAX_IMAGE: u64 = 1 << 20;
/// API 응답(커밋 100개) 최대 크기.
const MAX_JSON: u64 = 4 << 20;
/// 없다는 답을 다시 묻기까지.
const RETRY_MISSING: Duration = Duration::from_secs(24 * 60 * 60);
/// 받아 둔 이미지를 다시 묻기까지.
const REFRESH: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// 그래프를 한 번 열 때 커밋 해시로 따로 묻는 최대 수. 인증 없는 API 한도는 시간당 60번이다.
const MAX_LOOKUPS: usize = 10;
/// How long an email being fetched, or whose fetch failed, is not asked again by any graph view.
const RETRY_FAILED: Duration = Duration::from_secs(5 * 60);
const NOREPLY: &str = "@users.noreply.github.com";
const AVATAR_HOST: &str = "https://avatars.githubusercontent.com/";

pub type Avatar = (ImageFormat, Vec<u8>);

/// Emails in flight or failed lately. Reloads and other windows skip them, because each lookup may
/// spend the unauthenticated GitHub API allowance (60 an hour).
static BUSY: LazyLock<Mutex<HashMap<String, Instant>>> = LazyLock::new(Default::default);

/// Takes `email` for a lookup unless one is running or failed within `RETRY_FAILED`.
fn claim(email: &str) -> bool {
    let mut busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    if busy.get(email).is_some_and(|at| at.elapsed() < RETRY_FAILED) {
        return false;
    }
    busy.insert(email.to_owned(), Instant::now());
    true
}

/// Ends a lookup: a definite answer (an image or "none", both cached on disk) clears it,
/// a failure keeps it blocked for `RETRY_FAILED`.
fn release(email: &str, answered: bool) {
    let mut busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    if answered {
        busy.remove(email);
    } else {
        busy.insert(email.to_owned(), Instant::now());
    }
}

/// 비교·해시용 이메일: 앞뒤 공백을 떼고 소문자로.
pub fn normalize(email: &str) -> String {
    email.trim().to_lowercase()
}

/// GitHub noreply 주소면 그 계정의 이미지 주소. `email`은 `normalize`한 것.
fn noreply_url(email: &str) -> Option<String> {
    let user = email.strip_suffix(NOREPLY)?;
    match user.split_once('+') {
        Some((id, _)) if !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit()) => {
            Some(format!("{AVATAR_HOST}u/{id}?s={SIZE}"))
        }
        None if !user.is_empty()
            && user.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') =>
        {
            Some(format!("https://github.com/{user}.png?size={SIZE}"))
        }
        _ => None,
    }
}

/// `d=404`: 등록하지 않은 주소에 기본 그림 대신 404를 받아 없음을 가린다.
fn gravatar_url(email: &str) -> String {
    format!(
        "https://www.gravatar.com/avatar/{}?s={SIZE}&d=404",
        md5_hex(email.as_bytes())
    )
}

/// 원격 주소가 github.com 저장소면 `소유자/이름`.
pub fn github_repo(remote: &str) -> Option<String> {
    let path = [
        "https://github.com/",
        "ssh://git@github.com/",
        "git@github.com:",
    ]
    .iter()
    .find_map(|p| remote.trim().strip_prefix(p))?;
    let path = path.trim_end_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let (owner, name) = path.split_once('/')?;
    let ok = |s: &str| {
        !s.is_empty()
            && !s.starts_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    (ok(owner) && ok(name)).then(|| format!("{owner}/{name}"))
}

fn origin_repo(root: &Path) -> Option<String> {
    let out = ws_git::quiet_git(root)
        .args(["remote", "get-url", "origin"])
        .output()
        .ok()?;
    github_repo(&String::from_utf8_lossy(&out.stdout))
}

enum Got {
    Body(Vec<u8>),
    /// 없다는 답(404 등). 하루 동안 기억한다.
    Missing,
    /// 네트워크·요청 한도·서버 오류. 기억하지 않는다.
    Failed,
}

/// curl로 GET. `-q`로 `~/.curlrc`를 읽지 않아 설정 파일의 헤더·토큰이 섞이지 않는다.
fn get(url: &str, max: u64, accept: &str) -> Got {
    let output = crate::background::command("curl")
        .args([
            "-q",
            "-s",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "-L",
        ])
        .args(crate::proxy::curl_args())
        .args(["--max-redirs", "3", "--max-time", "8", "--max-filesize"])
        .arg(max.to_string())
        .args(["-A", "cozzle", "-H"])
        .arg(format!("Accept: {accept}"))
        .args(["-w", "\n%{http_code}", "--", url])
        .output();
    let Ok(output) = output else {
        return Got::Failed;
    };
    // 63: 크기 한도를 넘었다. 다시 받아도 같으니 없음으로 둔다.
    match output.status.code() {
        Some(0) => {}
        Some(63) => return Got::Missing,
        _ => return Got::Failed,
    }
    let out = output.stdout;
    let Some(cut) = out.iter().rposition(|&b| b == b'\n') else {
        return Got::Failed;
    };
    match std::str::from_utf8(&out[cut + 1..]).unwrap_or("") {
        "200" if cut as u64 <= max => Got::Body(out[..cut].to_vec()),
        "404" | "409" | "410" | "422" => Got::Missing,
        _ => Got::Failed,
    }
}

/// 이미지면 Some, 없으면 None, 묻지 못했으면 Err.
fn fetch_image(url: &str) -> Result<Option<Avatar>, ()> {
    match get(url, MAX_IMAGE, "image/png,image/jpeg") {
        Got::Body(bytes) => Ok(format(&bytes).map(|f| (f, bytes))),
        Got::Missing => Ok(None),
        Got::Failed => Err(()),
    }
}

/// `repo`의 커밋 목록(최대 100개)에서 작성자 이메일 → 프로필 이미지 주소.
/// `sha`가 없으면 기본 브랜치 끝에서부터 읽는다. 묻지 못했으면 Err.
fn github_authors(repo: &str, sha: Option<&str>) -> Result<HashMap<String, String>, ()> {
    let mut url = format!("https://api.github.com/repos/{repo}/commits?per_page=100");
    if let Some(sha) = sha {
        if sha.is_empty() || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(HashMap::new());
        }
        url.push_str("&sha=");
        url.push_str(sha);
    }
    if let Some(body) = gh_api(&url["https://api.github.com/".len()..]) {
        return Ok(parse_authors(&body));
    }
    match get(&url, MAX_JSON, "application/vnd.github+json") {
        Got::Body(body) => Ok(parse_authors(&body)),
        Got::Missing => Ok(HashMap::new()),
        Got::Failed => Err(()),
    }
}

/// 사용자의 `gh`로 GET. 없거나, 로그인하지 않았거나, 실패하면 None.
fn gh_api(path: &str) -> Option<Vec<u8>> {
    // 앱을 독에서 켜면 PATH가 짧아 흔한 설치 자리도 본다.
    let dirs = std::env::var_os("PATH").unwrap_or_default();
    let gh = std::env::split_paths(&dirs)
        .chain(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from))
        .map(|dir| dir.join("gh"))
        .find(|p| p.is_file())?;
    let mut child = crate::background::command(gh)
        .args(["api", "--method", "GET", "--", path])
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut out = child.stdout.take()?;
    // 멈춘 `gh`가 그래프를 붙잡지 않게 시간을 넘기면 끝낸다.
    let reader = std::thread::spawn(move || {
        let mut body = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(&mut out, MAX_JSON + 1), &mut body)
            .ok()
            .map(|_| body)
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let body = reader.join().ok()??;
                return (status.success() && body.len() as u64 <= MAX_JSON).then_some(body);
            }
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50));
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

fn parse_authors(body: &[u8]) -> HashMap<String, String> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_slice(body) else {
        return HashMap::new();
    };
    items
        .iter()
        .filter_map(|c| {
            let email = c.pointer("/commit/author/email")?.as_str()?;
            let url = c.pointer("/author/avatar_url")?.as_str()?;
            // 받은 주소는 GitHub 이미지 서버일 때만 따른다.
            let sep = if url.contains('?') { '&' } else { '?' };
            url.starts_with(AVATAR_HOST)
                .then(|| (normalize(email), format!("{url}{sep}s={SIZE}")))
        })
        .collect()
}

fn cache_dir() -> Option<PathBuf> {
    // UI tests load graphs of temporary repositories: with no cache every author counts as
    // missing, so they never write to the user's cache or ask the network.
    if cfg!(test) {
        return None;
    }
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    // `avatars`(첫 판)에는 GitHub을 묻지 못해 받은 Gravatar가 남아 있어 새 폴더를 쓴다.
    Some(base.join("cozzle/avatars-v2"))
}

/// (이미지 파일, 없음 표시 파일). 이름은 `normalize`한 이메일의 MD5.
fn cache_paths(email: &str) -> Option<(PathBuf, PathBuf)> {
    let dir = cache_dir()?;
    let key = md5_hex(email.as_bytes());
    Some((dir.join(&key), dir.join(format!("{key}.none"))))
}

enum Cached {
    Hit(Avatar),
    /// 하루 안에 없다는 답을 받았다.
    Missing,
    Unknown,
}

fn cached(email: &str) -> Cached {
    match cache_paths(email) {
        Some((file, none)) => cached_at(&file, &none),
        None => Cached::Missing,
    }
}

/// What the cache holds in the image file `file` and the "none" marker `none`.
fn cached_at(file: &Path, none: &Path) -> Cached {
    // 오래된 이미지는 다시 묻는다. 사용자가 프로필 사진을 바꿨거나, 예전에 GitHub을 묻지 못해 Gravatar를 받아 둔 경우.
    let young = fs::metadata(file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < REFRESH);
    if young
        && let Ok(bytes) = fs::read(file)
        && let Some(f) = format(&bytes)
    {
        return Cached::Hit((f, bytes));
    }
    let fresh = fs::metadata(none)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < RETRY_MISSING);
    if fresh {
        Cached::Missing
    } else {
        Cached::Unknown
    }
}

/// 받아야 할 작성자 하나. `github`는 GitHub API가 알려 준 이미지 주소, Err면 묻지 못했다.
pub struct Pending {
    pub email: String,
    github: Result<Option<String>, ()>,
}

/// 작성자마다 (이메일, 그 작성자의 가장 최근 커밋 해시)를 받아 캐시에 있는 이미지와 더 받아야 할 것으로 나눈다.
/// origin이 github.com이면 커밋 목록을 한 번(필요하면 해시마다 몇 번 더) 물어 이미지 주소를 찾아 둔다. 블로킹.
pub fn plan(root: &Path, authors: Vec<(String, String)>) -> (Vec<(String, Avatar)>, Vec<Pending>) {
    let mut hits = Vec::new();
    let mut todo = Vec::new();
    for (email, sha) in authors {
        match cached(&email) {
            Cached::Hit(avatar) => hits.push((email, avatar)),
            Cached::Missing => {}
            Cached::Unknown if claim(&email) => todo.push((email, sha)),
            Cached::Unknown => {}
        }
    }
    let needs_api = |e: &String| noreply_url(e).is_none();
    let repo = todo
        .iter()
        .any(|(e, _)| needs_api(e))
        .then(|| origin_repo(root))
        .flatten();
    let mut found = HashMap::new();
    let mut asked = HashSet::new();
    let mut failed = false;
    if let Some(repo) = &repo {
        match github_authors(repo, None) {
            Ok(map) => found = map,
            Err(()) => failed = true,
        }
        for (email, sha) in &todo {
            if failed || asked.len() >= MAX_LOOKUPS {
                break;
            }
            if found.contains_key(email) || !needs_api(email) {
                continue;
            }
            asked.insert(email.clone());
            match github_authors(repo, Some(sha)) {
                Ok(map) => {
                    for (k, v) in map {
                        found.entry(k).or_insert(v);
                    }
                }
                Err(()) => failed = true,
            }
        }
    }
    let pending = todo
        .into_iter()
        .map(|(email, _)| {
            let github = match found.get(&email) {
                Some(url) => Ok(Some(url.clone())),
                // GitHub 저장소인데 이 작성자를 끝까지 묻지 못했으면 없다고 단정하지 않는다.
                None if repo.is_some() && needs_api(&email) && !asked.contains(&email) => Err(()),
                None if failed && asked.contains(&email) => Err(()),
                None => Ok(None),
            };
            Pending { email, github }
        })
        .collect();
    (hits, pending)
}

/// 이미지를 받아 캐시에 넣는다. noreply면 그 계정 이미지, 아니면 GitHub API가 준 이미지, 그다음 Gravatar.
/// 모두 없다고 답하면 없음 표시를 남긴다. 블로킹이므로 뒤에서 부른다.
pub fn load(pending: &Pending) -> Option<Avatar> {
    let mut answered = false;
    let avatar = fetch_one(pending, &mut answered);
    release(&pending.email, avatar.is_some() || answered);
    avatar
}

fn fetch_one(pending: &Pending, answered: &mut bool) -> Option<Avatar> {
    let email = &pending.email;
    let (file, none) = cache_paths(email)?;
    let (sources, mut failed) = match noreply_url(email) {
        Some(url) => (vec![url], false),
        None => {
            let github = pending.github.clone();
            let first = github.clone().ok().flatten();
            (
                first.into_iter().chain([gravatar_url(email)]).collect(),
                github.is_err(),
            )
        }
    };
    let dir = file.parent()?;
    fs::create_dir_all(dir).ok()?;
    for url in sources {
        match fetch_image(&url) {
            Ok(Some(avatar)) => {
                // 다른 창이 반쯤 쓴 파일을 읽지 않게 옆에 쓰고 옮긴다.
                let part = file.with_extension(format!("{}.part", std::process::id()));
                if fs::write(&part, &avatar.1).is_ok() {
                    let _ = fs::rename(&part, &file);
                }
                let _ = fs::remove_file(&none);
                return Some(avatar);
            }
            Ok(None) => {}
            Err(()) => failed = true,
        }
    }
    if !failed {
        *answered = fs::write(&none, b"").is_ok();
    }
    None
}

/// 앞부분 바이트로 PNG·JPEG를 가린다. 그 밖의 형식은 쓰지 않는다.
fn format(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(ImageFormat::Jpeg)
    } else {
        None
    }
}

/// RFC 1321 MD5. 이 한 곳에만 쓰여서 의존성을 들이지 않았다.
fn md5_hex(input: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64)
        .map(|i| ((i as f64 + 1.).sin().abs() * 4294967296.) as u32)
        .collect();
    let mut msg = input.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&((input.len() as u64).wrapping_mul(8)).to_le_bytes());

    let mut h: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    for chunk in msg.chunks(64) {
        let m: Vec<u32> = chunk
            .chunks(4)
            .map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]]))
            .collect();
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d]) {
            *x = x.wrapping_add(y);
        }
    }
    h.iter()
        .flat_map(|x| x.to_le_bytes())
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn lookups_are_deduplicated_and_failures_wait() {
        let email = format!("dedupe-{}@example.invalid", std::process::id());
        assert!(claim(&email));
        assert!(!claim(&email), "in flight");
        release(&email, false);
        assert!(!claim(&email), "failed lately");
        release(&email, true);
        assert!(claim(&email));
        release(&email, true);
    }

    #[test]
    fn md5_matches_rfc_vectors() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            md5_hex(
                b"12345678901234567890123456789012345678901234567890123456789012345678901234567890"
            ),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }

    #[test]
    fn normalizes_email() {
        assert_eq!(normalize("  Kim@Example.COM \n"), "kim@example.com");
    }

    #[test]
    fn parses_noreply_forms() {
        assert_eq!(
            noreply_url("123+kim@users.noreply.github.com").as_deref(),
            Some("https://avatars.githubusercontent.com/u/123?s=64")
        );
        assert_eq!(
            noreply_url("41898282+github-actions[bot]@users.noreply.github.com").as_deref(),
            Some("https://avatars.githubusercontent.com/u/41898282?s=64")
        );
        assert_eq!(
            noreply_url("kim-lee@users.noreply.github.com").as_deref(),
            Some("https://github.com/kim-lee.png?size=64")
        );
        assert_eq!(noreply_url("x+kim@users.noreply.github.com"), None);
        assert_eq!(noreply_url("../a@users.noreply.github.com"), None);
        assert_eq!(noreply_url("kim@example.com"), None);
    }

    #[test]
    fn gravatar_url_asks_for_404() {
        // Gravatar 문서의 예: 소문자·공백 없는 주소의 MD5.
        assert_eq!(
            gravatar_url(&normalize(" MyEmailAddress@example.com ")),
            "https://www.gravatar.com/avatar/0bc83cb571cd1c50ba6f3e8a78ef1346?s=64&d=404"
        );
    }

    #[test]
    fn reads_github_remotes() {
        for remote in [
            "https://github.com/octocat/Hello-World.git",
            "https://github.com/octocat/Hello-World",
            "git@github.com:octocat/Hello-World.git\n",
            "ssh://git@github.com/octocat/Hello-World.git",
        ] {
            assert_eq!(github_repo(remote).as_deref(), Some("octocat/Hello-World"));
        }
        assert_eq!(github_repo("https://gitlab.com/a/b.git"), None);
        assert_eq!(github_repo("https://github.com/a/../b"), None);
        assert_eq!(github_repo("https://github.com.evil.io/a/b"), None);
        assert_eq!(github_repo("http://github.com/a/b"), None);
    }

    #[test]
    fn maps_api_authors() {
        let body = br#"[
            {"commit":{"author":{"email":"Kim@Example.com"}},"author":{"avatar_url":"https://avatars.githubusercontent.com/u/1?v=4"}},
            {"commit":{"author":{"email":"x@y.z"}},"author":null},
            {"commit":{"author":{"email":"e@v.il"}},"author":{"avatar_url":"http://evil.example/a.png"}}
        ]"#;
        let map = parse_authors(body);
        assert_eq!(map.len(), 1);
        assert_eq!(
            map["kim@example.com"],
            "https://avatars.githubusercontent.com/u/1?v=4&s=64"
        );
        assert!(parse_authors(b"{\"message\":\"rate limit\"}").is_empty());
    }

    #[test]
    fn cache_keeps_young_images_and_recent_misses() {
        let dir = std::env::temp_dir().join(format!("cozzle-avatar-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let (file, none) = (dir.join("key"), dir.join("key.none"));
        let age = |path: &Path, ago: Duration| {
            let at = std::time::SystemTime::now() - ago;
            fs::File::options().write(true).open(path).unwrap().set_modified(at).unwrap();
        };
        assert!(matches!(cached_at(&file, &none), Cached::Unknown));
        fs::write(&file, b"\x89PNG image").unwrap();
        let Cached::Hit((ImageFormat::Png, bytes)) = cached_at(&file, &none) else {
            panic!("young image is a hit");
        };
        assert_eq!(bytes, b"\x89PNG image");
        // A week-old image is asked for again (the profile picture may have changed).
        age(&file, REFRESH + Duration::from_secs(60));
        assert!(matches!(cached_at(&file, &none), Cached::Unknown));
        // A file that is not an image is never shown.
        fs::write(&file, b"<html>").unwrap();
        assert!(matches!(cached_at(&file, &none), Cached::Unknown));
        // "Nowhere" is remembered for a day.
        fs::write(&none, b"").unwrap();
        assert!(matches!(cached_at(&file, &none), Cached::Missing));
        age(&none, RETRY_MISSING + Duration::from_secs(60));
        assert!(matches!(cached_at(&file, &none), Cached::Unknown));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn origin_is_read_from_the_repository() {
        let dir = std::env::temp_dir().join(format!("cozzle-avatar-origin-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            assert!(Command::new("git").arg("-C").arg(&dir).args(args).status().unwrap().success());
        };
        git(&["init", "-q"]);
        assert_eq!(origin_repo(&dir), None);
        git(&["remote", "add", "origin", "git@github.com:acme/demo.git"]);
        assert_eq!(origin_repo(&dir).as_deref(), Some("acme/demo"));
        git(&["remote", "set-url", "origin", "https://gitlab.com/acme/demo.git"]);
        assert_eq!(origin_repo(&dir), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn commit_lookup_refuses_odd_hashes_without_asking() {
        for sha in ["", "HEAD", "abc&per_page=1"] {
            assert_eq!(github_authors("acme/demo", Some(sha)), Ok(HashMap::new()), "{sha}");
        }
    }

    #[test]
    fn avatar_urls_without_a_query_get_the_size_parameter() {
        let body = br#"[{"commit":{"author":{"email":"a@b.c"}},"author":{"avatar_url":"https://avatars.githubusercontent.com/u/9"}}]"#;
        assert_eq!(parse_authors(body)["a@b.c"], "https://avatars.githubusercontent.com/u/9?s=64");
    }

    #[test]
    fn sniffs_image_format() {
        assert_eq!(format(b"\x89PNG\r\n"), Some(ImageFormat::Png));
        assert_eq!(format(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(ImageFormat::Jpeg));
        assert_eq!(format(b"<html>"), None);
    }
}
