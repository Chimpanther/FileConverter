//! FFmpeg command lines (`ConversionJob_FFMPEG*.cs`).
//!
//! The arguments are produced as one Windows command-line string, byte for byte
//! like the original, because custom commands are spliced in verbatim and rely
//! on Windows quoting rules.

use crate::dotnet::{InvalidValue, format_two_decimals};
use crate::output::OutputType;
use crate::preset::{
    ConversionPreset, ConversionSettings, EncodingMode, HardwareAcceleration, VideoEncodingSpeed,
    keys,
};

const BASE: &str = "-n -progress pipe:1";
/// Lets Windows read MP3 tags.
const MP3_METADATA: &str = "-id3v2_version 3 -write_id3v1 1";
/// AAC has no standard tags; APEv2 is widely compatible.
const AAC_METADATA: &str = "-write_apetag 1";

/// One FFmpeg invocation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pass {
    /// Shown as the job state while running.
    pub name: PassName,
    /// Everything after the executable.
    pub arguments: String,
    /// Intermediate file removed after all passes.
    pub delete_afterwards: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PassName {
    Conversion,
    IndexingColors,
}

impl PassName {
    pub const fn text(self) -> &'static str {
        match self {
            Self::Conversion => "Conversion",
            Self::IndexingColors => "Indexing colors",
        }
    }
}

/// The planned invocations plus non-fatal problems worth reporting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub passes: Vec<Pass>,
    /// A rotation other than 0/90/180/270 was requested and is ignored.
    pub unsupported_rotation: Option<String>,
}

/// The preset cannot be turned into a command line.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PlanError {
    #[error(transparent)]
    InvalidValue(#[from] InvalidValue),
    #[error("unknown bitrate {0}")]
    UnknownBitrate(i32),
    #[error("unknown WAV encoding {0}")]
    UnknownWavEncoding(&'static str),
    #[error("converter not implemented for output file type {0}")]
    UnsupportedOutput(OutputType),
}

/// What [`plan`] needs besides the preset.
#[derive(Debug, Clone, Copy)]
pub struct PlanInput<'a> {
    pub input: &'a str,
    pub output: &'a str,
    pub hardware: HardwareAcceleration,
    /// Where the GIF palette goes. Must be a unique, not yet existing path.
    pub palette_path: &'a str,
}

/// The palette file name for a GIF conversion, before making it unique.
pub fn palette_file_name(input: &str) -> String {
    format!("{} - palette.png", crate::winpath::file_name(input))
}

fn vbr_quality(table: &[(i32, i32)], bitrate: i32) -> Result<i32, PlanError> {
    table
        .iter()
        .find(|(rate, _)| *rate == bitrate)
        .map(|&(_, quality)| quality)
        .ok_or(PlanError::UnknownBitrate(bitrate))
}

fn mp3_quality(bitrate: i32) -> Result<i32, PlanError> {
    const TABLE: [(i32, i32); 10] = [
        (245, 0),
        (225, 1),
        (190, 2),
        (175, 3),
        (165, 4),
        (130, 5),
        (115, 6),
        (100, 7),
        (85, 8),
        (65, 9),
    ];
    vbr_quality(&TABLE, bitrate)
}

fn vorbis_quality(bitrate: i32) -> Result<i32, PlanError> {
    const TABLE: [(i32, i32); 13] = [
        (500, 10),
        (320, 9),
        (256, 8),
        (224, 7),
        (192, 6),
        (160, 5),
        (128, 4),
        (112, 3),
        (96, 2),
        (80, 1),
        (64, 0),
        (48, -1),
        (32, -2),
    ];
    vbr_quality(&TABLE, bitrate)
}

fn aac_quality(bitrate: i32) -> Result<&'static str, PlanError> {
    Ok(match bitrate {
        460 => "3.9",
        340 => "3",
        256 => "2.2",
        224 => "1.9",
        192 => "1.6",
        155 => "1.3",
        128 => "1",
        112 => "0.9",
        96 => "0.75",
        80 => "0.6",
        64 => "0.45",
        48 => "0.3",
        32 => "0.2",
        16 => "0.1",
        other => return Err(PlanError::UnknownBitrate(other)),
    })
}

fn x264_preset(speed: VideoEncodingSpeed) -> &'static str {
    use VideoEncodingSpeed as S;
    match speed {
        S::UltraFast => "ultrafast",
        S::SuperFast => "superfast",
        S::VeryFast => "veryfast",
        S::Faster => "faster",
        S::Fast => "fast",
        S::Medium => "medium",
        S::Slow => "slow",
        S::Slower => "slower",
        S::VerySlow => "veryslow",
    }
}

fn nvenc_preset(speed: VideoEncodingSpeed) -> &'static str {
    use VideoEncodingSpeed as S;
    match speed {
        S::UltraFast => "p1",
        S::SuperFast => "p2",
        S::VeryFast => "p3",
        S::Faster | S::Fast | S::Medium => "p4",
        S::Slow => "p5",
        S::Slower => "p6",
        S::VerySlow => "p7",
    }
}

fn amf_quality(speed: VideoEncodingSpeed) -> &'static str {
    use VideoEncodingSpeed as S;
    match speed {
        S::UltraFast | S::SuperFast | S::VeryFast | S::Faster | S::Fast => "speed",
        S::Medium | S::Slow => "balanced",
        S::Slower | S::VerySlow => "quality",
    }
}

fn channel_arguments(settings: &ConversionSettings) -> Result<String, PlanError> {
    let channels = settings.int(keys::AUDIO_CHANNEL_COUNT)?;
    Ok(if channels > 0 {
        format!("-ac {channels}")
    } else {
        String::new()
    })
}

/// `-vf` scale and rotation chain.
fn transform_arguments(
    preset: &ConversionPreset,
    hardware: HardwareAcceleration,
    unsupported_rotation: &mut Option<String>,
) -> Result<String, PlanError> {
    let h264 = matches!(preset.output_type(), OutputType::Mkv | OutputType::Mp4);
    let scale = preset.settings.float(keys::VIDEO_SCALE)?;
    let factor = format_two_decimals(scale);
    let mut chain = Vec::new();

    if h264 {
        // H.264 requires even dimensions.
        chain.push(if hardware == HardwareAcceleration::Cuda {
            format!("scale_cuda=trunc(iw*{factor}/2)*2:trunc(ih*{factor}/2)*2:format=yuv420p")
        } else {
            format!("scale=trunc(iw*{factor}/2)*2:trunc(ih*{factor}/2)*2")
        });
    } else if (scale - 1.0).abs() >= 0.005 {
        chain.push(format!("scale=iw*{factor}:ih*{factor}"));
    }

    let rotation = preset.settings.float(keys::VIDEO_ROTATION)?;
    if rotation.abs() >= 0.05 {
        // transpose=2 is 90 degrees counter-clockwise, transpose=1 clockwise.
        if (rotation - 90.0).abs() <= 0.05 {
            chain.push("transpose=2".to_owned());
        } else if (rotation - 180.0).abs() <= 0.05 {
            chain.push("vflip,hflip".to_owned());
        } else if (rotation - 270.0).abs() <= 0.05 {
            chain.push("transpose=1".to_owned());
        } else {
            *unsupported_rotation = Some(rotation.to_string());
        }
    }

    // Broad player compatibility; the CUDA scaler already sets the format.
    if h264 && hardware != HardwareAcceleration::Cuda {
        chain.push("format=yuv420p".to_owned());
    }

    Ok(chain.join(","))
}

fn video_filter(chain: &str) -> String {
    if chain.is_empty() {
        String::new()
    } else {
        format!("-vf \"{chain}\"")
    }
}

fn image_scale_arguments(settings: &ConversionSettings) -> Result<String, PlanError> {
    let scale = settings.float(keys::IMAGE_SCALE)?;
    Ok(if (scale - 1.0).abs() >= 0.005 {
        let factor = format_two_decimals(scale);
        format!("-vf scale=iw*{factor}:ih*{factor}")
    } else {
        String::new()
    })
}

/// Plans the FFmpeg passes that convert `input` with `preset`.
pub fn plan(preset: &ConversionPreset, request: PlanInput<'_>) -> Result<Plan, PlanError> {
    let PlanInput {
        input,
        output,
        hardware,
        palette_path,
    } = request;
    let settings = &preset.settings;
    let mut unsupported_rotation = None;

    let single = |encoder: &str| Pass {
        name: PassName::Conversion,
        arguments: format!("{BASE} -i \"{input}\" {encoder} \"{output}\""),
        delete_afterwards: None,
    };

    if settings.bool(keys::ENABLE_FFMPEG_CUSTOM_COMMAND)? {
        let custom = settings
            .get(keys::FFMPEG_CUSTOM_COMMAND)
            .unwrap_or_default();
        return Ok(Plan {
            passes: vec![single(custom)],
            unsupported_rotation,
        });
    }

    let passes = match preset.output_type() {
        OutputType::Aac => {
            let channels = channel_arguments(settings)?;
            let quality = aac_quality(settings.int(keys::AUDIO_BITRATE)?)?;
            vec![single(&format!(
                "-c:a aac -q:a {quality} {channels} {AAC_METADATA}"
            ))]
        }
        OutputType::Avi => {
            let quality = settings.int(keys::VIDEO_QUALITY)?;
            let bitrate = settings.int(keys::AUDIO_BITRATE)?;
            let transform =
                transform_arguments(preset, HardwareAcceleration::Off, &mut unsupported_rotation)?;
            let audio = if settings.bool(keys::ENABLE_AUDIO)? {
                format!("-c:a libmp3lame -qscale:a {}", mp3_quality(bitrate)?)
            } else {
                "-an".to_owned()
            };
            let filter = video_filter(&transform);
            vec![single(&format!(
                "-c:v mpeg4 -vtag xvid -qscale:v {} {audio} {filter} {MP3_METADATA}",
                31_i32.wrapping_sub(quality)
            ))]
        }
        OutputType::Flac => {
            let channels = channel_arguments(settings)?;
            vec![single(&format!("-compression_level 12 {channels}"))]
        }
        OutputType::Gif => {
            let transform =
                transform_arguments(preset, HardwareAcceleration::Off, &mut unsupported_rotation)?;
            let fps = settings.int(keys::VIDEO_FRAMES_PER_SECOND)?;
            let chain = if transform.is_empty() {
                format!("fps={fps}")
            } else {
                format!("{transform},fps={fps}")
            };
            vec![
                Pass {
                    name: PassName::IndexingColors,
                    arguments: format!(
                        "{BASE} -i \"{input}\" -vf \"{chain},palettegen\" \"{palette_path}\""
                    ),
                    delete_afterwards: Some(palette_path.to_owned()),
                },
                single(&format!(
                    "-i \"{palette_path}\" -lavfi \"{chain},paletteuse\""
                )),
            ]
        }
        OutputType::Ico => vec![single("")],
        OutputType::Jpg => {
            let quality = settings.int(keys::IMAGE_QUALITY)?;
            let scale = image_scale_arguments(settings)?;
            vec![single(&format!(
                "-q:v {} {scale}",
                31_i32.wrapping_sub(quality)
            ))]
        }
        OutputType::Mp3 => {
            let channels = channel_arguments(settings)?;
            let mode = settings.encoding_mode()?;
            let bitrate = settings.int(keys::AUDIO_BITRATE)?;
            let encoder = match mode {
                EncodingMode::Mp3Vbr => format!(
                    "-codec:a libmp3lame -q:a {} {channels} {MP3_METADATA}",
                    mp3_quality(bitrate)?
                ),
                EncodingMode::Mp3Cbr => {
                    format!("-codec:a libmp3lame -b:a {bitrate}k {channels} {MP3_METADATA}")
                }
                _ => String::new(),
            };
            vec![single(&encoder)]
        }
        OutputType::Mkv | OutputType::Mp4 => {
            let quality = settings.int(keys::VIDEO_QUALITY)?;
            let speed = settings.video_encoding_speed()?;
            let bitrate = settings.int(keys::AUDIO_BITRATE)?;
            let transform = transform_arguments(preset, hardware, &mut unsupported_rotation)?;
            let filter = video_filter(&transform);
            let audio = if settings.bool(keys::ENABLE_AUDIO)? {
                format!("-c:a aac -qscale:a {}", aac_quality(bitrate)?)
            } else {
                "-an".to_owned()
            };
            let crf = 51_i32.wrapping_sub(quality);
            let (codec, codec_arguments, hardware_arguments) = match hardware {
                HardwareAcceleration::Off => (
                    "libx264",
                    format!("-preset {} -crf {crf}", x264_preset(speed)),
                    "",
                ),
                HardwareAcceleration::Cuda => (
                    "h264_nvenc",
                    format!("-preset {} -rc constqp -qp {crf}", nvenc_preset(speed)),
                    "-hwaccel cuda -hwaccel_output_format cuda",
                ),
                HardwareAcceleration::Amf => (
                    "h264_amf",
                    format!(
                        "-usage transcoding -quality {} -qp_i {crf} -qp_p {crf} -qp_b {}",
                        amf_quality(speed),
                        crf.saturating_add(2).min(51)
                    ),
                    "",
                ),
            };
            vec![Pass {
                name: PassName::Conversion,
                arguments: format!(
                    "{BASE} {hardware_arguments} -i \"{input}\" -c:v {codec} {codec_arguments} {audio} {filter} \"{output}\""
                ),
                delete_afterwards: None,
            }]
        }
        OutputType::Ogg => {
            let channels = channel_arguments(settings)?;
            let quality = vorbis_quality(settings.int(keys::AUDIO_BITRATE)?)?;
            vec![single(&format!(
                "-vn -codec:a libvorbis -qscale:a {quality} {channels}"
            ))]
        }
        OutputType::Ogv => {
            let quality = settings.int(keys::VIDEO_QUALITY)?;
            let bitrate = settings.int(keys::AUDIO_BITRATE)?;
            let transform =
                transform_arguments(preset, HardwareAcceleration::Off, &mut unsupported_rotation)?;
            let filter = video_filter(&transform);
            let audio = if settings.bool(keys::ENABLE_AUDIO)? {
                format!("-codec:a libvorbis -qscale:a {}", vorbis_quality(bitrate)?)
            } else {
                "-an".to_owned()
            };
            vec![single(&format!(
                "-codec:v libtheora -qscale:v {quality} {audio} {filter}"
            ))]
        }
        OutputType::Png => {
            let scale = image_scale_arguments(settings)?;
            vec![single(&format!("-compression_level 100 {scale}"))]
        }
        OutputType::Wav => {
            let channels = channel_arguments(settings)?;
            let codec = match settings.encoding_mode()? {
                EncodingMode::Wav8 => "pcm_s8le",
                EncodingMode::Wav16 => "pcm_s16le",
                EncodingMode::Wav24 => "pcm_s24le",
                EncodingMode::Wav32 => "pcm_s32le",
                other => return Err(PlanError::UnknownWavEncoding(other.name())),
            };
            vec![single(&format!("-acodec {codec} {channels}"))]
        }
        OutputType::Webm => {
            let quality = settings.int(keys::VIDEO_QUALITY)?;
            let bitrate = settings.int(keys::AUDIO_BITRATE)?;
            let encoding = if quality == 63 {
                "-lossless 1".to_owned()
            } else {
                format!("-crf {} -b:v 0", 63_i32.wrapping_sub(quality))
            };
            let transform =
                transform_arguments(preset, HardwareAcceleration::Off, &mut unsupported_rotation)?;
            let filter = video_filter(&transform);
            let audio = if settings.bool(keys::ENABLE_AUDIO)? {
                format!("-c:a libvorbis -qscale:a {}", vorbis_quality(bitrate)?)
            } else {
                "-an".to_owned()
            };
            vec![single(&format!(
                "-c:v libvpx-vp9 {encoding} {audio} {filter}"
            ))]
        }
        other @ (OutputType::None | OutputType::Avif | OutputType::Pdf | OutputType::Webp) => {
            return Err(PlanError::UnsupportedOutput(other));
        }
    };

    Ok(Plan {
        passes,
        unsupported_rotation,
    })
}
