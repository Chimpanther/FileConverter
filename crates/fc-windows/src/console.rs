//! Console of the process that started us.

use windows::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

/// Connects standard output to the console of the parent process, so that a
/// window application started from a command prompt can print.
///
/// Returns false when the parent has no console or one is already attached.
pub fn attach_parent_console() -> bool {
    // SAFETY: the call takes a plain process id constant.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) }.is_ok()
}
