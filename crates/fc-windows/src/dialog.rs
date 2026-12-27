//! Modal message boxes.

use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    IDYES, MB_ICONERROR, MB_ICONEXCLAMATION, MB_ICONINFORMATION, MB_OK, MB_YESNO,
    MESSAGEBOX_RESULT, MESSAGEBOX_STYLE, MessageBoxW,
};
use windows::core::HSTRING;

/// Shows the box owned by the active window of the calling thread, if any, as
/// WPF's `MessageBox.Show` does.
fn message_box(title: &str, text: &str, style: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    let (title, text) = (HSTRING::from(title), HSTRING::from(text));
    // SAFETY: `GetActiveWindow` has no preconditions and may return null.
    let owner = unsafe { GetActiveWindow() };
    // SAFETY: both strings are NUL terminated and live across the call; the
    // owner is null or a window of this thread.
    unsafe { MessageBoxW((!owner.is_invalid()).then_some(owner), &text, &title, style) }
}

/// An information box with an OK button.
pub fn show_info(title: &str, text: &str) {
    message_box(title, text, MB_OK | MB_ICONINFORMATION);
}

/// An error box with an OK button.
pub fn show_error(title: &str, text: &str) {
    message_box(title, text, MB_OK | MB_ICONERROR);
}

/// A box with no title and no icon, as `System.Windows.Forms.MessageBox.Show(text)`
/// in the Explorer extension.
pub fn show_plain(text: &str) {
    message_box("", text, MB_OK);
}

/// A warning box with Yes and No buttons, Yes being the default. Returns true
/// for Yes.
#[must_use]
pub fn ask_yes_no(title: &str, text: &str) -> bool {
    message_box(title, text, MB_YESNO | MB_ICONEXCLAMATION) == IDYES
}
