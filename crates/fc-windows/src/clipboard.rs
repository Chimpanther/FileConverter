//! The file list on the clipboard.

use std::io;
use std::time::Duration;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::CF_HDROP;
use windows::Win32::UI::Shell::DROPFILES;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
};
use windows::core::w;

/// The retries of the .NET clipboard while another program holds it.
const ATTEMPTS: u32 = 10;
const PAUSE: Duration = Duration::from_millis(100);

/// The `DROPFILES` block: header, each path NUL terminated, one final NUL.
fn drop_files<S: AsRef<str>>(paths: &[S]) -> Vec<u8> {
    let header = size_of::<DROPFILES>() as u32;
    let mut block = Vec::new();
    // pFiles, pt.x, pt.y, fNC, fWide.
    for field in [header, 0, 0, 0, 1] {
        block.extend_from_slice(&field.to_le_bytes());
    }
    for path in paths {
        for unit in path.as_ref().encode_utf16().chain([0]) {
            block.extend_from_slice(&unit.to_le_bytes());
        }
    }
    block.extend_from_slice(&[0, 0]);
    block
}

/// A hidden window: the clipboard refuses data from an ownerless opener.
struct Owner(HWND);

impl Owner {
    fn new() -> io::Result<Self> {
        // SAFETY: a message-only window of the built-in STATIC class, with no
        // creation parameter and static strings.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!(""),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }?;
        Ok(Self(window))
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: the window was created by this thread (`Owner` is not sent
        // anywhere) and is destroyed once.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// The open clipboard, closed on drop.
struct Clipboard<'a>(#[expect(dead_code, reason = "kept alive while open")] &'a Owner);

impl<'a> Clipboard<'a> {
    fn open(owner: &'a Owner) -> io::Result<Self> {
        let mut attempt = 1;
        loop {
            // SAFETY: the owner window is alive for the borrow.
            match unsafe { OpenClipboard(Some(owner.0)) } {
                Ok(()) => return Ok(Self(owner)),
                Err(error) if attempt == ATTEMPTS => return Err(error.into()),
                Err(_) => {
                    attempt += 1;
                    std::thread::sleep(PAUSE);
                }
            }
        }
    }

    fn replace_with_files(&self, block: &[u8]) -> io::Result<()> {
        // SAFETY: the clipboard is open for this thread.
        unsafe { EmptyClipboard() }?;
        let memory = global_copy(block)?;
        // SAFETY: `memory` is an unlocked movable block holding a complete
        // `DROPFILES` list. On success the system owns it.
        let result = unsafe { SetClipboardData(u32::from(CF_HDROP.0), Some(HANDLE(memory.0))) };
        if let Err(error) = result {
            // SAFETY: the system did not take the block, so it is still ours.
            let _ = unsafe { GlobalFree(Some(memory)) };
            return Err(error.into());
        }
        Ok(())
    }
}

impl Drop for Clipboard<'_> {
    fn drop(&mut self) {
        // SAFETY: only constructed after a successful `OpenClipboard`.
        let _ = unsafe { CloseClipboard() };
    }
}

fn global_copy(bytes: &[u8]) -> io::Result<HGLOBAL> {
    // SAFETY: plain allocation request.
    let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) }?;
    // SAFETY: `memory` was just allocated.
    let target = unsafe { GlobalLock(memory) };
    if target.is_null() {
        let error = io::Error::last_os_error();
        // SAFETY: the block is unlocked and nobody else knows it.
        let _ = unsafe { GlobalFree(Some(memory)) };
        return Err(error);
    }
    // SAFETY: the locked block is at least `bytes.len()` bytes long and cannot
    // overlap a Rust slice.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), target.cast(), bytes.len()) };
    // SAFETY: balances the lock above. It reports "no error" as an error when
    // the lock count reaches zero, so the result is ignored.
    let _ = unsafe { GlobalUnlock(memory) };
    Ok(memory)
}

/// Puts `paths` on the clipboard as copied files (`CF_HDROP`), the data staying
/// there after the process exits.
///
/// An empty list is refused, as by `Clipboard.SetFileDropList`.
pub fn set_clipboard_files<S: AsRef<str>>(paths: &[S]) -> io::Result<()> {
    if paths.is_empty() || paths.iter().any(|path| path.as_ref().is_empty()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the file list and its entries must not be empty",
        ));
    }
    let block = drop_files(paths);
    let owner = Owner::new()?;
    let clipboard = Clipboard::open(&owner)?;
    clipboard.replace_with_files(&block)
}

#[cfg(test)]
mod tests {
    use windows::Win32::System::DataExchange::GetClipboardData;
    use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};

    use super::*;

    fn read_back() -> Vec<String> {
        let owner = Owner::new().expect("window");
        let _open = Clipboard::open(&owner).expect("open");
        // SAFETY: the clipboard is open; the handle stays owned by the system.
        let handle = unsafe { GetClipboardData(u32::from(CF_HDROP.0)) }.expect("CF_HDROP");
        let drop = HDROP(handle.0);
        // SAFETY: `drop` is a valid CF_HDROP handle while the clipboard is open.
        let count = unsafe { DragQueryFileW(drop, u32::MAX, None) };
        (0..count)
            .map(|index| {
                let mut buffer = vec![0u16; 4096];
                // SAFETY: as above, with a writable buffer.
                let length = unsafe { DragQueryFileW(drop, index, Some(&mut buffer)) };
                String::from_utf16(&buffer[..length as usize]).expect("UTF-16")
            })
            .collect()
    }

    #[test]
    fn round_trips_unicode_and_long_paths() {
        let long = format!(r"C:\{}\x.mp3", "long folder ".repeat(40));
        let paths = [
            r"C:\a b\été ☃ 𝄞.png".to_owned(),
            r"\\server\share\f.ogg".to_owned(),
            long,
        ];
        set_clipboard_files(&paths).expect("set");
        assert_eq!(read_back(), paths);
    }

    #[test]
    fn refuses_empty_input() {
        assert!(set_clipboard_files::<&str>(&[]).is_err());
        assert!(set_clipboard_files(&[""]).is_err());
    }

    #[test]
    fn block_layout() {
        let block = drop_files(&["A"]);
        assert_eq!(&block[..4], &20u32.to_le_bytes());
        assert_eq!(&block[16..20], &1u32.to_le_bytes());
        assert_eq!(&block[20..], &[65, 0, 0, 0, 0, 0]);
    }
}
