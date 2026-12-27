//! The FileConverter application (`FileConverter.exe`).
//!
//! Everything that decides *what* happens lives in the portable modules and is
//! unit tested on any host: the command line, the preset editor's view model,
//! window lifetime, job rows, the update check and the diagnostics files. The
//! `gui` module, built for Windows only, draws them with Slint and connects
//! them to Windows.

pub mod animation;
pub mod cli;
pub mod conversion;
pub mod diagnostics;
pub mod editor;
pub mod format;
pub mod input_types;
pub mod markdown;
pub mod navigation;
pub mod preset_tree;
pub mod session;
pub mod startup;
pub mod upgrade;

#[cfg(windows)]
pub mod gui;
