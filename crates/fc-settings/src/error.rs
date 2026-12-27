//! Errors shared by all documents.

use std::io;
use std::path::PathBuf;

/// Why a document could not be read or written.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A file system operation failed.
    #[error("cannot access '{}'", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    /// The document at `path` was read but not accepted.
    #[error("invalid document '{}'", path.display())]
    File {
        path: PathBuf,
        #[source]
        source: Box<Error>,
    },

    /// The text is not well-formed XML.
    #[error("malformed XML")]
    Xml(#[from] roxmltree::Error),

    /// Only XML 1.0 is supported.
    #[error("unsupported XML version")]
    XmlVersion,

    /// The root element is not the one this kind of document has.
    #[error("the root element is not <{expected}>")]
    Root { expected: &'static str },

    /// An element that holds text has child elements.
    #[error("<{element}> must contain only text")]
    ElementContent { element: String },

    /// A value does not have the form its element or attribute requires.
    #[error("invalid value '{value}' for {name}")]
    Value { name: &'static str, value: String },

    /// A `<Settings>` entry lacks its `Key` or `Value` attribute.
    #[error("a preset setting has no key or no value")]
    IncompleteSetting,

    /// A string holds a character XML 1.0 cannot represent.
    #[error("the character U+{:04X} cannot be written to XML", u32::from(*.0))]
    Unwritable(char),
}

impl Error {
    pub(crate) fn value(name: &'static str, value: &str) -> Self {
        Self::Value {
            name,
            value: value.to_owned(),
        }
    }

    pub(crate) fn io(path: impl Into<PathBuf>) -> impl FnOnce(io::Error) -> Self {
        let path = path.into();
        move |source| Self::Io { path, source }
    }

    pub(crate) fn in_file(path: impl Into<PathBuf>) -> impl FnOnce(Self) -> Self {
        let path = path.into();
        move |source| Self::File {
            path,
            source: Box::new(source),
        }
    }
}
