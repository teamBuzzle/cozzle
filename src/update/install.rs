//! 설치 방식을 알아내고 그 방식대로 새 버전을 설치한 뒤 다시 켠다.
//!
//! - Homebrew cask: `brew upgrade --cask cozzle`
//! - winget(Windows): `winget upgrade --id teamBuzzle.Cozzle …`
//! - 설치 스크립트·직접 받은 앱(macOS): 릴리스 zip을 받아 SHA256SUMS.txt와 서명으로 확인하고 앱 번들을 바꿔 넣는다.
//! - Linux and Windows outside winget, from the release tar.gz or zip: downloads it, checks SHA256SUMS.txt and
//!   renames the new `cozzle` and `cozzle-cli` over the old ones in their folder (`Binaries`).
//!   A folder we cannot write to opens the release file instead (`Unknown`).
//! - Linux system package (`Package`): never replaced here, because the files belong to dpkg or rpm.
//!   The card offers the package manager's upgrade command in a terminal tab instead.
//! - 소스 빌드(`target/` 아래 실행 파일): 자동으로 바꾸지 않는다. `git pull` 뒤 다시 빌드하라고 알린다.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::i18n::{tr, tr_args};

use super::{
    Asset, MAX_DOWNLOAD, MAX_SMALL, Release, current, fetch_to, sha256, signed_sum, update_key,
    work_dir,
};

/// 번들 식별자. 서명이 없는(ad-hoc) 빌드는 새 앱이 이 값과 같은지로 확인한다.
const BUNDLE_ID: &str = "tools.buzzle.cozzle";
const CASK: &str = "cozzle";
const WINGET_ID: &str = "teamBuzzle.Cozzle";

/// cozzle을 설치한 방식.
#[derive(Clone, Debug, PartialEq)]
pub enum Method {
    Brew {
        brew: PathBuf,
        app: PathBuf,
    },
    Winget {
        exe: PathBuf,
    },
    /// 설치 스크립트(`install.json`에 적힌 앱).
    Script {
        app: PathBuf,
    },
    /// 직접 받은 dmg·zip의 앱.
    App {
        app: PathBuf,
    },
    /// Linux and Windows: the writable folder holding `cozzle` and `cozzle-cli` from a release archive.
    Binaries {
        dir: PathBuf,
    },
    /// Linux: the executable belongs to a system package, so only the package manager updates it.
    Package(Package),
    Source,
    /// An executable outside a bundle, or anything else that cannot be replaced automatically.
    Unknown,
}

/// The Linux package database that owns the running executable.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Package {
    Apt,
    Rpm,
}

impl Package {
    /// The command typed into a terminal tab. The user answers the sudo prompt; the app never runs sudo.
    pub fn upgrade_command(self) -> &'static str {
        match self {
            Package::Apt => "sudo apt update && sudo apt install --only-upgrade cozzle",
            Package::Rpm => "sudo dnf upgrade --refresh cozzle",
        }
    }

    /// The file that adds cozzle's package repository, under the name the install steps give it.
    fn repository_file(self) -> &'static str {
        match self {
            Package::Apt => "/etc/apt/sources.list.d/cozzle.sources",
            Package::Rpm => "/etc/yum.repos.d/cozzle.repo",
        }
    }

    /// Whether the package manager can find new versions. A package installed from a downloaded
    /// file has no repository, so the upgrade command would find nothing.
    pub fn has_repository(self) -> bool {
        Path::new(self.repository_file()).is_file()
    }

    /// The query (program, flag) that succeeds when a package of this database owns a file.
    fn owner_query(self) -> (&'static str, &'static str) {
        match self {
            Package::Apt => ("dpkg-query", "-S"),
            Package::Rpm => ("rpm", "-qf"),
        }
    }

    /// Whether this database says a package owns `exe`. A missing tool, or one that gives no answer in
    /// time, counts as not owned.
    fn owns(self, exe: &Path) -> bool {
        let (program, flag) = self.owner_query();
        succeeds_within(crate::background::command(program).arg(flag).arg(exe), OWNER_WAIT)
    }
}

const OWNER_WAIT: Duration = Duration::from_secs(10);

/// Runs `command` without input or output and tells whether it succeeded. One that takes longer than `limit`
/// is ended and did not.
fn succeeds_within(command: &mut Command, limit: Duration) -> bool {
    let quiet = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let Ok(mut child) = quiet.spawn() else { return false };
    let until = Instant::now() + limit;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

/// 설치 스크립트가 남기는 표식. `{"method": "script", "path": "/Applications/cozzle.app"}`
pub fn install_json() -> PathBuf {
    home().join(".config/cozzle/install.json")
}

/// How the running cozzle was installed. It can start other programs, so never call it on the UI thread.
pub fn detect() -> Method {
    let Ok(exe) = std::env::current_exe() else {
        return Method::Unknown;
    };
    let exe = dunce::canonicalize(&exe).unwrap_or_else(|_| before_replacement(exe));
    if cfg!(windows) {
        return detect_windows(&exe);
    }
    if !cfg!(target_os = "macos") {
        return detect_unix(&exe, |package| {
            cfg!(target_os = "linux") && package.owns(&exe)
        });
    }
    let marker = std::fs::read_to_string(install_json())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let brew = ["/opt/homebrew", "/usr/local"]
        .into_iter()
        .map(PathBuf::from)
        .find(|prefix| prefix.join("Caskroom").join(CASK).is_dir());
    detect_from(&exe, brew.as_deref(), marker.as_ref())
}

/// 소스 빌드로 돌 때 열 수 있는 설치된 앱. 설치 스크립트 표식, 그다음 흔한 자리.
pub fn installed_copy() -> Option<PathBuf> {
    let marker: Option<Value> = std::fs::read_to_string(install_json())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let marked = marker
        .as_ref()
        .and_then(|m| m["path"].as_str())
        .map(PathBuf::from);
    let home = home();
    marked
        .into_iter()
        .chain(
            [PathBuf::from("/Applications"), home.join("Applications")]
                .into_iter()
                .flat_map(|dir| [dir.join("cozzle.app"), dir.join("Cozzle.app")]),
        )
        .find(|app| app.join("Contents/Info.plist").is_file())
}

fn is_source(exe: &Path) -> bool {
    let parts: Vec<_> = exe.components().map(|c| c.as_os_str()).collect();
    parts
        .windows(2)
        .any(|w| w[0] == "target" && (w[1] == "debug" || w[1] == "release"))
        || parts
            .windows(3)
            .any(|w| w[0] == "target" && (w[2] == "debug" || w[2] == "release"))
}

/// File names of the app and CLI on this system.
const EXES: [&str; 2] = if cfg!(windows) {
    ["cozzle.exe", "cozzle-cli.exe"]
} else {
    ["cozzle", "cozzle-cli"]
};

/// `Binaries` when `exe` sits next to the CLI in a folder we can write to, so both can be renamed in place.
fn binaries(exe: &Path) -> Method {
    match exe.parent() {
        Some(dir) if dir.join(EXES[1]).is_file() && writable(dir) => Method::Binaries {
            dir: dir.to_path_buf(),
        },
        _ => Method::Unknown,
    }
}

/// Linux adds " (deleted)" to the path of a running executable whose file was replaced, as a package
/// upgrade does. The install method is that of the file now in its place.
fn before_replacement(exe: PathBuf) -> PathBuf {
    match exe.to_str().and_then(|p| p.strip_suffix(" (deleted)")) {
        Some(path) => PathBuf::from(path),
        None => exe,
    }
}

/// The decision on Windows, from the path alone. winget itself is not asked: it can wait for the network or for
/// an answer, and did so without an end. It unpacks a zip package into a folder named `<id>_<source>`; a copy
/// it was told to put elsewhere (`--location`) is replaced like a downloaded one.
fn detect_windows(exe: &Path) -> Method {
    let folder = exe.parent().and_then(Path::file_name).unwrap_or_default().to_string_lossy();
    let is_winget = folder.to_ascii_lowercase().starts_with(&format!("{}_", WINGET_ID.to_ascii_lowercase()));
    if is_source(exe) {
        Method::Source
    } else if is_winget {
        Method::Winget { exe: exe.to_path_buf() }
    } else {
        binaries(exe)
    }
}

/// The decision outside macOS and Windows. `owns` tells whether a package database owns `exe`.
/// A package wins over a writable folder: renaming files over ones dpkg or rpm tracks breaks them.
fn detect_unix(exe: &Path, owns: impl Fn(Package) -> bool) -> Method {
    if is_source(exe) {
        return Method::Source;
    }
    match [Package::Apt, Package::Rpm].into_iter().find(|p| owns(*p)) {
        Some(package) => Method::Package(package),
        None => binaries(exe),
    }
}

/// `exe`가 든 `.app` 번들.
fn bundle_of(exe: &Path) -> Option<PathBuf> {
    exe.ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
}

/// macOS 판정. `brew`는 `Caskroom/cozzle`이 있는 Homebrew 경로, `marker`는 install.json 내용.
fn detect_from(exe: &Path, brew: Option<&Path>, marker: Option<&Value>) -> Method {
    if is_source(exe) {
        return Method::Source;
    }
    let Some(app) = bundle_of(exe) else {
        return Method::Unknown;
    };
    if let Some(prefix) = brew
        && app
            .parent()
            .is_some_and(|dir| dir.ends_with("Applications"))
    {
        return Method::Brew {
            brew: prefix.join("bin/brew"),
            app,
        };
    }
    let scripted = marker.is_some_and(|m| {
        // 옛 설치 스크립트는 `Cozzle.app`을 적었다. macOS 기본 볼륨은 대소문자를 가리지 않는다.
        m["method"] == "script"
            && m["path"]
                .as_str()
                .is_some_and(|p| p.eq_ignore_ascii_case(&app.to_string_lossy()))
    });
    if scripted {
        Method::Script { app }
    } else {
        Method::App { app }
    }
}

/// `brew upgrade` 명령(프로그램, 인자).
pub fn brew_command(brew: &Path) -> (PathBuf, Vec<&'static str>) {
    (brew.to_path_buf(), vec!["upgrade", "--cask", CASK])
}

/// The `winget upgrade` command (program, arguments). It must never wait for an answer, because nobody can
/// give one. `--disable-interactivity` needs winget 1.4.
pub fn winget_command() -> (PathBuf, Vec<&'static str>) {
    (
        PathBuf::from("winget"),
        vec![
            "upgrade",
            "--id",
            WINGET_ID,
            "--exact",
            "--source",
            "winget",
            "--silent",
            "--disable-interactivity",
            "--accept-package-agreements",
            "--accept-source-agreements",
        ],
    )
}

/// 설치하는 동안 보내는 소식.
pub enum Progress {
    /// 지금 단계 이름.
    Step(String),
    /// 받은 바이트, 전체 바이트.
    Bytes(u64, u64),
    Done(Result<Installed, String>),
}

/// 설치를 마친 앱.
pub struct Installed {
    /// 다시 켤 앱 번들(macOS) 또는 실행 파일.
    pub app: PathBuf,
    /// 쓰기 권한이 없어 `~/Applications`에 설치했다.
    pub moved: bool,
}

type Tx = smol::channel::Sender<Progress>;

fn step(tx: &Tx, text: &str) {
    let _ = tx.send_blocking(Progress::Step(text.to_owned()));
}

/// 방식대로 설치한다. 뒤에서(블로킹) 부른다.
pub fn run(method: &Method, release: &Release, tx: &Tx) -> Result<Installed, String> {
    match method {
        Method::Brew { brew, app } => {
            let (program, args) = brew_command(brew);
            run_logged(&program, &args, tx)?;
            Ok(Installed {
                app: app.clone(),
                moved: false,
            })
        }
        Method::Winget { exe } => {
            let (program, args) = winget_command();
            // winget deletes the installed files before it places the new ones, and Windows cannot
            // delete a running .exe. Renamed aside they are out of its way.
            let aside = exe.parent().map(set_aside).unwrap_or_default();
            let upgraded = run_logged(&program, &args, tx);
            // Also after a success: winget may have upgraded another copy and placed nothing here.
            put_back(&aside);
            upgraded?;
            // The CLI between commands goes now; the running app goes at the next update.
            for (old, _) in &aside {
                let _ = std::fs::remove_file(old);
            }
            Ok(Installed {
                app: exe.clone(),
                moved: false,
            })
        }
        Method::Script { app } | Method::App { app } => {
            let installed = replace_app(app, release, tx)?;
            if matches!(method, Method::Script { .. }) {
                write_marker(&installed.app);
            }
            Ok(installed)
        }
        Method::Binaries { dir } => replace_binaries(dir, release, tx),
        Method::Package(_) | Method::Source | Method::Unknown => {
            Err(tr("update.error.manual_install").into())
        }
    }
}

/// Runs a command and shows each line it writes as the step. The error is the last lines of its error output,
/// or its last line: winget writes its errors to the normal output.
fn run_logged(program: &Path, args: &[&str], tx: &Tx) -> Result<(), String> {
    use std::io::BufRead;
    step(tx, &format!("{} {}", program.display(), args.join(" ")));
    let mut child = crate::background::command(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| {
            tr_args(
                "update.error.run_failed",
                &[("program", &program.display()), ("error", &e)],
            )
        })?;
    let stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut s) = stderr {
            let _ = std::io::Read::read_to_string(&mut s, &mut text);
        }
        text
    });
    let mut last = String::new();
    if let Some(out) = child.stdout.take() {
        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
            let line = line.trim();
            if !line.is_empty() {
                step(tx, line);
                last = line.to_owned();
            }
        }
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    let errors = errors.join().unwrap_or_default();
    if status.success() {
        return Ok(());
    }
    if errors.trim().is_empty() {
        return Err(last);
    }
    let tail: Vec<&str> = errors.lines().rev().take(3).collect();
    Err(tail.into_iter().rev().collect::<Vec<_>>().join(" · "))
}

/// Downloads a small release file whole, or fails with `sums_failed` unless it comes back as 200.
fn fetch_small(asset: &Asset, dest: &Path) -> Result<Vec<u8>, String> {
    let code = fetch_to(&asset.url, dest, MAX_SMALL, false, &|_| {});
    let bytes = std::fs::read(dest).unwrap_or_default();
    let _ = std::fs::remove_file(dest);
    if code? != 200 {
        return Err(tr("update.error.sums_failed").into());
    }
    Ok(bytes)
}

/// Downloads the release zip and checks it against SHA256SUMS.txt after checking the signature
/// of SHA256SUMS.txt and that it belongs to this newer release. Deletes the download when it does not match.
fn download_verified(release: &Release, tx: &Tx) -> Result<PathBuf, String> {
    let (Some(asset), Some(sums), Some(sig)) = (&release.zip, &release.sums, &release.sig) else {
        return Err(tr("update.error.missing_assets").into());
    };
    if asset.size > MAX_DOWNLOAD {
        return Err(tr("update.error.too_large").into());
    }
    let dir = work_dir()?;
    step(tx, tr("update.step.fetch_sums"));
    let pid = std::process::id();
    let sums_bytes = fetch_small(sums, &dir.join(format!("SHA256SUMS-{pid}.txt")))?;
    let sig_bytes = fetch_small(sig, &dir.join(format!("SHA256SUMS-{pid}.txt.sig")))?;
    let expected = signed_sum(
        &sums_bytes,
        &sig_bytes,
        &update_key(),
        &asset.name,
        release.version,
        current(),
    )?;
    let part = dir.join(format!("{}.part", asset.name));
    let _ = std::fs::remove_file(&part);
    step(tx, tr("update.step.downloading"));
    let code = fetch_to(&asset.url, &part, MAX_DOWNLOAD, true, &|got| {
        let _ = tx.send_blocking(Progress::Bytes(got, asset.size));
    });
    step(tx, tr("update.step.verifying_checksum"));
    let checked = match code {
        Ok(200) => match sha256(&part) {
            Ok(actual) if actual == expected => Ok(()),
            Ok(_) => Err(tr("update.error.checksum_mismatch").to_owned()),
            Err(e) => Err(e),
        },
        Ok(code) => Err(tr_args("update.error.download_failed", &[("code", &code)])),
        Err(e) => Err(e),
    };
    if let Err(e) = checked {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    Ok(part)
}

fn tool(program: &str, args: &[&str], path: &Path) -> std::io::Result<std::process::Output> {
    crate::background::command(program).args(args).arg(path).output()
}

/// 서명의 (팀 ID, 식별자). 서명이 없거나 ad-hoc이면 팀 ID는 None.
fn signature(app: &Path) -> (Option<String>, Option<String>) {
    let Ok(out) = tool("/usr/bin/codesign", &["-dv", "--verbose=2"], app) else {
        return (None, None);
    };
    let text = String::from_utf8_lossy(&out.stderr);
    let field = |key: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(key))
            .map(str::trim)
            .filter(|v| !v.is_empty() && *v != "not set")
            .map(str::to_owned)
    };
    (field("TeamIdentifier="), field("Identifier="))
}

fn bundle_id(app: &Path) -> Option<String> {
    let out = tool(
        "/usr/bin/plutil",
        &["-extract", "CFBundleIdentifier", "raw", "-o", "-"],
        &app.join("Contents/Info.plist"),
    )
    .ok()?;
    let id = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (out.status.success() && !id.is_empty()).then_some(id)
}

/// 새 앱이 지금 앱과 같은 곳에서 왔는지. 지금 앱이 팀 서명이면 새 앱도 서명이 온전하고 팀이 같아야 하고,
/// 서명이 없으면(ad-hoc) 번들 식별자가 같아야 한다.
fn same_origin(current: &Path, new: &Path) -> Result<(), String> {
    let new_id = bundle_id(new).ok_or(tr("update.error.no_bundle_id"))?;
    let want = bundle_id(current).unwrap_or_else(|| BUNDLE_ID.to_owned());
    if new_id != want {
        return Err(tr_args(
            "update.error.bundle_id_mismatch",
            &[("id", &new_id)],
        ));
    }
    if let (Some(team), _) = signature(current) {
        let verified = tool(
            "/usr/bin/codesign",
            &["--verify", "--deep", "--strict"],
            new,
        )
        .is_ok_and(|o| o.status.success());
        if !verified {
            return Err(tr("update.error.signature_unreadable").into());
        }
        if signature(new).0.as_deref() != Some(team.as_str()) {
            return Err(tr("update.error.team_mismatch").into());
        }
    }
    Ok(())
}

fn writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".cozzle-write-{}", std::process::id()));
    let ok = std::fs::File::create(&probe).is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// zip을 받아 확인하고 `app` 자리에 새 앱을 바꿔 넣는다.
fn replace_app(app: &Path, release: &Release, tx: &Tx) -> Result<Installed, String> {
    let file = download_verified(release, tx)?;
    step(tx, tr("update.step.unzipping"));
    let unpacked = work_dir()?.join(format!("unpacked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&unpacked);
    let result = (|| {
        let ok = crate::background::command("/usr/bin/ditto")
            .args(["-x", "-k"])
            .arg(&file)
            .arg(&unpacked)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return Err(tr("update.error.unzip_failed").to_owned());
        }
        let new = std::fs::read_dir(&unpacked)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == "app"))
            .ok_or(tr("update.error.no_app_in_zip"))?;
        step(tx, tr("update.step.verifying_signature"));
        same_origin(app, &new)?;
        step(tx, tr("update.step.replacing"));
        swap(&new, app)
    })();
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir_all(&unpacked);
    result
}

/// `new` 번들을 `target` 자리에 넣는다. 새 번들을 옆에 복사한 뒤 이름 바꾸기 두 번으로 바꾸고, 실패하면 되돌린다.
/// 폴더에 쓸 수 없으면 관리자 권한을 묻지 않고 `~/Applications`에 넣는다.
/// 옛 이름 `Cozzle.app`은 `cozzle.app`으로 바꾼다. 대소문자를 가리지 않는 APFS에서는 두 이름이 같은 자리라
/// 옛 앱을 임시 이름으로 먼저 옮긴 뒤 새 앱을 소문자 이름으로 놓아야 이름이 바뀐다.
fn swap(new: &Path, target: &Path) -> Result<Installed, String> {
    let mut current = target.to_path_buf();
    let mut moved = false;
    if !current.parent().is_some_and(writable) {
        let dir = home().join("Applications");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        current = dir.join("cozzle.app");
        moved = true;
    }
    let target = match current.file_name() {
        Some(n) if n.eq_ignore_ascii_case("cozzle.app") => current.with_file_name("cozzle.app"),
        _ => current.clone(),
    };
    let dir = target.parent().ok_or(tr("update.error.no_app_folder"))?;
    let pid = std::process::id();
    let staging = dir.join(format!(".cozzle-new-{pid}.app"));
    let old = dir.join(format!(".cozzle-old-{pid}.app"));
    let _ = std::fs::remove_dir_all(&staging);
    let copied = crate::background::command("/usr/bin/ditto")
        .arg(new)
        .arg(&staging)
        .status()
        .is_ok_and(|s| s.success());
    if !copied {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(tr("update.error.copy_failed").into());
    }
    let had_old = current.exists();
    if had_old && let Err(e) = std::fs::rename(&current, &old) {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(tr_args("update.error.move_old_failed", &[("error", &e)]));
    }
    if let Err(e) = std::fs::rename(&staging, &target) {
        if had_old {
            let _ = std::fs::rename(&old, &current);
        }
        let _ = std::fs::remove_dir_all(&staging);
        return Err(tr_args("update.error.place_new_failed", &[("error", &e)]));
    }
    if had_old {
        let _ = std::fs::remove_dir_all(&old);
    }
    // 받은 파일 표시를 지워 처음 켤 때 Gatekeeper 경고가 다시 뜨지 않게 한다.
    let _ = crate::background::command("/usr/bin/xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(&target)
        .status();
    Ok(Installed { app: target, moved })
}

/// Downloads the release archive, checks it and swaps the binaries in `dir`.
/// Same signed check as the macOS path (`download_verified`), then swaps the binaries in `dir`.
fn replace_binaries(dir: &Path, release: &Release, tx: &Tx) -> Result<Installed, String> {
    let file = download_verified(release, tx)?;
    step(tx, tr("update.step.unzipping"));
    let unpacked = work_dir()?.join(format!("unpacked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&unpacked);
    let result = (|| {
        std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
        // tar reads both the Linux tar.gz and, on Windows (bsdtar), the zip. Use the system copy on Windows
        // so another `tar` earlier on PATH is not picked up.
        let tar = std::env::var_os("SystemRoot")
            .filter(|_| cfg!(windows))
            .map_or_else(|| PathBuf::from("tar"), |root| PathBuf::from(root).join("System32\\tar.exe"));
        let ok = crate::background::command(tar)
            .arg("-xf")
            .arg(&file)
            .arg("-C")
            .arg(&unpacked)
            .stdin(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            return Err(tr("update.error.unzip_failed").to_owned());
        }
        let from = unpacked_dir(&unpacked).ok_or(tr("update.error.no_app_in_zip"))?;
        step(tx, tr("update.step.replacing"));
        swap_binaries(&from, dir, cfg!(windows))
    })();
    let _ = std::fs::remove_file(&file);
    let _ = std::fs::remove_dir_all(&unpacked);
    result
}

/// The folder in an unpacked archive that holds both binaries: the top (Windows zip) or the one
/// folder below it (Linux tar.gz, `cozzle-<version>-linux-<arch>/`). Links are not accepted.
fn unpacked_dir(root: &Path) -> Option<PathBuf> {
    let has_both = |dir: &Path| {
        EXES.iter().all(|name| {
            std::fs::symlink_metadata(dir.join(name)).is_ok_and(|m| m.file_type().is_file())
        })
    };
    if has_both(root) {
        return Some(root.to_path_buf());
    }
    std::fs::read_dir(root)
        .ok()?
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .find(|dir| has_both(dir))
}

/// Puts the binaries from `from` into `dir`. Each new file is first copied next to its target, then
/// renamed over it, so a running cozzle keeps its old file and nothing is ever half written.
/// Windows cannot replace a running .exe but can rename it, so `aside` first moves the old file to
/// `.<name>.old-<pid>` (removed by a later update) and puts it back if the new one cannot be placed.
fn swap_binaries(from: &Path, dir: &Path, aside: bool) -> Result<Installed, String> {
    let pid = std::process::id();
    remove_leftovers(dir);
    let staged: Vec<PathBuf> = EXES
        .iter()
        .map(|name| dir.join(format!(".{name}.new-{pid}")))
        .collect();
    let clean = || staged.iter().for_each(|p| drop(std::fs::remove_file(p)));
    for (name, stage) in EXES.iter().zip(&staged) {
        if std::fs::copy(from.join(name), stage).is_err() {
            clean();
            return Err(tr("update.error.copy_failed").into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let _ = std::fs::set_permissions(stage, std::fs::Permissions::from_mode(0o755));
        }
    }
    // The CLI first: if the app cannot be placed, the old app still runs with a compatible CLI.
    for (name, stage) in EXES.iter().zip(&staged).rev() {
        let target = dir.join(name);
        let old = dir.join(format!(".{name}.old-{pid}"));
        let moved = aside && target.exists();
        if moved && let Err(e) = std::fs::rename(&target, &old) {
            clean();
            return Err(tr_args("update.error.move_old_failed", &[("error", &e)]));
        }
        if let Err(e) = std::fs::rename(stage, &target) {
            if moved {
                let _ = std::fs::rename(&old, &target);
            }
            clean();
            return Err(tr_args("update.error.place_new_failed", &[("error", &e)]));
        }
        if moved {
            // Not in use any more (the CLI between commands) goes now; a running app goes next time.
            let _ = std::fs::remove_file(&old);
        }
    }
    Ok(Installed {
        app: dir.join(EXES[0]),
        moved: false,
    })
}

/// Deletes the `.<name>.old-<pid>` files an earlier update left in `dir`. One still in use stays
/// until the next time.
fn remove_leftovers(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if EXES.iter().any(|exe| name.starts_with(&format!(".{exe}.old-"))) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Renames the app and CLI in `dir` to `.<name>.old-<pid>` so a package manager can place new ones
/// while these run. Returns (where it went, where it was) for each file moved.
fn set_aside(dir: &Path) -> Vec<(PathBuf, PathBuf)> {
    remove_leftovers(dir);
    let pid = std::process::id();
    EXES.iter()
        .filter_map(|name| {
            let target = dir.join(name);
            let old = dir.join(format!(".{name}.old-{pid}"));
            std::fs::rename(&target, &old).ok().map(|()| (old, target))
        })
        .collect()
}

/// Undoes `set_aside` for every file that got no replacement.
fn put_back(aside: &[(PathBuf, PathBuf)]) {
    for (old, target) in aside {
        if !target.exists() {
            let _ = std::fs::rename(old, target);
        }
    }
}

/// 설치 스크립트 표식에 새 위치를 적는다.
fn write_marker(app: &Path) {
    let text = json!({"method": "script", "path": app}).to_string();
    let _ = std::fs::write(install_json(), text);
}

/// 다시 켜기를 부탁받은 때와 켤 앱. 앱이 끝날 때 이것이 있으면(2분 안) 새 앱을 띄운다.
pub struct Relaunch {
    pub at: Instant,
    pub app: PathBuf,
}

impl Relaunch {
    pub fn fresh(&self) -> bool {
        self.at.elapsed() < Duration::from_secs(120)
    }

    /// 이 프로세스가 끝나기를 기다렸다가 새 앱을 띄우는 프로세스를 남긴다. 앱이 끝날 때 부른다.
    pub fn spawn(&self) {
        let pid = std::process::id().to_string();
        #[allow(clippy::disallowed_methods, reason = "starts the app itself, which has its own window")]
        let mut command = if cfg!(windows) {
            let mut c = Command::new(&self.app);
            c.env_remove("COZZLE_TEST_UPDATE");
            c
        } else {
            let mut c = Command::new("/bin/sh");
            // 경로는 인자로만 넘겨 셸 글에 섞이지 않게 한다.
            c.args([
                "-c",
                "pid=$1; shift; while kill -0 \"$pid\" 2>/dev/null; do sleep 0.2; done; exec \"$@\"",
                "sh",
                &pid,
            ]);
            c.env_remove("COZZLE_TEST_UPDATE");
            // `open`은 제 환경을 새 앱에 물려준다. 다시 켠 앱이 또 설치하지 않게 뺀다.
            // Outside macOS the new binary runs directly.
            if cfg!(target_os = "macos") {
                c.args(["/usr/bin/open", "-n"]);
            }
            if cfg!(target_os = "macos") && super::test_input().is_some() {
                // 화면 확인: 앞으로 띄우지 않고(-g) 같은 시험 환경을 물려준다.
                // 입력 파일은 `<파일>.after`로 바꿔 지난 입력을 되풀이하지 않고, 출력은 `<파일>.log`에 남긴다.
                c.arg("-g");
                for key in ["HOME", "PATH", "SHELL", "COZZLE_UPDATE_URL"] {
                    if let Ok(value) = std::env::var(key) {
                        c.arg("--env").arg(format!("{key}={value}"));
                    }
                }
                if let Ok(input) = std::env::var("COZZLE_TEST_INPUT") {
                    c.arg("--env")
                        .arg(format!("COZZLE_TEST_INPUT={input}.after"));
                    c.args([
                        "--stdout",
                        &format!("{input}.log"),
                        "--stderr",
                        &format!("{input}.log"),
                    ]);
                }
            }
            c.arg(&self.app);
            c
        };
        let spawned = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        eprintln!(
            "cozzle: 다시 켜기 {}: {:?}",
            self.app.display(),
            spawned.map(|c| c.id())
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{Method, Package, Path, PathBuf, brew_command, detect_from, json, winget_command};

    /// 옛 이름 `Cozzle.app`을 바꿔 넣으면 이름까지 `cozzle.app`이 된다(대소문자를 가리지 않는 볼륨에서도).
    #[cfg(target_os = "macos")]
    #[test]
    fn swap_renames_legacy_bundle_to_lowercase() {
        let root = std::env::temp_dir().join(format!("cozzle-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let new = root.join("unpacked/cozzle.app");
        let apps = root.join("Applications");
        std::fs::create_dir_all(new.join("Contents")).unwrap();
        std::fs::write(new.join("Contents/v"), "new").unwrap();
        std::fs::create_dir_all(apps.join("Cozzle.app/Contents")).unwrap();
        std::fs::write(apps.join("Cozzle.app/Contents/v"), "old").unwrap();

        let installed = super::swap(&new, &apps.join("Cozzle.app")).unwrap();
        assert_eq!(installed.app, apps.join("cozzle.app"));
        assert!(!installed.moved);
        let names: Vec<_> = std::fs::read_dir(&apps)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["cozzle.app"]);
        assert_eq!(
            std::fs::read_to_string(apps.join("cozzle.app/Contents/v")).unwrap(),
            "new"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Linux and Windows updates: find the binaries in the unpacked archive and rename them over the
    /// installed ones, with or without moving the old file aside first (Windows).
    #[test]
    fn swaps_binaries_in_place() {
        use super::{EXES, binaries, swap_binaries, unpacked_dir};
        let root = std::env::temp_dir().join(format!("cozzle-bins-{}", std::process::id()));
        for aside in [false, true] {
            let _ = std::fs::remove_dir_all(&root);
            let unpacked = root.join("unpacked");
            let from = unpacked.join("cozzle-v9.0.0-linux-x86_64");
            let dir = root.join("bin");
            std::fs::create_dir_all(&from).unwrap();
            std::fs::create_dir_all(&dir).unwrap();
            for name in EXES {
                std::fs::write(from.join(name), "new").unwrap();
                std::fs::write(dir.join(name), "old").unwrap();
            }
            std::fs::write(dir.join(format!(".{}.old-1", EXES[0])), "stale").unwrap();
            assert_eq!(unpacked_dir(&unpacked), Some(from.clone()));
            assert_eq!(binaries(&dir.join(EXES[0])), Method::Binaries { dir: dir.clone() });

            let installed = swap_binaries(&from, &dir, aside).unwrap();
            assert_eq!(installed.app, dir.join(EXES[0]));
            let mut names: Vec<_> = std::fs::read_dir(&dir)
                .unwrap()
                .map(|e| e.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            let mut want = EXES.map(String::from).to_vec();
            want.sort();
            assert_eq!(names, want, "aside={aside}");
            for name in EXES {
                assert_eq!(std::fs::read_to_string(dir.join(name)).unwrap(), "new");
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt as _;
                    let mode = std::fs::metadata(dir.join(name)).unwrap().permissions().mode();
                    assert_eq!(mode & 0o777, 0o755);
                }
            }

            // A broken archive leaves the installed files alone and no staged copies behind.
            std::fs::remove_file(from.join(EXES[1])).unwrap();
            assert!(unpacked_dir(&unpacked).is_none());
            std::fs::write(dir.join(EXES[0]), "kept").unwrap();
            assert!(swap_binaries(&from, &dir, aside).is_err());
            assert_eq!(std::fs::read_to_string(dir.join(EXES[0])).unwrap(), "kept");
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
            // Without the CLI next to it, the app is not a release folder.
            std::fs::remove_file(dir.join(EXES[1])).unwrap();
            assert_eq!(binaries(&dir.join(EXES[0])), Method::Unknown);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_install_method() {
        let exe = Path::new("/Applications/cozzle.app/Contents/MacOS/cozzle");
        let app = PathBuf::from("/Applications/cozzle.app");
        assert_eq!(
            detect_from(exe, None, None),
            Method::App { app: app.clone() }
        );
        let brew = Path::new("/opt/homebrew");
        assert_eq!(
            detect_from(exe, Some(brew), None),
            Method::Brew {
                brew: PathBuf::from("/opt/homebrew/bin/brew"),
                app: app.clone()
            }
        );
        let marker = json!({"method": "script", "path": "/Applications/cozzle.app"});
        assert_eq!(
            detect_from(exe, None, Some(&marker)),
            Method::Script { app: app.clone() }
        );
        // 옛 설치 스크립트가 적은 `Cozzle.app`도 같은 앱으로 본다.
        let legacy = json!({"method": "script", "path": "/Applications/Cozzle.app"});
        assert_eq!(
            detect_from(exe, None, Some(&legacy)),
            Method::Script { app: app.clone() }
        );
        // 표식이 다른 앱을 가리키면 직접 받은 앱으로 본다.
        let other = json!({"method": "script", "path": "/Users/a/Applications/cozzle.app"});
        assert_eq!(detect_from(exe, None, Some(&other)), Method::App { app });
        let source = Path::new("/Users/a/cozzle/target/release/cozzle");
        assert_eq!(detect_from(source, Some(brew), None), Method::Source);
        let cross = Path::new("/w/target/aarch64-apple-darwin/release/cozzle");
        assert_eq!(detect_from(cross, None, None), Method::Source);
        assert_eq!(
            detect_from(Path::new("/usr/local/bin/cozzle"), None, None),
            Method::Unknown
        );
    }

    fn release(zip: Option<u64>) -> super::Release {
        let asset = |name: &str, size| super::Asset {
            name: name.to_owned(),
            url: format!("https://github.com/teamBuzzle/cozzle/releases/download/v99.0.0/{name}"),
            size,
        };
        super::Release {
            tag: "v99.0.0".into(),
            version: (99, 0, 0),
            notes: String::new(),
            page: String::new(),
            zip: zip.map(|size| asset("cozzle-v99.0.0-macos-arm64.zip", size)),
            sums: Some(asset("SHA256SUMS.txt", 1)),
            sig: Some(asset("SHA256SUMS.txt.sig", 64)),
        }
    }

    #[cfg(unix)]
    fn steps(rx: &smol::channel::Receiver<super::Progress>) -> Vec<String> {
        std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|p| match p {
                super::Progress::Step(s) => Some(s),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn source_and_unknown_installs_are_never_replaced() {
        let (tx, rx) = smol::channel::unbounded();
        for method in [
            Method::Source,
            Method::Unknown,
            Method::Package(Package::Apt),
            Method::Package(Package::Rpm),
        ] {
            let error = super::run(&method, &release(Some(1)), &tx).err().unwrap();
            assert_eq!(error, super::tr("update.error.manual_install"));
        }
        assert!(rx.try_recv().is_err(), "nothing was downloaded or run");
    }

    #[test]
    fn a_system_package_is_left_to_its_package_manager() {
        use super::{EXES, detect_unix};
        let root = std::env::temp_dir().join(format!("cozzle-pkg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        // A writable folder with both binaries: `Binaries` unless a package owns them.
        let exe = root.join(EXES[0]);
        for name in EXES {
            std::fs::write(root.join(name), "x").unwrap();
        }
        assert_eq!(detect_unix(&exe, |p| p == Package::Apt), Method::Package(Package::Apt));
        assert_eq!(detect_unix(&exe, |p| p == Package::Rpm), Method::Package(Package::Rpm));
        // Both databases present (rpm tools on a dpkg system): the first owner wins.
        assert_eq!(detect_unix(&exe, |_| true), Method::Package(Package::Apt));
        assert_eq!(detect_unix(&exe, |_| false), Method::Binaries { dir: root.clone() });
        assert_eq!(
            detect_unix(Path::new("/nonexistent/bin/cozzle"), |_| false),
            Method::Unknown
        );
        // Still running the old file after an upgrade: the path is the installed one again.
        let replaced = PathBuf::from("/usr/bin/cozzle (deleted)");
        assert_eq!(super::before_replacement(replaced), Path::new("/usr/bin/cozzle"));
        assert_eq!(super::before_replacement(exe.clone()), exe);
        // A source build is never asked about, whatever the database would say.
        let source = Path::new("/w/target/release/cozzle");
        assert_eq!(detect_unix(source, |_| panic!("not asked")), Method::Source);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn download_needs_every_release_file_and_a_sane_size() {
        let (tx, _rx) = smol::channel::unbounded();
        let error = super::download_verified(&release(None), &tx).unwrap_err();
        assert_eq!(error, super::tr("update.error.missing_assets"));
        let mut no_sig = release(Some(1));
        no_sig.sig = None;
        assert_eq!(
            super::download_verified(&no_sig, &tx).unwrap_err(),
            super::tr("update.error.missing_assets")
        );
        let huge = release(Some(super::MAX_DOWNLOAD + 1));
        assert_eq!(
            super::download_verified(&huge, &tx).unwrap_err(),
            super::tr("update.error.too_large")
        );
    }

    #[test]
    fn relaunch_expires_after_two_minutes() {
        let now = std::time::Instant::now();
        let relaunch = |at| super::Relaunch { at, app: PathBuf::from("/x") };
        assert!(relaunch(now).fresh());
        let old = now.checked_sub(std::time::Duration::from_secs(121));
        if let Some(old) = old {
            assert!(!relaunch(old).fresh());
        }
    }

    #[cfg(unix)]
    #[test]
    fn logged_command_reports_its_output_as_steps() {
        let (tx, rx) = smol::channel::unbounded();
        let sh = Path::new("/bin/sh");
        super::run_logged(sh, &["-c", "echo one; echo; echo '  two  '"], &tx).unwrap();
        assert_eq!(steps(&rx), ["/bin/sh -c echo one; echo; echo '  two  '", "one", "two"]);
    }

    #[cfg(unix)]
    #[test]
    fn failed_command_returns_its_last_error_lines() {
        let (tx, _rx) = smol::channel::unbounded();
        let script = "for n in 1 2 3 4 5; do echo e$n >&2; done; exit 3";
        let error = super::run_logged(Path::new("/bin/sh"), &["-c", script], &tx).unwrap_err();
        assert_eq!(error, "e3 · e4 · e5");
        let missing = Path::new("/nonexistent/cozzle-test-brew");
        let error = super::run_logged(missing, &[], &tx).unwrap_err();
        assert!(error.contains("cozzle-test-brew"), "{error}");
    }

    /// The Homebrew path runs `brew upgrade --cask cozzle` and keeps the app where it is.
    #[cfg(unix)]
    #[test]
    fn brew_install_upgrades_the_cask() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = std::env::temp_dir().join(format!("cozzle-brew-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("bin")).unwrap();
        let brew = root.join("bin/brew");
        let log = root.join("args");
        std::fs::write(&brew, format!("#!/bin/sh\necho \"$@\" > '{}'\n", log.display())).unwrap();
        std::fs::set_permissions(&brew, std::fs::Permissions::from_mode(0o755)).unwrap();
        let app = PathBuf::from("/Applications/cozzle.app");
        let (tx, _rx) = smol::channel::unbounded();
        let method = Method::Brew { brew: brew.clone(), app: app.clone() };
        let installed = super::run(&method, &release(Some(1)), &tx).unwrap();
        assert_eq!((installed.app, installed.moved), (app, false));
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "upgrade --cask cozzle\n");
        // A failing brew is a failed update.
        std::fs::write(&brew, "#!/bin/sh\necho 'Error: no cask' >&2\nexit 1\n").unwrap();
        let error = super::run(&method, &release(Some(1)), &tx).err().unwrap();
        assert_eq!(error, "Error: no cask");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// An archive whose binaries are links is not accepted: renaming them would place a link.
    #[cfg(unix)]
    #[test]
    fn unpacked_binaries_must_be_real_files() {
        use super::{EXES, unpacked_dir};
        let root = std::env::temp_dir().join(format!("cozzle-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("target"), "x").unwrap();
        std::fs::write(root.join(EXES[0]), "app").unwrap();
        std::os::unix::fs::symlink(root.join("target"), root.join(EXES[1])).unwrap();
        assert_eq!(unpacked_dir(&root), None);
        std::fs::remove_file(root.join(EXES[1])).unwrap();
        std::fs::write(root.join(EXES[1]), "cli").unwrap();
        // Both at the top (the Windows zip layout).
        assert_eq!(unpacked_dir(&root), Some(root.clone()));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A fake bundle with only an Info.plist, enough for `plutil` and an unsigned `codesign` check.
    #[cfg(target_os = "macos")]
    fn bundle(dir: &Path, id: Option<&str>) -> PathBuf {
        let app = dir.join("cozzle.app");
        std::fs::create_dir_all(app.join("Contents")).unwrap();
        let key = id.map_or(String::new(), |id| {
            format!("<key>CFBundleIdentifier</key><string>{id}</string>")
        });
        std::fs::write(
            app.join("Contents/Info.plist"),
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<plist version=\"1.0\"><dict>{key}</dict></plist>\n"
            ),
        )
        .unwrap();
        app
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn new_app_must_have_the_same_bundle_id() {
        let root = std::env::temp_dir().join(format!("cozzle-origin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let current = bundle(&root.join("cur"), Some("tools.buzzle.cozzle"));
        let same = bundle(&root.join("same"), Some("tools.buzzle.cozzle"));
        let other = bundle(&root.join("other"), Some("com.example.evil"));
        let none = bundle(&root.join("none"), None);
        assert_eq!(super::bundle_id(&same).as_deref(), Some("tools.buzzle.cozzle"));
        assert_eq!(super::bundle_id(&none), None);
        // Unsigned (ad-hoc) bundles: the bundle id decides.
        assert_eq!(super::signature(&current).0, None);
        assert!(super::same_origin(&current, &same).is_ok());
        let error = super::same_origin(&current, &other).unwrap_err();
        assert!(error.contains("com.example.evil"), "{error}");
        assert_eq!(
            super::same_origin(&current, &none).unwrap_err(),
            super::tr("update.error.no_bundle_id")
        );
        // A current app without a readable id is compared with cozzle's own id.
        assert!(super::same_origin(&none, &same).is_ok());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A new app that cannot be copied leaves the installed one in place.
    #[cfg(target_os = "macos")]
    #[test]
    fn failed_copy_keeps_the_installed_app() {
        let root = std::env::temp_dir().join(format!("cozzle-swapfail-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let installed = bundle(&root, Some("tools.buzzle.cozzle"));
        let error = super::swap(&root.join("missing/cozzle.app"), &installed)
            .err()
            .unwrap();
        assert_eq!(error, super::tr("update.error.copy_failed"));
        assert!(installed.join("Contents/Info.plist").is_file());
        let names: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["cozzle.app"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Script, app and archive installs all check the release files before touching anything.
    #[test]
    fn installs_without_release_files_fail_before_changing_anything() {
        let (tx, rx) = smol::channel::unbounded();
        let missing = super::tr("update.error.missing_assets");
        for method in [
            Method::Script { app: PathBuf::from("/nonexistent/cozzle.app") },
            Method::App { app: PathBuf::from("/nonexistent/cozzle.app") },
            Method::Binaries { dir: PathBuf::from("/nonexistent/bin") },
        ] {
            assert_eq!(super::run(&method, &release(None), &tx).err().unwrap(), missing);
        }
        assert!(rx.try_recv().is_err(), "no step was reported");
    }

    #[test]
    fn test_binaries_under_target_count_as_a_source_build() {
        // Where `cargo test` puts them; agent sessions share a build dir elsewhere, so not current_exe.
        assert!(super::is_source(Path::new("/w/target/release/deps/cozzle-0a1b")));
        assert!(super::is_source(Path::new("/w/target/aarch64-apple-darwin/debug/deps/cozzle-0a1b")));
        assert!(!super::is_source(Path::new("/Applications/cozzle.app/Contents/MacOS/cozzle")));
    }

    #[test]
    fn installed_copy_follows_the_install_script_marker() {
        let Some(home) = crate::test_home::isolated(concat!(
            module_path!(),
            "::installed_copy_follows_the_install_script_marker"
        )) else {
            return;
        };
        let app = home.join("Apps/cozzle.app");
        std::fs::create_dir_all(app.join("Contents")).unwrap();
        std::fs::create_dir_all(home.join(".config/cozzle")).unwrap();
        // The marker the script leaves, written the way an update rewrites it.
        super::write_marker(&app);
        let marker: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(super::install_json()).unwrap()).unwrap();
        assert_eq!(marker, json!({"method": "script", "path": app}));
        // No Info.plist yet: not an app to open.
        let without = super::installed_copy();
        assert_ne!(without.as_deref(), Some(app.as_path()));
        std::fs::write(app.join("Contents/Info.plist"), "").unwrap();
        assert_eq!(super::installed_copy(), Some(app));
    }

    /// The running pair moves out of the package manager's way, and comes back only where no new
    /// file took its place.
    #[test]
    fn set_aside_moves_both_and_put_back_restores_the_missing() {
        let dir = std::env::temp_dir().join(format!("cozzle-aside-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let [app, cli] = super::EXES.map(|name| dir.join(name));
        std::fs::write(&app, "old app").unwrap();
        std::fs::write(&cli, "old cli").unwrap();
        let leftover = dir.join(format!(".{}.old-1", super::EXES[0]));
        std::fs::write(&leftover, "older").unwrap();

        let aside = super::set_aside(&dir);
        assert_eq!(aside.len(), 2);
        assert!(!app.exists() && !cli.exists() && !leftover.exists());

        // The upgrade placed a new app and then failed.
        std::fs::write(&app, "new app").unwrap();
        super::put_back(&aside);
        assert_eq!(std::fs::read_to_string(&app).unwrap(), "new app");
        assert_eq!(std::fs::read_to_string(&cli).unwrap(), "old cli");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The path alone tells, so no program can hold the answer back.
    #[test]
    fn a_windows_copy_is_told_by_its_folder() {
        let root = std::env::temp_dir().join(format!("cozzle-winget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        // winget's own folders for a user and for a machine, and one the user chose in its settings.
        for packages in ["Microsoft/WinGet/Packages", "WinGet/Packages", "tools"] {
            for folder in ["teamBuzzle.Cozzle_Microsoft.Winget.Source_8wekyb3d8bbwe", "teambuzzle.cozzle__DefaultSource"] {
                let exe = root.join(packages).join(folder).join("cozzle.exe");
                assert_eq!(super::detect_windows(&exe), Method::Winget { exe: exe.clone() });
            }
        }
        for folder in ["Desktop", "teamBuzzle.CozzleOther_x", "other.App_teamBuzzle.Cozzle_x"] {
            let dir = root.join(folder);
            std::fs::create_dir_all(&dir).unwrap();
            let exe = dir.join("cozzle.exe");
            assert_eq!(super::detect_windows(&exe), Method::Unknown, "without the CLI beside it");
            std::fs::write(dir.join(super::EXES[1]), "").unwrap();
            assert_eq!(super::detect_windows(&exe), Method::Binaries { dir });
        }
        let source = root.join("target/release/cozzle.exe");
        assert_eq!(super::detect_windows(&source), Method::Source);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_never_ends_is_ended() {
        use std::time::{Duration, Instant};
        let run = |script: &str, limit| {
            super::succeeds_within(crate::background::command("/bin/sh").args(["-c", script]), Duration::from_millis(limit))
        };
        assert!(run("exit 0", 60_000) && !run("exit 3", 60_000));
        let pid = std::env::temp_dir().join(format!("cozzle-never-ends-{}", std::process::id()));
        let started = Instant::now();
        assert!(!run(&format!("echo $$ > '{}'; exec sleep 600", pid.display()), 1_000));
        assert!(started.elapsed() < Duration::from_secs(60), "it was waited for");
        // Without a line in the file it was ended even before it began.
        let id: Option<i32> = std::fs::read_to_string(&pid).ok().and_then(|text| text.trim().parse().ok());
        // SAFETY: signal 0 only asks whether the process is there.
        assert!(id.is_none_or(|id| unsafe { libc::kill(id, 0) } != 0), "it still runs");
        let _ = std::fs::remove_file(&pid);
        assert!(!super::succeeds_within(&mut crate::background::command("/nonexistent/tool"), Duration::from_secs(60)));
    }

    /// winget writes why it failed to its normal output.
    #[cfg(unix)]
    #[test]
    fn a_failed_command_says_why() {
        let (tx, _rx) = smol::channel::unbounded();
        let run = |script: &str| super::run_logged(Path::new("/bin/sh"), &["-c", script], &tx);
        assert_eq!(run("echo found; echo 'no network'; exit 1"), Err("no network".into()));
        assert_eq!(run("echo found; echo 'no network' >&2; exit 1"), Err("no network".into()));
        assert_eq!(run("echo found"), Ok(()));
    }

    #[test]
    fn package_manager_commands() {
        let (program, args) = brew_command(Path::new("/opt/homebrew/bin/brew"));
        assert_eq!(program, Path::new("/opt/homebrew/bin/brew"));
        assert_eq!(args, ["upgrade", "--cask", "cozzle"]);
        let (program, args) = winget_command();
        assert_eq!(program, Path::new("winget"));
        assert_eq!(
            args,
            [
                "upgrade",
                "--id",
                "teamBuzzle.Cozzle",
                "--exact",
                "--source",
                "winget",
                "--silent",
                "--disable-interactivity",
                "--accept-package-agreements",
                "--accept-source-agreements"
            ]
        );
        assert_eq!(
            Package::Apt.upgrade_command(),
            "sudo apt update && sudo apt install --only-upgrade cozzle"
        );
        assert_eq!(Package::Rpm.upgrade_command(), "sudo dnf upgrade --refresh cozzle");
        assert_eq!(Package::Apt.owner_query(), ("dpkg-query", "-S"));
        assert_eq!(Package::Rpm.owner_query(), ("rpm", "-qf"));
    }
}
