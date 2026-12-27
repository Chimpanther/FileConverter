//! Everything FileConverter asks of Windows.
//!
//! [`WindowsPlatform`] implements [`fc_engine::platform::Platform`] for the
//! conversion engines. The free functions serve the application. The shell
//! extension does not use this crate: it is loaded into Explorer and reads the
//! registry and shows its messages itself (`fc-shell`, `com/host.rs`).
//!
//! Together with the COM module of `fc-shell`, this is the only crate that may
//! use `unsafe`. Modules opt in one by one below; the public API is safe.
//!
//! The crate is empty on other operating systems.
#![cfg(windows)]

#[allow(unsafe_code)]
mod admin;
mod cd;
#[allow(unsafe_code)]
mod cd_device;
#[allow(unsafe_code)]
mod clipboard;
#[allow(unsafe_code)]
mod clock;
#[allow(unsafe_code)]
mod com;
#[allow(unsafe_code)]
mod console;
#[allow(unsafe_code)]
mod dialog;
mod files;
#[allow(unsafe_code)]
mod folders;
#[allow(unsafe_code)]
mod locale;
mod office;
mod platform;
#[allow(unsafe_code)]
mod proxy;
#[allow(unsafe_code)]
mod registry;
#[allow(unsafe_code)]
mod session_end;
#[allow(unsafe_code)]
mod shell;
#[allow(unsafe_code)]
mod shell_extension;
#[allow(unsafe_code)]
mod taskbar;
#[cfg(test)]
mod test_dir;
#[cfg(test)]
mod test_key;
#[allow(unsafe_code)]
mod wide;

pub use clipboard::set_clipboard_files;
pub use console::attach_parent_console;
pub use dialog::{ask_yes_no, show_error};
pub use folders::user_data_dir;
pub use locale::ui_culture_name;
pub use platform::WindowsPlatform;
pub use proxy::{AutoProxy, Route};
pub use session_end::SessionEndListener;
pub use shell::shell_open;
pub use shell_extension::{
    RegistrationError, SHELL_EXTENSION_CLSID, register_shell_extension, unregister_shell_extension,
};
pub use taskbar::{Taskbar, TaskbarState};
