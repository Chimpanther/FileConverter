//! Conversion engines: one [`Job`] converts one input with one preset,
//! following `ConversionJob*.cs` of the original.
//!
//! FFmpeg and ImageMagick run as child processes; everything else the
//! operating system provides goes through [`platform::Platform`].

mod engine;
mod failure;
mod files;
mod job;
mod magick;
pub mod platform;
mod process;
mod status;

pub use engine::{Engine, LogSink};
pub use failure::{JobFailure, JobNotice, JobStage};
pub use job::Job;
pub use status::{JobEvent, JobHandle, JobListener, JobState, JobStatus};
