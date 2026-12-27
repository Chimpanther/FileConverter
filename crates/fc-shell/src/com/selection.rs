//! The selected paths, from the data object Explorer passes.

use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, TYMED_HGLOBAL,
};
use windows::Win32::System::Ole::{CF_HDROP, ReleaseStgMedium};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows_core::Result;

/// A medium filled by `GetData`, released when dropped.
struct Medium(STGMEDIUM);

impl Drop for Medium {
    fn drop(&mut self) {
        // SAFETY: the medium was filled by a successful `GetData` and is
        // released only here.
        unsafe { ReleaseStgMedium(&mut self.0) };
    }
}

/// The `CF_HDROP` paths as UTF-16, of any length (DECISIONS V8). Fails for items
/// that are not files, so they get no menu.
pub(super) fn read(data: &IDataObject) -> Result<Vec<Vec<u16>>> {
    let format = FORMATETC {
        cfFormat: CF_HDROP.0,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    };
    // SAFETY: `format` is a valid description that lives across the call.
    let medium = Medium(unsafe { data.GetData(&format) }?);
    if medium.0.tymed != TYMED_HGLOBAL.0 as u32 {
        return Err(E_FAIL.into());
    }
    // SAFETY: `tymed` says the union holds a global memory handle.
    let hdrop = HDROP(unsafe { medium.0.u.hGlobal }.0);
    if hdrop.is_invalid() {
        return Err(E_FAIL.into());
    }

    // SAFETY: `hdrop` is the `CF_HDROP` data, alive until `medium` is released;
    // index -1 asks for the number of files.
    let count = unsafe { DragQueryFileW(hdrop, u32::MAX, None) };
    let paths = (0..count)
        .filter_map(|index| {
            // SAFETY: as above; without a buffer the length is returned.
            let length = unsafe { DragQueryFileW(hdrop, index, None) };
            if length == 0 {
                return None;
            }
            let mut path = vec![0; length as usize + 1];
            // SAFETY: as above, with a buffer that the binding bounds by its
            // length.
            let copied = unsafe { DragQueryFileW(hdrop, index, Some(&mut path)) };
            path.truncate(copied as usize);
            Some(path)
        })
        .collect();
    Ok(paths)
}
