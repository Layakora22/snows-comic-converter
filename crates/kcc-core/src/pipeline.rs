//! High-level conversion pipeline orchestrating archive loading, parallel
//! image processing, live progress reporting, cancellation, and packaging.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

use rayon::prelude::*;
use thiserror::Error;

use crate::archive::{is_image_name, load_input, natural_cmp, ArchiveError};
use crate::epub::{write_cbz, write_epub};
use crate::image_proc::{process_page, ImageError, ImageOptions, ResizeFilter, SpreadMode};
use crate::profiles::find_profile;

/// If `input` is a directory containing `.cbz`/`.zip` archives (and no direct image files),
/// returns those archives sorted in natural order for batch conversion.
pub fn discover_batch_archives(input: &Path) -> Vec<PathBuf> {
    if !input.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(input) else {
        return Vec::new();
    };
    let mut archives = Vec::new();
    let mut has_images = false;
    for entry in entries.flatten() {
        let p = entry.path();
        if !p.is_file() {
            continue;
        }
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default();
        if is_image_name(name) {
            has_images = true;
            break;
        }
        let ext = p
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(ext.as_str(), "cbz" | "zip") {
            archives.push(p);
        }
    }
    if has_images {
        return Vec::new();
    }
    archives.sort_by(|a, b| natural_cmp(&a.to_string_lossy(), &b.to_string_lossy()));
    archives
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputFormat {
    Cbz,
    Epub,
}

#[derive(Debug, Clone)]
pub struct ConversionOptions {
    pub input: PathBuf,
    pub output: Option<PathBuf>,
    pub profile_code: String,
    pub format: OutputFormat,
    pub crop_margins: bool,
    pub crop_dark_margins: bool,
    pub grayscale: Option<bool>,
    pub eink_16: bool,
    pub auto_contrast: bool,
    pub pad_to_screen: bool,
    pub gamma: Option<f32>,
    pub spread_mode: SpreadMode,
    pub manga_style: bool,
    pub filter: ResizeFilter,
    pub jpeg_quality: u8,
}

impl ConversionOptions {
    pub fn with_defaults(input: PathBuf, profile_code: impl Into<String>, format: OutputFormat) -> Self {
        Self {
            input,
            output: None,
            profile_code: profile_code.into(),
            format,
            crop_margins: true,
            crop_dark_margins: true,
            grayscale: None,
            eink_16: false,
            auto_contrast: false,
            pad_to_screen: false,
            gamma: None,
            spread_mode: SpreadMode::Keep,
            manga_style: false,
            filter: ResizeFilter::Lanczos3,
            jpeg_quality: 85,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConversionReport {
    pub title: String,
    pub input_pages: usize,
    pub output_pages: usize,
    pub output_path: PathBuf,
    pub profile_code: String,
}

#[derive(Debug, Error)]
pub enum PipelineError {
    #[error("unknown device profile: {0}")]
    UnknownProfile(String),
    #[error("conversion cancelled")]
    Cancelled,
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    #[error(transparent)]
    Image(#[from] ImageError),
    #[error("output write error: {0}")]
    Io(#[from] io::Error),
}

pub fn convert(opts: &ConversionOptions) -> Result<ConversionReport, PipelineError> {
    convert_with_progress(opts, None, |_, _| {})
}

pub fn convert_with_progress<F>(
    opts: &ConversionOptions,
    cancel: Option<&AtomicBool>,
    on_progress: F,
) -> Result<ConversionReport, PipelineError>
where
    F: Fn(usize, usize) + Send + Sync,
{
    let profile = find_profile(&opts.profile_code)
        .ok_or_else(|| PipelineError::UnknownProfile(opts.profile_code.clone()))?;

    let comic = load_input(&opts.input)?;
    let title = comic.metadata.display_title(&comic.title_hint);
    let input_pages = comic.pages.len();
    on_progress(0, input_pages);

    let mut img_opts = ImageOptions::from_profile(profile);
    img_opts.crop_margins = opts.crop_margins;
    img_opts.crop_dark_margins = opts.crop_dark_margins;
    if let Some(g) = opts.grayscale {
        img_opts.grayscale = g;
    }
    img_opts.eink_16 = opts.eink_16;
    img_opts.auto_contrast = opts.auto_contrast;
    img_opts.pad_to_screen = opts.pad_to_screen;
    if let Some(gamma) = opts.gamma {
        img_opts.gamma = gamma;
    }
    img_opts.spread_mode = opts.spread_mode;
    img_opts.manga_style = opts.manga_style;
    img_opts.filter = opts.filter;
    img_opts.jpeg_quality = opts.jpeg_quality;

    let done = AtomicUsize::new(0);
    let cb_lock = Mutex::new(());
    let nested: Result<Vec<_>, PipelineError> = comic
        .pages
        .par_iter()
        .enumerate()
        .map(|(idx, page)| {
            if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                return Err(PipelineError::Cancelled);
            }
            let out = process_page(&page.bytes, idx, &img_opts)?;
            let current = done.fetch_add(1, Ordering::Relaxed) + 1;
            if let Ok(_guard) = cb_lock.try_lock() {
                on_progress(current, input_pages);
            }
            Ok(out)
        })
        .collect();
    let processed: Vec<_> = nested?.into_iter().flatten().collect();
    on_progress(input_pages, input_pages);

    if cancel.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
        return Err(PipelineError::Cancelled);
    }

    let out_path = opts
        .output
        .clone()
        .unwrap_or_else(|| default_output_path(&opts.input, opts.format, profile.code));

    match opts.format {
        OutputFormat::Cbz => write_cbz(&out_path, &processed)?,
        OutputFormat::Epub => write_epub(
            &out_path,
            &title,
            &comic.metadata,
            &processed,
            profile.width,
            profile.height,
            opts.manga_style,
        )?,
    }

    Ok(ConversionReport {
        title,
        input_pages,
        output_pages: processed.len(),
        output_path: out_path,
        profile_code: profile.code.to_string(),
    })
}

fn default_output_path(input: &Path, format: OutputFormat, profile_code: &str) -> PathBuf {
    let stem = input
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let ext = match format {
        OutputFormat::Cbz => "cbz",
        OutputFormat::Epub => "epub",
    };
    let parent = input.parent().unwrap_or_else(|| Path::new("."));
    parent.join(format!("{stem}_{profile_code}.{ext}"))
}
