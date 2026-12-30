//! Who a process is, by its signature: the app an agent asks for, cozzle at the other end of the socket, and the helper
//! itself.
//!
//! The setting lives here too. The helper is in `cozzle.app` twice, with two identities, and macOS keeps a permission
//! for each. Which of them the person allowed under System Settings is the setting (`Mode`): no file, command or older
//! copy of a file can raise it, only a person at that switch can. Without the permission a helper can do nothing.

use std::ffi::c_void;
use std::os::fd::AsRawFd as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use core_foundation::base::{CFTypeRef, TCFType};
use core_foundation::data::CFData;
use core_foundation::dictionary::CFDictionary;
use core_foundation::string::{CFString, CFStringRef};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSRunningApplication;
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSString};
use security_framework::os::macos::code_signing::{Flags, GuestAttributes, SecCode, SecRequirement};

use super::Mode;
use super::rules::{App, Traits};

/// Ends of the helpers' identities, after the one of cozzle.
const ASK: &str = ".computer";
const BYPASS: &str = ".computer-bypass";

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn SecCodeCopyDesignatedRequirement(code: CFTypeRef, flags: u32, requirement: *mut CFTypeRef) -> i32;
    fn SecCodeCopySigningInformation(code: CFTypeRef, flags: u32, information: *mut CFTypeRef) -> i32;
    fn SecRequirementCopyString(requirement: CFTypeRef, flags: u32, text: *mut CFStringRef) -> i32;
}

fn fits(code: &SecCode, requirement: &str) -> bool {
    requirement.parse::<SecRequirement>().is_ok_and(|r| code.check_validity(Flags::NONE, &r).is_ok())
}

/// The requirement macOS ties this program's permissions to, as text.
fn own_requirement() -> Option<String> {
    let me = SecCode::for_self(Flags::NONE).ok()?;
    let mut requirement: CFTypeRef = std::ptr::null();
    // SAFETY: a live code object (the call takes running code too) and room for one reference, which is ours.
    let requirement = unsafe {
        let error = SecCodeCopyDesignatedRequirement(me.as_CFTypeRef(), 0, &raw mut requirement);
        if error != 0 || requirement.is_null() {
            return None;
        }
        core_foundation::base::CFType::wrap_under_create_rule(requirement)
    };
    let mut text: CFStringRef = std::ptr::null();
    // SAFETY: as above.
    unsafe {
        let error = SecRequirementCopyString(requirement.as_CFTypeRef(), 0, &raw mut text);
        (error == 0 && !text.is_null()).then(|| CFString::wrap_under_create_rule(text).to_string())
    }
}

/// What cozzle's part named `id` must meet, for a program with the requirement `own`: the same, with that identity in
/// place of its own. False: signed without a certificate, so anybody can sign the same.
fn requirement_for(id: &str, own: &str) -> (String, bool) {
    let name = own.split_once("identifier \"").and_then(|(_, rest)| rest.split_once('"')).map(|(name, _)| name);
    match name.filter(|_| own.contains("certificate leaf")) {
        Some(name) => (own.replacen(&format!("identifier \"{name}\""), &format!("identifier \"{id}\""), 1), true),
        None => (format!("identifier \"{id}\""), false),
    }
}

/// The mode this helper stands for and the identity of its cozzle. None: not a helper.
pub fn own_mode() -> Option<(Mode, String)> {
    let id = NSBundle::mainBundle().bundleIdentifier()?.to_string();
    let me = SecCode::for_self(Flags::NONE).ok()?;
    // The bundle's file can say anything; the signature has to say the same.
    if !fits(&me, &format!("identifier \"{id}\"")) {
        return None;
    }
    mode_of(&id)
}

fn mode_of(id: &str) -> Option<(Mode, String)> {
    let part = |end: &str| id.strip_suffix(end).map(str::to_owned);
    part(BYPASS).map(|app| (Mode::Bypass, app)).or_else(|| part(ASK).map(|app| (Mode::Ask, app)))
}

/// The bundle id of the helper that stands for `mode`.
pub fn helper_id(app: &str, mode: Mode) -> Option<String> {
    match mode {
        Mode::Off => None,
        Mode::Ask => Some(format!("{app}{ASK}")),
        Mode::Bypass => Some(format!("{app}{BYPASS}")),
    }
}

/// Without this one a helper does nothing, whatever else it may.
pub const ACCESSIBILITY: &str = "Accessibility";
pub const PICTURES: &str = "ScreenCapture";

/// The command that has macOS take the permission `service` of the helper `id` away.
pub fn reset(id: &str, service: &str) -> std::process::Command {
    let mut command = crate::background::command("/usr/bin/tccutil");
    command.args(["reset", service, id]);
    command
}

/// Where the helper that stands for `mode` is in `cozzle.app`.
pub fn helper_path(app: &Path, mode: Mode) -> Option<PathBuf> {
    let name = match mode {
        Mode::Off => return None,
        Mode::Ask => "cozzle Computer Use.app",
        Mode::Bypass => "cozzle Computer Use (No Questions).app",
    };
    Some(app.join("Contents/Helpers").join(name))
}

/// Names one run of one program: a process that starts another program in its place gets a new one.
pub type Token = [u32; 8];

/// Who used the other end of a socket last.
pub fn peer_token(stream: &UnixStream) -> Option<Token> {
    const SOL_LOCAL: i32 = 0;
    const LOCAL_PEERTOKEN: i32 = 6;
    // An audit token: a process number alone can be used again by another process.
    let mut token: Token = [0; 8];
    let mut size = std::mem::size_of_val(&token) as libc::socklen_t;
    let into: *mut c_void = token.as_mut_ptr().cast();
    // SAFETY: an open socket and a buffer of the size the call is told.
    let error = unsafe { libc::getsockopt(stream.as_raw_fd(), SOL_LOCAL, LOCAL_PEERTOKEN, into, &raw mut size) };
    (error == 0 && size as usize == std::mem::size_of_val(&token)).then_some(token)
}

fn code_of(token: &Token) -> Option<SecCode> {
    let bytes: Vec<u8> = token.iter().flat_map(|n| n.to_ne_bytes()).collect();
    let data = CFData::from_buffer(&bytes);
    let mut attributes = GuestAttributes::new();
    attributes.set_audit_token(data.as_concrete_TypeRef());
    SecCode::copy_guest_with_attribues(None, &attributes, Flags::NONE).ok()
}

/// Whether this program is signed with a certificate. Without one anybody can make a program with its identity, and
/// then only what asks the person runs.
pub fn has_certificate() -> bool {
    own_requirement().is_some_and(|own| requirement_for("", &own).1)
}

/// Whether the other end is the live cozzle that this helper is a part of: its identity, the same certificate, and
/// this helper inside its bundle. So a copy of the helper elsewhere serves nobody.
/// Its token, which every later request must come with too.
pub fn own_cozzle(stream: &UnixStream, app_id: &str) -> Option<Token> {
    let (requirement, _) = requirement_for(app_id, &own_requirement()?);
    let token = peer_token(stream)?;
    let code = code_of(&token).filter(|code| fits(code, &requirement))?;
    let bundle = code.path(Flags::NONE).ok().and_then(|url| url.to_path());
    let me = std::env::current_exe().and_then(|p| p.canonicalize()).ok();
    is_part_of(&me?, &bundle?.canonicalize().ok()?).then_some(token)
}

/// For cozzle: whether the other end is its own helper.
pub fn is_own_helper(stream: &UnixStream, helper_id: &str) -> bool {
    let Some(own) = own_requirement() else { return false };
    peer_token(stream).as_ref().and_then(code_of).is_some_and(|code| fits(&code, &requirement_for(helper_id, &own).0))
}

/// Whether the program `me` is a helper inside the app `bundle`.
fn is_part_of(me: &Path, bundle: &Path) -> bool {
    bundle.extension().is_some_and(|e| e == "app") && me.starts_with(bundle.join("Contents/Helpers"))
}

fn strings(value: Option<Retained<AnyObject>>) -> Vec<String> {
    let Some(list) = value.and_then(|v| v.downcast::<NSArray>().ok()) else {
        return Vec::new();
    };
    list.iter().filter_map(|item| item.downcast::<NSString>().ok()).map(|s| s.to_string()).collect()
}

fn dictionaries(info: &NSDictionary<NSString, AnyObject>, key: &str) -> Vec<Retained<NSDictionary<NSString, AnyObject>>> {
    let Some(list) = info.objectForKey(&NSString::from_str(key)).and_then(|v| v.downcast::<NSArray>().ok()) else {
        return Vec::new();
    };
    // SAFETY: `downcast` checked for a dictionary, and a key that is no string is only not found.
    let typed = |d: Retained<NSDictionary>| unsafe { Retained::cast_unchecked(d) };
    list.iter().filter_map(|item| item.downcast::<NSDictionary>().ok()).map(typed).collect()
}

/// What the app says it opens: web addresses, and scripts it runs.
fn declared(info: &NSDictionary<NSString, AnyObject>) -> (bool, bool) {
    const RUN: [&str; 2] = ["public.unix-executable", "com.apple.terminal.shell-script"];
    let of = |d: &NSDictionary<NSString, AnyObject>, key: &str| d.objectForKey(&NSString::from_str(key));
    let schemes = dictionaries(info, "CFBundleURLTypes").iter().flat_map(|d| strings(of(d, "CFBundleURLSchemes"))).collect::<Vec<_>>();
    let is_browser = schemes.iter().any(|s| s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https"));
    let runs = |d: &Retained<NSDictionary<NSString, AnyObject>>| {
        let role = of(d, "CFBundleTypeRole").and_then(|v| v.downcast::<NSString>().ok()).map(|s| s.to_string());
        role.as_deref() == Some("Shell") || strings(of(d, "LSItemContentTypes")).iter().any(|t| RUN.contains(&t.as_str()))
    };
    (is_browser, dictionaries(info, "CFBundleDocumentTypes").iter().any(runs))
}

/// The team in the signature of a running app.
fn team_of(code: &SecCode) -> Option<[u8; 10]> {
    const SIGNING: u32 = 1 << 1;
    let mut about: CFTypeRef = std::ptr::null();
    // SAFETY: a live code object (the call takes running code too) and room for one reference, which is ours. The answer
    // is a dictionary with string keys.
    let about: CFDictionary<CFString, core_foundation::base::CFType> = unsafe {
        if SecCodeCopySigningInformation(code.as_CFTypeRef(), SIGNING, &raw mut about) != 0 || about.is_null() {
            return None;
        }
        CFDictionary::wrap_under_create_rule(about.cast())
    };
    about.find(CFString::new("teamid"))?.downcast::<CFString>()?.to_string().into_bytes().try_into().ok()
}

/// Whether the app brings an extension with which the system fills passwords in from it. What cannot be read may be one.
fn has_autofill(app: &Path) -> bool {
    const POINT: &str = "com.apple.authentication-services-credential-provider-ui";
    let point_of = |extension: &Path| -> Option<String> {
        let bundle = NSBundle::bundleWithPath(&NSString::from_str(extension.to_str()?))?;
        let about = bundle.infoDictionary()?.objectForKey(&NSString::from_str("NSExtension"))?.downcast::<NSDictionary>().ok()?;
        // SAFETY: `downcast` checked for a dictionary, and a key that is no string is only not found.
        let about: Retained<NSDictionary<NSString, AnyObject>> = unsafe { Retained::cast_unchecked(about) };
        let point = about.objectForKey(&NSString::from_str("NSExtensionPointIdentifier"))?.downcast::<NSString>().ok()?;
        Some(point.to_string())
    };
    // None: there is no such folder.
    let entries = |folder: PathBuf| -> Option<Vec<std::io::Result<PathBuf>>> {
        match std::fs::read_dir(folder) {
            Ok(entries) => Some(entries.map(|entry| entry.map(|e| e.path())).collect()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => Some(vec![Err(error)]),
        }
    };
    // Apps for other devices lie in a wrapper, without the usual folders of a Mac app.
    let mut apps = vec![Ok(app.to_owned())];
    apps.extend(entries(app.join("Wrapper")).into_iter().flatten());
    let is_autofill = |extension: std::io::Result<PathBuf>| {
        let Ok(extension) = extension else { return true };
        extension.extension().is_some_and(|e| e == "appex") && point_of(&extension).is_none_or(|point| point == POINT)
    };
    apps.into_iter().any(|app| {
        let Ok(app) = app else { return true };
        let named = NSBundle::bundleWithPath(&NSString::from_str(&app.to_string_lossy())).and_then(|b| b.builtInPlugInsPath());
        let usual = ["Contents/PlugIns", "Contents/Extensions", "PlugIns", "Extensions"].map(|folder| app.join(folder));
        let folders = usual.into_iter().chain(named.map(|path| PathBuf::from(path.to_string())));
        folders.filter_map(entries).flatten().any(is_autofill)
    })
}

/// A running app as `rules` judges it.
pub fn identify(app: &NSRunningApplication) -> Option<App> {
    let pid = app.processIdentifier();
    let started = super::mac_desktop::started(pid)?;
    let id = app.bundleIdentifier()?.to_string();
    let mut attributes = GuestAttributes::new();
    attributes.set_pid(pid);
    let code = SecCode::copy_guest_with_attribues(None, &attributes, Flags::NONE);
    // An id with other characters could change the requirement.
    let is_plain = id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
    let code = code.ok().filter(|_| is_plain);
    let is_identified = code.as_ref().is_some_and(|code| fits(code, &format!("anchor apple generic and identifier \"{id}\"")));
    // Signed by Apple as a part of the system, or by its store.
    const VOUCHED: &str = "anchor apple or (anchor apple generic and certificate leaf[field.1.2.840.113635.100.6.1.9] exists)";
    let is_vouched = is_identified && code.as_ref().is_some_and(|code| fits(code, VOUCHED));
    let team = code.as_ref().and_then(team_of).unwrap_or_default();
    let info = app.bundleURL().and_then(|url| NSBundle::bundleWithURL(&url)).and_then(|b| b.infoDictionary());
    // An app that hides what it opens is treated as one that opens everything.
    let (is_browser, runs_scripts) = info.map_or((true, true), |info| declared(&info));
    let fills_passwords = app.bundleURL().and_then(|url| url.path()).is_none_or(|path| has_autofill(Path::new(&path.to_string())));
    let name = app.localizedName().map_or_else(|| id.clone(), |n| n.to_string());
    let name = super::rules::plain_line(&name, 60);
    // The same process as at the start of this look.
    (super::mac_desktop::started(pid) == Some(started))
        .then_some(App { pid, started, id, name, traits: Traits { is_identified, is_browser, runs_scripts, fills_passwords, is_vouched, team, is_refused: false } })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELEASE: &str = r#"identifier "tools.buzzle.cozzle.computer" and certificate leaf = H"d72e593e68a04c3bb08c58bbdc20854d1b66b36d""#;

    #[test]
    fn the_other_end_needs_the_same_certificate() {
        let (requirement, has_certificate) = requirement_for("tools.buzzle.cozzle", RELEASE);
        assert_eq!(requirement, r#"identifier "tools.buzzle.cozzle" and certificate leaf = H"d72e593e68a04c3bb08c58bbdc20854d1b66b36d""#);
        assert!(has_certificate && requirement.parse::<SecRequirement>().is_ok());
        // One with a Developer ID, whose requirement has alternatives in parentheses.
        let apple = r#"anchor apple generic and identifier "tools.buzzle.cozzle.computer" and (certificate leaf[field.1.2.840.113635.100.6.1.9] or certificate 1[field.1.2.840.113635.100.6.2.6] and certificate leaf[field.1.2.840.113635.100.6.1.13] and certificate leaf[subject.OU] = ABCDE12345)"#;
        let (requirement, has_certificate) = requirement_for("tools.buzzle.cozzle", apple);
        assert!(has_certificate && requirement.parse::<SecRequirement>().is_ok(), "{requirement}");
        assert_eq!(requirement, apple.replace(".cozzle.computer", ".cozzle"));
        // A build without a certificate, whose requirement is the hash of its code.
        let (requirement, has_certificate) = requirement_for("test.cozzle.x", r#"cdhash H"00""#);
        assert!(!has_certificate && requirement.parse::<SecRequirement>().is_ok());
    }

    #[test]
    fn the_identity_says_the_mode() {
        let app = "tools.buzzle.cozzle".to_owned();
        assert_eq!(mode_of("tools.buzzle.cozzle.computer"), Some((Mode::Ask, app.clone())));
        assert_eq!(mode_of("tools.buzzle.cozzle.computer-bypass"), Some((Mode::Bypass, app)));
        assert_eq!(mode_of("tools.buzzle.cozzle"), None);
        for mode in [Mode::Ask, Mode::Bypass] {
            let id = helper_id("a.b", mode).unwrap();
            assert_eq!(mode_of(&id), Some((mode, "a.b".into())));
        }
        assert_eq!((helper_id("a.b", Mode::Off), helper_path(Path::new("/x.app"), Mode::Off)), (None, None));
    }

    #[test]
    fn a_copy_of_the_helper_is_no_part_of_cozzle() {
        let app = Path::new("/Applications/cozzle.app");
        assert!(is_part_of(Path::new("/Applications/cozzle.app/Contents/Helpers/x.app/Contents/MacOS/x"), app));
        for other in ["/tmp/x.app/Contents/MacOS/x", "/Applications/cozzle.app/Contents/MacOS/x", "/Applications/cozzle.app2/Contents/Helpers/x"] {
            assert!(!is_part_of(Path::new(other), app), "{other}");
        }
        assert!(!is_part_of(Path::new("/Contents/Helpers/x"), Path::new("/")));
    }

    /// The test program is neither cozzle nor its helper, whatever it says.
    #[test]
    fn any_other_program_is_turned_away() {
        let (here, there) = UnixStream::pair().unwrap();
        assert!(own_cozzle(&here, "tools.buzzle.cozzle").is_none());
        assert_eq!(peer_token(&here), peer_token(&there), "one program at both ends");
        assert!(!has_certificate(), "nor may a test go without asking");
        assert!(!is_own_helper(&here, "tools.buzzle.cozzle.computer"));
        assert!(own_mode().is_none());
    }

    #[test]
    fn a_password_manager_is_told_by_its_extension() {
        let app = std::env::temp_dir().join(format!("cozzle-autofill-{}.app", std::process::id()));
        let extension = app.join("Contents/PlugIns/Fill.appex/Contents");
        std::fs::create_dir_all(&extension).unwrap();
        // One that tells nothing, in a folder of its own: the system remembers a bundle.
        let silent = app.with_extension("silent.app");
        std::fs::create_dir_all(silent.join("Wrapper/Phone.app/PlugIns/Any.appex")).unwrap();
        assert!(has_autofill(&silent), "in the wrapper too");
        std::fs::remove_dir_all(&silent).unwrap();
        // A folder that cannot be listed.
        std::fs::create_dir_all(&silent).unwrap();
        std::fs::write(silent.join("Extensions"), "no folder").unwrap();
        assert!(has_autofill(&silent));
        std::fs::remove_dir_all(&silent).unwrap();
        let write = |point: &str| {
            let plist = format!("<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>CFBundleIdentifier</key><string>test.cozzle.{point}</string><key>NSExtension</key><dict><key>NSExtensionPointIdentifier</key><string>{point}</string></dict></dict></plist>");
            std::fs::write(extension.join("Info.plist"), plist).unwrap();
        };
        write("com.apple.authentication-services-credential-provider-ui");
        assert!(has_autofill(&app));
        // Another path: the system remembers a bundle.
        let other = app.with_extension("other.app");
        write("com.apple.widgetkit-extension");
        std::fs::rename(&app, &other).unwrap();
        assert!(!has_autofill(&other) && !has_autofill(Path::new("/nowhere.app")));
        std::fs::remove_dir_all(&other).unwrap();
    }

    #[test]
    fn an_app_tells_what_it_opens() {
        let read = |plist: &str| {
            let data = objc2_foundation::NSString::from_str(plist);
            // SAFETY: parses a property list in the old text format; the result is a dictionary here.
            let value: Option<Retained<AnyObject>> = unsafe { objc2::msg_send![&*data, propertyList] };
            let value = value.unwrap().downcast::<NSDictionary>().unwrap();
            // SAFETY: the keys above are strings.
            let value: Retained<NSDictionary<NSString, AnyObject>> = unsafe { Retained::cast_unchecked(value) };
            declared(&value)
        };
        assert_eq!(read(r#"{ CFBundleURLTypes = ( { CFBundleURLSchemes = ( mailto, HTTPS ); } ); }"#), (true, false));
        assert_eq!(read(r#"{ CFBundleDocumentTypes = ( { CFBundleTypeRole = Shell; } ); }"#), (false, true));
        let content = r#"{ CFBundleDocumentTypes = ( { LSItemContentTypes = ( "public.unix-executable" ); } ); }"#;
        assert_eq!(read(content), (false, true));
        assert_eq!(read(r#"{ CFBundleDocumentTypes = ( { LSItemContentTypes = ( "public.text" ); } ); }"#), (false, false));
    }
}
