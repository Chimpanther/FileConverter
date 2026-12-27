//! `Registry.xml`, a small key/value store kept next to the settings
//! (`Registry.cs`). It is unrelated to the Windows registry.

use crate::error::Error;
use crate::xml::{self, Writer};

const LAST_UPDATE_CHECK_DATE: &str = "LastUpdateCheckDate";
const IMPORT_INITIAL_FOLDER: &str = "ImportInitialFolder";

/// The entries in file order. An entry read with no text has no value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Registry {
    entries: Vec<(String, Option<String>)>,
}

impl Registry {
    /// Reads a `<Registry>` document. Entries without a key are skipped and the
    /// first of two entries with one key wins.
    ///
    /// # Errors
    ///
    /// When the text is not a well-formed `<Registry>` document. The original
    /// then continues with an empty store.
    pub fn from_xml(xml: &str) -> Result<Self, Error> {
        let document = xml::parse(xml)?;
        let root = xml::root(&document, "Registry")?;
        let mut registry = Self::default();
        for (_, node) in xml::elements(root).filter(|&(name, _)| name == "Entry") {
            let Some(key) = xml::attribute(node, "Key") else {
                continue;
            };
            if registry.position(key).is_some() {
                continue;
            }

            let mut value = None::<String>;
            for child in node.children() {
                if child.is_element() {
                    // The serialiser keeps only the text after the last
                    // unknown element.
                    value = None;
                } else if child.is_text()
                    && let Some(text) = xml::significant_text(child)
                {
                    value.get_or_insert_default().push_str(&text);
                }
            }
            registry.entries.push((key.to_owned(), value));
        }
        Ok(registry)
    }

    /// The document for these entries.
    ///
    /// # Errors
    ///
    /// [`Error::Unwritable`] when a string holds a character XML cannot carry.
    pub fn to_xml(&self) -> Result<String, Error> {
        let mut writer = Writer::new();
        writer.root("Registry", &[], !self.entries.is_empty(), |writer| {
            for (key, value) in &self.entries {
                if let Some(value) = value {
                    writer.text("Entry", &[("Key", key)], value)?;
                }
            }
            // The original sizes its array by the number of keys, so each
            // entry without a value leaves an empty element at the end.
            for _ in self.entries.iter().filter(|(_, value)| value.is_none()) {
                writer.element("Entry", &[], false, |_| Ok(()))?;
            }
            Ok(())
        })?;
        Ok(writer.finish())
    }

    /// The raw value of a key.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries[self.position(key)?].1.as_deref()
    }

    /// Replaces a value, or appends a new entry.
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = Some(value.into());
        match self.position(key) {
            Some(index) => self.entries[index].1 = value,
            None => self.entries.push((key.to_owned(), value)),
        }
    }

    /// When the update check last succeeded, as a Windows `FILETIME`. `None`
    /// when absent or not an integer.
    pub fn last_update_check_date(&self) -> Option<i64> {
        self.get(LAST_UPDATE_CHECK_DATE)?.trim().parse().ok()
    }

    pub fn set_last_update_check_date(&mut self, file_time: i64) {
        self.set(LAST_UPDATE_CHECK_DATE, file_time.to_string());
    }

    /// The folder the preset import and export dialogs start in.
    pub fn import_initial_folder(&self) -> Option<&str> {
        self.get(IMPORT_INITIAL_FOLDER)
    }

    pub fn set_import_initial_folder(&mut self, folder: impl Into<String>) {
        self.set(IMPORT_INITIAL_FOLDER, folder);
    }

    fn position(&self, key: &str) -> Option<usize> {
        self.entries.iter().position(|(k, _)| k == key)
    }
}
