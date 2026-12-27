//! FileConverter domain model.
//!
//! Everything here is pure: no filesystem, registry, clock or process access.
//! Behaviour is ported from the C# sources under `Application/` and checked
//! against golden files recorded from that code (`tests/golden/`).

pub mod category;
pub mod dotnet;
pub mod ffmpeg;
pub mod output;
pub mod preset;
pub mod progress;
pub mod route;
pub mod settings;
pub mod template;
pub mod version;
pub mod winpath;

pub use category::{InputCategory, OfficeApp};
pub use output::OutputType;
pub use preset::{
    ConversionPreset, ConversionSettings, EncodingMode, HardwareAcceleration, PostConversionAction,
    VideoEncodingSpeed,
};
pub use route::JobKind;
pub use settings::Settings;
pub use version::Version;

/// Version of the application, shown in window titles and compared by the
/// update check.
pub const APP_VERSION: Version = Version::new(3, 0, 0);
