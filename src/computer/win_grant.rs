//! Where the choice in the settings is kept on Windows, which has no permission of its own for this.
//!
//! "On, ask every time" is a file of the user. A program can write it too, and gains nothing: each app still asks.
//! "On, without asking" is a key in the part of the registry that only an administrator writes to. The user may delete
//! that one key, and nobody without an administrator can bring it back.

use std::ffi::c_void;
use std::path::PathBuf;

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_INFORMATION_CLASS, TOKEN_QUERY, TOKEN_USER, TokenElevation, TokenUser};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_QUERY_VALUE, KEY_WOW64_64KEY, RRF_RT_REG_DWORD, RegCloseKey, RegDeleteKeyExW, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SW_HIDE};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use super::Mode;

const ROOT: &str = "SOFTWARE\\cozzle\\ComputerUse";
/// How long the tool of the administrator may take once they confirmed it.
const TOOL: u32 = 60_000;

fn ask_file() -> Option<PathBuf> {
    Some(crate::settings::config_dir()?.join("computer-use-ask"))
}

/// Whether the user turned this mode on.
pub fn has(mode: Mode) -> bool {
    match mode {
        Mode::Off => false,
        Mode::Ask => ask_file().is_some_and(|file| std::fs::symlink_metadata(file).is_ok_and(|meta| meta.is_file())),
        // Where nobody is asked before a program becomes an administrator, the key proves nothing.
        Mode::Bypass => asks_for_administrator() && user().is_some_and(|user| is_there(&key_of(&user))),
    }
}

/// `mode` as the user just chose it. For "without asking" Windows asks for an administrator, which can take long.
pub fn give(mode: Mode) -> Result<(), String> {
    match mode {
        Mode::Off => Ok(()),
        Mode::Ask => {
            let file = ask_file().ok_or("no home folder")?;
            file.parent().map(std::fs::create_dir_all).transpose().map_err(|e| e.to_string())?;
            std::fs::write(file, "").map_err(|e| e.to_string())
        }
        Mode::Bypass => {
            if !asks_for_administrator() {
                return Err("Windows does not ask here before a program becomes an administrator, so nobody could confirm it".into());
            }
            // An older one may not be the user's to delete.
            take(mode);
            let user = user().ok_or("Windows did not say who the user is")?;
            run_as_administrator(&format!("-NoProfile -NonInteractive -WindowStyle Hidden -Command \"{}\"", script(&user)));
            if has(mode) { Ok(()) } else { Err("no administrator confirmed it".into()) }
        }
    }
}

/// Takes `mode` away. Needs nobody. Whether it worked says `has`.
pub fn take(mode: Mode) {
    match mode {
        Mode::Off => {}
        Mode::Ask => drop(ask_file().map(std::fs::remove_file)),
        Mode::Bypass => {
            if let Some(user) = user() {
                // SAFETY: a name that outlives the call.
                _ = unsafe { RegDeleteKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(key_of(&user)), KEY_WOW64_64KEY.0, None) };
            }
        }
    }
}

fn key_of(user: &str) -> String {
    format!("{ROOT}\\{user}")
}

fn is_there(key: &str) -> bool {
    let mut open = HKEY::default();
    // SAFETY: a name that outlives the call and room for the key, which is closed here.
    unsafe {
        let found = RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), None, KEY_QUERY_VALUE | KEY_WOW64_64KEY, &raw mut open) == ERROR_SUCCESS;
        if found {
            _ = RegCloseKey(open);
        }
        found
    }
}

/// What the administrator runs: makes the key of `user`, which everybody may read and the user may delete, and nothing
/// else. It names every type in full and calls no cmdlet, so it loads no module: the user's variables say where those lie.
// ponytail: variables of the user can still make .NET load a profiler into it, as into every .NET program that the user lets
// run as an administrator. A signed program of our own in a folder of the administrator would end that.
fn script(user: &str) -> String {
    /// Owner and full rights: the administrators. Others only read. Nothing comes from the key above.
    const CLOSED: &str = "O:BAG:BAD:P(A;;KA;;;BA)(A;;KA;;;SY)(A;;KR;;;BU)";
    let make = |key: &str, more: &str| {
        format!("$s=[Security.AccessControl.RegistrySecurity]::new();$s.SetSecurityDescriptorSddlForm('{CLOSED}{more}');[void][Microsoft.Win32.Registry]::LocalMachine.CreateSubKey('{key}','ReadWriteSubTree',$s);")
    };
    // 0x30019: read and delete.
    make("SOFTWARE\\cozzle", "") + &make(ROOT, "") + &make(&key_of(user), &format!("(A;;0x30019;;;{user})"))
}

/// Runs the system's PowerShell after an administrator confirmed it, and waits for its end.
fn run_as_administrator(arguments: &str) {
    let mut folder = [0u16; 512];
    // SAFETY: a buffer of a known size.
    let length = unsafe { GetSystemDirectoryW(Some(&mut folder)) } as usize;
    if length == 0 || length >= folder.len() {
        return;
    }
    let folder = String::from_utf16_lossy(&folder[..length]);
    let (program, folder, arguments) = (HSTRING::from(format!("{folder}\\WindowsPowerShell\\v1.0\\powershell.exe")), HSTRING::from(folder), HSTRING::from(arguments));
    // SAFETY: the structure says its size and its texts outlive the call. The process it hands over is closed here.
    unsafe {
        let is_ready = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let mut what = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
            // The settings of cozzle, where the user just pressed. Otherwise the question waits in the task bar.
            hwnd: GetForegroundWindow(),
            lpVerb: w!("runas"),
            lpFile: PCWSTR(program.as_ptr()),
            lpParameters: PCWSTR(arguments.as_ptr()),
            lpDirectory: PCWSTR(folder.as_ptr()),
            nShow: SW_HIDE.0,
            ..Default::default()
        };
        if ShellExecuteExW(&raw mut what).is_ok() && !what.hProcess.is_invalid() {
            _ = WaitForSingleObject(what.hProcess, TOOL) == WAIT_OBJECT_0;
            CloseHandle(what.hProcess).ok();
        }
        if is_ready {
            CoUninitialize();
        }
    }
}

/// Whether a program of the user needs somebody's yes to become an administrator.
fn asks_for_administrator() -> bool {
    let says = |name: &str| -> Option<u32> {
        const KEY: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Policies\\System");
        let (mut value, mut size) = (0u32, std::mem::size_of::<u32>() as u32);
        // SAFETY: room for one number, of the size the call is told.
        let got = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, KEY, &HSTRING::from(name), RRF_RT_REG_DWORD, None, Some((&raw mut value).cast()), Some(&raw mut size)) };
        (got == ERROR_SUCCESS).then_some(value)
    };
    is_asked(says("EnableLUA"), says("ConsentPromptBehaviorAdmin"), is_elevated())
}

/// 0 for administrators means without a question. Not set, Windows asks.
fn is_asked(uac: Option<u32>, for_administrators: Option<u32>, is_elevated: bool) -> bool {
    uac == Some(1) && for_administrators != Some(0) && !is_elevated
}

/// What Windows says about the user this process runs as. The numbers keep the answer aligned.
fn about_token(what: TOKEN_INFORMATION_CLASS) -> Option<Vec<u64>> {
    let mut token = HANDLE::default();
    let (mut answer, mut length) = (vec![0u64; 64], 0u32);
    // SAFETY: a handle that is closed here, and a buffer of the size the call is told.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).ok()?;
        let size = std::mem::size_of_val(answer.as_slice()) as u32;
        let got = GetTokenInformation(token, what, Some(answer.as_mut_ptr().cast::<c_void>()), size, &raw mut length);
        CloseHandle(token).ok();
        got.ok().map(|()| answer)
    }
}

/// Unknown counts as yes.
fn is_elevated() -> bool {
    // SAFETY: Windows filled the buffer with this structure, and it is aligned for it.
    about_token(TokenElevation).is_none_or(|answer| unsafe { (*answer.as_ptr().cast::<TOKEN_ELEVATION>()).TokenIsElevated != 0 })
}

/// The user's number, such as `S-1-5-21-1-2-3-1001`.
fn user() -> Option<String> {
    let answer = about_token(TokenUser)?;
    let mut text = PWSTR::null();
    // SAFETY: Windows filled the buffer with this structure, whose number lies behind it in the same buffer. The text is
    // freed here.
    let user = unsafe {
        ConvertSidToStringSidW((*answer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &raw mut text).ok()?;
        let user = text.to_string().ok();
        LocalFree(Some(HLOCAL(text.0.cast())));
        user?
    };
    // It becomes a part of a command.
    let is_plain = user.starts_with("S-1-") && user[4..].bytes().all(|b| b.is_ascii_digit() || b == b'-');
    is_plain.then_some(user)
}

#[cfg(test)]
mod tests {
    use windows::Win32::Security::{
        CreateRestrictedToken, CreateWellKnownSid, DISABLE_MAX_PRIVILEGE, ImpersonateLoggedOnUser, PSID, RevertToSelf, SID_AND_ATTRIBUTES,
        TOKEN_ACCESS_MASK, WinBuiltinAdministratorsSid,
    };
    use windows::Win32::System::Registry::{KEY_ALL_ACCESS, REG_OPTION_VOLATILE, RegCreateKeyExW};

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
    fn without_a_question_of_windows_nobody_can_turn_it_on() {
        assert!(is_asked(Some(1), Some(5), false) && is_asked(Some(1), None, false));
        for (uac, administrators, elevated) in [(Some(0), Some(5), false), (None, Some(5), false), (Some(1), Some(0), false), (Some(1), Some(5), true)] {
            assert!(!is_asked(uac, administrators, elevated));
        }
        // Runs nothing where Windows would not ask, as on a runner. Elsewhere it would ask the person.
        if !asks_for_administrator() {
            assert!(give(Mode::Bypass).is_err() && !has(Mode::Bypass));
        }
    }

    #[test]
    fn the_command_holds_nothing_but_the_users_number() {
        let user = user().expect("everybody has one");
        let script = script(&user);
        assert!(!script.contains('"') && !script.contains('`') && script.contains(&key_of(&user)), "{script}");
        assert_eq!(script.matches("CreateSubKey").count(), 3);
    }

    /// Does `f` as the same user without the rights of an administrator.
    fn as_plain_user<R>(f: impl FnOnce() -> R) -> R {
        // SAFETY: the number and the tokens live through the calls. Only this thread acts as somebody else, until the end.
        unsafe {
            let (mut own, mut plain) = (HANDLE::default(), HANDLE::default());
            OpenProcessToken(GetCurrentProcess(), TOKEN_ACCESS_MASK(0x000f_01ff), &raw mut own).unwrap();
            let (mut number, mut size) = ([0u64; 9], 72u32);
            let administrators = PSID(number.as_mut_ptr().cast());
            CreateWellKnownSid(WinBuiltinAdministratorsSid, None, Some(administrators), &raw mut size).unwrap();
            let deny = [SID_AND_ATTRIBUTES { Sid: administrators, Attributes: 0 }];
            CreateRestrictedToken(own, DISABLE_MAX_PRIVILEGE, Some(&deny), None, None, &raw mut plain).unwrap();
            ImpersonateLoggedOnUser(plain).unwrap();
            let result = f();
            RevertToSelf().unwrap();
            CloseHandle(plain).unwrap();
            CloseHandle(own).unwrap();
            result
        }
    }

    /// Whether a key can be made.
    fn makes(key: &str) -> bool {
        let mut made = HKEY::default();
        // SAFETY: a name that outlives the call and room for the key, which is closed here.
        unsafe {
            let done = RegCreateKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(key), None, None, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, None, &raw mut made, None);
            if done == ERROR_SUCCESS {
                _ = RegCloseKey(made);
            }
            done == ERROR_SUCCESS
        }
    }

    /// With the real key. The runner of CI is an administrator already, so nobody is asked.
    #[test]
    #[ignore = "makes a key of the administrator; computer-windows.yml runs it"]
    fn what_the_administrator_gave_ends_for_good_when_the_user_takes_it() {
        assert!(std::env::var_os("CI").is_some() && is_elevated(), "only on a runner");
        let key = key_of(&user().unwrap());
        assert!(!is_there(&key));
        let done = std::process::Command::new("powershell.exe").args(["-NoProfile", "-NonInteractive", "-Command", &script(&user().unwrap())]).status();
        assert!(done.unwrap().success() && is_there(&key));
        as_plain_user(|| {
            assert!(is_there(&key), "the user sees it");
            assert!(!makes(&format!("{key}\\more")) && !makes(&key), "changes it");
            assert!(!makes(&format!("{ROOT}\\S-1-5-21-0")), "makes another");
            take(Mode::Bypass);
            assert!(!is_there(&key), "a stop needs nobody");
            assert!(!makes(&key) && !is_there(&key), "makes it again");
        });
    }
}
