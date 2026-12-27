//! Lookup with .NET resource fallback, and the places where the original builds
//! a text from a resource.

use std::fmt;
use std::iter;

use fc_core::settings::parent_culture;
use fc_core::{
    HardwareAcceleration, InputCategory, OutputType, PostConversionAction, VideoEncodingSpeed,
};

use crate::Key;
use crate::tables::Table;

/// The tables of a culture and of its parents, nearest first.
fn tables_along(culture: &str) -> impl Iterator<Item = &'static Table> {
    iter::successors(Some(culture), |culture| {
        Some(parent_culture(culture)).filter(|parent| !parent.is_empty())
    })
    .filter_map(Table::find)
}

/// The strings of one application language.
///
/// A key is taken from the culture itself, then from its parents, then from the
/// neutral resources. A translation that is present but empty is used as it is
/// (`ApplicationWillTerminateInMultipleSeconds` in ko-KR is blank).
#[derive(Clone, Copy, Default)]
pub struct Strings {
    /// The culture's table and its parent's, where they exist. Only
    /// `ru-RU` has both.
    chain: [Option<&'static Table>; 2],
}

impl fmt::Debug for Strings {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let cultures = self.chain.iter().flatten().map(|table| table.culture);
        formatter.debug_list().entries(cultures).finish()
    }
}

impl Strings {
    /// The strings for a culture name such as `fr-FR`, in any case. An empty
    /// or unknown name gives the neutral strings.
    pub fn for_culture(culture: &str) -> Self {
        let mut tables = tables_along(culture);
        Self {
            chain: [tables.next(), tables.next()],
        }
    }

    /// The text of a resource, with any `{0}` left in place.
    pub fn get(&self, key: Key) -> &'static str {
        self.chain
            .iter()
            .flatten()
            .find_map(|table| table.get(key))
            .unwrap_or_else(|| key.neutral())
    }

    /// Name of an input or output category.
    pub fn category(&self, category: InputCategory) -> &'static str {
        self.get(match category {
            InputCategory::Audio => Key::StringAudioName,
            InputCategory::Video => Key::StringVideoName,
            InputCategory::Image => Key::StringImageName,
            InputCategory::AnimatedImage => Key::StringAnimatedImageName,
            InputCategory::Document => Key::StringDocumentName,
            InputCategory::Misc => Key::StringMiscName,
        })
    }

    /// Name of an action applied to the input file after conversion.
    pub fn post_conversion_action(&self, action: PostConversionAction) -> &'static str {
        self.get(match action {
            PostConversionAction::None => Key::InputPostConversionActionNoneName,
            PostConversionAction::MoveInArchiveFolder => {
                Key::InputPostConversionActionMoveInArchiveFolderName
            }
            PostConversionAction::Delete => Key::InputPostConversionActionDeleteName,
        })
    }

    /// Name of an x264 encoding speed.
    pub fn video_encoding_speed(&self, speed: VideoEncodingSpeed) -> &'static str {
        self.get(match speed {
            VideoEncodingSpeed::UltraFast => Key::VideoEncodingSpeedUltraFastName,
            VideoEncodingSpeed::SuperFast => Key::VideoEncodingSpeedSuperFastName,
            VideoEncodingSpeed::VeryFast => Key::VideoEncodingSpeedVeryFastName,
            VideoEncodingSpeed::Faster => Key::VideoEncodingSpeedFasterName,
            VideoEncodingSpeed::Fast => Key::VideoEncodingSpeedFastName,
            VideoEncodingSpeed::Medium => Key::VideoEncodingSpeedMediumName,
            VideoEncodingSpeed::Slow => Key::VideoEncodingSpeedSlowName,
            VideoEncodingSpeed::Slower => Key::VideoEncodingSpeedSlowerName,
            VideoEncodingSpeed::VerySlow => Key::VideoEncodingSpeedVerySlowName,
        })
    }

    /// Name of a hardware acceleration mode.
    pub fn hardware_acceleration(&self, mode: HardwareAcceleration) -> &'static str {
        self.get(match mode {
            HardwareAcceleration::Off => Key::HardwareAccelerationModeOffName,
            HardwareAcceleration::Cuda => Key::HardwareAccelerationModeCUDAName,
            HardwareAcceleration::Amf => Key::HardwareAccelerationModeAMFName,
        })
    }

    /// The message of the conversion window while it counts down to exit
    /// (`MainViewModel.cs`). NaN means the countdown was abandoned.
    ///
    /// Translations are shown as they are: fa-IR has a literal `0` instead of
    /// the number, ko-KR is blank, and ar-EG shows `{1}` for one second.
    pub fn exit_countdown(&self, remaining_seconds: f32) -> String {
        if remaining_seconds.is_nan() {
            return String::new();
        }

        // Truncates toward zero, like the C# cast.
        match remaining_seconds as i32 {
            seconds @ 2.. => self.format(Key::ApplicationWillTerminateInMultipleSeconds, seconds),
            1 => self
                .get(Key::ApplicationWillTerminateInOneSecond)
                .to_owned(),
            _ => self.get(Key::ApplicationIsTerminating).to_owned(),
        }
    }

    /// Error of an image conversion to a type that has no writer.
    pub fn unsupported_output_format(&self, output: OutputType) -> String {
        self.format(Key::ErrorUnsupportedOutputFormat, output.name())
    }

    /// Error of a CD extraction whose drive is not a CD drive.
    pub fn cannot_read_cd_drive(&self, drive_letter: char) -> String {
        self.format(Key::ErrorFailToReadCDDrive, drive_letter)
    }

    /// The licence text put above the change log in the About tab
    /// (`ChangelogConverter.cs`).
    pub fn change_log_header(&self) -> String {
        format!(
            "{}\n{}\n\n{}\n\n",
            self.get(Key::LicenceHeader1),
            self.get(Key::LicenceHeader2),
            self.get(Key::LicenceHeader3),
        )
    }

    /// `string.Format` with one argument. The formatted resources contain no
    /// other brace syntax in any language (checked by a test), so replacing
    /// `{0}` is equivalent.
    fn format(&self, key: Key, argument: impl fmt::Display) -> String {
        self.get(key).replace("{0}", &argument.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_fallback_chain_is_cut_short() {
        for table in Table::all() {
            let child = format!("{}-XX", table.culture);
            assert!(tables_along(&child).count() <= 2, "{child}");
        }
    }
}
