//! The Windows hook for `js_dialogs`: WebView2's own dialogs are turned off, and `ScriptDialogOpening`
//! hands each `alert`, `confirm` and `prompt` to cozzle, which shows it as a card above the tab.
//! The page waits on a deferral until the card is answered.

use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_SCRIPT_DIALOG_KIND, COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT,
    COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD, COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM,
    COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT, ICoreWebView2, ICoreWebView2Controller,
    ICoreWebView2ScriptDialogOpeningEventArgs,
};
use webview2_com::{ScriptDialogOpeningEventHandler, take_pwstr};
use windows::core::{BOOL, HSTRING, PWSTR};

/// One page dialog. `answer(accepted, prompt text)` must be called once; until then the page waits.
pub struct Opened {
    pub kind: &'static str,
    /// The address of the frame that opened it.
    pub uri: String,
    pub message: String,
    pub default_text: Option<String>,
    /// The tab is shown. A hidden tab's dialog gets the default answer at once.
    pub visible: bool,
    pub answer: Box<dyn FnOnce(bool, Option<String>)>,
}

/// Turns off the engine's dialogs for `webview` and sends each one to `open` instead.
/// `beforeunload` is accepted at once, so leaving a page never waits on a card.
pub fn install(
    webview: &ICoreWebView2,
    controller: &ICoreWebView2Controller,
    open: impl Fn(Opened) + 'static,
) -> windows::core::Result<()> {
    let controller = controller.clone();
    let handler = ScriptDialogOpeningEventHandler::create(Box::new(
        move |_, args: Option<ICoreWebView2ScriptDialogOpeningEventArgs>| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_SCRIPT_DIALOG_KIND::default();
            // SAFETY: WebView2 event args, read on the UI thread during the event.
            unsafe { args.Kind(&mut kind)? };
            let Some(kind) = kind_name(kind) else {
                // SAFETY: as above.
                return unsafe { args.Accept() };
            };
            let text = |read: unsafe fn(
                &ICoreWebView2ScriptDialogOpeningEventArgs,
                *mut PWSTR,
            ) -> windows::core::Result<()>| {
                let mut value = PWSTR::null();
                // SAFETY: the string is allocated by WebView2 and freed once by `take_pwstr`.
                unsafe { read(&args, &mut value) }.map(|()| take_pwstr(value))
            };
            let uri = text(ICoreWebView2ScriptDialogOpeningEventArgs::Uri)?;
            let message = text(ICoreWebView2ScriptDialogOpeningEventArgs::Message)?;
            let default_text = (kind == "prompt")
                .then(|| text(ICoreWebView2ScriptDialogOpeningEventArgs::DefaultText))
                .transpose()?;
            let mut visible = BOOL::default();
            // SAFETY: the tab's own controller, on the UI thread.
            unsafe { controller.IsVisible(&mut visible)? };
            // SAFETY: as above. The deferral keeps the page waiting until `Complete`.
            let deferral = unsafe { args.GetDeferral()? };
            let answer = Box::new(move |accept: bool, text: Option<String>| {
                // SAFETY: called once on the UI thread, while the deferral holds the event args.
                unsafe {
                    if accept {
                        if let Some(text) = text {
                            args.SetResultText(&HSTRING::from(text)).ok();
                        }
                        args.Accept().ok();
                    }
                    deferral.Complete().ok();
                }
            });
            open(Opened {
                kind,
                uri,
                message,
                default_text,
                visible: visible.as_bool(),
                answer,
            });
            Ok(())
        },
    ));
    let mut token = 0i64;
    // SAFETY: WebView2 public API on the UI thread. The web view keeps the handler alive.
    unsafe {
        webview
            .Settings()?
            .SetAreDefaultScriptDialogsEnabled(false)?;
        webview.add_ScriptDialogOpening(&handler, &mut token)
    }
}

/// The `js_dialogs` name of a dialog kind; None for `beforeunload`, which cozzle does not ask about.
fn kind_name(kind: COREWEBVIEW2_SCRIPT_DIALOG_KIND) -> Option<&'static str> {
    match kind {
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_ALERT => Some("alert"),
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_CONFIRM => Some("confirm"),
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_PROMPT => Some("prompt"),
        COREWEBVIEW2_SCRIPT_DIALOG_KIND_BEFOREUNLOAD => None,
        _ => None,
    }
}
