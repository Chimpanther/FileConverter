//! Opening documents, URLs and installers.

use std::io;

use windows::Win32::UI::Shell::{
    SEE_MASK_FLAG_DDEWAIT, SEE_MASK_FLAG_NO_UI, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, PCWSTR};

use crate::com::ComApartment;

/// `Process.Start(target)`: opens a URL, document or installer with whatever
/// Windows associates with it.
pub fn shell_open(target: &str) -> io::Result<()> {
    let target = HSTRING::from(target);
    // The shell may delegate to COM handlers that need a single-threaded
    // apartment, which the caller may not be.
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .spawn_scoped(scope, || execute(&target))?
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("the shell thread panicked")))
    })
}

fn execute(target: &HSTRING) -> io::Result<()> {
    let _apartment = ComApartment::single_threaded();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_FLAG_DDEWAIT | SEE_MASK_FLAG_NO_UI,
        lpFile: PCWSTR(target.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` has its size set, its only pointer is the NUL-terminated
    // `target`, which outlives the call, and every other field is null.
    unsafe { ShellExecuteExW(&mut info) }?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_dir::TestDir;

    #[test]
    fn opening_a_missing_file_fails_without_a_dialog() {
        let dir = TestDir::new("open");
        let missing = dir.join("nothing.here");
        assert!(shell_open(&missing.to_string_lossy()).is_err());
    }
}
