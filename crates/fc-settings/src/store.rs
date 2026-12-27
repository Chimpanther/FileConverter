//! The documents on disk (`SettingsService.cs`).

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use fc_core::{ConversionPreset, Settings};

use crate::error::Error;
use crate::preset::{read_presets, write_presets};
use crate::reference::{PresetReference, preset_references};
use crate::registry::Registry;
use crate::settings::{LoadContext, read_settings, write_settings};
use crate::xml::decode;

const USER_SETTINGS: &str = "Settings.user.xml";
const DEFAULT_SETTINGS: &str = "Settings.default.xml";
const REGISTRY: &str = "Registry.xml";

/// Reads a document file as text.
///
/// # Errors
///
/// [`Error::Io`] when the file cannot be read.
pub fn read_text(path: &Path) -> Result<String, Error> {
    let bytes = fs::read(path).map_err(Error::io(path))?;
    Ok(decode(&bytes).into_owned())
}

/// Replaces `path` with `contents` so that a reader, or a crash, sees either the
/// old file or the new one (DECISIONS V11). The folder is created if needed.
///
/// # Errors
///
/// [`Error::Io`] when the file cannot be written; `path` is then unchanged.
pub fn write_atomically(path: &Path, contents: &[u8]) -> Result<(), Error> {
    static SEQUENCE: AtomicU32 = AtomicU32::new(0);

    if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(folder).map_err(Error::io(folder))?;
    }

    // Unique per process and call, so concurrent writers do not share it.
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(format!(
        ".{}-{}.tmp",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let temporary = path.with_file_name(name);

    let replace = || -> io::Result<()> {
        let mut file = File::create_new(&temporary)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)
    };
    replace().map_err(|source| {
        // Best effort: the write error is the one worth reporting.
        let _ = fs::remove_file(&temporary);
        Error::io(path)(source)
    })
}

/// Reads an exported preset file. See [`read_presets`].
///
/// # Errors
///
/// When the file cannot be read or is not a preset document.
pub fn import_presets(path: &Path, default_name: &str) -> Result<Vec<ConversionPreset>, Error> {
    read_presets(&read_text(path)?, default_name).map_err(Error::in_file(path))
}

/// Writes `presets` to an export file. Nothing is written when they cannot be
/// serialised.
///
/// # Errors
///
/// When a preset cannot be written as XML or the file cannot be replaced.
pub fn export_presets(path: &Path, presets: &[ConversionPreset]) -> Result<(), Error> {
    write_atomically(path, write_presets(presets)?.as_bytes())
}

/// Why [`SettingsStore::load`] produced no settings.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// The user's file is there but cannot be loaded. The original asks
    /// whether to delete it: on yes call
    /// [`SettingsStore::delete_user_settings`] and load again, on no carry on
    /// without settings.
    #[error("the user settings cannot be loaded")]
    CorruptUserSettings(#[source] Error),

    /// There is no user file and the shipped defaults are not there either.
    #[error("default settings not found at '{}'", path.display())]
    MissingDefaultSettings { path: PathBuf },

    /// The shipped defaults cannot be loaded.
    #[error("the default settings cannot be loaded")]
    InvalidDefaultSettings(#[source] Error),

    /// Migrated or merged settings could not be saved.
    #[error("the settings cannot be saved")]
    Save(#[source] Error),

    /// The post-installation step could not remove an unreadable user file.
    #[error("the unreadable user settings cannot be removed")]
    Delete(#[source] Error),
}

/// The settings files of one user and one installation.
#[derive(Debug, Clone)]
pub struct SettingsStore {
    user_data_dir: PathBuf,
    application_dir: PathBuf,
}

impl SettingsStore {
    /// `user_data_dir` is `%LocalAppData%\FileConverter`; `application_dir`
    /// holds the executable and `Settings.default.xml`.
    pub fn new(user_data_dir: impl Into<PathBuf>, application_dir: impl Into<PathBuf>) -> Self {
        Self {
            user_data_dir: user_data_dir.into(),
            application_dir: application_dir.into(),
        }
    }

    pub fn user_settings_path(&self) -> PathBuf {
        self.user_data_dir.join(USER_SETTINGS)
    }

    pub fn default_settings_path(&self) -> PathBuf {
        self.application_dir.join(DEFAULT_SETTINGS)
    }

    pub fn registry_path(&self) -> PathBuf {
        self.user_data_dir.join(REGISTRY)
    }

    /// The user's settings, or the shipped defaults when the user has none.
    /// A file from another version is migrated and saved at once. Loading the
    /// defaults writes nothing.
    ///
    /// # Errors
    ///
    /// See [`LoadError`]; only [`LoadError::CorruptUserSettings`] is a question
    /// for the user.
    pub fn load(&self, context: &LoadContext<'_>) -> Result<Settings, LoadError> {
        let user = self.user_settings_path();
        if !user.is_file() {
            return self.load_defaults(context);
        }

        let mut settings = load_file(&user, context).map_err(LoadError::CorruptUserSettings)?;
        if settings.migrate() {
            self.save(&settings).map_err(LoadError::Save)?;
        }
        Ok(settings)
    }

    fn load_defaults(&self, context: &LoadContext<'_>) -> Result<Settings, LoadError> {
        let path = self.default_settings_path();
        if !path.is_file() {
            return Err(LoadError::MissingDefaultSettings { path });
        }
        load_file(&path, context).map_err(LoadError::InvalidDefaultSettings)
    }

    /// Removes the user's file; it is not an error if there is none.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] when the file cannot be removed.
    pub fn delete_user_settings(&self) -> Result<(), Error> {
        let path = self.user_settings_path();
        match fs::remove_file(&path) {
            Err(source) if source.kind() != io::ErrorKind::NotFound => Err(Error::io(path)(source)),
            _ => Ok(()),
        }
    }

    /// Replaces the user's file. On failure the previous file is left as it
    /// was (DECISIONS V11).
    ///
    /// # Errors
    ///
    /// When the settings cannot be written as XML or the file cannot be
    /// replaced.
    pub fn save(&self, settings: &Settings) -> Result<(), Error> {
        let xml = write_settings(settings)?;
        write_atomically(&self.user_settings_path(), xml.as_bytes())
    }

    /// The `--post-install-init` step: the user's own presets are kept, the
    /// shipped ones are replaced by the current defaults, and the result is
    /// saved. A user file that cannot be loaded is deleted without asking.
    ///
    /// The original runs [`load`](Self::load) just before this, which is where
    /// the question about a corrupt file appears; the caller does the same.
    ///
    /// # Errors
    ///
    /// When the defaults cannot be loaded (nothing is changed) or the result
    /// cannot be saved.
    pub fn post_install(&self, context: &LoadContext<'_>) -> Result<(), LoadError> {
        let defaults = self.load_defaults(context)?;

        let path = self.user_settings_path();
        let mut user = None;
        if path.is_file() {
            match load_file(&path, context) {
                Ok(settings) => user = Some(settings),
                Err(_) => self.delete_user_settings().map_err(LoadError::Delete)?,
            }
        }

        self.save(&Settings::post_install(user, defaults))
            .map_err(LoadError::Save)
    }

    /// The presets the Explorer extension shows: from the user's file, or from
    /// the defaults when that one is missing or unreadable.
    ///
    /// # Errors
    ///
    /// The failure for the default file, when neither can be read.
    pub fn preset_references(&self) -> Result<Vec<PresetReference>, Error> {
        let read =
            |path: PathBuf| preset_references(&read_text(&path)?).map_err(Error::in_file(path));
        read(self.user_settings_path()).or_else(|_| read(self.default_settings_path()))
    }

    /// The contents of `Registry.xml`; empty when there is no file.
    ///
    /// # Errors
    ///
    /// When the file cannot be loaded. The original logs this and continues
    /// with [`Registry::default`].
    pub fn load_registry(&self) -> Result<Registry, Error> {
        let path = self.registry_path();
        if !path.is_file() {
            return Ok(Registry::default());
        }
        Registry::from_xml(&read_text(&path)?).map_err(Error::in_file(path))
    }

    /// Replaces `Registry.xml`.
    ///
    /// # Errors
    ///
    /// When the entries cannot be written as XML or the file cannot be
    /// replaced.
    pub fn save_registry(&self, registry: &Registry) -> Result<(), Error> {
        write_atomically(&self.registry_path(), registry.to_xml()?.as_bytes())
    }
}

fn load_file(path: &Path, context: &LoadContext<'_>) -> Result<Settings, Error> {
    read_settings(&read_text(path)?, context).map_err(Error::in_file(path))
}
