//! Windows path handling with .NET `System.IO.Path` semantics, on strings.
//!
//! `std::path` differs in ways users can observe (`.mp3` has an extension in
//! .NET, none in `std`), so the original rules are reproduced here. Working on
//! strings also makes the rules testable on any host.

use std::sync::LazyLock;

use regex_lite::Regex;

static VALID_PATH: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"^(?:\\\\[^\\/:*?"<>|\r\n]+\\|[a-zA-Z]:\\)(?:[^\\/:*?"<>|\r\n]+\\)*[^.\\/:*?"<>|\r\n][^\\/:*?"<>|\r\n]*$"#,
    )
    .expect("static pattern")
});
static DRIVE_LETTER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[a-zA-Z]:\\").expect("static pattern"));
static CDA_TRACK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[a-zA-Z]:\\Track([0-9]+)\.cda").expect("static pattern"));

fn is_separator(c: char) -> bool {
    c == '\\' || c == '/'
}

/// Byte index where the file name starts.
fn file_name_start(path: &str) -> usize {
    path.rfind(|c| is_separator(c) || c == ':')
        .map_or(0, |index| index + 1)
}

/// The last path component (`Path.GetFileName`).
pub fn file_name(path: &str) -> &str {
    &path[file_name_start(path)..]
}

/// The extension including its dot, or `""` (`Path.GetExtension`).
pub fn extension(path: &str) -> &str {
    let name = file_name(path);
    match name.rfind('.') {
        Some(index) if index + 1 < name.len() => &name[index..],
        _ => "",
    }
}

/// The extension without its dot, or `""`.
pub fn extension_without_dot(path: &str) -> &str {
    extension(path).get(1..).unwrap_or("")
}

/// The path with its extension removed.
pub fn without_extension(path: &str) -> &str {
    &path[..path.len() - extension(path).len()]
}

/// The file name without extension.
pub fn file_stem(path: &str) -> &str {
    without_extension(file_name(path))
}

/// Length of the root prefix: `C:\`, `C:`, `\`, or `\\server\share`.
fn root_length(path: &str) -> usize {
    let bytes = path.as_bytes();
    let sep = |i: usize| bytes.get(i).is_some_and(|&b| b == b'\\' || b == b'/');
    if sep(0) && sep(1) {
        let mut separators = 0;
        for (index, byte) in bytes.iter().enumerate().skip(2) {
            if *byte == b'\\' || *byte == b'/' {
                separators += 1;
                if separators == 2 {
                    return index;
                }
            }
        }
        return path.len();
    }
    if sep(0) {
        return 1;
    }
    if bytes.len() >= 2 && bytes[1] == b':' && bytes[0].is_ascii_alphabetic() {
        return if sep(2) { 3 } else { 2 };
    }
    0
}

/// Converts `/` to `\` and collapses repeated separators, keeping a UNC prefix.
fn normalize_separators(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    let unc = path.len() >= 2 && path.chars().take(2).all(is_separator);
    for c in path.chars() {
        if is_separator(c) {
            let keep = !out.ends_with('\\') || (unc && out.len() == 1);
            if keep {
                out.push('\\');
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// The containing directory (`Path.GetDirectoryName`); `None` for a root.
pub fn directory_name(path: &str) -> Option<String> {
    let root = root_length(path);
    if path.len() <= root {
        return None;
    }
    let mut end = path
        .rfind(is_separator)
        .map_or(root, |index| index.max(root));
    while end > root && is_separator(path.as_bytes()[end - 1] as char) {
        end -= 1;
    }
    Some(normalize_separators(&path[..end]))
}

/// Appends `name` to `directory` with a single separator.
pub fn join(directory: &str, name: &str) -> String {
    if directory.is_empty() || directory.ends_with(is_separator) {
        format!("{directory}{name}")
    } else {
        format!("{directory}\\{name}")
    }
}

/// Whether an output path is acceptable: rooted on a drive or share, without
/// forbidden characters, and with a file name not starting with a dot.
pub fn is_valid(path: &str) -> bool {
    // .NET's `$` also matches before one trailing newline.
    VALID_PATH.is_match(path.strip_suffix('\n').unwrap_or(path))
}

/// The first `X:\` found in the path.
pub fn drive_root(path: &str) -> Option<&str> {
    DRIVE_LETTER.find(path).map(|m| m.as_str())
}

/// Track number of an audio-CD entry such as `E:\Track03.cda`.
pub fn cda_track_number(path: &str) -> Option<u32> {
    CDA_TRACK.captures(path)?.get(1)?.as_str().parse().ok()
}

/// Appends ` (2)`, ` (3)`, … until the path neither exists nor is reserved.
///
/// Reserved names compare case-sensitively, as in the original; `exists`
/// decides how the filesystem compares.
pub fn unique_path(path: &str, reserved: &[String], exists: impl Fn(&str) -> bool) -> String {
    let base = without_extension(path);
    let ext = extension(path);
    let mut candidate = path.to_owned();
    let mut index: u32 = 2;
    while exists(&candidate) || reserved.contains(&candidate) {
        candidate = format!("{base} ({index}){ext}");
        index += 1;
    }
    candidate
}
