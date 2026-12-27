//! Image conversion through `magick.exe`, reproducing the calls the original
//! made into Magick.NET (`ConversionJob_ImageMagick.cs`).

use std::process::Command;

use fc_core::dotnet::{InvalidValue, to_lower_invariant};
use fc_core::preset::keys;
use fc_core::{ConversionPreset, OutputType, winpath};

use crate::engine::Engine;
use crate::failure::JobFailure;
use crate::files;
use crate::process::{self, Diagnostics};
use crate::status::Shared;

/// Resolution PDF pages are rasterised at, and recorded in PDF outputs.
pub(crate) const PDF_DPI: f32 = 200.0;

/// Variables of a user's own ImageMagick installation that would make the
/// bundled one load foreign modules or configuration.
const FOREIGN_VARIABLES: [&str; 4] = [
    "MAGICK_HOME",
    "MAGICK_CONFIGURE_PATH",
    "MAGICK_CODER_MODULE_PATH",
    "MAGICK_CODER_FILTER_PATH",
];

/// Prefixes ImageMagick puts before its messages.
const PROGRAM_PREFIXES: [&str; 4] = ["magick.exe: ", "magick: ", "identify.exe: ", "identify: "];

/// `input` as `magick` has to be given it to read that very file: it expands `%`
/// escapes in the name of an image it is asked to convert (`y%d.png` reads
/// `y0.png`), which Magick.NET did not. `identify` takes names literally, and
/// output names are expanded by both, so neither goes through this.
fn literal(input: &str) -> String {
    input.replace('%', "%%")
}

/// Fails unless `input` is a file. `magick` takes a missing name containing
/// `[..]` or `{..}` as a pattern and would read another file, where Magick.NET
/// reports the missing one.
pub(crate) fn require_input(input: &str) -> Result<(), JobFailure> {
    if files::is_file(input) {
        Ok(())
    } else {
        Err(JobFailure::Exception(format!(
            "unable to open image '{input}': No such file or directory"
        )))
    }
}

/// The input argument for one page of a document.
pub(crate) fn page_spec(input: &str, page: usize) -> String {
    format!("{}[{page}]", literal(input))
}

/// The input argument for a single-image read: the forced format the original
/// sets for some extensions, and the first frame.
pub(crate) fn read_spec(input: &str) -> String {
    let format = match to_lower_invariant(winpath::extension(input)).as_str() {
        ".avif" => "avif:",
        ".cr2" => "cr2:",
        ".dng" => "dng:",
        _ => "",
    };
    format!("{format}{}[0]", literal(input))
}

/// The percentage Magick.NET applies for a scale factor: a whole number,
/// rounded half away from zero.
fn percentage(scale: f32) -> f64 {
    f64::from(scale * 100.0).round()
}

/// The square an image is fitted into when clamped to a power of two.
pub(crate) fn power_of_two(width: u32, height: u32) -> u32 {
    let reference = u64::from(width.min(height));
    let mut size: u64 = 2;
    while size * 2 <= reference {
        size *= 2;
    }
    u32::try_from(size).unwrap_or(u32::MAX)
}

/// The operations applied to one image, in the original's order. The power of
/// two clamp needs the size the image has at that point, so it splits the list.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Operations {
    pub before_clamp: Vec<String>,
    pub clamp_to_power_of_two: bool,
    pub after_clamp: Vec<String>,
}

fn pair(flag: &str, value: impl Into<String>) -> [String; 2] {
    [flag.to_owned(), value.into()]
}

/// `ConvertImage` up to the write. PDF pages ignore the scale setting because
/// it already set their resolution.
pub(crate) fn operations(
    preset: &ConversionPreset,
    ignore_scale: bool,
) -> Result<Operations, JobFailure> {
    let settings = &preset.settings;
    let invalid = |error: InvalidValue| JobFailure::Exception(error.to_string());
    let mut operations = Operations::default();

    if !ignore_scale && settings.contains(keys::IMAGE_SCALE) {
        let scale = settings.float(keys::IMAGE_SCALE).map_err(invalid)?;
        if (scale - 1.0).abs() >= 0.005 {
            let value = format!("{}%", percentage(scale));
            operations.before_clamp.extend(pair("-scale", value));
        }
    }

    if settings.contains(keys::IMAGE_ROTATION) {
        let angle = settings.float(keys::IMAGE_ROTATION).map_err(invalid)?;
        if angle.abs() >= 0.05 {
            // ImageMagick turns clockwise for positive angles, presets
            // counter-clockwise.
            let value = f64::from(-angle).to_string();
            operations.before_clamp.extend(pair("-rotate", value));
        }
    }

    if settings.contains(keys::IMAGE_CLAMP_SIZE_POWER_OF_2) {
        operations.clamp_to_power_of_two = settings
            .bool(keys::IMAGE_CLAMP_SIZE_POWER_OF_2)
            .map_err(invalid)?;
    }

    if settings.contains(keys::IMAGE_MAXIMUM_SIZE) {
        let maximum = settings.uint(keys::IMAGE_MAXIMUM_SIZE).map_err(invalid)?;
        if maximum > 0 {
            // Fit inside the square, shrinking only.
            let value = format!("{maximum}x{maximum}>");
            operations.after_clamp.extend(pair("-scale", value));
        }
    }

    match preset.output_type() {
        OutputType::Avif | OutputType::Jpg | OutputType::Webp => {
            let quality = settings.uint(keys::IMAGE_QUALITY).map_err(invalid)?;
            // The Magick.NET property clamps; 0 would mean "unset" here.
            let value = quality.clamp(1, 100).to_string();
            operations.after_clamp.extend(pair("-quality", value));
        }
        OutputType::Png => operations.after_clamp.extend(pair("-quality", "95")),
        OutputType::Pdf => {
            // `-density` alone keeps the unit of the source, so a metric one
            // (every BMP) would mean 200 dots per centimetre.
            operations
                .after_clamp
                .extend(pair("-units", "PixelsPerInch"));
            operations
                .after_clamp
                .extend(pair("-density", PDF_DPI.to_string()));
        }
        other => return Err(JobFailure::UnsupportedOutputFormat(other)),
    }

    Ok(operations)
}

/// The share of one operation reported by a `-monitor` line. Reading the input
/// is not reported because the original attached its handler after loading.
fn monitor_percentage(line: &str) -> Option<Option<f32>> {
    let rest = line.strip_suffix("% complete")?;
    let (operation, percentage) = rest.rsplit_once(", ")?;
    let loading = operation
        .get(..4)
        .is_some_and(|start| start.eq_ignore_ascii_case("load"));
    let percentage = percentage.parse::<f32>().ok()?;
    Some((!loading).then_some(percentage))
}

/// The message Magick.NET would have raised: the first error ImageMagick
/// printed, without the program name.
fn error_message(diagnostics: &str) -> Option<String> {
    let mut entries: Vec<String> = Vec::new();
    for line in diagnostics.lines() {
        let message = PROGRAM_PREFIXES
            .iter()
            .find_map(|prefix| line.strip_prefix(prefix));
        match (message, entries.last_mut()) {
            (Some(message), _) => entries.push(message.to_owned()),
            (None, Some(entry)) => {
                entry.push('\n');
                entry.push_str(line);
            }
            (None, None) => entries.push(line.to_owned()),
        }
    }
    let severe = entries
        .iter()
        .position(|entry| entry.contains("@ error/") || entry.contains("@ fatal/"))
        .unwrap_or(0);
    let entry = entries.get(severe)?.trim_end();
    Some(entry.strip_suffix('.').unwrap_or(entry).to_owned())
}

/// Runs the bundled ImageMagick for one job.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Magick<'a> {
    engine: &'a Engine,
    job: &'a Shared,
}

impl<'a> Magick<'a> {
    pub(crate) fn new(engine: &'a Engine, job: &'a Shared) -> Self {
        Self { engine, job }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(self.engine.magick_path());
        command.env("MAGICK_GHOSTSCRIPT_PATH", &self.engine.application_dir);
        for variable in FOREIGN_VARIABLES {
            command.env_remove(variable);
        }
        command
    }

    /// Runs one command and returns what it wrote to standard output. A
    /// cancelled run returns `Canceled`.
    fn run(
        &self,
        arguments: &[String],
        mut on_percentage: impl FnMut(f32),
    ) -> Result<String, JobFailure> {
        let mut command = self.command();
        command.args(arguments);
        self.engine
            .log(&format!("Execute command: magick {}.", arguments.join(" ")));

        // The progress reports are a great many small writes.
        let collected = if arguments.first().is_some_and(|first| first == "-monitor") {
            Diagnostics::File
        } else {
            Diagnostics::Pipe
        };

        let mut diagnostics = String::new();
        let finished =
            process::run(
                &mut command,
                self.job,
                true,
                collected,
                |line| match monitor_percentage(line) {
                    Some(Some(percentage)) => on_percentage(percentage),
                    Some(None) => {}
                    None if line.is_empty() => {}
                    None => {
                        diagnostics.push_str(line);
                        diagnostics.push('\n');
                    }
                },
            )
            .map_err(|error| JobFailure::Exception(error.to_string()))?;

        let Some(finished) = finished else {
            return Err(JobFailure::Canceled);
        };
        if self.job.is_cancel_requested() {
            return Err(JobFailure::Canceled);
        }
        if !diagnostics.is_empty() {
            self.engine.log(&format!("magick output: {diagnostics}"));
        }
        if finished.status.success() {
            Ok(finished.stdout)
        } else {
            let message = error_message(&diagnostics)
                .unwrap_or_else(|| format!("magick failed ({})", finished.status));
            Err(JobFailure::Exception(message))
        }
    }

    /// The number of images in a document.
    pub(crate) fn page_count(&self, input: &str) -> Result<usize, JobFailure> {
        require_input(input)?;
        let arguments = ["identify", "-format", "x\\n", input].map(str::to_owned);
        let output = self.run(&arguments, |_| {})?;
        Ok(output.lines().filter(|line| !line.is_empty()).count())
    }

    fn size(&self, read: &[String], operations: &[String]) -> Result<(u32, u32), JobFailure> {
        let mut arguments = [read, operations].concat();
        arguments.extend(["-format", "%w %h\\n", "info:"].map(str::to_owned));
        let output = self.run(&arguments, |_| {})?;
        let mut numbers = output
            .split_whitespace()
            .map_while(|number| number.parse().ok());
        match (numbers.next(), numbers.next()) {
            (Some(width), Some(height)) => Ok((width, height)),
            _ => Err(JobFailure::Exception(format!(
                "magick did not report the image size: {output}"
            ))),
        }
    }

    /// Reads `read` (reading options and input), applies `operations` and
    /// writes `output`. `on_percentage` follows each step from 0 to 100.
    pub(crate) fn convert(
        &self,
        read: &[String],
        operations: Operations,
        output: &str,
        on_percentage: impl FnMut(f32),
    ) -> Result<(), JobFailure> {
        let Operations {
            mut before_clamp,
            clamp_to_power_of_two,
            after_clamp,
        } = operations;
        if clamp_to_power_of_two {
            let (width, height) = self.size(read, &before_clamp)?;
            let size = power_of_two(width, height);
            self.engine.log(&format!(
                "Clamp size to the nearest power of 2 size (from {width}x{height} to {size}x{size})."
            ));
            before_clamp.extend(pair("-scale", format!("{size}x{size}")));
        }

        let mut arguments = vec!["-monitor".to_owned()];
        arguments.extend_from_slice(read);
        arguments.extend(before_clamp);
        arguments.extend(after_clamp);
        arguments.push(output.to_owned());
        self.run(&arguments, on_percentage)?;
        // Magick.NET raises when it cannot write; magick.exe can fail to write
        // (a PNG beyond the path length limit) and still report success. A `%`
        // in the name is expanded by ImageMagick, so such a file is expected to
        // be elsewhere.
        if !output.contains('%') && !files::is_file(output) {
            return Err(JobFailure::Exception(format!(
                "WriteBlob Failed `{output}'"
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preset(output: OutputType, settings: &[(&str, &str)]) -> ConversionPreset {
        let mut preset = ConversionPreset::new("p", output, &[]);
        for (key, value) in settings {
            preset.settings.set(key, *value);
        }
        preset
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|&value| value.to_owned()).collect()
    }

    #[test]
    fn read_specs_force_formats_and_take_the_first_frame() {
        assert_eq!(read_spec("C:\\a\\p.JPG"), "C:\\a\\p.JPG[0]");
        assert_eq!(read_spec("C:\\a\\p.CR2"), "cr2:C:\\a\\p.CR2[0]");
        assert_eq!(read_spec("C:\\a\\p.avif"), "avif:C:\\a\\p.avif[0]");
        assert_eq!(read_spec("C:\\a\\p.gif"), "C:\\a\\p.gif[0]");
    }

    #[test]
    fn percent_signs_in_input_names_are_not_expanded() {
        assert_eq!(read_spec("C:\\a%d\\y%%.png"), "C:\\a%%d\\y%%%%.png[0]");
        assert_eq!(read_spec("C:\\100%.dng"), "dng:C:\\100%%.dng[0]");
        assert_eq!(page_spec("C:\\y%d.pdf", 2), "C:\\y%%d.pdf[2]");
    }

    #[test]
    fn scale_becomes_a_whole_percentage() {
        // Measured with Magick.NET: 7.5 % becomes 8 % and 12.5 % becomes 13 %.
        for (scale, expected) in [(0.075, 8.0), (0.125, 13.0), (0.5, 50.0), (16.0, 1600.0)] {
            assert_eq!(percentage(scale), expected, "{scale}");
        }
    }

    #[test]
    fn operations_follow_the_original_order() {
        let preset = preset(
            OutputType::Jpg,
            &[
                (keys::IMAGE_SCALE, "0.5"),
                (keys::IMAGE_ROTATION, "90"),
                (keys::IMAGE_CLAMP_SIZE_POWER_OF_2, "True"),
                (keys::IMAGE_MAXIMUM_SIZE, "256"),
                (keys::IMAGE_QUALITY, "0"),
            ],
        );
        assert_eq!(
            operations(&preset, false),
            Ok(Operations {
                before_clamp: strings(&["-scale", "50%", "-rotate", "-90"]),
                clamp_to_power_of_two: true,
                after_clamp: strings(&["-scale", "256x256>", "-quality", "1"]),
            })
        );
        assert_eq!(
            operations(&preset, true).map(|o| o.before_clamp),
            Ok(strings(&["-rotate", "-90"]))
        );
    }

    #[test]
    fn outputs_have_their_own_quality_rules() {
        assert_eq!(
            operations(&preset(OutputType::Png, &[]), false).map(|o| o.after_clamp),
            Ok(strings(&["-quality", "95"]))
        );
        assert_eq!(
            operations(&preset(OutputType::Pdf, &[]), false).map(|o| o.after_clamp),
            Ok(strings(&["-units", "PixelsPerInch", "-density", "200"]))
        );
        assert_eq!(
            operations(&preset(OutputType::Mp3, &[]), false),
            Err(JobFailure::UnsupportedOutputFormat(OutputType::Mp3))
        );
    }

    #[test]
    fn power_of_two_fits_the_smaller_side() {
        assert_eq!(power_of_two(1920, 1080), 1024);
        assert_eq!(power_of_two(1, 1), 2);
        assert_eq!(power_of_two(1000, 10), 8);
        assert_eq!(power_of_two(256, 512), 256);
    }

    #[test]
    fn monitor_lines_report_every_step_but_loading() {
        assert_eq!(
            monitor_percentage("load image[photo.jpg]: 3 of 180, 01% complete"),
            Some(None)
        );
        assert_eq!(
            monitor_percentage("Load/Image/C:\\a, b\\x.pdf: 3 of 4, 75% complete"),
            Some(None)
        );
        assert_eq!(
            monitor_percentage("save image[mon.jpg]: 149 of 150, 100% complete"),
            Some(Some(100.0))
        );
        assert_eq!(
            monitor_percentage("magick.exe: improper image header"),
            None
        );
    }

    #[test]
    fn error_messages_match_magick_net() {
        assert_eq!(
            error_message(
                "magick.exe: improper image header `C:\\a\\broken.png' @ error/png.c/ReadPNGImage/3992.\n\
                 magick.exe: no images defined `x.jpg' @ error/convert.c/ConvertImageCommand/3362.\n"
            )
            .as_deref(),
            Some("improper image header `C:\\a\\broken.png' @ error/png.c/ReadPNGImage/3992")
        );
        assert_eq!(
            error_message(
                "magick.exe: some warning @ warning/a.c/B/1.\n\
                 magick.exe: Postscript delegate failed `gs': rangecheck\n @ error/g.h/I/308.\n"
            )
            .as_deref(),
            Some("Postscript delegate failed `gs': rangecheck\n @ error/g.h/I/308")
        );
        assert_eq!(error_message(""), None);
    }
}
