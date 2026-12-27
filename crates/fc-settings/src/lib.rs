//! The XML documents FileConverter reads and writes, and the flows around them.
//!
//! The original serialises with .NET `XmlSerializer`. Users may roll back to it
//! (DECISIONS D9), so reading keeps its tolerance and strictness, and writing
//! reproduces its bytes. Behaviour is checked against `tests/golden/` (recorded
//! by `tests/oracle`) and `crates/fc-settings/tests/golden/` (recorded by
//! `tests/probe`).
//!
//! | Document | Read | Write |
//! |---|---|---|
//! | `Settings.user.xml`, `Settings.default.xml` | [`read_settings`] | [`write_settings`] |
//! | Preset import and export (`<Presets>`) | [`read_presets`] | [`write_presets`] |
//! | The Explorer extension's view of the settings | [`preset_references`] | |
//! | `Registry.xml` | [`Registry::from_xml`] | [`Registry::to_xml`] |
//! | `version.xml` | [`read_version_file`] | |
//!
//! [`SettingsStore`] ties these to the files on disk.
//!
//! Every reader takes text. Use [`decode`] or [`read_text`] to get it from
//! bytes the way the original does.

mod culture;
mod error;
mod preset;
mod reference;
mod registry;
mod settings;
mod store;
mod version_file;
mod xml;

pub use error::Error;
pub use preset::{read_presets, write_presets};
pub use reference::{PresetReference, preset_references};
pub use registry::Registry;
pub use settings::{LoadContext, read_settings, write_settings};
pub use store::{
    LoadError, SettingsStore, export_presets, import_presets, read_text, write_atomically,
};
pub use version_file::{VersionFile, read_version_file};
pub use xml::decode;
