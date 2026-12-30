use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, ValueEnum};
use kcc_core::{
    convert, discover_batch_archives, ConversionOptions, OutputFormat, ResizeFilter, SpreadMode,
    PROFILES,
};

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliFormat {
    Cbz,
    Epub,
}

impl From<CliFormat> for OutputFormat {
    fn from(value: CliFormat) -> Self {
        match value {
            CliFormat::Cbz => OutputFormat::Cbz,
            CliFormat::Epub => OutputFormat::Epub,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliFilter {
    Fast,
    Lanczos3,
}

impl From<CliFilter> for ResizeFilter {
    fn from(value: CliFilter) -> Self {
        match value {
            CliFilter::Fast => ResizeFilter::Fast,
            CliFilter::Lanczos3 => ResizeFilter::Lanczos3,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
enum CliSpread {
    Keep,
    Split,
    Rotate,
}

impl From<CliSpread> for SpreadMode {
    fn from(value: CliSpread) -> Self {
        match value {
            CliSpread::Keep => SpreadMode::Keep,
            CliSpread::Split => SpreadMode::Split,
            CliSpread::Rotate => SpreadMode::Rotate,
        }
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "kcc-rs",
    about = "Snow's Comic Converter CLI — fast native Rust comic & manga converter"
)]
struct Args {
    /// Input CBZ/ZIP archive, image directory, or folder of CBZ/ZIP volumes
    input: Option<PathBuf>,

    /// Output file path (or output directory for batch folders)
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Target device profile code (use --list-profiles to see options)
    #[arg(short, long, default_value = "KPW5")]
    profile: String,

    /// Output container format
    #[arg(short, long, value_enum, default_value_t = CliFormat::Epub)]
    format: CliFormat,

    /// Disable automatic outer margin cropping
    #[arg(long)]
    no_crop: bool,

    /// Only crop light/white margins (leave dark margins untouched)
    #[arg(long)]
    light_margins_only: bool,

    /// Force grayscale output even on color profiles
    #[arg(long)]
    grayscale: bool,

    /// Quantize grayscale output to 16 evenly spaced e-ink levels
    #[arg(long)]
    eink_16: bool,

    /// Apply gentle 0.5% percentile auto-contrast stretch
    #[arg(long)]
    auto_contrast: bool,

    /// Center and pad resized pages to the exact device screen resolution
    #[arg(long)]
    pad: bool,

    /// Override gamma correction factor
    #[arg(long)]
    gamma: Option<f32>,

    /// How to handle landscape double-page spreads
    #[arg(long, value_enum, default_value_t = CliSpread::Keep)]
    spread: CliSpread,

    /// Enable right-to-left manga reading order
    #[arg(long)]
    manga_style: bool,

    /// Image resampling filter
    #[arg(long, value_enum, default_value_t = CliFilter::Lanczos3)]
    filter: CliFilter,

    /// JPEG output quality (1-100)
    #[arg(long, default_value_t = 85)]
    quality: u8,

    /// Print supported device profiles and exit
    #[arg(long)]
    list_profiles: bool,
}

fn main() -> ExitCode {
    let args = Args::parse();

    if args.list_profiles {
        println!("{:<6} {:<11} {:<6} Description", "CODE", "RESOLUTION", "COLOR");
        for p in PROFILES {
            println!(
                "{:<6} {}x{:<6} {:<6} {}",
                p.code,
                p.width,
                p.height,
                if p.supports_color { "yes" } else { "no" },
                p.label
            );
        }
        return ExitCode::SUCCESS;
    }

    let Some(input) = args.input else {
        eprintln!("error: <INPUT> is required unless --list-profiles is specified");
        return ExitCode::FAILURE;
    };

    let format: OutputFormat = args.format.into();
    let filter: ResizeFilter = args.filter.into();
    let spread_mode: SpreadMode = args.spread.into();
    let quality = args.quality.clamp(1, 100);
    let batch = discover_batch_archives(&input);

    if !batch.is_empty() {
        let total = batch.len();
        for (idx, archive) in batch.iter().enumerate() {
            let out_file = args.output.as_ref().map(|dir| {
                let stem = archive
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("output");
                let ext = match format {
                    OutputFormat::Cbz => "cbz",
                    OutputFormat::Epub => "epub",
                };
                dir.join(format!("{stem}_{}.{ext}", args.profile))
            });
            let opts = ConversionOptions {
                input: archive.clone(),
                output: out_file,
                profile_code: args.profile.clone(),
                format,
                crop_margins: !args.no_crop,
                crop_dark_margins: !args.light_margins_only,
                grayscale: args.grayscale.then_some(true),
                eink_16: args.eink_16,
                auto_contrast: args.auto_contrast,
                pad_to_screen: args.pad,
                gamma: args.gamma,
                spread_mode,
                manga_style: args.manga_style,
                filter,
                jpeg_quality: quality,
            };
            match convert(&opts) {
                Ok(r) => println!(
                    "[{}/{total}] Converted \"{}\" ({} -> {} pages) -> {}",
                    idx + 1,
                    r.title,
                    r.input_pages,
                    r.output_pages,
                    r.output_path.display()
                ),
                Err(err) => {
                    eprintln!("error on {}: {err}", archive.display());
                    return ExitCode::FAILURE;
                }
            }
        }
        return ExitCode::SUCCESS;
    }

    let opts = ConversionOptions {
        input,
        output: args.output,
        profile_code: args.profile,
        format,
        crop_margins: !args.no_crop,
        crop_dark_margins: !args.light_margins_only,
        grayscale: args.grayscale.then_some(true),
        eink_16: args.eink_16,
        auto_contrast: args.auto_contrast,
        pad_to_screen: args.pad,
        gamma: args.gamma,
        spread_mode,
        manga_style: args.manga_style,
        filter,
        jpeg_quality: quality,
    };

    match convert(&opts) {
        Ok(report) => {
            println!(
                "Converted \"{}\" ({} -> {} pages) [{}] -> {}",
                report.title,
                report.input_pages,
                report.output_pages,
                report.profile_code,
                report.output_path.display()
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
