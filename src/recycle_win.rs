//! The Windows Recycle Bin. Asked to recycle a file that the bin does not take, the shell deletes it for good.
//! A progress sink sees each item first and stops that.

use std::ffi::c_void;
use std::path::Path;

use windows::Win32::Foundation::{E_ABORT, E_NOINTERFACE, S_OK};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NO_CONNECTED_ELEMENTS, FOF_NO_UI, FOFX_EARLYFAILURE,
    FOFX_RECYCLEONDELETE, FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Vtbl,
    IShellItem, SHCreateItemFromParsingName, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, Interface, PCWSTR, Result};

/// Nothing may ask: nobody is there to answer. An error ends the work instead of being skipped.
const QUIET: u32 = FOF_NO_UI.0 | FOFX_EARLYFAILURE.0 | FOF_NO_CONNECTED_ELEMENTS.0;
const TO_BIN: u32 = QUIET | FOF_ALLOWUNDO.0 | FOFX_RECYCLEONDELETE.0;

/// Moves `path` to the Recycle Bin. False when it was not moved: what the bin does not take stays where it is.
pub fn recycle(path: &Path) -> bool {
    delete(path, FILEOPERATION_FLAGS(TO_BIN))
}

/// Runs the deletion on a thread of its own: the shell needs a single-threaded apartment for it, and a pool
/// thread may be in the other kind.
fn delete(path: &Path, flags: FILEOPERATION_FLAGS) -> bool {
    let work = || {
        // SAFETY: the thread is new, so COM is not in use on it.
        let is_ready = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok();
        if !is_ready {
            return false;
        }
        let is_done = delete_here(path, flags).unwrap_or(false);
        // SAFETY: matches the call above. `delete_here` has released all that it held.
        unsafe { CoUninitialize() };
        is_done
    };
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().name("recycle".into()).spawn_scoped(scope, work);
        thread.is_ok_and(|thread| thread.join().unwrap_or(false))
    })
}

fn delete_here(path: &Path, flags: FILEOPERATION_FLAGS) -> Result<bool> {
    let name = HSTRING::from(path);
    let sink = (&raw const SINK).cast_mut().cast::<c_void>();
    // SAFETY: `delete` made COM ready on this thread. `name` lives until the end, and `sink` points to a static that
    // starts with the table of that interface.
    unsafe {
        let item: IShellItem = SHCreateItemFromParsingName(&name, None)?;
        let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
        work.SetOperationFlags(flags)?;
        work.Advise(IFileOperationProgressSink::from_raw_borrowed(&sink))?;
        work.DeleteItem(&item, None)?;
        work.PerformOperations()?;
        // It also ends well when something was stopped.
        Ok(!work.GetAnyOperationsAborted()?.as_bool())
    }
}

/// An `IFileOperationProgressSink` without any state, so one is enough and it is never freed. Written by hand
/// because the `implement` macro needs one more dependency.
#[repr(C)]
struct Sink {
    table: &'static IFileOperationProgressSink_Vtbl,
}

static SINK: Sink = Sink { table: &TABLE };

static TABLE: IFileOperationProgressSink_Vtbl = IFileOperationProgressSink_Vtbl {
    base__: IUnknown_Vtbl { QueryInterface: query_interface, AddRef: count, Release: count },
    StartOperations: goes_on,
    FinishOperations: finished,
    PreRenameItem: before_naming,
    PostRenameItem: after_rename,
    PreMoveItem: before_transfer,
    PostMoveItem: after_transfer,
    PreCopyItem: before_transfer,
    PostCopyItem: after_transfer,
    PreDeleteItem: before_delete,
    PostDeleteItem: after_delete,
    PreNewItem: before_naming,
    PostNewItem: after_new,
    UpdateProgress: progress,
    ResetTimer: goes_on,
    PauseTimer: goes_on,
    ResumeTimer: goes_on,
};

/// The flag is missing for an item that would not go to the bin. An error cancels its deletion and all that is left.
unsafe extern "system" fn before_delete(_: *mut c_void, flags: u32, _: *mut c_void) -> HRESULT {
    let is_recycled = flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0;
    if is_recycled { S_OK } else { E_ABORT }
}

unsafe extern "system" fn query_interface(this: *mut c_void, id: *const GUID, out: *mut *mut c_void) -> HRESULT {
    // SAFETY: by the rules of COM both pointers are valid.
    unsafe {
        let is_known = *id == IUnknown::IID || *id == IFileOperationProgressSink::IID;
        *out = if is_known { this } else { std::ptr::null_mut() };
        if is_known { S_OK } else { E_NOINTERFACE }
    }
}

/// A static is not counted.
unsafe extern "system" fn count(_: *mut c_void) -> u32 {
    1
}

/// The calls that change nothing.
macro_rules! goes_on {
    ($($name:ident($($argument:ty),*);)*) => {
        $(unsafe extern "system" fn $name(_: *mut c_void, $(_: $argument),*) -> HRESULT {
            S_OK
        })*
    };
}

goes_on! {
    goes_on();
    finished(HRESULT);
    before_naming(u32, *mut c_void, PCWSTR);
    after_rename(u32, *mut c_void, PCWSTR, HRESULT, *mut c_void);
    before_transfer(u32, *mut c_void, *mut c_void, PCWSTR);
    after_transfer(u32, *mut c_void, *mut c_void, PCWSTR, HRESULT, *mut c_void);
    after_delete(u32, *mut c_void, HRESULT, *mut c_void);
    after_new(u32, *mut c_void, PCWSTR, PCWSTR, u32, HRESULT, *mut c_void);
    progress(u32, u32);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without the flags for the bin the shell would delete for good, as it does with what the bin does not take.
    #[test]
    fn what_does_not_go_to_the_bin_is_not_deleted() {
        let dir = std::env::temp_dir().join(format!("cozzle-recycle-{}", std::process::id()));
        let (file, folder) = (dir.join("file.txt"), dir.join("folder"));
        std::fs::create_dir_all(&folder).expect("makes");
        std::fs::write(&file, "x").expect("writes");
        std::fs::write(folder.join("inner.txt"), "x").expect("writes");
        for path in [&file, &folder] {
            assert!(!delete(path, FILEOPERATION_FLAGS(QUIET)), "{}", path.display());
        }
        assert!(file.is_file() && folder.join("inner.txt").is_file());
        // The same call with them works, so the sink is what stopped it.
        assert!(recycle(&file) && !file.exists());
        std::fs::remove_dir_all(&dir).expect("removes");
    }

    #[test]
    fn the_shell_can_call_the_sink() {
        let sink = (&raw const SINK).cast_mut().cast::<c_void>();
        // SAFETY: `SINK` starts with the table of that interface and is never freed.
        unsafe {
            let sink = IFileOperationProgressSink::from_raw_borrowed(&sink).expect("not null");
            let any: IUnknown = sink.cast().expect("known");
            let sink: IFileOperationProgressSink = any.cast().expect("known");
            assert!(sink.cast::<IShellItem>().is_err());
            assert_eq!(sink.PreDeleteItem(0, None).map_err(|e| e.code()), Err(E_ABORT));
            assert!(sink.PreDeleteItem(TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32, None).is_ok());
            assert!(sink.FinishOperations(E_ABORT).is_ok() && sink.UpdateProgress(2, 1).is_ok());
        }
    }
}
