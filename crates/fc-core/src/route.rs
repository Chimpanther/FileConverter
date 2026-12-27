//! Which engine converts a file (`ConversionJobFactory.cs`).

use crate::category::OfficeApp;
use crate::dotnet::to_lower_invariant;
use crate::output::OutputType;
use crate::winpath;

/// The conversion pipeline used for a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JobKind {
    /// Audio-CD track extraction followed by encoding.
    CdTrack,
    /// Document export through Microsoft Office.
    Office(OfficeApp),
    /// PNG intermediate followed by FFmpeg.
    Icon,
    /// Optional PNG intermediate followed by FFmpeg.
    Gif,
    ImageMagick,
    Ffmpeg,
}

/// The input has no extension, which the original cannot handle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the input file has no extension")]
pub struct NoExtension;

/// Picks the pipeline. The input extension wins over the output type.
pub fn job_kind(input: &str, output: OutputType) -> Result<JobKind, NoExtension> {
    let extension = to_lower_invariant(winpath::extension_without_dot(input));
    if extension.is_empty() {
        return Err(NoExtension);
    }
    if extension == "cda" {
        return Ok(JobKind::CdTrack);
    }
    if let Some(app) = OfficeApp::for_extension(&extension) {
        return Ok(JobKind::Office(app));
    }
    Ok(match output {
        OutputType::Ico => JobKind::Icon,
        OutputType::Gif => JobKind::Gif,
        OutputType::Pdf
        | OutputType::Avif
        | OutputType::Jpg
        | OutputType::Png
        | OutputType::Webp => JobKind::ImageMagick,
        _ => JobKind::Ffmpeg,
    })
}
