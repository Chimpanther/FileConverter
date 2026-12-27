//! Plays Explorer against the built `FileConverterExtension.dll`: loads it,
//! asks for the class object, initialises with a data object for disposable
//! files, walks the menu it builds and invokes its commands. This executable,
//! copied as `FileConverter.exe`, stands in for the application and records
//! how it was started.
//!
//! Without arguments only the checks that leave the machine alone run. The menu
//! scenarios write `HKCU\Software\FileConverter` and the user's settings file:
//! run them with `-- --ignored`, in a disposable Wine prefix or virtual machine.
//! They refuse to start where either already exists.

// Acting as Explorer is all Win32 calls.
#![allow(unsafe_code)]

#[cfg(windows)]
mod host;
#[cfg(windows)]
mod scenarios;
#[cfg(windows)]
#[path = "../support/mod.rs"]
mod support;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let launched = arguments
        .first()
        .and_then(|first| first.to_str())
        .is_some_and(|first| first == "--settings" || first == "--conversion-preset");
    if launched {
        host::record_launch();
        return std::process::ExitCode::SUCCESS;
    }
    scenarios::run(&arguments)
}

#[cfg(not(windows))]
fn main() {
    println!("explorer: the shell extension exists on Windows only; nothing to run");
}
