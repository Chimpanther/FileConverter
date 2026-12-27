//! The command lines that start `FileConverter.exe`
//! (`FileConverterExtension.cs`: `ConvertFiles`, `OpenSettings`).
//!
//! Text is UTF-16, the form the shell delivers paths in and the form .NET
//! measures.

use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// Arguments of "Configure presets...".
pub const SETTINGS_ARGUMENT: &str = "--settings";

/// An argument string of this many UTF-16 units or more is replaced by a list
/// file.
const MAXIMUM_ARGUMENTS_LENGTH: usize = 8000;

const LIST_NAME: &str = "file-converter-input-list";

/// `--conversion-preset  "name"`, two spaces included. Nothing is escaped.
fn preset_argument(preset: &str) -> Vec<u16> {
    "--conversion-preset  \""
        .encode_utf16()
        .chain(preset.encode_utf16())
        .chain("\"".encode_utf16())
        .collect()
}

fn push_quoted(line: &mut Vec<u16>, value: &[u16]) {
    line.extend(" \"".encode_utf16());
    line.extend_from_slice(value);
    line.extend("\"".encode_utf16());
}

/// The arguments naming every path, or `None` when they are too long and a list
/// file is needed.
pub fn inline_arguments(preset: &str, paths: &[Vec<u16>]) -> Option<Vec<u16>> {
    let mut line = preset_argument(preset);
    for path in paths {
        push_quoted(&mut line, path);
        if line.len() >= MAXIMUM_ARGUMENTS_LENGTH {
            return None;
        }
    }
    Some(line)
}

/// The arguments naming the list file.
pub fn list_arguments(preset: &str, list: &[u16]) -> Vec<u16> {
    let mut line = preset_argument(preset);
    line.extend(" --input-files ".encode_utf16());
    push_quoted(&mut line, list);
    line
}

/// One path per line, UTF-8 without a byte order mark, CRLF.
pub fn list_contents(paths: &[Vec<u16>]) -> Vec<u8> {
    let mut contents = String::new();
    for path in paths {
        contents.push_str(&String::from_utf16_lossy(path));
        contents.push_str("\r\n");
    }
    contents.into_bytes()
}

/// Writes a list file under the first free name in `directory`.
///
/// # Errors
///
/// When no file can be created or written there.
pub fn create_list(directory: &Path, contents: &[u8]) -> io::Result<PathBuf> {
    let mut path = directory.join(format!("{LIST_NAME}.txt"));
    let mut index = 0_u32;
    loop {
        match File::create_new(&path) {
            Ok(mut file) => {
                file.write_all(contents)?;
                return Ok(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                index = index.checked_add(1).ok_or(error)?;
                path = directory.join(format!("{LIST_NAME}-{index}.txt"));
            }
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    fn narrow(line: &[u16]) -> String {
        String::from_utf16(line).expect("UTF-16")
    }

    #[test]
    fn spacing_is_that_of_the_original() {
        let line = inline_arguments("A/b c", &[wide(r"C:\x y"), wide(r"C:\z")]).expect("short");
        assert_eq!(
            narrow(&line),
            r#"--conversion-preset  "A/b c" "C:\x y" "C:\z""#
        );
        assert_eq!(
            narrow(&list_arguments("p", &wide(r"C:\t\l.txt"))),
            r#"--conversion-preset  "p" --input-files  "C:\t\l.txt""#
        );
    }

    /// The limit counts UTF-16 units, not bytes or characters.
    #[test]
    fn the_limit_is_8000_utf16_units() {
        // `--conversion-preset  "p"` is 24 units; a path adds 3 and its length.
        let fill = |units: usize| inline_arguments("p", &[vec![u16::from(b'a'); units]]);
        assert_eq!(fill(7999 - 27).map(|line| line.len()), Some(7999));
        assert_eq!(fill(8000 - 27), None);

        let emoji = wide(&"🎉".repeat((8000 - 27) / 2 + 1));
        assert_eq!(inline_arguments("p", &[emoji]), None);
    }

    #[test]
    fn list_names_count_up() {
        let directory = tempfile::tempdir().expect("directory");
        let names: Vec<String> = (0..3)
            .map(|i| {
                let path = create_list(directory.path(), &[b'0' + i]).expect("list");
                assert_eq!(std::fs::read(&path).expect("read"), [b'0' + i]);
                path.file_name()
                    .expect("name")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(
            names,
            [
                "file-converter-input-list.txt",
                "file-converter-input-list-1.txt",
                "file-converter-input-list-2.txt",
            ]
        );
    }

    #[test]
    fn list_is_utf8_with_crlf_and_replaces_lone_surrogates() {
        let contents = list_contents(&[wide("C:\\æ"), vec![0x43, 0xD800]]);
        assert_eq!(contents, "C:\\æ\r\nC\u{FFFD}\r\n".as_bytes());
    }
}
