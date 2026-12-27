//! `FileConverterExtension.dll`, the Explorer context menu of FileConverter.
//!
//! It only reads preset names and input types, shows the menu and starts
//! `FileConverter.exe`; conversions never run inside Explorer. The menu rules
//! are platform independent ([`menu`], [`command`], [`presets`], [`icon`]) and
//! checked against `tests/golden/menu.json`. The COM server around them exists
//! on Windows only and exports `DllGetClassObject` and `DllCanUnloadNow`.
//! Registration belongs to `fc-windows`.

// The library is named after the file it builds.
#![allow(non_snake_case)]

pub mod command;
pub mod icon;
pub mod menu;
pub mod presets;

#[cfg(windows)]
#[allow(unsafe_code)]
mod com;

#[cfg(windows)]
pub use com::CLSID;
