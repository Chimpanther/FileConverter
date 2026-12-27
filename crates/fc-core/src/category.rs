//! Input extension categories and input/output compatibility
//! (`Helpers.cs` in the original).

use crate::output::OutputType;

/// Extensions offered in the preset editor. `xcf` is deliberately absent even
/// though it is an image extension: the original omits it too.
pub const COMPATIBLE_INPUT_EXTENSIONS: [&str; 62] = [
    "3gp", "3gpp", "aac", "aiff", "ape", "arw", "avi", "avif", "bik", "bmp", "cda", "cr2", "dds",
    "dng", "doc", "docx", "exr", "flac", "flv", "gif", "heic", "ico", "jfif", "jpg", "jpeg", "m4a",
    "m4b", "m4v", "mkv", "mov", "mp3", "mp4", "mpg", "mpeg", "nef", "odp", "ods", "odt", "oga",
    "ogg", "ogv", "opus", "pdf", "png", "ppt", "pptx", "psd", "raf", "rm", "svg", "tga", "tif",
    "tiff", "ts", "vob", "wav", "webm", "webp", "wma", "wmv", "xls", "xlsx",
];

/// Broad kind of an input file, decided from its extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InputCategory {
    Audio,
    Video,
    Image,
    AnimatedImage,
    Document,
    /// Unknown extension. Treated as compatible with everything.
    Misc,
}

impl InputCategory {
    /// The category name used by the original (and by localisation keys).
    pub const fn name(self) -> &'static str {
        match self {
            Self::Audio => "Audio",
            Self::Video => "Video",
            Self::Image => "Image",
            Self::AnimatedImage => "Animated Image",
            Self::Document => "Document",
            Self::Misc => "Misc",
        }
    }

    /// Category of an extension without dot.
    ///
    /// The comparison is case-sensitive, so `MP3` is [`InputCategory::Misc`].
    pub fn of(extension: &str) -> Self {
        match extension {
            "aac" | "aiff" | "ape" | "cda" | "flac" | "mp3" | "m4a" | "m4b" | "oga" | "ogg"
            | "opus" | "wav" | "wma" => Self::Audio,
            "3gp" | "3gpp" | "avi" | "bik" | "flv" | "m4v" | "mp4" | "mpg" | "mpeg" | "mov"
            | "mkv" | "ogv" | "rm" | "ts" | "vob" | "webm" | "wmv" => Self::Video,
            "arw" | "avif" | "bmp" | "cr2" | "dds" | "dng" | "exr" | "heic" | "ico" | "jfif"
            | "jpg" | "jpeg" | "nef" | "png" | "psd" | "raf" | "tga" | "tif" | "tiff" | "svg"
            | "xcf" | "webp" => Self::Image,
            "gif" => Self::AnimatedImage,
            "pdf" | "doc" | "docx" | "ppt" | "pptx" | "odp" | "ods" | "odt" | "xls" | "xlsx" => {
                Self::Document
            }
            _ => Self::Misc,
        }
    }

    /// Whether a file of this category can be converted to `output`.
    pub fn accepts(self, output: OutputType) -> bool {
        use InputCategory::{AnimatedImage, Audio, Document, Image, Misc, Video};
        use OutputType as O;

        if self == Misc {
            return true;
        }

        match output {
            O::Aac | O::Flac | O::Mp3 | O::Ogg | O::Wav => matches!(self, Audio | Video),
            O::Avi | O::Mkv | O::Mp4 | O::Ogv | O::Webm => matches!(self, Video | AnimatedImage),
            O::Avif | O::Ico | O::Jpg | O::Png | O::Webp => {
                matches!(self, Image | Document | AnimatedImage)
            }
            O::Gif => matches!(self, Image | Video | AnimatedImage),
            O::Pdf => matches!(self, Image | Document),
            O::None => false,
        }
    }
}

/// Microsoft Office application needed to read an input document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OfficeApp {
    Word,
    Excel,
    PowerPoint,
}

impl OfficeApp {
    /// The application that opens the given extension (case-sensitive).
    pub fn for_extension(extension: &str) -> Option<Self> {
        match extension {
            "doc" | "docx" | "odt" => Some(Self::Word),
            "ppt" | "pptx" | "odp" => Some(Self::PowerPoint),
            "ods" | "xls" | "xlsx" => Some(Self::Excel),
            _ => None,
        }
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Word => "Word",
            Self::Excel => "Excel",
            Self::PowerPoint => "PowerPoint",
        }
    }

    /// Executable registered under `App Paths`.
    pub const fn executable(self) -> &'static str {
        match self {
            Self::Word => "winword.exe",
            Self::Excel => "excel.exe",
            Self::PowerPoint => "powerpnt.exe",
        }
    }
}
