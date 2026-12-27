//! The in-process COM server: DLL exports and class factory.
//!
//! No panic may cross into the host: unwinding out of an `extern "system"`
//! function aborts Explorer. Every entry point therefore runs inside [`guard`].

mod context_menu;
mod host;
mod native_menu;
mod selection;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::UI::Shell::IContextMenu;
use windows_core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

/// The class id of the extension, unchanged since the .NET version.
pub const CLSID: GUID = GUID::from_u128(0xAF9B72B5_F4E4_44B0_A3D9_B55B748EFE90);

/// Objects alive plus `LockServer` locks.
static REFERENCES: AtomicIsize = AtomicIsize::new(0);

/// Keeps the DLL loaded while a COM object exists.
#[derive(Debug)]
struct ModuleReference;

impl ModuleReference {
    fn new() -> Self {
        REFERENCES.fetch_add(1, Ordering::SeqCst);
        Self
    }
}

impl Drop for ModuleReference {
    fn drop(&mut self) {
        REFERENCES.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Turns a panic into `E_FAIL`.
fn guard<T>(call: impl FnOnce() -> Result<T>) -> Result<T> {
    catch_unwind(AssertUnwindSafe(call)).unwrap_or_else(|_| Err(E_FAIL.into()))
}

#[implement(IClassFactory)]
struct ClassFactory {
    _module: ModuleReference,
}

impl IClassFactory_Impl for ClassFactory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        guard(|| {
            if object.is_null() || iid.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: COM passes a writable out pointer; it was checked for null.
            unsafe { object.write(std::ptr::null_mut()) };
            if outer.is_some() {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            let menu: IContextMenu = context_menu::ContextMenu::new().into();
            // SAFETY: `iid` is not null and, by the contract of this method,
            // points to an interface id; `object` is writable.
            unsafe { menu.query(iid, object) }.ok()
        })
    }

    fn LockServer(&self, lock: BOOL) -> Result<()> {
        if lock.as_bool() {
            REFERENCES.fetch_add(1, Ordering::SeqCst);
        } else {
            REFERENCES.fetch_sub(1, Ordering::SeqCst);
        }
        Ok(())
    }
}

/// Hands out the class factory of [`CLSID`].
///
/// # Safety
///
/// Called by COM: `class` and `iid` are null or point to GUIDs, and `object`
/// is null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    class: *const GUID,
    iid: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    let result = guard(|| {
        if class.is_null() || iid.is_null() || object.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: `object` is not null, hence writable (see the contract above).
        unsafe { object.write(std::ptr::null_mut()) };
        // SAFETY: `class` is not null, hence points to a GUID.
        if unsafe { *class } != CLSID {
            return Err(CLASS_E_CLASSNOTAVAILABLE.into());
        }
        let factory: IClassFactory = ClassFactory {
            _module: ModuleReference::new(),
        }
        .into();
        // SAFETY: `iid` and `object` were checked above.
        unsafe { factory.query(iid, object) }.ok()
    });
    match result {
        Ok(()) => S_OK,
        Err(error) => error.code(),
    }
}

/// `S_OK` when no object or lock is left and no thread of this DLL can still be
/// running.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if REFERENCES.load(Ordering::SeqCst) == 0 && !host::is_pinned() {
        S_OK
    } else {
        S_FALSE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panic_becomes_a_failure() {
        let result: Result<()> = guard(|| panic!("expected by this test"));
        assert_eq!(result.map_err(|error| error.code()), Err(E_FAIL));
    }
}
