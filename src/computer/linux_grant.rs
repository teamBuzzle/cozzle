//! Where the choice in the settings is kept on Linux, which has no permission of its own for this.
//!
//! "On, ask every time" is a file of the user. A program can write it too, and gains nothing: each app still asks.
//! "On, without asking" is an empty folder that belongs to the administrator, inside a folder of the user. Only an
//! administrator can make it. The user can delete it, and nobody without an administrator can bring it back: Linux lets
//! no one move a folder of another owner somewhere else, and any second entry beside it voids it.

use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::Mode;

const ROOT: &str = "/var/lib/cozzle-computer-use";
const GRANT: &str = "allowed";
/// Run by the administrator, with `ROOT` and the user's number. The names of the programs are looked up on the path
/// that `pkexec` sets.
const MAKE: &str = r#"set -eu; umask 022; mkdir -p "$1"; install -d -o "$2" -m 700 "$1/$2"; mkdir "$1/$2/allowed""#;

fn me() -> u32 {
    // SAFETY: takes nothing and cannot fail.
    unsafe { libc::geteuid() }
}

/// cozzle's settings folder, for the helper, which knows no home.
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

pub fn use_folder(folder: PathBuf) {
    FOLDER.set(folder).ok();
}

fn ask_file() -> Option<PathBuf> {
    Some(FOLDER.get().cloned().or_else(crate::settings::config_dir)?.join("computer-use-ask"))
}

/// Whether the user turned this mode on.
pub fn has(mode: Mode) -> bool {
    match mode {
        Mode::Off => false,
        Mode::Ask => ask_file().is_some_and(|file| std::fs::symlink_metadata(file).is_ok_and(|meta| meta.is_file() && meta.uid() == me())),
        Mode::Bypass => is_granted(Path::new(ROOT), me()),
    }
}

/// `mode` as the user just chose it. For "without asking" the system asks for an administrator, which can take long.
pub fn give(mode: Mode) -> Result<(), String> {
    match mode {
        Mode::Off => Ok(()),
        Mode::Ask => {
            let file = ask_file().ok_or("no home folder")?;
            file.parent().map(std::fs::create_dir_all).transpose().map_err(|e| e.to_string())?;
            std::fs::OpenOptions::new().write(true).create(true).truncate(false).mode(0o600).open(file).map(drop).map_err(|e| e.to_string())
        }
        Mode::Bypass => {
            // What is there does not count, or there would be nothing to give.
            take_from(&Path::new(ROOT).join(me().to_string()));
            let pkexec = pkexec().ok_or("this system has no pkexec to ask for an administrator")?;
            let made = crate::background::command(pkexec)
                .args(["--disable-internal-agent", "/bin/sh", "-c", MAKE, "sh", ROOT, &me().to_string()])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .status();
            match made {
                Ok(status) if status.success() && has(Mode::Bypass) => Ok(()),
                _ => Err("no administrator confirmed it".into()),
            }
        }
    }
}

/// Takes `mode` away. Needs nobody. Whether it worked says `has`.
pub fn take(mode: Mode) {
    match mode {
        Mode::Off => {}
        Mode::Ask => drop(ask_file().map(std::fs::remove_file)),
        Mode::Bypass => take_from(&Path::new(ROOT).join(me().to_string())),
    }
}

/// Deletes every folder in it, whatever its name: a renamed one could be put back.
fn take_from(own: &Path) {
    for entry in std::fs::read_dir(own).into_iter().flatten().flatten() {
        std::fs::remove_dir(entry.path()).ok();
    }
}

/// The system's program that asks for an administrator, where only the system can have put it.
fn pkexec() -> Option<&'static str> {
    ["/usr/bin/pkexec", "/run/wrappers/bin/pkexec"].into_iter().find(|path| {
        std::fs::metadata(path).is_ok_and(|meta| meta.uid() == 0 && meta.mode() & 0o4000 != 0 && meta.mode() & 0o022 == 0)
    })
}

/// Whether nobody but `owner` can write to a folder or file. A link counts as writable.
pub fn is_only_of(path: &Path, owner: u32) -> bool {
    let is_so = |meta: std::fs::Metadata| meta.uid() == owner && !meta.file_type().is_symlink() && meta.mode() & 0o022 == 0;
    std::fs::symlink_metadata(path).is_ok_and(is_so)
}

/// `is_only_of` the administrator for a path and every folder above it.
pub fn is_only_of_the_system(path: &Path) -> bool {
    path.is_absolute() && path.ancestors().all(|part| is_only_of(part, 0))
}

fn is_granted(root: &Path, user: u32) -> bool {
    let own = root.join(user.to_string());
    let Ok(entries) = std::fs::read_dir(&own) else { return false };
    let names: Vec<_> = entries.map(|entry| entry.map(|e| e.file_name()).ok()).collect();
    let grant = own.join(GRANT);
    is_only_of_the_system(root)
        && is_only_of(&own, user)
        && names == [Some(GRANT.into())]
        && is_only_of(&grant, 0)
        && std::fs::read_dir(&grant).is_ok_and(|mut inside| inside.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mode_that_asks_is_a_file_of_the_user() {
        assert!(!has(Mode::Ask) && !has(Mode::Off));
        give(Mode::Ask).unwrap();
        give(Mode::Ask).expect("again changes nothing");
        assert!(has(Mode::Ask) && !has(Mode::Off));
        take(Mode::Ask);
        assert!(!has(Mode::Ask));
    }

    #[test]
    fn what_the_user_can_write_is_not_the_systems() {
        assert!(is_only_of_the_system(Path::new("/usr/bin")) && !is_only_of_the_system(Path::new("usr/bin")));
        for path in [std::env::temp_dir(), std::env::current_exe().unwrap(), "/proc/self/exe".into(), "/no/such/file".into()] {
            assert!(!is_only_of_the_system(&path), "{}", path.display());
        }
    }

    /// The user's own folders in place of the administrator's.
    #[test]
    fn a_program_of_the_user_cannot_give_itself_the_mode() {
        let root = std::env::temp_dir().join(format!("cozzle-grant-{}", std::process::id()));
        std::fs::create_dir_all(root.join(me().to_string()).join(GRANT)).unwrap();
        assert!(!is_granted(&root, me()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// With the real folder and `sudo` in place of `pkexec`, on a runner of CI only: it needs no password there.
    #[test]
    #[ignore = "makes a folder of the administrator; computer-linux.yml runs it"]
    fn what_the_administrator_gave_ends_for_good_when_the_user_takes_it() {
        assert!(std::env::var_os("CI").is_some() && me() != 0, "only on a runner, as a plain user");
        let make = || {
            let sudo = ["-n", "/bin/sh", "-c", MAKE, "sh", ROOT, &me().to_string()].map(str::to_owned);
            std::process::Command::new("sudo").args(sudo).status().unwrap().success()
        };
        assert!(!has(Mode::Bypass));
        assert!(make() && has(Mode::Bypass));
        let own = Path::new(ROOT).join(me().to_string());
        // Put aside and back: beside another one it does not count, and it cannot leave the folder.
        std::fs::rename(own.join(GRANT), own.join("aside")).unwrap();
        assert!(!has(Mode::Bypass));
        let elsewhere = own.join("sub");
        std::fs::create_dir(&elsewhere).unwrap();
        assert!(std::fs::rename(own.join("aside"), elsewhere.join("aside")).is_err(), "moved out of its folder");
        std::fs::remove_dir(&elsewhere).unwrap();
        assert!(make() && !has(Mode::Bypass), "one aside voids it");
        take(Mode::Bypass);
        assert!(!has(Mode::Bypass) && std::fs::read_dir(&own).unwrap().next().is_none());
        std::fs::create_dir(own.join(GRANT)).unwrap();
        assert!(!has(Mode::Bypass), "made by the user");
        take(Mode::Bypass);
    }
}
