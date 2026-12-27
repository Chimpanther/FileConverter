//! Known folders.

use std::io;
use std::path::PathBuf;

use fc_core::template::KnownFolders;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Documents, FOLDERID_LocalAppData, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos,
    KF_FLAG_DEFAULT, SHGetKnownFolderPath,
};
use windows::core::GUID;

/// `Environment.GetFolderPath`: `None` when the folder does not exist.
fn known_folder(id: &GUID) -> Option<String> {
    // SAFETY: `id` is a live GUID and no token is passed, so the current user
    // is queried. On success the result is a NUL-terminated string that we own.
    let path = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None) }.ok()?;
    // SAFETY: `path` is the NUL-terminated string returned above, still alive.
    let text = String::from_utf16_lossy(unsafe { path.as_wide() });
    // SAFETY: the string was allocated by the call above with the COM task
    // allocator and is not used after this point.
    unsafe { CoTaskMemFree(Some(path.0.cast_const().cast())) };
    Some(text)
}

/// The folders behind the `(p:…)` template tokens. A missing folder is an empty
/// string, as in .NET.
pub(crate) fn known_folders() -> KnownFolders {
    let folder = |id| known_folder(id).unwrap_or_default();
    KnownFolders {
        documents: folder(&FOLDERID_Documents),
        music: folder(&FOLDERID_Music),
        videos: folder(&FOLDERID_Videos),
        pictures: folder(&FOLDERID_Pictures),
    }
}

/// `%LocalAppData%\FileConverter`, created when missing.
///
/// Holds the user settings, `Registry.xml` and the diagnostics folders.
pub fn user_data_dir() -> io::Result<PathBuf> {
    let base = known_folder(&FOLDERID_LocalAppData).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "the local application data folder is not available",
        )
    })?;
    let path = PathBuf::from(base).join("FileConverter");
    std::fs::create_dir_all(&path)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_are_existing_directories() {
        let folders = known_folders();
        for path in [
            folders.documents,
            folders.music,
            folders.videos,
            folders.pictures,
        ] {
            assert!(!path.ends_with('\\'), "{path}");
            assert!(std::path::Path::new(&path).is_dir(), "{path}");
        }
    }

    #[test]
    fn user_data_dir_is_under_local_app_data() {
        let path = user_data_dir().expect("user data");
        assert!(path.is_dir());
        assert!(path.ends_with("FileConverter"), "{path:?}");
    }
}
