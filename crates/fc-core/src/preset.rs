//! Conversion presets (`ConversionPreset.cs` in the original).

use std::str::FromStr;

use crate::category::InputCategory;
use crate::dotnet::{self, InvalidValue};
use crate::output::OutputType;

/// Setting keys as persisted in the XML.
pub mod keys {
    pub const AUDIO_ENCODING_MODE: &str = "AudioEncodingMode";
    pub const AUDIO_BITRATE: &str = "AudioBitrate";
    pub const AUDIO_CHANNEL_COUNT: &str = "AudioChannelCount";
    pub const IMAGE_QUALITY: &str = "ImageQuality";
    pub const IMAGE_SCALE: &str = "ImageScale";
    pub const IMAGE_ROTATION: &str = "ImageRotation";
    pub const IMAGE_CLAMP_SIZE_POWER_OF_2: &str = "ImageClampSizePowerOf2";
    pub const IMAGE_MAXIMUM_SIZE: &str = "ImageMaximumSize";
    pub const VIDEO_QUALITY: &str = "VideoQuality";
    pub const VIDEO_ENCODING_SPEED: &str = "VideoEncodingSpeed";
    pub const VIDEO_SCALE: &str = "VideoScale";
    pub const VIDEO_ROTATION: &str = "VideoRotation";
    pub const VIDEO_FRAMES_PER_SECOND: &str = "VideoFramesPerSecond";
    pub const FFMPEG_CUSTOM_COMMAND: &str = "FFMPEGCustomCommand";
    pub const ENABLE_AUDIO: &str = "EnableAudio";
    pub const ENABLE_FFMPEG_CUSTOM_COMMAND: &str = "EnableFFMPEGCustomCommand";
}

macro_rules! named_enum {
    (
        $(#[$meta:meta])*
        $name:ident { $($variant:ident => $text:literal),+ $(,)? }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
        pub enum $name {
            #[default]
            $($variant),+
        }

        impl $name {
            /// Every variant in ordinal order.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// The persisted name.
            pub const fn name(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }

            /// Exact, case-sensitive name lookup.
            pub fn from_name(text: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|value| value.name() == text)
            }

            /// .NET `Enum.Parse` rules: surrounding white space is ignored
            /// and a number selects the variant by ordinal.
            pub fn parse_setting(text: &str) -> Result<Self, InvalidValue> {
                let trimmed = text.trim();
                if let Ok(ordinal) = trimmed.parse::<usize>() {
                    return Self::ALL.get(ordinal).copied().ok_or_else(|| InvalidValue::new(text));
                }

                Self::from_name(trimmed).ok_or_else(|| InvalidValue::new(text))
            }
        }

        impl FromStr for $name {
            type Err = InvalidValue;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Self::parse_setting(text)
            }
        }
    };
}

named_enum!(
    /// Audio encoding mode. `OggVbr` and `AacVbr` only drive the editor slider.
    EncodingMode {
        Wav8 => "Wav8",
        Wav16 => "Wav16",
        Wav24 => "Wav24",
        Wav32 => "Wav32",
        Mp3Vbr => "Mp3VBR",
        Mp3Cbr => "Mp3CBR",
        OggVbr => "OggVBR",
        AacVbr => "AacVBR",
    }
);

named_enum!(
    /// x264 speed preset.
    VideoEncodingSpeed {
        UltraFast => "UltraFast",
        SuperFast => "SuperFast",
        VeryFast => "VeryFast",
        Faster => "Faster",
        Fast => "Fast",
        Medium => "Medium",
        Slow => "Slow",
        Slower => "Slower",
        VerySlow => "VerySlow",
    }
);

named_enum!(
    /// What happens to the input file after a successful conversion.
    PostConversionAction {
        None => "None",
        MoveInArchiveFolder => "MoveInArchiveFolder",
        Delete => "Delete",
    }
);

named_enum!(
    /// Hardware video encoder selection.
    HardwareAcceleration {
        Off => "Off",
        Cuda => "CUDA",
        Amf => "AMF",
    }
);

/// Setting keys and their default values.
type Defaults = &'static [(&'static str, &'static str)];

/// Ordered key/value settings. Order is preserved because it is written back to
/// the user's XML file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConversionSettings {
    entries: Vec<(String, String)>,
}

impl ConversionSettings {
    /// The settings a preset of the given type starts with, in canonical order.
    pub fn defaults(output: OutputType) -> Self {
        use OutputType as O;
        use keys::*;

        const CUSTOM: [(&str, &str); 2] = [
            (ENABLE_FFMPEG_CUSTOM_COMMAND, "False"),
            (FFMPEG_CUSTOM_COMMAND, ""),
        ];
        const IMAGE: [(&str, &str); 4] = [
            (IMAGE_SCALE, "1"),
            (IMAGE_ROTATION, "0"),
            (IMAGE_CLAMP_SIZE_POWER_OF_2, "False"),
            (IMAGE_MAXIMUM_SIZE, "0"),
        ];

        let (head, tail): (Defaults, Defaults) = match output {
            O::Aac => (
                &[(AUDIO_BITRATE, "128"), (AUDIO_CHANNEL_COUNT, "0")],
                &CUSTOM,
            ),
            O::Flac => (&[(AUDIO_CHANNEL_COUNT, "0")], &CUSTOM),
            O::Ogg => (
                &[(AUDIO_BITRATE, "160"), (AUDIO_CHANNEL_COUNT, "0")],
                &CUSTOM,
            ),
            O::Mp3 => (
                &[
                    (AUDIO_ENCODING_MODE, "Mp3VBR"),
                    (AUDIO_BITRATE, "190"),
                    (AUDIO_CHANNEL_COUNT, "0"),
                ],
                &CUSTOM,
            ),
            O::Wav => (
                &[(AUDIO_ENCODING_MODE, "Wav16"), (AUDIO_CHANNEL_COUNT, "0")],
                &CUSTOM,
            ),
            O::Avi => (
                &[
                    (ENABLE_AUDIO, "True"),
                    (VIDEO_QUALITY, "20"),
                    (VIDEO_SCALE, "1"),
                    (VIDEO_ROTATION, "0"),
                    (AUDIO_BITRATE, "190"),
                ],
                &CUSTOM,
            ),
            O::Mkv | O::Mp4 => (
                &[
                    (ENABLE_AUDIO, "True"),
                    (VIDEO_QUALITY, "28"),
                    (VIDEO_ENCODING_SPEED, "Medium"),
                    (VIDEO_SCALE, "1"),
                    (VIDEO_ROTATION, "0"),
                    (AUDIO_BITRATE, "128"),
                ],
                &CUSTOM,
            ),
            O::Ogv => (
                &[
                    (ENABLE_AUDIO, "True"),
                    (VIDEO_QUALITY, "7"),
                    (VIDEO_SCALE, "1"),
                    (VIDEO_ROTATION, "0"),
                    (AUDIO_BITRATE, "160"),
                ],
                &CUSTOM,
            ),
            O::Webm => (
                &[
                    (ENABLE_AUDIO, "True"),
                    (AUDIO_BITRATE, "160"),
                    (VIDEO_QUALITY, "40"),
                    (VIDEO_SCALE, "1"),
                    (VIDEO_ROTATION, "0"),
                ],
                &CUSTOM,
            ),
            O::Avif => (&[(IMAGE_QUALITY, "50")], &IMAGE),
            O::Jpg => (&[(IMAGE_QUALITY, "90")], &IMAGE),
            O::Webp => (&[(IMAGE_QUALITY, "40")], &IMAGE),
            O::Png => (&[], &IMAGE),
            O::Gif => (
                &[
                    (VIDEO_SCALE, "1"),
                    (VIDEO_ROTATION, "0"),
                    (VIDEO_FRAMES_PER_SECOND, "15"),
                ],
                &[],
            ),
            O::Ico | O::Pdf | O::None => (&[], &[]),
        };

        Self {
            entries: head
                .iter()
                .chain(tail)
                .map(|&(key, value)| (key.to_owned(), value.to_owned()))
                .collect(),
        }
    }

    /// The raw value of a setting.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    pub fn contains(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Replaces the value of a key that is relevant for this preset type.
    /// Unknown keys are ignored, as in the original.
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        if let Some(entry) = self.entries.iter_mut().find(|(k, _)| k == key) {
            entry.1 = value.into();
        }
    }

    /// Key/value pairs in persisted order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    /// `false` when the key is missing.
    pub fn bool(&self, key: &str) -> Result<bool, InvalidValue> {
        self.get(key).map_or(Ok(false), dotnet::parse_bool)
    }

    /// `0` when the key is missing.
    pub fn int(&self, key: &str) -> Result<i32, InvalidValue> {
        self.get(key).map_or(Ok(0), dotnet::parse_i32)
    }

    /// `0` when the key is missing.
    pub fn uint(&self, key: &str) -> Result<u32, InvalidValue> {
        self.get(key).map_or(Ok(0), dotnet::parse_u32)
    }

    /// `0.0` when the key is missing.
    pub fn float(&self, key: &str) -> Result<f32, InvalidValue> {
        self.get(key).map_or(Ok(0.0), dotnet::parse_f32)
    }

    /// The first variant when the key is missing.
    pub fn encoding_mode(&self) -> Result<EncodingMode, InvalidValue> {
        self.get(keys::AUDIO_ENCODING_MODE)
            .map_or(Ok(EncodingMode::default()), EncodingMode::parse_setting)
    }

    /// The first variant when the key is missing.
    pub fn video_encoding_speed(&self) -> Result<VideoEncodingSpeed, InvalidValue> {
        self.get(keys::VIDEO_ENCODING_SPEED).map_or(
            Ok(VideoEncodingSpeed::default()),
            VideoEncodingSpeed::parse_setting,
        )
    }
}

/// A named conversion: target format, accepted inputs, options and naming.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConversionPreset {
    /// Menu folders the preset lives in, outermost first.
    pub folders: Vec<String>,
    /// Name without folders.
    pub name: String,
    output_type: OutputType,
    /// Set on presets shipped with the application; they are replaced on upgrade.
    pub is_default_settings: bool,
    /// Lower-case extensions without dot.
    pub input_types: Vec<String>,
    pub post_action: PostConversionAction,
    pub settings: ConversionSettings,
    /// `None` when the XML has no element; behaves like an empty template.
    pub output_file_name_template: Option<String>,
}

impl ConversionPreset {
    /// A new preset as the original's constructor creates it, with template
    /// `(p)(f)`. Input types are lower-cased but not filtered for
    /// compatibility; that happens on load and on output type change.
    pub fn new(name: impl Into<String>, output: OutputType, input_types: &[&str]) -> Self {
        let mut preset = Self {
            name: name.into(),
            output_file_name_template: Some("(p)(f)".to_owned()),
            ..Self::default()
        };
        preset.set_output_type(output);
        preset.input_types = input_types
            .iter()
            .map(|t| dotnet::to_lower_invariant(t))
            .collect();
        preset
    }

    pub fn output_type(&self) -> OutputType {
        self.output_type
    }

    /// Changes the target format. All settings are reset to the new type's
    /// defaults and input types that cannot produce it are removed.
    pub fn set_output_type(&mut self, output: OutputType) {
        self.output_type = output;
        self.settings = ConversionSettings::defaults(output);
        self.coerce_input_types();
    }

    /// `folder/sub/name`, the identity used by the command line and Explorer.
    pub fn full_name(&self) -> String {
        let mut full = String::new();
        for folder in &self.folders {
            full.push_str(folder);
            full.push('/');
        }
        full.push_str(&self.name);
        full
    }

    pub fn set_full_name(&mut self, full_name: &str) {
        let mut parts: Vec<String> = full_name.split('/').map(str::to_owned).collect();
        self.name = parts.pop().unwrap_or_default();
        self.folders = parts;
    }

    /// Removes input types whose category is incompatible with the output type.
    pub fn coerce_input_types(&mut self) {
        let output = self.output_type;
        self.input_types
            .retain(|input| InputCategory::of(input).accepts(output));
    }

    /// Lower-cases the input types and drops incompatible ones, as happens when
    /// settings are loaded (but not when presets are imported).
    pub fn normalize_input_types(&mut self) {
        for input in &mut self.input_types {
            *input = dotnet::to_lower_invariant(input);
        }
        self.coerce_input_types();
    }

    /// The editor's "duplicate": copies format, inputs, template and settings,
    /// but not the post-conversion action or the shipped-default flag.
    pub fn duplicate(&self, name: impl Into<String>) -> Self {
        Self {
            folders: self.folders.clone(),
            name: name.into(),
            is_default_settings: false,
            post_action: PostConversionAction::None,
            ..self.clone()
        }
    }
}
