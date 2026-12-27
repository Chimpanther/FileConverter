//! Progress on the taskbar button.

use std::io;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    ITaskbarList3, TBPF_ERROR, TBPF_NOPROGRESS, TBPF_NORMAL, TaskbarList,
};

use crate::com::ComApartment;

/// The states the conversion window uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TaskbarState {
    /// No indicator.
    #[default]
    None,
    /// Green.
    Normal,
    /// Red.
    Error,
}

/// Parts in the value sent to the taskbar.
const SCALE: u16 = 1000;

/// The taskbar of the thread that created it; keep it on the GUI thread.
#[derive(Debug)]
pub struct Taskbar {
    // Field order matters: the interface is released before COM is.
    list: ITaskbarList3,
    _apartment: ComApartment,
}

impl Taskbar {
    pub fn new() -> io::Result<Self> {
        let apartment = ComApartment::single_threaded();
        // SAFETY: COM is initialised on this thread for as long as `apartment`
        // lives, which covers the returned interface.
        let list: ITaskbarList3 =
            unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }?;
        // SAFETY: `list` is a live interface; `HrInit` must precede other calls.
        unsafe { list.HrInit() }?;
        Ok(Self {
            list,
            _apartment: apartment,
        })
    }

    /// Updates the button of the window `hwnd`. `fraction` is between 0 and 1
    /// and ignored for [`TaskbarState::None`]. An unknown window is an error.
    pub fn set(&self, hwnd: isize, state: TaskbarState, fraction: f32) -> io::Result<()> {
        let hwnd = HWND(std::ptr::with_exposed_provenance_mut(hwnd as usize));
        let flag = match state {
            TaskbarState::None => TBPF_NOPROGRESS,
            TaskbarState::Normal => TBPF_NORMAL,
            TaskbarState::Error => TBPF_ERROR,
        };
        // SAFETY: a window handle is only an identifier to the taskbar, which
        // validates it; no memory is reached through it.
        unsafe { self.list.SetProgressState(hwnd, flag) }?;
        if state != TaskbarState::None {
            // NaN and negative values become 0.
            let done = (fraction.clamp(0.0, 1.0) * f32::from(SCALE)) as u64;
            // SAFETY: as above.
            unsafe { self.list.SetProgressValue(hwnd, done, u64::from(SCALE)) }?;
        }
        Ok(())
    }
}
