//! User-facing strings of File Converter.
//!
//! [`Strings`] looks up the translated resources generated from the original
//! `.resx` files, [`LANGUAGES`] is the list offered in the settings window, and
//! [`english`] holds the text the original hard-codes in English.
//!
//! ```
//! use fc_i18n::{Key, Strings};
//!
//! let strings = Strings::for_culture("fr-FR");
//! assert_eq!(strings.get(Key::ConversionStateDone), "Réussi");
//! ```

pub mod english;
mod language;
mod strings;
mod tables;

pub use language::{LANGUAGE_NAMES, LANGUAGES, Language, language_label};
pub use strings::Strings;
pub use tables::Key;
