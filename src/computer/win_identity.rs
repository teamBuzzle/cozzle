//! Who a running program is on Windows, by what the user cannot change: its signature, the package Windows installed it
//! from, or a place among the parts of Windows itself.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, FILETIME, GENERIC_EXECUTE, GENERIC_READ, HANDLE, HWND};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL,
    WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WinVerifyTrust,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, GetFileVersionInfoSizeW, GetFileVersionInfoW, OPEN_EXISTING, VerQueryValueW,
};
use windows::Win32::Storage::Packaging::Appx::{
    GetPackageFamilyName, GetPackageFullName, GetStagedPackageOrigin, PackageOrigin, PackageOrigin_Inbox, PackageOrigin_LineOfBusiness,
    PackageOrigin_Store,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyW, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

use super::rules::{App, Traits, names_a_refused_app, plain_line};
use super::win_desktop::top_windows;

/// An open handle, closed at the end.
struct Owned(HANDLE);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: whoever made this handed the handle over, and nothing else closes it.
        unsafe { CloseHandle(self.0) }.ok();
    }
}

/// An open process. While it is open, Windows gives its number to no other.
struct Process(Owned);

impl Process {
    fn open(pid: i32) -> Option<Self> {
        Self::open_for(pid, PROCESS_QUERY_LIMITED_INFORMATION)
    }

    fn open_for(pid: i32, rights: PROCESS_ACCESS_RIGHTS) -> Option<Self> {
        let pid = u32::try_from(pid).ok().filter(|pid| *pid != 0)?;
        // SAFETY: plain values.
        unsafe { OpenProcess(rights, false, pid) }.ok().map(|handle| Self(Owned(handle)))
    }

    fn started(&self) -> Option<u64> {
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        // SAFETY: an open process and room for the four times.
        unsafe { GetProcessTimes(self.0.0, &raw mut start, &raw mut end, &raw mut kernel, &raw mut user) }.ok()?;
        Some((u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime))
    }

    fn program(&self) -> Option<PathBuf> {
        let mut path = vec![0u16; 32 * 1024];
        let mut length = path.len() as u32;
        // SAFETY: a buffer of the size the call is told.
        unsafe { QueryFullProcessImageNameW(self.0.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &raw mut length) }.ok()?;
        Some(PathBuf::from(String::from_utf16(&path[..length as usize]).ok()?))
    }

    /// The package of the app, such as `Microsoft.WindowsNotepad_8wekyb3d8bbwe`, and whether Windows vouches for where it
    /// came from: a part of Windows, the Store, or the organization that manages this computer. One that a developer put
    /// there is not.
    fn package(&self) -> Option<(String, bool)> {
        let text = |name: &[u16], length: u32| String::from_utf16_lossy(&name[..(length as usize).saturating_sub(1).min(name.len())]);
        let (mut family, mut full) = ([0u16; 256], [0u16; 512]);
        let (mut family_length, mut full_length) = (family.len() as u32, full.len() as u32);
        let mut origin = PackageOrigin(0);
        // SAFETY: an open process and buffers of the sizes the calls are told. A length counts the final zero.
        unsafe {
            if GetPackageFamilyName(self.0.0, &raw mut family_length, Some(PWSTR(family.as_mut_ptr()))) != ERROR_SUCCESS {
                return None;
            }
            let has_full = GetPackageFullName(self.0.0, &raw mut full_length, Some(PWSTR(full.as_mut_ptr()))) == ERROR_SUCCESS;
            let is_known = has_full && GetStagedPackageOrigin(&HSTRING::from(text(&full, full_length)), &raw mut origin) == ERROR_SUCCESS;
            let is_trusted = [PackageOrigin_Inbox, PackageOrigin_Store, PackageOrigin_LineOfBusiness].contains(&origin);
            Some((text(&family, family_length), is_known && is_trusted))
        }
    }
}

pub fn started(pid: i32) -> Option<u64> {
    Process::open(pid)?.started()
}

/// The file of a running program, held open so that nobody changes, moves or replaces it meanwhile.
struct Program {
    path: PathBuf,
    file: Owned,
}

impl Program {
    /// None: it cannot be opened that way, or the process runs from another file than the one that lies there now.
    fn of(pid: i32) -> Option<Self> {
        let program = Self::open(&Process::open(pid)?.program()?)?;
        program.is_run_by(pid).then_some(program)
    }

    fn open(path: &Path) -> Option<Self> {
        let rights = GENERIC_READ.0 | GENERIC_EXECUTE.0;
        // SAFETY: a path that outlives the call.
        let file = unsafe { CreateFileW(&HSTRING::from(path), rights, FILE_SHARE_READ, None, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, None) };
        Some(Self { path: path.to_owned(), file: Owned(file.ok()?) })
    }

    /// Asks the system whether this file is the image that process `pid` runs. A path says only what lies there now.
    fn is_run_by(&self, pid: i32) -> bool {
        /// `ProcessImageFileMapping`: takes a handle of a file and succeeds for the process's own image.
        const IMAGE_FILE_MAPPING: PROCESSINFOCLASS = PROCESSINFOCLASS(30);
        let Some(process) = Process::open_for(pid, PROCESS_QUERY_INFORMATION) else { return false };
        let mut file = self.file.0;
        let size = std::mem::size_of::<HANDLE>() as u32;
        // SAFETY: two open handles; the call reads the second one from the place it is told.
        unsafe { NtQueryInformationProcess(process.0.0, IMAGE_FILE_MAPPING, (&raw mut file).cast(), size, std::ptr::null_mut()) }.is_ok()
    }
}

/// Whether the program has a signature of a publisher that Windows trusts, and is unchanged since.
fn is_signed(program: &Program) -> bool {
    let path = HSTRING::from(program.path.as_path());
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        hFile: program.file.0,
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
    // SAFETY: both structures name their size, and the path and the open file outlive the calls. The second one frees what the first kept.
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

/// The folder of Windows, from Windows: the variable `SystemRoot` can say anything.
fn windows_folder() -> Option<PathBuf> {
    let mut path = [0u16; 512];
    // SAFETY: a buffer of a known size.
    let length = unsafe { GetSystemWindowsDirectoryW(Some(&mut path)) } as usize;
    (0 < length && length < path.len()).then(|| PathBuf::from(String::from_utf16_lossy(&path[..length])))
}

/// The names its maker gave a program, the one it was built with first. The signature covers them.
fn made_names(program: &Path) -> Vec<String> {
    let names = ["OriginalFilename", "InternalName", "ProductName"].into_iter().filter_map(|name| version_text(program, name));
    // The texts of Windows' own programs lie in a file for each language.
    names.map(|name| name.to_lowercase()).map(|name| name.strip_suffix(".mui").unwrap_or(&name).to_owned()).filter(|n| !n.is_empty()).collect()
}

/// A package without its publisher and their hash: `8bitsolutionsllc.bitwarden_h4e7` is "bitwarden".
fn product_of(package: &str) -> &str {
    let name = package.split('_').next().unwrap_or_default();
    name.split_once('.').map_or(name, |(_, product)| product)
}

/// A running app as `rules` judges it.
pub fn identify(pid: i32) -> Option<App> {
    let process = Process::open(pid)?;
    let started = process.started()?;
    let path = process.program()?;
    let file = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    let program = Program::of(pid);
    let made = made_names(&path);
    let package = process.package();
    let (id, is_identified) = match (&package, &program) {
        (_, None) => (file.clone(), false),
        (Some((package, is_trusted)), _) => (package.to_lowercase(), *is_trusted),
        (None, Some(program)) => {
            let is_of_windows = windows_folder().is_some_and(|windows| is_of_windows(&program.path, &windows));
            // A signature without a name in it says who made the program, but not which one it is.
            (made.first().unwrap_or(&file).clone(), is_of_windows || (!made.is_empty() && is_signed(program)))
        }
    };
    let title = version_text(&path, "FileDescription");
    let mut names: Vec<&str> = made.iter().map(String::as_str).chain([file.as_str()]).chain(title.as_deref()).collect();
    names.extend(package.iter().flat_map(|(package, _)| [package.as_str(), product_of(package)]));
    let is_refused = names.into_iter().any(names_a_refused_app);
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let name = plain_line(&title.unwrap_or(stem), 60);
    let low = path.to_string_lossy().to_lowercase();
    let is_browser = browsers().iter().any(|command| command.contains(&low));
    let traits = Traits { is_identified, is_browser, runs_scripts: has_console(pid), is_refused };
    // The same process as at the start of this look.
    (self::started(pid) == Some(started)).then_some(App { pid, started, id, name, traits })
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

    /// A copy under another name, in a folder of the test.
    fn copy_of(program: &str, name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("cozzle-identity-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let copy = folder.join(name);
        std::fs::copy(windows_folder().unwrap().join("System32").join(program), &copy).unwrap();
        copy
    }

    #[test]
    fn a_running_program_is_told_from_a_file_like_it() {
        let me = i32::try_from(std::process::id()).unwrap();
        let own = Program::of(me).expect("its own file");
        assert_eq!(own.path, Process::open(me).unwrap().program().unwrap());
        let other = Program::open(&copy_of("where.exe", "other.exe")).expect("opens");
        assert!(!other.is_run_by(me), "another program");
        assert!(!own.is_run_by(0) && !own.is_run_by(4), "a process that cannot be asked");
        // Nobody changes or moves the file while it is looked at.
        assert!(std::fs::OpenOptions::new().write(true).open(&other.path).is_err());
        assert!(std::fs::rename(&other.path, other.path.with_extension("old")).is_err());
        let path = other.path.clone();
        drop(other);
        std::fs::rename(&path, path.with_extension("old")).expect("free again");
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
    }

    /// The program moves away and another file takes its place.
    #[test]
    fn a_file_put_in_the_place_of_a_running_program_is_refused() {
        let program = copy_of("waitfor.exe", "moved.exe");
        let mut child = std::process::Command::new(&program).args(["/t", "60", "cozzle-never"]).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        let pid = child.id().cast_signed();
        let is_its_own = Program::of(pid).is_some();
        std::fs::rename(&program, program.with_extension("old")).expect("a running program can be moved");
        std::fs::copy(windows_folder().unwrap().join("System32").join("where.exe"), &program).unwrap();
        let planted = Program::open(&program).expect("opens");
        let is_planted_taken = planted.is_run_by(pid);
        child.kill().unwrap();
        child.wait().unwrap();
        drop(planted);
        std::fs::remove_dir_all(program.parent().unwrap()).unwrap();
        assert!(is_its_own && !is_planted_taken);
    }

    #[test]
    fn a_package_is_known_by_its_product_too() {
        assert_eq!(product_of("8bitsolutionsllc.bitwarden_h4e712dmw3xyy"), "bitwarden");
        assert_eq!(product_of("nopublisher_x"), "nopublisher");
        assert!(windows_folder().unwrap().join("System32").is_dir());
    }
}
