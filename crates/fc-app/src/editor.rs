//! The per-output-type options of a preset
//! (`ConversionPresetTemplates.xaml` and `EncodingQualitySliderControl`).
//!
//! [`fields`] says which controls are shown, with their labels and values; the
//! other functions apply what the user does with them. A value is only written
//! when the user touches its control, so a stored value that a control cannot
//! display (an off-tick bitrate, say) is kept.

use fc_core::preset::keys;
use fc_core::{
    ConversionPreset, EncodingMode, InputCategory, OutputType, VideoEncodingSpeed, dotnet,
};
use fc_i18n::english::editor as text;
use fc_i18n::{Key, Strings};

use crate::format::NumberStyle;

/// The entries of the output format combo box, grouped by category. AVIF is
/// missing, so the box is blank for an AVIF preset.
pub const OUTPUT_CHOICES: [OutputType; 16] = [
    OutputType::Ogg,
    OutputType::Mp3,
    OutputType::Aac,
    OutputType::Flac,
    OutputType::Wav,
    OutputType::Mkv,
    OutputType::Mp4,
    OutputType::Ogv,
    OutputType::Webm,
    OutputType::Avi,
    OutputType::Png,
    OutputType::Jpg,
    OutputType::Webp,
    OutputType::Ico,
    OutputType::Gif,
    OutputType::Pdf,
];

/// The group an output type is listed under.
pub fn output_category(output: OutputType) -> InputCategory {
    InputCategory::of(output.extension())
}

/// Changes the format. Choosing the current one does nothing; any other one
/// resets the options and drops incompatible input types.
pub fn set_output_type(preset: &mut ConversionPreset, output: OutputType) {
    if preset.output_type() != output {
        preset.set_output_type(output);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldId {
    Advanced,
    CustomCommand,
    Encoding,
    Channels,
    Bitrate,
    Quality,
    Speed,
    Scale,
    Rotation,
    Fps,
    Clamp,
    EnableAudio,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceOption {
    pub label: String,
    pub tooltip: String,
    pub selected: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SliderView {
    /// Tick positions from 0 (minimum) to 1 (maximum).
    pub ticks: Vec<f32>,
    pub position: f32,
    /// The recommended range, drawn in blue.
    pub blue: Option<(f32, f32)>,
    /// Shown beside the slider; empty when there is no label.
    pub value_label: String,
    /// Shown above the thumb while it is used; empty when there is none.
    pub thumb_tip: String,
    /// Shown under the slider.
    pub caption: String,
}

/// One row of the options panel.
#[derive(Debug, Clone, PartialEq)]
pub enum Field {
    /// Radio buttons.
    Choice {
        id: FieldId,
        label: String,
        tooltip: String,
        options: Vec<ChoiceOption>,
    },
    Slider {
        id: FieldId,
        label: String,
        tooltip: String,
        enabled: bool,
        slider: SliderView,
    },
    Combo {
        id: FieldId,
        label: String,
        tooltip: String,
        options: Vec<String>,
        selected: usize,
    },
    Check {
        id: FieldId,
        label: String,
        checked: bool,
    },
    /// A section title, optionally with a check box.
    Heading {
        title: String,
        codec: String,
        toggle: Option<(FieldId, bool)>,
    },
    /// The custom FFmpeg arguments with their help link.
    Command {
        label: String,
        tooltip: String,
        text: String,
    },
}

/// The range and ticks of a numeric option.
#[derive(Debug, Clone, PartialEq)]
pub struct Range {
    pub key: &'static str,
    /// Ascending; the first is the minimum and the last the maximum.
    pub ticks: Vec<f64>,
    pub blue: Option<(f64, f64)>,
    /// PageUp and PageDown.
    pub large_change: f64,
    /// Used when the preset has no value.
    pub missing: f64,
}

const VIDEO_SCALES: [f64; 10] = [0.075, 0.125, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
const IMAGE_SCALES: [f64; 16] = [
    0.075, 0.125, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 1.75, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0,
];

/// The bitrates a slider of this mode can take, with its recommended range.
pub fn bitrates(mode: EncodingMode) -> Option<(&'static [u16], (u16, u16))> {
    match mode {
        EncodingMode::Mp3Vbr => Some((
            &[65, 85, 100, 115, 130, 165, 175, 190, 225, 245],
            (115, 245),
        )),
        EncodingMode::Mp3Cbr => Some((
            &[
                8, 16, 24, 32, 40, 48, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
            ],
            (128, 256),
        )),
        EncodingMode::OggVbr => Some((
            &[32, 48, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 500],
            (80, 192),
        )),
        EncodingMode::AacVbr => Some((
            &[
                16, 32, 48, 64, 80, 96, 112, 128, 155, 192, 224, 256, 340, 460,
            ],
            (96, 256),
        )),
        EncodingMode::Wav8 | EncodingMode::Wav16 | EncodingMode::Wav24 | EncodingMode::Wav32 => {
            None
        }
    }
}

fn steps(last: u16, step: u16) -> Vec<f64> {
    (0..=last)
        .step_by(usize::from(step))
        .map(f64::from)
        .collect()
}

/// The range of a slider of this preset, or `None` when it has none.
pub fn range(preset: &ConversionPreset, id: FieldId) -> Option<Range> {
    use OutputType as O;

    let output = preset.output_type();
    let linear = |key, ticks, blue, large_change| Range {
        key,
        ticks,
        blue: Some(blue),
        large_change,
        missing: 0.0,
    };
    let scale = |key, ticks: &[f64]| Range {
        key,
        ticks: ticks.to_vec(),
        blue: None,
        large_change: 0.25,
        missing: 0.0,
    };

    match id {
        FieldId::Quality => Some(match output {
            O::Mkv | O::Mp4 => linear(keys::VIDEO_QUALITY, steps(51, 1), (20.0, 33.0), 6.0),
            O::Avi => linear(keys::VIDEO_QUALITY, steps(30, 1), (20.0, 28.0), 5.0),
            O::Ogv => linear(keys::VIDEO_QUALITY, steps(10, 1), (5.0, 8.0), 3.0),
            O::Webm => linear(keys::VIDEO_QUALITY, steps(63, 1), (20.0, 40.0), 5.0),
            O::Jpg | O::Webp => Range {
                missing: 25.0,
                ..linear(keys::IMAGE_QUALITY, steps(100, 5), (30.0, 100.0), 15.0)
            },
            _ => return None,
        }),
        FieldId::Fps => (output == O::Gif).then(|| Range {
            key: keys::VIDEO_FRAMES_PER_SECOND,
            ticks: (1..=30_u8).map(f64::from).collect(),
            blue: Some((10.0, 20.0)),
            large_change: 4.0,
            missing: 1.0,
        }),
        FieldId::Scale => match output {
            O::Avi | O::Gif | O::Webm | O::Mkv | O::Mp4 | O::Ogv => {
                Some(scale(keys::VIDEO_SCALE, &VIDEO_SCALES))
            }
            O::Jpg | O::Webp | O::Png => Some(scale(keys::IMAGE_SCALE, &IMAGE_SCALES)),
            _ => None,
        },
        FieldId::Bitrate => {
            let (mode, missing) = match output {
                O::Mp3 => (preset.settings.encoding_mode().unwrap_or_default(), 190.0),
                O::Ogg => (EncodingMode::OggVbr, 160.0),
                O::Aac => (EncodingMode::AacVbr, 128.0),
                O::Mkv | O::Mp4 => (EncodingMode::AacVbr, 128.0),
                O::Avi => (EncodingMode::Mp3Vbr, 0.0),
                O::Ogv => (EncodingMode::OggVbr, 128.0),
                O::Webm => (EncodingMode::OggVbr, 0.0),
                _ => return None,
            };
            let (ticks, (low, high)) = bitrates(mode)?;
            Some(Range {
                key: keys::AUDIO_BITRATE,
                ticks: ticks.iter().copied().map(f64::from).collect(),
                blue: Some((f64::from(low), f64::from(high))),
                large_change: 32.0,
                missing,
            })
        }
        _ => None,
    }
}

impl Range {
    fn minimum(&self) -> f64 {
        self.ticks.first().copied().unwrap_or(0.0)
    }

    fn maximum(&self) -> f64 {
        self.ticks.last().copied().unwrap_or(0.0)
    }

    /// The tick closest to `value`; the lower one on a tie.
    pub fn nearest(&self, value: f64) -> f64 {
        self.ticks
            .iter()
            .copied()
            .min_by(|a, b| (value - a).abs().total_cmp(&(value - b).abs()))
            .unwrap_or(value)
    }

    fn stored(&self, preset: &ConversionPreset) -> f64 {
        preset
            .settings
            .get(self.key)
            .and_then(|value| value.trim().parse::<f64>().ok())
            .filter(|value| value.is_finite())
            .unwrap_or(self.missing)
    }

    /// Where the thumb is: the stored value kept within the range, and on a
    /// tick for bitrates.
    fn shown(&self, preset: &ConversionPreset, id: FieldId) -> f64 {
        let value = self.stored(preset).max(self.minimum()).min(self.maximum());
        if id == FieldId::Bitrate {
            self.nearest(value)
        } else {
            value
        }
    }

    fn fraction(&self, value: f64) -> f32 {
        let span = self.maximum() - self.minimum();
        if span <= 0.0 {
            return 0.0;
        }
        ((value - self.minimum()) / span) as f32
    }

    /// The tick nearest to a position between 0 and 1.
    pub fn at(&self, fraction: f32) -> f64 {
        let span = self.maximum() - self.minimum();
        self.nearest(self.minimum() + f64::from(fraction) * span)
    }

    /// The tick a key press moves to.
    pub fn step(&self, from: f64, step: Step) -> f64 {
        let above = |value: f64| self.ticks.iter().copied().find(|&tick| tick > value);
        let below = |value: f64| self.ticks.iter().copied().rfind(|&tick| tick < value);
        match step {
            Step::Next => above(from).unwrap_or_else(|| self.maximum()),
            Step::Previous => below(from).unwrap_or_else(|| self.minimum()),
            Step::PageUp => {
                let target = self.nearest(from + self.large_change);
                if target > from {
                    target
                } else {
                    above(from).unwrap_or_else(|| self.maximum())
                }
            }
            Step::PageDown => {
                let target = self.nearest(from - self.large_change);
                if target < from {
                    target
                } else {
                    below(from).unwrap_or_else(|| self.minimum())
                }
            }
            Step::First => self.minimum(),
            Step::Last => self.maximum(),
        }
    }
}

/// A key press on a focused slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Previous,
    Next,
    PageDown,
    PageUp,
    First,
    Last,
}

/// Sets a slider to a position between 0 and 1.
pub fn slide(preset: &mut ConversionPreset, id: FieldId, fraction: f32) {
    if let Some(range) = range(preset, id) {
        let value = range.at(fraction);
        // .NET and Rust agree on the shortest text of these values.
        preset.settings.set(range.key, value.to_string());
    }
}

/// Moves a slider by a key press.
pub fn step(preset: &mut ConversionPreset, id: FieldId, step: Step) {
    if let Some(range) = range(preset, id) {
        let value = range.step(range.shown(preset, id), step);
        preset.settings.set(range.key, value.to_string());
    }
}

const ROTATIONS: [(Key, Key, &str); 4] = [
    (
        Key::ZeroDegreesRotationTitle,
        Key::ZeroDegreesRotationTooltip,
        "0",
    ),
    (
        Key::NinetyDegreesRotationTitle,
        Key::NinetyDegreesRotationTooltip,
        "90",
    ),
    (
        Key::OneEightyDegreesRotationTitle,
        Key::OneEightyDegreesRotationTooltip,
        "180",
    ),
    (
        Key::TwoSeventyDegreesRotationTitle,
        Key::TwoSeventyDegreesRotationTooltip,
        "270",
    ),
];

const CHANNELS: [(Key, &str); 3] = [
    (Key::SameChannelCountOption, "0"),
    (Key::MonoOption, "1"),
    (Key::StereoOption, "2"),
];

/// The encodings offered as radio buttons, with their labels and tooltips.
fn encodings(output: OutputType) -> &'static [(&'static str, Key, EncodingMode)] {
    match output {
        OutputType::Wav => &[
            (
                text::WAV_8_BITS,
                Key::Wav8bitsDescription,
                EncodingMode::Wav8,
            ),
            (
                text::WAV_16_BITS,
                Key::Wav16bitsDescription,
                EncodingMode::Wav16,
            ),
            (
                text::WAV_24_BITS,
                Key::Wav24bitsDescription,
                EncodingMode::Wav24,
            ),
            (
                text::WAV_32_BITS,
                Key::Wav32bitsDescription,
                EncodingMode::Wav32,
            ),
        ],
        OutputType::Mp3 => &[
            (text::MP3_VBR, Key::Mp3VbrDescription, EncodingMode::Mp3Vbr),
            (text::MP3_CBR, Key::Mp3CbrDescription, EncodingMode::Mp3Cbr),
        ],
        _ => &[],
    }
}

fn rotation_key(output: OutputType) -> &'static str {
    match output {
        OutputType::Jpg | OutputType::Webp | OutputType::Png => keys::IMAGE_ROTATION,
        _ => keys::VIDEO_ROTATION,
    }
}

/// Selects a radio button or a combo box entry.
pub fn choose(preset: &mut ConversionPreset, id: FieldId, index: usize) {
    let output = preset.output_type();
    match id {
        FieldId::Encoding => {
            let Some(&(_, _, mode)) = encodings(output).get(index) else {
                return;
            };
            preset.settings.set(keys::AUDIO_ENCODING_MODE, mode.name());
            // Narrowing the range moved the slider, which wrote the bitrate.
            if let Some(range) = range(preset, FieldId::Bitrate) {
                let stored = range.stored(preset);
                let kept = stored.max(range.minimum()).min(range.maximum());
                if kept != stored {
                    preset.settings.set(range.key, kept.to_string());
                }
            }
        }
        FieldId::Channels => {
            if let Some(&(_, value)) = CHANNELS.get(index) {
                preset.settings.set(keys::AUDIO_CHANNEL_COUNT, value);
            }
        }
        FieldId::Rotation => {
            if let Some(&(_, _, value)) = ROTATIONS.get(index) {
                preset.settings.set(rotation_key(output), value);
            }
        }
        FieldId::Speed => {
            if let Some(speed) = VideoEncodingSpeed::ALL.get(index) {
                preset
                    .settings
                    .set(keys::VIDEO_ENCODING_SPEED, speed.name());
            }
        }
        _ => {}
    }
}

/// Ticks or clears a check box.
pub fn check(preset: &mut ConversionPreset, id: FieldId, checked: bool) {
    let key = match id {
        FieldId::Advanced => keys::ENABLE_FFMPEG_CUSTOM_COMMAND,
        FieldId::EnableAudio => keys::ENABLE_AUDIO,
        FieldId::Clamp => keys::IMAGE_CLAMP_SIZE_POWER_OF_2,
        _ => return,
    };
    preset
        .settings
        .set(key, if checked { "True" } else { "False" });
}

pub fn set_custom_command(preset: &mut ConversionPreset, command: &str) {
    preset.settings.set(keys::FFMPEG_CUSTOM_COMMAND, command);
}

struct Panel<'a> {
    preset: &'a ConversionPreset,
    strings: &'a Strings,
    numbers: NumberStyle,
    fields: Vec<Field>,
}

impl Panel<'_> {
    fn text(&self, key: Key) -> String {
        self.strings.get(key).to_owned()
    }

    fn flag(&self, key: &str) -> bool {
        self.preset
            .settings
            .get(key)
            .is_some_and(|value| dotnet::parse_bool(value).unwrap_or(false))
    }

    fn radios<'a>(
        &mut self,
        id: FieldId,
        label: Key,
        tooltip: Option<Key>,
        key: &str,
        options: impl IntoIterator<Item = (String, String, &'a str)>,
    ) {
        let current = self.preset.settings.get(key);
        let options = options
            .into_iter()
            .map(|(label, tooltip, value)| ChoiceOption {
                label,
                tooltip,
                selected: current == Some(value),
            })
            .collect();
        let field = Field::Choice {
            id,
            label: self.text(label),
            tooltip: tooltip.map(|key| self.text(key)).unwrap_or_default(),
            options,
        };
        self.fields.push(field);
    }

    fn encoding(&mut self) {
        let options: Vec<_> = encodings(self.preset.output_type())
            .iter()
            .map(|&(label, tooltip, mode)| (label.to_owned(), self.text(tooltip), mode.name()))
            .collect();
        self.radios(
            FieldId::Encoding,
            Key::Encoding,
            None,
            keys::AUDIO_ENCODING_MODE,
            options,
        );
    }

    fn channels(&mut self) {
        let options: Vec<_> = CHANNELS
            .iter()
            .map(|&(label, value)| (self.text(label), String::new(), value))
            .collect();
        self.radios(
            FieldId::Channels,
            Key::ChannelCountTitle,
            Some(Key::ChannelCountTooltip),
            keys::AUDIO_CHANNEL_COUNT,
            options,
        );
    }

    fn rotation(&mut self) {
        let options: Vec<_> = ROTATIONS
            .iter()
            .map(|&(label, tooltip, value)| (self.text(label), self.text(tooltip), value))
            .collect();
        self.radios(
            FieldId::Rotation,
            Key::Rotate,
            None,
            rotation_key(self.preset.output_type()),
            options,
        );
    }

    fn slider(&mut self, id: FieldId, label: Key, tooltip: Option<Key>, enabled: bool) {
        let Some(range) = range(self.preset, id) else {
            return;
        };
        let value = range.shown(self.preset, id);
        let output = self.preset.output_type();
        let (value_label, thumb_tip, caption) = match id {
            FieldId::Bitrate => (
                text::bitrate(value),
                String::new(),
                self.text(Key::RecommendedBitrateRangeInBlue),
            ),
            FieldId::Scale => {
                let decimals = usize::from(!matches!(
                    output,
                    OutputType::Avi | OutputType::Gif | OutputType::Webm
                ));
                (
                    self.numbers.percent(value, decimals),
                    String::new(),
                    String::new(),
                )
            }
            _ => (String::new(), format!("{}", value.round()), String::new()),
        };
        let slider = SliderView {
            ticks: range
                .ticks
                .iter()
                .map(|&tick| range.fraction(tick))
                .collect(),
            position: range.fraction(value),
            blue: range
                .blue
                .map(|(low, high)| (range.fraction(low), range.fraction(high))),
            value_label,
            thumb_tip,
            caption,
        };
        let field = Field::Slider {
            id,
            label: self.text(label),
            tooltip: tooltip.map(|key| self.text(key)).unwrap_or_default(),
            enabled,
            slider,
        };
        self.fields.push(field);
    }

    fn video(&mut self, codec: &str, audio_codec: &str) {
        let output = self.preset.output_type();
        self.fields.push(Field::Heading {
            title: self.text(Key::VideoTitle),
            codec: codec.to_owned(),
            toggle: None,
        });
        self.slider(
            FieldId::Quality,
            Key::Quality,
            Some(Key::VideoEncodingQualityTooltip),
            true,
        );
        if matches!(output, OutputType::Mkv | OutputType::Mp4) {
            // A preset without the value shows the slowest speed.
            let selected = self
                .preset
                .settings
                .get(keys::VIDEO_ENCODING_SPEED)
                .and_then(|value| VideoEncodingSpeed::parse_setting(value).ok())
                .unwrap_or(VideoEncodingSpeed::VerySlow);
            let options = VideoEncodingSpeed::ALL
                .iter()
                .map(|&speed| self.strings.video_encoding_speed(speed).to_owned())
                .collect();
            self.fields.push(Field::Combo {
                id: FieldId::Speed,
                label: self.text(Key::EncodingSpeed),
                tooltip: self.text(Key::VideoEncodingSpeedTooltip),
                options,
                selected: VideoEncodingSpeed::ALL
                    .iter()
                    .position(|&speed| speed == selected)
                    .unwrap_or(0),
            });
        }
        self.slider(FieldId::Scale, Key::Scale, None, true);
        self.rotation();
        let audio = self.flag(keys::ENABLE_AUDIO);
        self.fields.push(Field::Heading {
            title: self.text(Key::AudioTitle),
            codec: audio_codec.to_owned(),
            toggle: Some((FieldId::EnableAudio, audio)),
        });
        self.slider(FieldId::Bitrate, Key::Quality, None, audio);
    }

    fn image(&mut self, quality: bool) {
        if quality {
            self.slider(FieldId::Quality, Key::Quality, None, true);
        }
        self.slider(FieldId::Scale, Key::Scale, None, true);
        self.fields.push(Field::Check {
            id: FieldId::Clamp,
            label: self.text(Key::ClampToLowestPowerOfTwoSize),
            checked: self.flag(keys::IMAGE_CLAMP_SIZE_POWER_OF_2),
        });
        self.rotation();
    }
}

/// The rows of the options panel for a preset.
pub fn fields(preset: &ConversionPreset, strings: &Strings, numbers: NumberStyle) -> Vec<Field> {
    use OutputType as O;

    let mut panel = Panel {
        preset,
        strings,
        numbers,
        fields: Vec::new(),
    };

    if preset.settings.contains(keys::ENABLE_FFMPEG_CUSTOM_COMMAND) {
        let checked = panel.flag(keys::ENABLE_FFMPEG_CUSTOM_COMMAND);
        panel.fields.push(Field::Check {
            id: FieldId::Advanced,
            label: panel.text(Key::AdvancedMode),
            checked,
        });
        if checked {
            panel.fields.push(Field::Command {
                label: panel.text(Key::FFMPEGCustomArguments),
                tooltip: panel.text(Key::FFMPEGCustomArgumentsTooltip),
                text: preset
                    .settings
                    .get(keys::FFMPEG_CUSTOM_COMMAND)
                    .unwrap_or_default()
                    .to_owned(),
            });
            return panel.fields;
        }
    }

    match preset.output_type() {
        O::Aac | O::Ogg => {
            panel.slider(FieldId::Bitrate, Key::Quality, None, true);
            panel.channels();
        }
        O::Flac => panel.channels(),
        O::Mp3 => {
            panel.encoding();
            panel.slider(FieldId::Bitrate, Key::Quality, None, true);
            panel.channels();
        }
        O::Wav => {
            panel.encoding();
            panel.channels();
        }
        O::Avi => panel.video(text::CODEC_XVID, text::CODEC_MP3),
        O::Mkv | O::Mp4 => panel.video(text::CODEC_H264, text::CODEC_AAC),
        O::Ogv => panel.video(text::CODEC_THEORA, text::CODEC_VORBIS),
        O::Webm => panel.video(text::CODEC_VP9, text::CODEC_OGG_VORBIS),
        O::Gif => {
            panel.slider(FieldId::Fps, Key::FramesPerSecond, None, true);
            panel.slider(FieldId::Scale, Key::Scale, None, true);
            panel.rotation();
        }
        O::Jpg | O::Webp => panel.image(true),
        O::Png => panel.image(false),
        O::Ico | O::Pdf | O::Avif | O::None => {}
    }
    panel.fields
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(output: OutputType) -> ConversionPreset {
        ConversionPreset::new("x", output, &[])
    }

    fn view(preset: &ConversionPreset) -> Vec<Field> {
        fields(preset, &Strings::default(), NumberStyle::for_culture("en"))
    }

    /// A short name per row.
    fn rows(preset: &ConversionPreset) -> Vec<String> {
        view(preset)
            .iter()
            .map(|field| match field {
                Field::Choice { id, .. }
                | Field::Slider { id, .. }
                | Field::Combo { id, .. }
                | Field::Check { id, .. } => format!("{id:?}"),
                Field::Heading { codec, .. } => codec.clone(),
                Field::Command { .. } => "Command".into(),
            })
            .collect()
    }

    fn slider(preset: &ConversionPreset, wanted: FieldId) -> (SliderView, bool) {
        view(preset)
            .into_iter()
            .find_map(|field| match field {
                Field::Slider {
                    id,
                    slider,
                    enabled,
                    ..
                } if id == wanted => Some((slider, enabled)),
                _ => None,
            })
            .expect("slider is shown")
    }

    #[test]
    fn each_output_type_has_its_panel() {
        let video = |codec, audio| {
            vec![
                "Advanced", codec, "Quality", "Scale", "Rotation", audio, "Bitrate",
            ]
        };
        assert_eq!(rows(&preset(OutputType::Avi)), video("(Xvid)", "(Mp3)"));
        assert_eq!(
            rows(&preset(OutputType::Ogv)),
            video("(theora)", "(vorbis)")
        );
        assert_eq!(
            rows(&preset(OutputType::Webm)),
            video("(vp9)", "(Ogg vorbis)")
        );
        assert_eq!(
            rows(&preset(OutputType::Mp4)),
            [
                "Advanced", "(H.264)", "Quality", "Speed", "Scale", "Rotation", "(AAC)", "Bitrate"
            ]
        );
        assert_eq!(
            rows(&preset(OutputType::Mp3)),
            ["Advanced", "Encoding", "Bitrate", "Channels"]
        );
        assert_eq!(
            rows(&preset(OutputType::Wav)),
            ["Advanced", "Encoding", "Channels"]
        );
        assert_eq!(rows(&preset(OutputType::Flac)), ["Advanced", "Channels"]);
        assert_eq!(rows(&preset(OutputType::Gif)), ["Fps", "Scale", "Rotation"]);
        assert_eq!(
            rows(&preset(OutputType::Jpg)),
            ["Quality", "Scale", "Clamp", "Rotation"]
        );
        assert_eq!(
            rows(&preset(OutputType::Png)),
            ["Scale", "Clamp", "Rotation"]
        );
        for output in [OutputType::Ico, OutputType::Pdf, OutputType::Avif] {
            assert!(rows(&preset(output)).is_empty(), "{output:?}");
        }
    }

    #[test]
    fn advanced_mode_replaces_the_panel() {
        let mut mp3 = preset(OutputType::Mp3);
        check(&mut mp3, FieldId::Advanced, true);
        set_custom_command(&mut mp3, "-q:a 0");
        assert_eq!(rows(&mp3), ["Advanced", "Command"]);
        assert_eq!(
            mp3.settings.get(keys::FFMPEG_CUSTOM_COMMAND),
            Some("-q:a 0")
        );
    }

    #[test]
    fn bitrate_sliders_take_their_exact_values() {
        let mut mp3 = preset(OutputType::Mp3);
        let (view, _) = slider(&mp3, FieldId::Bitrate);
        assert_eq!(view.ticks.len(), 10);
        assert_eq!(view.value_label, "190 kbit/s");
        slide(&mut mp3, FieldId::Bitrate, 0.0);
        assert_eq!(mp3.settings.get(keys::AUDIO_BITRATE), Some("65"));
        step(&mut mp3, FieldId::Bitrate, Step::Next);
        assert_eq!(mp3.settings.get(keys::AUDIO_BITRATE), Some("85"));
        step(&mut mp3, FieldId::Bitrate, Step::PageUp);
        assert_eq!(mp3.settings.get(keys::AUDIO_BITRATE), Some("115"));
        step(&mut mp3, FieldId::Bitrate, Step::Last);
        assert_eq!(mp3.settings.get(keys::AUDIO_BITRATE), Some("245"));
        for (mode, count) in [
            (EncodingMode::Mp3Cbr, 16),
            (EncodingMode::OggVbr, 13),
            (EncodingMode::AacVbr, 14),
        ] {
            assert_eq!(bitrates(mode).map(|(ticks, _)| ticks.len()), Some(count));
        }
    }

    #[test]
    fn a_stored_value_between_ticks_is_shown_snapped_but_kept() {
        let mut mp3 = preset(OutputType::Mp3);
        mp3.settings.set(keys::AUDIO_BITRATE, "92");
        assert_eq!(slider(&mp3, FieldId::Bitrate).0.value_label, "85 kbit/s");
        assert_eq!(mp3.settings.get(keys::AUDIO_BITRATE), Some("92"));
    }

    #[test]
    fn changing_the_mp3_mode_writes_only_an_out_of_range_bitrate() {
        let mut mp3 = preset(OutputType::Mp3);
        choose(&mut mp3, FieldId::Encoding, 1);
        assert_eq!(mp3.settings.get(keys::AUDIO_ENCODING_MODE), Some("Mp3CBR"));
        assert_eq!(mp3.settings.get(keys::AUDIO_BITRATE), Some("190"));
        mp3.settings.set(keys::AUDIO_BITRATE, "320");
        choose(&mut mp3, FieldId::Encoding, 0);
        assert_eq!(mp3.settings.get(keys::AUDIO_BITRATE), Some("245"));
    }

    #[test]
    fn scales_use_their_ticks_and_the_percent_format_of_the_panel() {
        let mut mkv = preset(OutputType::Mkv);
        assert_eq!(slider(&mkv, FieldId::Scale).0.value_label, "100.0 %");
        slide(&mut mkv, FieldId::Scale, 0.0);
        assert_eq!(mkv.settings.get(keys::VIDEO_SCALE), Some("0.075"));
        assert_eq!(slider(&mkv, FieldId::Scale).0.value_label, "7.5 %");

        let webm = preset(OutputType::Webm);
        assert_eq!(slider(&webm, FieldId::Scale).0.value_label, "100 %");

        let mut png = preset(OutputType::Png);
        slide(&mut png, FieldId::Scale, 1.0);
        assert_eq!(png.settings.get(keys::IMAGE_SCALE), Some("16"));
    }

    #[test]
    fn disabling_audio_greys_the_bitrate() {
        let mut mkv = preset(OutputType::Mkv);
        assert!(slider(&mkv, FieldId::Bitrate).1);
        check(&mut mkv, FieldId::EnableAudio, false);
        assert_eq!(mkv.settings.get(keys::ENABLE_AUDIO), Some("False"));
        assert!(!slider(&mkv, FieldId::Bitrate).1);
    }

    #[test]
    fn choosing_the_same_output_type_keeps_the_options() {
        let mut jpg = preset(OutputType::Jpg);
        jpg.settings.set(keys::IMAGE_QUALITY, "50");
        set_output_type(&mut jpg, OutputType::Jpg);
        assert_eq!(jpg.settings.get(keys::IMAGE_QUALITY), Some("50"));
        set_output_type(&mut jpg, OutputType::Webp);
        assert_eq!(jpg.settings.get(keys::IMAGE_QUALITY), Some("40"));
    }

    #[test]
    fn the_output_list_is_grouped_and_without_avif() {
        let categories: Vec<_> = OUTPUT_CHOICES
            .iter()
            .map(|&output| output_category(output).name())
            .collect();
        let mut grouped = categories.clone();
        grouped.dedup();
        assert_eq!(
            grouped,
            ["Audio", "Video", "Image", "Animated Image", "Document"]
        );
        assert!(!OUTPUT_CHOICES.contains(&OutputType::Avif));
    }
}
