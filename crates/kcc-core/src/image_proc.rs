//! High-speed parallel image processing pipeline with KCC-grade options:
//! Lanczos3/Triangle resampling, light/dark margin cropping, auto-contrast,
//! 16-level e-ink grayscale quantization, spread split/rotate, and exact
//! quality-controlled JPEG encoding for both grayscale and color.

use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, GenericImageView, ImageBuffer, Luma, Rgb};
use thiserror::Error;

use crate::profiles::DeviceProfile;

#[derive(Debug, Error)]
pub enum ImageError {
    #[error("image decode/encode error: {0}")]
    Image(#[from] image::ImageError),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ResizeFilter {
    /// Fast bilinear/triangle downsampling.
    Fast,
    /// High-quality Lanczos3 downsampling (best for manga screentones & text).
    #[default]
    Lanczos3,
}

impl ResizeFilter {
    pub fn to_image_filter(self) -> FilterType {
        match self {
            ResizeFilter::Fast => FilterType::Triangle,
            ResizeFilter::Lanczos3 => FilterType::Lanczos3,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SpreadMode {
    #[default]
    Keep,
    /// Split landscape double-page spreads into two portrait pages.
    Split,
    /// Rotate landscape double-page spreads 90° clockwise to fill portrait screens.
    Rotate,
}

#[derive(Debug, Clone, Copy)]
pub struct ImageOptions {
    pub target_width: u32,
    pub target_height: u32,
    pub crop_margins: bool,
    pub crop_dark_margins: bool,
    pub crop_light_threshold: u8,
    pub crop_dark_threshold: u8,
    pub grayscale: bool,
    pub eink_16: bool,
    pub auto_contrast: bool,
    pub pad_to_screen: bool,
    pub gamma: f32,
    pub spread_mode: SpreadMode,
    pub manga_style: bool,
    pub filter: ResizeFilter,
    pub jpeg_quality: u8,
}

impl ImageOptions {
    pub fn from_profile(profile: &DeviceProfile) -> Self {
        Self {
            target_width: profile.width,
            target_height: profile.height,
            crop_margins: true,
            crop_dark_margins: true,
            crop_light_threshold: 245,
            crop_dark_threshold: 12,
            grayscale: !profile.supports_color,
            eink_16: false,
            auto_contrast: false,
            pad_to_screen: false,
            gamma: profile.default_gamma,
            spread_mode: SpreadMode::Keep,
            manga_style: false,
            filter: ResizeFilter::Lanczos3,
            jpeg_quality: 85,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProcessedPage {
    pub filename: String,
    pub width: u32,
    pub height: u32,
    pub jpeg_bytes: Vec<u8>,
}

/// Processes a single source image into one or two (if spread-split) output JPEG pages.
pub fn process_page(
    raw: &[u8],
    page_index: usize,
    opts: &ImageOptions,
) -> Result<Vec<ProcessedPage>, ImageError> {
    let img = image::load_from_memory(raw)?;
    let segments = if img.width() > img.height() {
        match opts.spread_mode {
            SpreadMode::Keep => vec![img],
            SpreadMode::Split => split_double_spread(&img, opts.manga_style),
            SpreadMode::Rotate => vec![img.rotate90()],
        }
    } else {
        vec![img]
    };

    let mut outputs = Vec::with_capacity(segments.len());
    for (sub_idx, seg) in segments.into_iter().enumerate() {
        let cropped = if opts.crop_margins {
            crop_outer_margins(
                &seg,
                opts.crop_light_threshold,
                opts.crop_dark_margins.then_some(opts.crop_dark_threshold),
            )
        } else {
            seg
        };

        let resized = fit_within(
            &cropped,
            opts.target_width,
            opts.target_height,
            opts.filter.to_image_filter(),
        );
        let framed = if opts.pad_to_screen {
            pad_centered(&resized, opts.target_width, opts.target_height, opts.grayscale)
        } else {
            resized
        };

        let (width, height) = framed.dimensions();
        let jpeg_bytes = encode_page(&framed, opts)?;
        let filename = if sub_idx == 0 {
            format!("page_{page_index:04}.jpg")
        } else {
            format!("page_{page_index:04}_{sub_idx}.jpg")
        };
        outputs.push(ProcessedPage {
            filename,
            width,
            height,
            jpeg_bytes,
        });
    }

    Ok(outputs)
}

fn split_double_spread(img: &DynamicImage, manga_style: bool) -> Vec<DynamicImage> {
    let (w, h) = img.dimensions();
    let mid = w / 2;
    let left = img.crop_imm(0, 0, mid, h);
    let right = img.crop_imm(mid, 0, w - mid, h);
    if manga_style {
        vec![right, left]
    } else {
        vec![left, right]
    }
}

/// Trims uniform near-white (and optionally near-black) outer borders while keeping small padding.
pub fn crop_outer_margins(
    img: &DynamicImage,
    light_threshold: u8,
    dark_threshold: Option<u8>,
) -> DynamicImage {
    let gray = img.to_luma8();
    let (w, h) = gray.dimensions();
    if w < 8 || h < 8 {
        return img.clone();
    }

    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0u32;
    let mut max_y = 0u32;

    for (x, y, px) in gray.enumerate_pixels() {
        let v = px[0];
        let is_light_margin = v >= light_threshold;
        let is_dark_margin = dark_threshold.is_some_and(|t| v <= t);
        if !is_light_margin && !is_dark_margin {
            if x < min_x {
                min_x = x;
            }
            if y < min_y {
                min_y = y;
            }
            if x > max_x {
                max_x = x;
            }
            if y > max_y {
                max_y = y;
            }
        }
    }

    if max_x <= min_x || max_y <= min_y {
        return img.clone();
    }

    let pad = 2u32;
    let x0 = min_x.saturating_sub(pad);
    let y0 = min_y.saturating_sub(pad);
    let x1 = (max_x + 1 + pad).min(w);
    let y1 = (max_y + 1 + pad).min(h);
    img.crop_imm(x0, y0, x1 - x0, y1 - y0)
}

fn fit_within(img: &DynamicImage, max_w: u32, max_h: u32, filter: FilterType) -> DynamicImage {
    let (w, h) = img.dimensions();
    if w <= max_w && h <= max_h {
        return img.clone();
    }
    img.resize(max_w, max_h, filter)
}

fn pad_centered(img: &DynamicImage, target_w: u32, target_h: u32, grayscale: bool) -> DynamicImage {
    let (w, h) = img.dimensions();
    if w == target_w && h == target_h {
        return img.clone();
    }
    let ox = ((target_w.saturating_sub(w)) / 2) as i64;
    let oy = ((target_h.saturating_sub(h)) / 2) as i64;

    if grayscale {
        let mut canvas = ImageBuffer::from_pixel(target_w, target_h, Luma([255u8]));
        let src = img.to_luma8();
        imageops::overlay(&mut canvas, &src, ox, oy);
        DynamicImage::ImageLuma8(canvas)
    } else {
        let mut canvas = ImageBuffer::from_pixel(target_w, target_h, Rgb([255u8, 255u8, 255u8]));
        let src = img.to_rgb8();
        imageops::overlay(&mut canvas, &src, ox, oy);
        DynamicImage::ImageRgb8(canvas)
    }
}

fn encode_page(img: &DynamicImage, opts: &ImageOptions) -> Result<Vec<u8>, ImageError> {
    let lut = build_gamma_lut(opts.gamma);
    let apply_gamma = (opts.gamma - 1.0).abs() > 0.01;
    let mut buf = Vec::new();

    if opts.grayscale {
        let mut luma: ImageBuffer<Luma<u8>, Vec<u8>> = img.to_luma8();
        if opts.auto_contrast {
            stretch_luma_contrast(&mut luma);
        }
        if apply_gamma {
            for px in luma.pixels_mut() {
                px[0] = lut[px[0] as usize];
            }
        }
        if opts.eink_16 {
            quantize_eink_16(&mut luma);
        }
        let mut encoder = JpegEncoder::new_with_quality(&mut buf, opts.jpeg_quality);
        encoder.encode_image(&DynamicImage::ImageLuma8(luma))?;
    } else {
        let mut rgb: ImageBuffer<Rgb<u8>, Vec<u8>> = img.to_rgb8();
        if opts.auto_contrast {
            stretch_rgb_contrast(&mut rgb);
        }
        if apply_gamma {
            for px in rgb.pixels_mut() {
                px[0] = lut[px[0] as usize];
                px[1] = lut[px[1] as usize];
                px[2] = lut[px[2] as usize];
            }
        }
        let mut encoder = JpegEncoder::new_with_quality(&mut buf, opts.jpeg_quality);
        encoder.encode_image(&DynamicImage::ImageRgb8(rgb))?;
    }

    Ok(buf)
}

pub fn build_gamma_lut(gamma: f32) -> [u8; 256] {
    let g = if gamma <= 0.0 { 1.0 } else { gamma };
    let mut lut = [0u8; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let normalized = i as f32 / 255.0;
        *slot = (normalized.powf(g) * 255.0).round().clamp(0.0, 255.0) as u8;
    }
    lut
}

/// Quantizes grayscale pixels to the standard 16 evenly spaced e-ink levels (0, 17, ..., 255).
pub fn quantize_eink_16(img: &mut ImageBuffer<Luma<u8>, Vec<u8>>) {
    for px in img.pixels_mut() {
        let level = ((px[0] as f32 / 255.0) * 15.0).round() as u8;
        px[0] = level * 17;
    }
}

/// Gentle percentile (0.5%) contrast stretch for grayscale scans.
fn stretch_luma_contrast(img: &mut ImageBuffer<Luma<u8>, Vec<u8>>) {
    let mut hist = [0u64; 256];
    for px in img.pixels() {
        hist[px[0] as usize] += 1;
    }
    let total: u64 = hist.iter().sum();
    if total == 0 {
        return;
    }
    let (low, high) = percentile_bounds(&hist, total, 0.005);
    if high <= low {
        return;
    }
    let span = (high - low) as f32;
    for px in img.pixels_mut() {
        let v = ((px[0].saturating_sub(low)) as f32 / span * 255.0)
            .round()
            .clamp(0.0, 255.0) as u8;
        px[0] = v;
    }
}

fn stretch_rgb_contrast(img: &mut ImageBuffer<Rgb<u8>, Vec<u8>>) {
    let mut hist = [0u64; 256];
    for px in img.pixels() {
        let lum = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) as usize;
        hist[lum.min(255)] += 1;
    }
    let total: u64 = hist.iter().sum();
    if total == 0 {
        return;
    }
    let (low, high) = percentile_bounds(&hist, total, 0.005);
    if high <= low {
        return;
    }
    let span = (high - low) as f32;
    for px in img.pixels_mut() {
        for c in &mut px.0 {
            *c = ((*c).saturating_sub(low) as f32 / span * 255.0)
                .round()
                .clamp(0.0, 255.0) as u8;
        }
    }
}

fn percentile_bounds(hist: &[u64; 256], total: u64, clip: f64) -> (u8, u8) {
    let low_target = (total as f64 * clip) as u64;
    let high_target = total.saturating_sub(low_target);
    let mut acc = 0u64;
    let mut low = 0u8;
    let mut high = 255u8;
    for (i, &count) in hist.iter().enumerate() {
        acc += count;
        if acc >= low_target {
            low = i as u8;
            break;
        }
    }
    acc = 0;
    for (i, &count) in hist.iter().enumerate() {
        acc += count;
        if acc >= high_target {
            high = i as u8;
            break;
        }
    }
    (low, high)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eink_quantization_snaps_to_multiples_of_17() {
        let mut buf = ImageBuffer::from_raw(4, 1, vec![0, 50, 128, 255]).unwrap();
        quantize_eink_16(&mut buf);
        for px in buf.pixels() {
            assert_eq!(px[0] % 17, 0);
        }
        assert_eq!(buf.get_pixel(0, 0)[0], 0);
        assert_eq!(buf.get_pixel(3, 0)[0], 255);
    }

    #[test]
    fn crops_white_and_black_margins() {
        let mut buf = ImageBuffer::from_pixel(40, 40, Luma([255u8]));
        for y in 10..30 {
            for x in 10..30 {
                buf.put_pixel(x, y, Luma([100u8]));
            }
        }
        let cropped = crop_outer_margins(&DynamicImage::ImageLuma8(buf), 245, Some(12));
        assert!(cropped.width() < 30 && cropped.height() < 30);
        assert!(cropped.width() >= 20 && cropped.height() >= 20);
    }

    #[test]
    fn gamma_lut_preserves_endpoints() {
        let lut = build_gamma_lut(1.8);
        assert_eq!(lut[0], 0);
        assert_eq!(lut[255], 255);
        assert!(lut[128] < 128);
    }
}
