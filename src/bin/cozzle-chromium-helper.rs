//! The program behind every helper process of the optional Chromium engine (`cef_runtime`): page
//! renderers, the GPU process and the network and other services. It enters the engine's sandbox
//! first, and stops when it cannot.
//!
//! It runs as `<app>/Contents/Frameworks/cozzle Helper*.app/Contents/MacOS/cozzle Helper*`.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    match mac::run() {
        Ok(code) => std::process::exit(code),
        Err(error) => {
            eprintln!("cozzle helper: {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::os::unix::ffi::OsStrExt as _;
    use std::path::Path;

    pub fn run() -> Result<i32, String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        // `Contents/Frameworks`, above `<helper>.app/Contents/MacOS/<helper>`.
        let frameworks = exe.ancestors().nth(4).ok_or("not inside an app bundle")?;
        let framework = frameworks.join("Chromium Embedded Framework.framework");
        let args = cef::args::Args::new();
        enter_sandbox(&framework.join("Libraries/libcef_sandbox.dylib"), args.as_main_args())?;
        let engine = c_path(&framework.join("Chromium Embedded Framework"))?;
        // SAFETY: a NUL-terminated path inside our own bundle.
        if unsafe { cef::load_library(Some(&*engine.as_ptr().cast())) } != 1 {
            return Err("the engine could not be loaded".into());
        }
        let _ = cef::api_hash(cef::sys::CEF_API_VERSION_LAST, 0);
        Ok(cef::execute_process(Some(args.as_main_args()), None::<&mut cef::App>, std::ptr::null_mut()))
    }

    /// Enters the sandbox the engine chose for this process. Nothing else of the engine is loaded
    /// before it. A process that gets no sandbox stops here, as in the engine's own samples.
    fn enter_sandbox(library: &Path, args: &cef::MainArgs) -> Result<(), String> {
        type Initialize = unsafe extern "C" fn(c_int, *mut *mut c_char) -> *mut c_void;
        let path = c_path(library)?;
        // SAFETY: a library inside our own bundle, with the signature its header gives. The context
        // it returns lives until the process ends.
        let context = unsafe {
            let handle = libc::dlopen(path.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if handle.is_null() {
                return Err(last_error());
            }
            let symbol = libc::dlsym(handle, c"cef_sandbox_initialize".as_ptr());
            if symbol.is_null() {
                return Err(last_error());
            }
            let initialize = std::mem::transmute::<*mut c_void, Initialize>(symbol);
            initialize(args.argc, args.argv)
        };
        if context.is_null() {
            return Err("the sandbox did not start".into());
        }
        Ok(())
    }

    fn c_path(path: &Path) -> Result<CString, String> {
        CString::new(path.as_os_str().as_bytes()).map_err(|e| e.to_string())
    }

    fn last_error() -> String {
        // SAFETY: dlerror gives null or a NUL-terminated string.
        unsafe {
            let text = libc::dlerror();
            if text.is_null() { String::new() } else { CStr::from_ptr(text).to_string_lossy().into_owned() }
        }
    }
}
