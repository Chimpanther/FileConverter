//! File time stamps.

use std::fs::{self, File, FileTimes};
use std::io;
use std::os::windows::fs::FileTimesExt;
use std::path::Path;

/// Copies the creation, last access and last write times of `from` onto `to`.
///
/// As `File.GetCreationTimeUtc` and friends, the times of a link are those of
/// the link itself. A read-only or missing target is an error, which the
/// original only logs.
pub(crate) fn copy_file_times(from: &Path, to: &Path) -> io::Result<()> {
    let source = fs::symlink_metadata(from)?;
    let times = FileTimes::new()
        .set_created(source.created()?)
        .set_accessed(source.accessed()?)
        .set_modified(source.modified()?);
    File::options().write(true).open(to)?.set_times(times)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::*;
    use crate::test_dir::TestDir;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    #[test]
    fn copies_all_three_times_and_keeps_the_content() {
        let dir = TestDir::new("times");
        let (from, to) = (dir.join("entrée ☃.txt"), dir.join("sortie.txt"));
        fs::write(&from, "a").expect("source");
        fs::write(&to, "content").expect("target");
        File::options()
            .write(true)
            .open(&from)
            .and_then(|file| {
                file.set_times(
                    FileTimes::new()
                        .set_created(at(1_000_000_000))
                        .set_accessed(at(1_100_000_000))
                        .set_modified(at(1_200_000_000)),
                )
            })
            .expect("source times");

        copy_file_times(&from, &to).expect("copy");

        let target = fs::metadata(&to).expect("metadata");
        assert_eq!(target.modified().expect("modified"), at(1_200_000_000));
        assert_eq!(target.accessed().expect("accessed"), at(1_100_000_000));
        // Compared with what the source reports, not with the value set: Wine
        // keeps no creation time of its own and derives it from the last write.
        let source_created = fs::metadata(&from).and_then(|meta| meta.created());
        assert_eq!(
            target.created().expect("created"),
            source_created.expect("created")
        );
        assert_eq!(fs::read_to_string(&to).expect("content"), "content");
    }

    #[test]
    fn missing_source_or_target_is_an_error_and_creates_nothing() {
        let dir = TestDir::new("times-missing");
        let present = dir.join("present");
        fs::write(&present, "x").expect("file");
        let absent = dir.join("absent");

        assert!(copy_file_times(&absent, &present).is_err());
        assert!(copy_file_times(&present, &absent).is_err());
        assert!(!absent.exists());
    }
}
