//! The physical drive, through the CD-ROM and storage device controls
//! documented in the Windows Driver Kit (`ntddcdrm.h`, `ntddstor.h`).

use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, GetDriveTypeW, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::WindowsProgramming::DRIVE_CDROM;
use windows::core::HSTRING;

use crate::cd::{CdDrive, SECTOR_BYTES, TOC_BYTES, Toc};

const IOCTL_CDROM_READ_TOC: u32 = 0x0002_4000;
const IOCTL_CDROM_RAW_READ: u32 = 0x0002_403E;
const IOCTL_STORAGE_CHECK_VERIFY: u32 = 0x002D_4800;
const IOCTL_STORAGE_MEDIA_REMOVAL: u32 = 0x002D_4804;
/// `TRACK_MODE_TYPE::CDDA`.
const CDDA: u32 = 2;
/// Byte offsets of raw reads are expressed with cooked 2048-byte sectors.
const COOKED_SECTOR_BYTES: i64 = 2048;

/// `RAW_READ_INFO`: `LARGE_INTEGER DiskOffset; ULONG SectorCount;
/// TRACK_MODE_TYPE TrackMode`, 16 bytes without padding.
fn raw_read_info(first: i32, sector_count: u32) -> [u8; 16] {
    let mut info = [0; 16];
    info[..8].copy_from_slice(&(i64::from(first) * COOKED_SECTOR_BYTES).to_le_bytes());
    info[8..12].copy_from_slice(&sector_count.to_le_bytes());
    info[12..].copy_from_slice(&CDDA.to_le_bytes());
    info
}

/// The letter of `drive_root` (`E:\`) when it is an optical drive.
///
/// Only upper-case C to Z qualify: the original compares against the list of
/// drive letters it enumerated that way.
pub(crate) fn drive_letter(drive_root: &str) -> Option<char> {
    let letter = drive_root.chars().next()?;
    if !letter.is_ascii_uppercase() || letter < 'C' {
        return None;
    }
    let root = HSTRING::from(format!("{letter}:\\"));
    // SAFETY: `root` is NUL terminated and outlives the call.
    (unsafe { GetDriveTypeW(&root) } == DRIVE_CDROM).then_some(letter)
}

/// An open drive. When opening failed, every operation fails, which the
/// original reports as "not ready".
#[derive(Debug)]
pub(crate) struct DriveHandle {
    handle: Option<HANDLE>,
    locked: bool,
}

impl DriveHandle {
    pub(crate) fn open(letter: char) -> Self {
        Self::open_path(&format!(r"\\.\{letter}:"))
    }

    fn open_path(path: &str) -> Self {
        let path = HSTRING::from(path);
        // SAFETY: `path` is NUL terminated; no security attributes or template.
        let handle = unsafe {
            CreateFileW(
                &path,
                GENERIC_READ.0,
                FILE_SHARE_READ,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        }
        .ok();
        Self {
            handle,
            locked: false,
        }
    }

    /// Issues a device control and returns whether it succeeded.
    fn control(&self, code: u32, input: &[u8], output: &mut [u8]) -> bool {
        let Some(handle) = self.handle else {
            return false;
        };
        let mut returned = 0;
        // SAFETY: the handle is open and synchronous; both buffers are live
        // slices passed with their exact lengths, and `returned` is live.
        unsafe {
            DeviceIoControl(
                handle,
                code,
                (!input.is_empty()).then_some(input.as_ptr().cast()),
                input.len() as u32,
                (!output.is_empty()).then_some(output.as_mut_ptr().cast()),
                output.len() as u32,
                Some(&mut returned),
                None,
            )
        }
        .is_ok()
    }
}

impl CdDrive for DriveHandle {
    fn is_ready(&mut self) -> bool {
        self.control(IOCTL_STORAGE_CHECK_VERIFY, &[], &mut [])
    }

    fn read_toc(&mut self) -> Option<Toc> {
        let mut raw = [0; TOC_BYTES];
        self.control(IOCTL_CDROM_READ_TOC, &[], &mut raw)
            .then(|| Toc::parse(&raw))
    }

    fn set_locked(&mut self, locked: bool) -> bool {
        // PREVENT_MEDIA_REMOVAL is a single BOOLEAN.
        let done = self.control(IOCTL_STORAGE_MEDIA_REMOVAL, &[u8::from(locked)], &mut []);
        if done {
            self.locked = locked;
        }
        done
    }

    fn read_sectors(&mut self, first: i32, buffer: &mut [u8]) -> bool {
        let input = raw_read_info(first, (buffer.len() / SECTOR_BYTES) as u32);
        self.control(IOCTL_CDROM_RAW_READ, &input, buffer)
    }
}

impl Drop for DriveHandle {
    fn drop(&mut self) {
        if self.locked {
            self.set_locked(false);
        }
        if let Some(handle) = self.handle.take() {
            // SAFETY: the handle was opened by us and is closed once.
            let _ = unsafe { CloseHandle(handle) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_optical_drives_with_upper_case_letters_count() {
        // The system drive is never optical.
        assert_eq!(drive_letter(r"C:\"), None);
        for root in ["", r"c:\", r"A:\", r"\\server\share", "1:\\", "é:\\"] {
            assert_eq!(drive_letter(root), None, "{root:?}");
        }
    }

    #[test]
    fn raw_read_request_layout() {
        let info = raw_read_info(13, 7);
        assert_eq!(info[..8], (13i64 * 2048).to_le_bytes());
        assert_eq!(info[8..], [7, 0, 0, 0, 2, 0, 0, 0]);
    }

    #[test]
    fn a_drive_that_cannot_be_opened_is_not_ready() {
        let mut drive = DriveHandle::open_path(r"\\.\FileConverterNoSuchDevice");
        assert!(!drive.is_ready());
        assert!(!drive.set_locked(true));
        assert_eq!(drive.read_toc(), None);
        assert!(!drive.read_sectors(0, &mut [0; SECTOR_BYTES]));
    }
}
