//! File operations with the behaviour of the .NET calls the original makes.
//!
//! Paths are the Windows path strings the domain model works with.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

use fc_core::winpath;

/// `File.Exists`: directories do not count.
pub(crate) fn is_file(path: &str) -> bool {
    !path.is_empty() && Path::new(path).is_file()
}

/// `PathHelpers.GenerateUniquePath`.
pub(crate) fn unique_path(path: &str, reserved: &[String]) -> String {
    winpath::unique_path(path, reserved, is_file)
}

/// The cumulative folders that must exist for `path`: everything below its
/// drive or server, without the file name.
fn folders_of(path: &str) -> impl Iterator<Item = &str> {
    // `X:\` or `\\server\`.
    let root = if let Some(share) = path.strip_prefix("\\\\") {
        share.find('\\').map(|end| end + 3)
    } else if path.get(1..3) == Some(":\\") {
        Some(3)
    } else {
        None
    };
    path.match_indices('\\')
        .map(|(index, _)| index + 1)
        .filter(move |&end| root.is_some_and(|root| end > root))
        .map(move |end| &path[..end])
}

/// `PathHelpers.CreateFolders`: creates the missing folders below the drive or
/// server, one level at a time.
pub(crate) fn create_folders(path: &str) -> io::Result<()> {
    for folder in folders_of(path) {
        if !Path::new(folder).is_dir() {
            std::fs::create_dir(folder)?;
        }
    }
    Ok(())
}

/// `File.Move`: unlike `rename`, never replaces an existing file.
pub(crate) fn move_file(from: &str, to: &str) -> io::Result<()> {
    if Path::new(to).exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Cannot create a file when that file already exists.",
        ));
    }
    std::fs::rename(from, to)
}

/// Opens `path` emptied, the way the original holds an image it is writing:
/// until the file is closed, others can read it but, on Windows, neither write
/// nor delete it.
pub(crate) fn claim(path: &str) -> io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        const FILE_SHARE_READ: u32 = 1;
        options.share_mode(FILE_SHARE_READ);
    }
    options.open(path)
}

/// `File.Delete`: a missing file is not an error, a read-only file is.
pub(crate) fn delete_file(path: &str) -> io::Result<()> {
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.permissions().readonly() => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("Access to the path '{path}' is denied."),
        )),
        Ok(_) => std::fs::remove_file(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folders(path: &str) -> Vec<&str> {
        folders_of(path).collect()
    }

    #[cfg(windows)]
    #[test]
    fn a_claimed_file_has_one_writer_and_cannot_be_deleted() {
        let file = std::env::temp_dir().join(format!("fc-claim-{}.png", std::process::id()));
        let path = file.to_string_lossy().into_owned();
        std::fs::write(&path, "old").unwrap();
        let held = claim(&path).unwrap();
        assert!(claim(&path).is_err());
        assert!(delete_file(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"");
        drop(held);
        drop(claim(&path).unwrap());
        delete_file(&path).unwrap();
    }

    #[test]
    fn folders_below_the_drive_or_server() {
        assert_eq!(folders("C:\\a\\b\\c.mp3"), ["C:\\a\\", "C:\\a\\b\\"]);
        assert!(folders("C:\\c.mp3").is_empty());
        assert_eq!(
            folders("\\\\server\\share\\d\\c.mp3"),
            ["\\\\server\\share\\", "\\\\server\\share\\d\\"]
        );
        assert!(folders("relative\\c.mp3").is_empty());
    }
}
