//! Output formats.

use std::fmt;
use std::str::FromStr;

/// Target format of a preset. The variant names are the persisted XML values.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum OutputType {
    #[default]
    None,
    Aac,
    Avi,
    Avif,
    Flac,
    Gif,
    Ico,
    Jpg,
    Mkv,
    Mp3,
    Mp4,
    Ogg,
    Ogv,
    Pdf,
    Png,
    Wav,
    Webm,
    Webp,
}

impl OutputType {
    /// Every variant, in declaration (persisted ordinal) order.
    pub const ALL: [Self; 18] = [
        Self::None,
        Self::Aac,
        Self::Avi,
        Self::Avif,
        Self::Flac,
        Self::Gif,
        Self::Ico,
        Self::Jpg,
        Self::Mkv,
        Self::Mp3,
        Self::Mp4,
        Self::Ogg,
        Self::Ogv,
        Self::Pdf,
        Self::Png,
        Self::Wav,
        Self::Webm,
        Self::Webp,
    ];

    /// The XML / display name.
    pub const fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Aac => "Aac",
            Self::Avi => "Avi",
            Self::Avif => "Avif",
            Self::Flac => "Flac",
            Self::Gif => "Gif",
            Self::Ico => "Ico",
            Self::Jpg => "Jpg",
            Self::Mkv => "Mkv",
            Self::Mp3 => "Mp3",
            Self::Mp4 => "Mp4",
            Self::Ogg => "Ogg",
            Self::Ogv => "Ogv",
            Self::Pdf => "Pdf",
            Self::Png => "Png",
            Self::Wav => "Wav",
            Self::Webm => "Webm",
            Self::Webp => "Webp",
        }
    }

    /// Lower-case file extension without the dot.
    pub const fn extension(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Aac => "aac",
            Self::Avi => "avi",
            Self::Avif => "avif",
            Self::Flac => "flac",
            Self::Gif => "gif",
            Self::Ico => "ico",
            Self::Jpg => "jpg",
            Self::Mkv => "mkv",
            Self::Mp3 => "mp3",
            Self::Mp4 => "mp4",
            Self::Ogg => "ogg",
            Self::Ogv => "ogv",
            Self::Pdf => "pdf",
            Self::Png => "png",
            Self::Wav => "wav",
            Self::Webm => "webm",
            Self::Webp => "webp",
        }
    }
}

impl fmt::Display for OutputType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.name())
    }
}

/// The text is not the exact name of an [`OutputType`].
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("unknown output type '{0}'")]
pub struct UnknownOutputType(pub String);

impl FromStr for OutputType {
    type Err = UnknownOutputType;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::ALL
            .into_iter()
            .find(|output| output.name() == text)
            .ok_or_else(|| UnknownOutputType(text.to_owned()))
    }
}
