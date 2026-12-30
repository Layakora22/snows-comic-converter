//! Core library for `kcc-rs` / **Snow's Comic Converter** — a fast, native
//! Rust rewrite of Kindle Comic Converter's core pipeline.

pub mod archive;
pub mod epub;
pub mod image_proc;
pub mod metadata;
pub mod pipeline;
pub mod profiles;

pub use image_proc::{ResizeFilter, SpreadMode};
pub use metadata::ComicMetadata;
pub use pipeline::{
    convert, convert_with_progress, discover_batch_archives, ConversionOptions, ConversionReport,
    OutputFormat, PipelineError,
};
pub use profiles::{find_profile, DeviceProfile, PROFILES};
