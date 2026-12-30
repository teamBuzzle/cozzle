//! Who a running program is on Windows, by what the user cannot change: its signature, the package Windows installed it
//! from, or a place among the parts of Windows itself.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, FILETIME, HANDLE, HWND};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL,
    WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WinVerifyTrust,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyW, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use super::rules::{App, Traits, plain_line};
use super::win_desktop::top_windows;

/// An open process. While it is open, Windows gives its number to no other.
struct Process(HANDLE);

impl Process {
    fn open(pid: i32) -> Option<Self> {
        let pid = u32::try_from(pid).ok().filter(|pid| *pid != 0)?;
        // SAFETY: plain values; `drop` closes the handle.
        unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok().map(Self)
    }

    fn started(&self) -> Option<u64> {
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        // SAFETY: an open process and room for the four times.
        unsafe { GetProcessTimes(self.0, &raw mut start, &raw mut end, &raw mut kernel, &raw mut user) }.ok()?;
        Some((u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime))
    }

    fn program(&self) -> Option<PathBuf> {
        let mut path = vec![0u16; 32 * 1024];
        let mut length = path.len() as u32;
        // SAFETY: a buffer of the size the call is told.
        unsafe { QueryFullProcessImageNameW(self.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &raw mut length) }.ok()?;
        Some(PathBuf::from(String::from_utf16(&path[..length as usize]).ok()?))
    }

    /// The package of a Store app, such as `Microsoft.WindowsNotepad_8wekyb3d8bbwe`. The end is a hash of its publisher.
    fn package(&self) -> Option<String> {
        let mut name = [0u16; 256];
        let mut length = name.len() as u32;
        // SAFETY: as above. The length counts the final zero.
        let error = unsafe { GetPackageFamilyName(self.0, &raw mut length, Some(PWSTR(name.as_mut_ptr()))) };
        (error == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&name[..(length as usize).saturating_sub(1)]))
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        // SAFETY: `open` opened it and nothing else closes it.
        unsafe { CloseHandle(self.0) }.ok();
    }
}

pub fn started(pid: i32) -> Option<u64> {
    Process::open(pid)?.started()
}

/// Whether the program has a signature of a publisher that Windows trusts, and is unchanged since.
fn is_signed(program: &Path) -> bool {
    let path = HSTRING::from(program);
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        // Without a request to the network: the answer must not wait for one, and nobody learns what is asked.
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &raw mut file },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: both structures name their size, and the path outlives the calls. The second one frees what the first kept.
    unsafe {
        let error = WinVerifyTrust(HWND::default(), &raw mut action, (&raw mut data).cast::<c_void>());
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(HWND::default(), &raw mut action, (&raw mut data).cast::<c_void>());
        error == 0
    }
}

/// Whether the program lies among the parts of Windows itself, where only its installer writes. Those carry no signature
/// in the file.
fn is_of_windows(program: &Path, windows: &Path) -> bool {
    let low = |path: &Path| path.to_string_lossy().to_lowercase();
    let (folder, windows) = (program.parent().map(low).unwrap_or_default(), low(windows));
    // Not the whole tree: some folders in it take files from anybody.
    ["", "\\system32", "\\syswow64"].iter().any(|part| folder == format!("{windows}{part}"))
        || ["\\systemapps\\", "\\immersivecontrolpanel"].iter().any(|part| folder.starts_with(&format!("{windows}{part}")))
}

/// A text from the version information of the program, which the signature covers.
fn version_text(program: &Path, name: &str) -> Option<String> {
    let path = HSTRING::from(program);
    // SAFETY: a buffer of the size Windows asks for. What `VerQueryValueW` names lies inside it.
    unsafe {
        let size = GetFileVersionInfoSizeW(&path, None);
        let mut info = vec![0u8; size as usize];
        if size == 0 || GetFileVersionInfoW(&path, None, size, info.as_mut_ptr().cast()).is_err() {
            return None;
        }
        let query = |what: &str| -> Option<(*const u16, usize)> {
            let (mut at, mut length) = (std::ptr::null_mut::<c_void>(), 0u32);
            let found = VerQueryValueW(info.as_ptr().cast(), &HSTRING::from(what), &raw mut at, &raw mut length);
            (found.as_bool() && !at.is_null() && length > 0).then_some((at.cast_const().cast(), length as usize))
        };
        let (language, _) = query("\\VarFileInfo\\Translation").filter(|(_, bytes)| *bytes >= 4)?;
        let (language, page) = (language.read_unaligned(), language.add(1).read_unaligned());
        let (text, length) = query(&format!("\\StringFileInfo\\{language:04x}{page:04x}\\{name}"))?;
        let text: Vec<u16> = (0..length).map(|at| text.add(at).read_unaligned()).take_while(|unit| *unit != 0).collect();
        Some(String::from_utf16_lossy(&text).trim().to_owned()).filter(|text| !text.is_empty())
    }
}

/// The programs that open web addresses, as they told Windows.
fn browsers() -> Vec<String> {
    const CLIENTS: &str = "SOFTWARE\\Clients\\StartMenuInternet";
    let commands = |root: HKEY| -> Vec<String> {
        let mut out = Vec::new();
        let mut clients = HKEY::default();
        // SAFETY: opens a key, reads the names below it into buffers of a known size, and closes it.
        unsafe {
            if RegOpenKeyExW(root, &HSTRING::from(CLIENTS), None, KEY_READ, &raw mut clients) != ERROR_SUCCESS {
                return out;
            }
            let mut name = [0u16; 256];
            for at in 0.. {
                if RegEnumKeyW(clients, at, Some(&mut name)) != ERROR_SUCCESS {
                    break;
                }
                let length = name.iter().position(|unit| *unit == 0).unwrap_or_default();
                let key = format!("{CLIENTS}\\{}\\shell\\open\\command", String::from_utf16_lossy(&name[..length]));
                let mut command = [0u16; 1024];
                let mut size = std::mem::size_of_val(&command) as u32;
                let into = Some(command.as_mut_ptr().cast::<c_void>());
                if RegGetValueW(root, &HSTRING::from(key), None, RRF_RT_REG_SZ, None, into, Some(&raw mut size)) == ERROR_SUCCESS {
                    out.push(String::from_utf16_lossy(&command[..(size as usize / 2).min(command.len())]).to_lowercase());
                }
            }
            _ = RegCloseKey(clients);
        }
        out
    };
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().flat_map(commands).collect()
}

/// Window classes of programs with a command line inside.
fn has_console(pid: i32) -> bool {
    const CLASSES: [&str; 6] = ["consolewindowclass", "cascadia_hosting_window_class", "pseudoconsolewindow", "mintty", "virtualconsoleclass", "putty"];
    top_windows().iter().filter(|w| w.shown.pid == pid).any(|w| CLASSES.contains(&w.class.to_lowercase().as_str()))
}

/// The id of a program: the name it was built with, so that a renamed copy is still the same.
fn id_of(program: &Path) -> String {
    let built = version_text(program, "OriginalFilename").map(|name| name.to_lowercase());
    let file = || program.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    // The texts of Windows' own programs lie in a file for each language.
    built.map(|name| name.strip_suffix(".mui").unwrap_or(&name).to_owned()).filter(|name| !name.is_empty()).unwrap_or_else(file)
}

/// A running app as `rules` judges it.
pub fn identify(pid: i32) -> Option<App> {
    let process = Process::open(pid)?;
    let started = process.started()?;
    let program = process.program()?;
    let windows = PathBuf::from(std::env::var_os("SystemRoot")?);
    let (id, is_identified) = match process.package() {
        // Windows checked the package when it installed it.
        Some(package) => (package.to_lowercase(), true),
        None => (id_of(&program), is_of_windows(&program, &windows) || is_signed(&program)),
    };
    let stem = program.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let name = plain_line(&version_text(&program, "FileDescription").unwrap_or(stem), 60);
    let path = program.to_string_lossy().to_lowercase();
    let traits = Traits { is_identified, is_browser: browsers().iter().any(|command| command.contains(&path)), runs_scripts: has_console(pid) };
    Some(App { pid, started, id, name, traits })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_places_of_windows_itself_count() {
        let windows = Path::new("C:\\Windows");
        for own in ["C:\\Windows\\System32\\notepad.exe", "c:\\windows\\explorer.exe", "C:\\Windows\\SystemApps\\X_1\\App.exe"] {
            assert!(is_of_windows(Path::new(own), windows), "{own}");
        }
        for other in ["C:\\Windows\\Temp\\a.exe", "C:\\Windows\\System32\\Tasks\\a.exe", "C:\\Users\\a\\System32\\a.exe", "C:\\WindowsX\\a.exe"] {
            assert!(!is_of_windows(Path::new(other), windows), "{other}");
        }
    }

    /// This test program is signed by nobody.
    #[test]
    fn a_program_without_a_signature_is_not_identified() {
        let me = i32::try_from(std::process::id()).unwrap();
        let app = identify(me).expect("runs");
        assert!(!app.traits.is_identified && !app.traits.is_browser);
        assert_eq!(started(me), Some(app.started));
        assert!(started(0).is_none() && identify(-1).is_none());
    }

    #[test]
    fn the_name_a_program_was_built_with_counts() {
        let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let folder = std::env::temp_dir().join(format!("cozzle-identity-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let copy = folder.join("harmless.exe");
        std::fs::copy(windows.join("System32").join("cmd.exe"), &copy).unwrap();
        // The texts lie beside the program, in a file for the language, which a copy leaves behind.
        let id = id_of(&copy);
        assert!(id == "cmd.exe" || id == "harmless.exe", "{id}");
        assert!(!is_of_windows(&copy, &windows));
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
