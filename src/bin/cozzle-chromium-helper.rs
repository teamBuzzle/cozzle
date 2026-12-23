//! The program behind every helper process of the optional Chromium engine (`cef_runtime`): page
//! renderers, the GPU process and the network and other services. It enters the engine's sandbox
//! first, and stops when it cannot.
//!
//! In page renderers it also refuses passkey requests in documents that the app does not reach (`FrameGate`).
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

    use cef::*;

    /// The passkey gate for documents that DevTools of the app does not reach: frames in another process than the page,
    /// and the first document of a new window. DevTools is not attached to such frames, because parts of them do not
    /// work then (#200). Where it is attached, its binding is there before this runs, and the app puts the gate in
    /// itself (`browser_cef.rs`), with its notice. A page cannot fake that: it is an own property of the
    /// window, which only a script can add (an element with that name is not one), and this runs before any script.
    fn frame_gate() -> String {
        // For the test of the engine's own refusal (`passkey_script` in `browser_cef.rs`).
        if cfg!(debug_assertions) && std::env::var_os("COZZLE_TEST_NO_PASSKEY_GATE").is_some() {
            return String::new();
        }
        let gate = include_str!("../browser_passkeys.js").replace("__COZZLE_PASSKEYS__", "0");
        format!("(() => {{ const binding = Object.getOwnPropertyDescriptor(window, \"cozzlePage\");\nif (binding && typeof binding.value === \"function\") return;\n{gate}\n}})()")
    }

    wrap_render_process_handler! {
        struct FrameGate;

        impl RenderProcessHandler {
            fn on_context_created(
                &self,
                _browser: Option<&mut Browser>,
                _frame: Option<&mut Frame>,
                context: Option<&mut V8Context>,
            ) {
                if let Some(context) = context {
                    let code = CefString::from(frame_gate().as_str());
                    context.eval(Some(&code), None, 0, Some(&mut None), Some(&mut None));
                }
            }
        }
    }

    wrap_app! {
        struct HelperApp;

        impl App {
            fn render_process_handler(&self) -> Option<RenderProcessHandler> {
                Some(FrameGate::new())
            }
        }
    }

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
        Ok(cef::execute_process(Some(args.as_main_args()), Some(&mut HelperApp::new()), std::ptr::null_mut()))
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
