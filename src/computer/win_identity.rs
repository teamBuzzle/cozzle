//! Who a running program is on Windows, by what the user cannot change: its signature, the package Windows installed it
//! from, or a place among the parts of Windows itself.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use windows::Wdk::System::Threading::{NtQueryInformationProcess, PROCESSINFOCLASS};
use windows::Win32::Foundation::{CloseHandle, ERROR_SUCCESS, FILETIME, GENERIC_EXECUTE, GENERIC_READ, HANDLE, HWND, UNICODE_STRING};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL,
    WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WinVerifyTrust,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_NAME_NORMALIZED, FILE_NAME_OPENED, FILE_SHARE_READ, GETFINALPATHNAMEBYHANDLE_FLAGS,
    GetFileVersionInfoSizeW, GetFileVersionInfoW, GetFinalPathNameByHandleW, OPEN_EXISTING, VOLUME_NAME_NT, VerQueryValueW,
};
use windows::Win32::Storage::Packaging::Appx::{
    GetPackageFamilyName, GetPackageFullName, GetStagedPackageOrigin, PackageOrigin, PackageOrigin_Inbox, PackageOrigin_LineOfBusiness,
    PackageOrigin_Store,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPMODULE,
    TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::ProcessStatus::K32GetMappedFileNameW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyW, RegGetValueW, RegOpenKeyExW,
};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_ACCESS_RIGHTS, PROCESS_NAME_WIN32, PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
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
        // SAFETY: an open process and room for the four times. The end is zero for as long as it runs: a process that ended
        // stays known while anybody holds it open.
        unsafe { GetProcessTimes(self.0.0, &raw mut start, &raw mut end, &raw mut kernel, &raw mut user) }.ok()?;
        let has_ended = end.dwHighDateTime != 0 || end.dwLowDateTime != 0;
        (!has_ended).then_some((u64::from(start.dwHighDateTime) << 32) | u64::from(start.dwLowDateTime))
    }

    fn program(&self) -> Option<PathBuf> {
        let mut path = vec![0u16; 32 * 1024];
        let mut length = path.len() as u32;
        // SAFETY: a buffer of the size the call is told.
        unsafe { QueryFullProcessImageNameW(self.0.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &raw mut length) }.ok()?;
        Some(PathBuf::from(String::from_utf16(&path[..length as usize]).ok()?))
    }

    /// The package of the app, such as `Microsoft.WindowsNotepad_8wekyb3d8bbwe`, and where Windows had it from.
    fn package(&self) -> Option<(String, PackageOrigin)> {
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
            // An error leaves `PackageOrigin_Unknown`.
            if has_full && GetStagedPackageOrigin(&HSTRING::from(text(&full, full_length)), &raw mut origin) != ERROR_SUCCESS {
                origin = PackageOrigin(0);
            }
            Some((text(&family, family_length), origin))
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

    /// Whether process `pid` runs this very file. The path of a process says only from where it was started: its file can
    /// have moved since, and another one taken its place. The system knows the present name of the file whose code it
    /// runs, and this one keeps its name for as long as it is held open.
    fn is_run_by(&self, pid: i32) -> bool {
        let Some(image) = image_of(pid) else { return false };
        [FILE_NAME_NORMALIZED, FILE_NAME_OPENED].into_iter().any(|kind| self.name(kind).is_some_and(|own| own.eq_ignore_ascii_case(&image)))
    }

    /// Its name as the system has it, such as `\\Device\\HarddiskVolume3\\Windows\\notepad.exe`.
    fn name(&self, kind: GETFINALPATHNAMEBYHANDLE_FLAGS) -> Option<String> {
        let mut name = vec![0u16; 32 * 1024];
        // SAFETY: an open file and a buffer of a known size.
        let length = unsafe { GetFinalPathNameByHandleW(self.file.0, &mut name, GETFINALPATHNAMEBYHANDLE_FLAGS(VOLUME_NAME_NT.0 | kind.0)) } as usize;
        (0 < length && length < name.len()).then(|| String::from_utf16_lossy(&name[..length]))
    }
}

/// The present name of the file whose code process `pid` runs, as `Program::name` gives it.
fn image_of(pid: i32) -> Option<String> {
    let process = Process::open_for(pid, PROCESS_QUERY_INFORMATION | PROCESS_VM_READ)?;
    let mut module = MODULEENTRY32W { dwSize: std::mem::size_of::<MODULEENTRY32W>() as u32, ..Default::default() };
    let mut name = vec![0u16; 32 * 1024];
    // SAFETY: the entry says its size, `Owned` closes the snapshot, and the name has a buffer of a known size. The address
    // is only looked up in the other process.
    unsafe {
        // A process that loads code meanwhile makes it fail, so a few times.
        let look = || CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid.cast_unsigned()).ok();
        let modules = Owned((0..10).find_map(|_| look())?);
        // The first one is the program itself.
        Module32FirstW(modules.0, &raw mut module).ok()?;
        let length = K32GetMappedFileNameW(process.0.0, module.modBaseAddr.cast_const().cast(), &mut name) as usize;
        (length > 0).then(|| String::from_utf16_lossy(&name[..length]))
    }
}

/// Names the publisher that signed the program, by the start of the hash of their certificate. None: nobody Windows
/// trusts signed it, or it changed since.
fn signer(program: &Program) -> Option<[u8; 10]> {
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
        let signer = (error == 0).then(|| certificate(data.hWVTStateData)).flatten();
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(HWND::default(), &raw mut action, (&raw mut data).cast::<c_void>());
        signer
    }
}

/// The start of the hash of the certificate that signed, from an open check.
///
/// # Safety
/// `state` is what `WinVerifyTrust` left in its data, not closed yet.
unsafe fn certificate(state: HANDLE) -> Option<[u8; 10]> {
    use sha2::Digest as _;
    // SAFETY: each of these lies in the state, which the caller keeps. The first certificate of a chain is the signer's own.
    let hash = unsafe {
        let provider = WTHelperProvDataFromStateData(state);
        let signer = (!provider.is_null()).then(|| WTHelperGetProvSignerFromChain(provider, 0, false, 0)).filter(|s| !s.is_null())?;
        let chain = ((*signer).csCertChain > 0 && !(*signer).pasCertChain.is_null()).then_some((*signer).pasCertChain)?;
        let own = (!(*chain).pCert.is_null()).then_some((*chain).pCert)?;
        sha2::Sha256::digest(std::slice::from_raw_parts((*own).pbCertEncoded, (*own).cbCertEncoded as usize))
    };
    hash[..10].try_into().ok()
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

/// What a process was started with. The system tells it for every process of the user.
fn command_line(pid: i32) -> Option<String> {
    /// `ProcessCommandLineInformation`: a `UNICODE_STRING` with its text behind it.
    const COMMAND_LINE: PROCESSINFOCLASS = PROCESSINFOCLASS(60);
    let process = Process::open(pid)?;
    // Numbers, so that it is aligned. As long as Windows lets a command be.
    let mut answer = vec![0u64; 9 * 1024];
    let size = std::mem::size_of_val(answer.as_slice()) as u32;
    // SAFETY: a buffer of the size the call is told. The text lies inside it, as long as the structure in front says.
    unsafe {
        NtQueryInformationProcess(process.0.0, COMMAND_LINE, answer.as_mut_ptr().cast(), size, std::ptr::null_mut()).ok().ok()?;
        let text = &*answer.as_ptr().cast::<UNICODE_STRING>();
        if text.Buffer.is_null() {
            return None;
        }
        Some(String::from_utf16_lossy(std::slice::from_raw_parts(text.Buffer.0, usize::from(text.Length) / 2)))
    }
}

/// Whether the process is a terminal without a window of its own, which an app starts to show one itself. The console that
/// Windows gives any other program without a window is the same program, started another way.
fn is_pseudo_console(pid: i32, name: &str) -> bool {
    ["conhost.exe", "openconsole.exe"].contains(&name) && command_line(pid).is_none_or(|line| line.contains("--headless"))
}

/// Every process, by its program's name without `.exe`. The console that a program brings along says nothing here: many
/// apps run a tool with one that nobody sees.
pub fn processes() -> Vec<super::rules::Process> {
    let mut out = Vec::new();
    let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: the entry says its size, and `Owned` closes the snapshot.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).map(Owned) else { return Vec::new() };
        let mut more = Process32FirstW(snapshot.0, &raw mut entry);
        while more.is_ok() {
            let length = entry.szExeFile.iter().position(|unit| *unit == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..length]).to_lowercase();
            let pid = entry.th32ProcessID.cast_signed();
            out.push((started(pid), super::rules::Process {
                pid,
                parent: entry.th32ParentProcessID.cast_signed(),
                responsible: pid,
                terminal: u32::from(is_pseudo_console(pid, &name)),
                age: None,
                name: Some(name.strip_suffix(".exe").unwrap_or(&name).to_owned()),
            }));
            more = Process32NextW(snapshot.0, &raw mut entry);
        }
    }
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let read = |(start, mut process): (Option<u64>, super::rules::Process)| {
        /// Tenths of a microsecond from 1601, where Windows starts to count, to 1970.
        const TO_1970: u64 = 116_444_736_000_000_000;
        let since = start.and_then(|start| start.checked_sub(TO_1970)).map(|ticks| Duration::from_micros(ticks / 10));
        process.age = since.and_then(|since| now.checked_sub(since));
        process
    };
    // Windows keeps the number of a parent that ended, which another process may have by now. That one then counts as the
    // parent: the clock that would tell can be set back, and an app refused by mistake works again after its restart.
    out.into_iter().map(read).collect()
}

/// Window classes of programs with a command line inside.
fn has_console(pid: i32) -> bool {
    const CLASSES: [&str; 6] = ["consolewindowclass", "cascadia_hosting_window_class", "pseudoconsolewindow", "mintty", "virtualconsoleclass", "putty"];
    top_windows().iter().filter(|w| w.shown.pid == pid).any(|w| CLASSES.contains(&w.class.to_lowercase().as_str()))
}

/// The folder of Windows, from Windows: the variable `SystemRoot` can say anything.
pub fn windows_folder() -> Option<PathBuf> {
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

/// What to call a program to the person. Says nothing about who it is.
pub fn name_of(pid: i32) -> String {
    let path = Process::open(pid).and_then(|process| process.program());
    let name = path.and_then(|path| version_text(&path, "FileDescription").or_else(|| Some(path.file_stem()?.to_string_lossy().into_owned())));
    plain_line(&name.unwrap_or_else(|| "Windows".into()), 40)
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
    // Vouched for: a part of Windows. Nothing here says whether another app fills in passwords (`Traits::fills_passwords`),
    // also not of one from the Store, so the person is asked about it at least once.
    let mut team = [0; 10];
    let (id, is_identified, is_vouched) = match (&package, &program) {
        (_, None) => (file.clone(), false, false),
        // A package names its publisher itself. The organization that manages this computer can bring one too, a developer
        // cannot.
        (Some((package, origin)), _) => {
            let is_identified = [PackageOrigin_Inbox, PackageOrigin_Store, PackageOrigin_LineOfBusiness].contains(origin);
            (package.to_lowercase(), is_identified, *origin == PackageOrigin_Inbox)
        }
        (None, Some(program)) => {
            let is_of_windows = windows_folder().is_some_and(|windows| is_of_windows(&program.path, &windows));
            // A signature without a name in it says who made the program, but not which one it is.
            let signer = signer(program);
            team = signer.unwrap_or_default();
            (made.first().unwrap_or(&file).clone(), is_of_windows || (!made.is_empty() && signer.is_some()), is_of_windows)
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
    let traits = Traits { is_identified, is_browser, runs_scripts: has_console(pid), is_refused, is_vouched, team, ..Traits::default() };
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
        let names = |program: &Program| format!("{:?} {:?} {:?}", image_of(me), program.name(FILE_NAME_NORMALIZED), program.name(FILE_NAME_OPENED));
        let own = Program::open(&std::env::current_exe().unwrap()).expect("opens");
        assert!(own.is_run_by(me) && Program::of(me).is_some(), "{}", names(&own));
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

    /// The test as the app: it starts a shell that waits for input.
    #[test]
    fn a_shell_inside_is_seen_and_an_ended_process_is_gone() {
        use super::super::rules::runs_terminal;
        let me = std::process::id().cast_signed();
        assert!(!runs_terminal(me, &processes()), "{:?}", processes().iter().filter(|p| p.parent == me).collect::<Vec<_>>());
        let mut shell = std::process::Command::new("cmd.exe").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).spawn().unwrap();
        let pid = shell.id().cast_signed();
        let until = std::time::Instant::now() + Duration::from_secs(60);
        while !runs_terminal(me, &processes()) && std::time::Instant::now() < until {
            std::thread::sleep(Duration::from_millis(50));
        }
        let (has_shell, ran) = (runs_terminal(me, &processes()), started(pid).is_some());
        shell.kill().unwrap();
        shell.wait().unwrap();
        // `shell` still holds the ended process open.
        assert!(has_shell && ran && started(pid).is_none());
        drop(shell);
        assert!(!runs_terminal(me, &processes()));
    }

    /// A terminal without a window, as an app with a terminal inside starts it, and the console of a tool.
    #[test]
    fn a_terminal_inside_is_told_from_the_console_of_a_tool() {
        use std::os::windows::process::CommandExt as _;
        let me = std::process::id().cast_signed();
        assert!(command_line(me).is_some_and(|line| line.contains("cozzle")), "{:?}", command_line(me));
        let quiet = |command: &mut std::process::Command| command.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::null()).creation_flags(0x0800_0000).spawn().unwrap();
        let until = |what: &str, is_so: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + Duration::from_secs(60);
            while !is_so() {
                assert!(std::time::Instant::now() < end, "never: {what}; {:?}", processes());
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let consoles = |parent: i32| processes().into_iter().filter(|p| p.parent == parent && p.name.as_deref() == Some("conhost")).map(|p| p.terminal).collect::<Vec<_>>();
        let mut tool = quiet(std::process::Command::new("cmd.exe").arg("/k"));
        let own = tool.id().cast_signed();
        until("the console of a tool", &|| consoles(own) == [0]);
        tool.kill().unwrap();
        tool.wait().unwrap();
        let mut terminal = quiet(std::process::Command::new("conhost.exe").args(["--headless", "cmd.exe", "/k"]));
        let own = terminal.id().cast_signed();
        until("the terminal", &|| processes().iter().any(|p| p.pid == own && p.terminal != 0));
        terminal.kill().unwrap();
        terminal.wait().unwrap();
    }

    /// Windows' own programs carry no signature in the file; one of the runner does, when it is there.
    #[test]
    fn a_publisher_is_told_by_the_certificate() {
        let own = Program::open(&std::env::current_exe().unwrap()).expect("opens");
        assert_eq!(signer(&own), None, "nobody signed the test");
        let signed = Path::new("C:\\Program Files\\Git\\cmd\\git.exe");
        if let Some(program) = Program::open(signed) {
            let first = signer(&program).expect("signed");
            assert!(first != [0; 10] && signer(&program) == Some(first));
        }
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
        let names = format!("{:?} {:?} {:?}", image_of(pid), planted.name(FILE_NAME_NORMALIZED), planted.name(FILE_NAME_OPENED));
        child.kill().unwrap();
        child.wait().unwrap();
        drop(planted);
        std::fs::remove_dir_all(program.parent().unwrap()).unwrap();
        assert!(is_its_own && !is_planted_taken, "{is_its_own} {names}");
    }

    #[test]
    fn a_package_is_known_by_its_product_too() {
        assert_eq!(product_of("8bitsolutionsllc.bitwarden_h4e712dmw3xyy"), "bitwarden");
        assert_eq!(product_of("nopublisher_x"), "nopublisher");
        assert!(windows_folder().unwrap().join("System32").is_dir());
    }
}
