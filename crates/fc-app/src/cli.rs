//! The command line (`Application.Initialize` in the original).

use std::io;

use fc_core::dotnet::to_lower_invariant;
use fc_i18n::english;

/// What the arguments ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// No arguments: the help window.
    Help,
    PostInstallInit,
    RegisterShellExtension(String),
    UnregisterShellExtension(String),
    Version,
    /// Conversions and/or windows.
    Run(Request),
    /// A value is missing or the input list cannot be read; the process ends.
    Abort,
    /// Parsing stopped at an unknown option. No conversion and no update check
    /// happens, but windows asked for before it still open.
    UnknownOption {
        settings: bool,
        verbose: bool,
    },
}

/// The options that lead to windows and conversions.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Request {
    pub settings: bool,
    pub verbose: bool,
    /// The full preset name, verbatim; the last one wins.
    pub preset: Option<String>,
    /// Inputs in the order given.
    pub files: Vec<String>,
}

/// An error the original reports in a message box while parsing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLineError {
    /// The exit code it sets; the first code of a run wins.
    pub code: Option<u32>,
    pub message: String,
}

impl CommandLineError {
    fn new(code: u32, message: impl Into<String>) -> Self {
        Self {
            code: Some(code),
            message: message.into(),
        }
    }
}

/// The lines of a text as .NET's `StreamReader.ReadLine` returns them: `\r\n`,
/// `\r` and `\n` end a line, and a final terminator adds no empty line.
pub fn split_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut rest = text;
    while let Some(end) = rest.find(['\r', '\n']) {
        lines.push(rest[..end].to_owned());
        let width = if rest[end..].starts_with("\r\n") {
            2
        } else {
            1
        };
        rest = &rest[end + width..];
    }
    if !rest.is_empty() {
        lines.push(rest.to_owned());
    }
    lines
}

/// Interprets the arguments, `args[0]` being the program.
///
/// Arguments are processed left to right and errors are reported as they are
/// met. `read_list` returns the lines of an `--input-files` list.
pub fn parse(
    args: &[String],
    mut read_list: impl FnMut(&str) -> io::Result<Vec<String>>,
    mut report: impl FnMut(CommandLineError),
) -> Launch {
    if args.len() == 1 {
        return Launch::Help;
    }

    let mut request = Request::default();
    let mut rest = args.iter().skip(1);
    while let Some(argument) = rest.next() {
        if argument.is_empty() {
            continue;
        }
        let Some(option) = argument.strip_prefix("--") else {
            request.files.push(argument.clone());
            continue;
        };
        match to_lower_invariant(option).as_str() {
            "post-install-init" => return Launch::PostInstallInit,
            // A missing path is reported and parsing goes on; it can only be
            // the last argument.
            "register-shell-extension" => match rest.next() {
                Some(path) => return Launch::RegisterShellExtension(path.clone()),
                None => report(CommandLineError::new(0x0B, english::INVALID_FORMAT)),
            },
            "unregister-shell-extension" => match rest.next() {
                Some(path) => return Launch::UnregisterShellExtension(path.clone()),
                None => report(CommandLineError::new(0x0D, english::INVALID_FORMAT)),
            },
            "version" => return Launch::Version,
            "settings" => request.settings = true,
            "conversion-preset" => match rest.next() {
                Some(name) => request.preset = Some(name.clone()),
                None => {
                    report(CommandLineError::new(0x01, english::INVALID_FORMAT));
                    return Launch::Abort;
                }
            },
            "input-files" => {
                let Some(list) = rest.next() else {
                    report(CommandLineError::new(0x02, english::INVALID_FORMAT));
                    return Launch::Abort;
                };
                match read_list(list) {
                    Ok(lines) => request.files.extend(lines),
                    Err(error) => {
                        report(CommandLineError::new(
                            0x03,
                            english::cant_read_input_files_list(error),
                        ));
                        return Launch::Abort;
                    }
                }
            }
            "verbose" => request.verbose = true,
            unknown => {
                report(CommandLineError {
                    code: None,
                    message: english::unknown_argument(unknown),
                });
                return Launch::UnknownOption {
                    settings: request.settings,
                    verbose: request.verbose,
                };
            }
        }
    }
    Launch::Run(request)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(args: &[&str]) -> (Launch, Vec<CommandLineError>) {
        let args: Vec<String> = std::iter::once("FileConverter.exe")
            .chain(args.iter().copied())
            .map(str::to_owned)
            .collect();
        let mut errors = Vec::new();
        let launch = parse(
            &args,
            |list| match list {
                "list.txt" => Ok(vec!["b.wav".to_owned(), String::new()]),
                _ => Err(io::Error::from(io::ErrorKind::NotFound)),
            },
            |error| errors.push(error),
        );
        (launch, errors)
    }

    fn codes(errors: &[CommandLineError]) -> Vec<Option<u32>> {
        errors.iter().map(|error| error.code).collect()
    }

    fn request(args: &[&str]) -> Request {
        match run(args).0 {
            Launch::Run(request) => request,
            other => panic!("expected a run, got {other:?}"),
        }
    }

    #[test]
    fn no_arguments_show_the_help() {
        assert_eq!(run(&[]).0, Launch::Help);
    }

    #[test]
    fn inputs_keep_their_order_and_the_last_preset_wins() {
        let got = request(&[
            "a.wav",
            "--Conversion-Preset",
            "A",
            "--input-files",
            "list.txt",
            "",
            "--CONVERSION-PRESET",
            "Folder/To Mp3",
            "c.wav",
        ]);
        assert_eq!(got.files, ["a.wav", "b.wav", "", "c.wav"]);
        assert_eq!(got.preset.as_deref(), Some("Folder/To Mp3"));
        assert!(!got.settings && !got.verbose);
    }

    #[test]
    fn a_preset_name_is_taken_verbatim() {
        assert_eq!(
            request(&["--conversion-preset", "--verbose"])
                .preset
                .as_deref(),
            Some("--verbose")
        );
    }

    #[test]
    fn immediate_options_stop_parsing() {
        assert_eq!(run(&["--version", "--nope"]).0, Launch::Version);
        assert_eq!(run(&["--post-install-init"]).0, Launch::PostInstallInit);
        assert_eq!(
            run(&["--register-shell-extension", "x.dll", "--nope"]).0,
            Launch::RegisterShellExtension("x.dll".into())
        );
        assert_eq!(
            run(&["--unregister-shell-extension", "x.dll"]).0,
            Launch::UnregisterShellExtension("x.dll".into())
        );
    }

    #[test]
    fn missing_values_and_unreadable_lists_end_the_run() {
        for (args, code) in [
            (&["--conversion-preset"][..], 1),
            (&["--input-files"][..], 2),
            (&["--input-files", "missing.txt"][..], 3),
        ] {
            let (launch, errors) = run(args);
            assert_eq!(launch, Launch::Abort);
            assert_eq!(codes(&errors), [Some(code)]);
        }
    }

    #[test]
    fn a_register_option_without_path_is_reported_and_parsing_goes_on() {
        let (launch, errors) = run(&["a.wav", "--register-shell-extension"]);
        assert_eq!(codes(&errors), [Some(0x0B)]);
        assert!(matches!(launch, Launch::Run(request) if request.files == ["a.wav"]));

        let (_, errors) = run(&["--unregister-shell-extension"]);
        assert_eq!(codes(&errors), [Some(0x0D)]);
    }

    #[test]
    fn an_unknown_option_keeps_the_windows_asked_for_so_far() {
        let (launch, errors) = run(&["--settings", "--Wrong", "--verbose"]);
        assert_eq!(
            launch,
            Launch::UnknownOption {
                settings: true,
                verbose: false
            }
        );
        assert_eq!(errors[0].code, None);
        assert_eq!(
            errors[0].message,
            "Unknown application argument: '--wrong'."
        );
    }

    #[test]
    fn lines_split_like_stream_reader() {
        assert_eq!(split_lines("a\r\nb\rc\n\nd"), ["a", "b", "c", "", "d"]);
        assert_eq!(split_lines("a\n"), ["a"]);
        assert!(split_lines("").is_empty());
    }
}
