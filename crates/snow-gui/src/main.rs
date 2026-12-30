#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

use eframe::egui;
use kcc_core::{
    convert_with_progress, discover_batch_archives, ConversionOptions, ConversionReport,
    OutputFormat, ResizeFilter, SpreadMode, PROFILES,
};

const LOGO_PNG: &[u8] = include_bytes!("../assets/logo.png");

fn load_logo_rgba() -> (Vec<u8>, u32, u32) {
    let img = image::load_from_memory(LOGO_PNG)
        .expect("embedded logo.png must be valid")
        .to_rgba8();
    let (w, h) = img.dimensions();
    (img.into_raw(), w, h)
}

fn load_window_icon() -> egui::IconData {
    let (rgba, width, height) = load_logo_rgba();
    egui::IconData {
        rgba,
        width,
        height,
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Snow's Comic Converter")
            .with_icon(load_window_icon())
            .with_inner_size([740.0, 620.0])
            .with_min_inner_size([660.0, 560.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "Snow's Comic Converter",
        options,
        Box::new(|cc| Ok(Box::new(SnowApp::new(cc)))),
    )
}

enum WorkerMessage {
    Progress {
        fraction: f32,
        text: String,
    },
    Done(Result<(String, PathBuf), String>),
}

struct SnowApp {
    input_path: String,
    output_path: String,
    profile_idx: usize,
    format: OutputFormat,
    crop_margins: bool,
    crop_dark_margins: bool,
    force_grayscale: bool,
    eink_16: bool,
    auto_contrast: bool,
    pad_to_screen: bool,
    override_gamma: bool,
    gamma: f32,
    spread_mode: SpreadMode,
    manga_style: bool,
    filter: ResizeFilter,
    jpeg_quality: u8,

    converting: bool,
    progress: f32,
    status: String,
    last_output_dir: Option<PathBuf>,
    last_error: bool,
    cancel_flag: Option<Arc<AtomicBool>>,
    rx: Option<Receiver<WorkerMessage>>,
    logo_texture: Option<egui::TextureHandle>,
}

impl SnowApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut visuals = egui::Visuals::dark();
        visuals.window_rounding = egui::Rounding::same(8.0);
        visuals.widgets.active.rounding = egui::Rounding::same(6.0);
        visuals.widgets.inactive.rounding = egui::Rounding::same(6.0);
        visuals.widgets.hovered.rounding = egui::Rounding::same(6.0);
        cc.egui_ctx.set_visuals(visuals);

        let (rgba, w, h) = load_logo_rgba();
        let color_image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
        let logo_texture = Some(cc.egui_ctx.load_texture(
            "snow_logo",
            color_image,
            egui::TextureOptions::LINEAR,
        ));

        Self {
            input_path: String::new(),
            output_path: String::new(),
            profile_idx: 0, // KPW5 default
            format: OutputFormat::Epub,
            crop_margins: true,
            crop_dark_margins: true,
            force_grayscale: false,
            eink_16: false,
            auto_contrast: false,
            pad_to_screen: false,
            override_gamma: false,
            gamma: 1.8,
            spread_mode: SpreadMode::Keep,
            manga_style: true,
            filter: ResizeFilter::Lanczos3,
            jpeg_quality: 85,

            converting: false,
            progress: 0.0,
            status: "Ready. Pick a CBZ/ZIP file, image folder, or folder of CBZ/ZIP volumes."
                .to_string(),
            last_output_dir: None,
            last_error: false,
            cancel_flag: None,
            rx: None,
            logo_texture,
        }
    }

    fn start_conversion(&mut self, ctx: &egui::Context) {
        let trimmed = self.input_path.trim().trim_matches('"');
        if trimmed.is_empty() {
            self.status = "Please select an input file or folder first.".to_string();
            self.last_error = true;
            return;
        }
        let input = PathBuf::from(trimmed);
        if !input.exists() {
            self.status = format!("Input not found: {}", input.display());
            self.last_error = true;
            return;
        }

        let out_trimmed = self.output_path.trim().trim_matches('"');
        let explicit_output = (!out_trimmed.is_empty()).then(|| PathBuf::from(out_trimmed));
        let profile_code = PROFILES[self.profile_idx].code.to_string();
        let format = self.format;
        let crop_margins = self.crop_margins;
        let crop_dark_margins = self.crop_dark_margins;
        let grayscale = self.force_grayscale.then_some(true);
        let eink_16 = self.eink_16;
        let auto_contrast = self.auto_contrast;
        let pad_to_screen = self.pad_to_screen;
        let gamma = self.override_gamma.then_some(self.gamma);
        let spread_mode = self.spread_mode;
        let manga_style = self.manga_style;
        let filter = self.filter;
        let jpeg_quality = self.jpeg_quality.clamp(1, 100);

        let batch = discover_batch_archives(&input);
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.rx = Some(rx);
        self.cancel_flag = Some(cancel.clone());
        self.converting = true;
        self.progress = 0.0;
        self.last_error = false;
        self.last_output_dir = None;

        if batch.is_empty() {
            self.status = "Loading input...".to_string();
        } else {
            self.status = format!("Found {} archives — starting batch conversion...", batch.len());
        }

        let ctx_clone = ctx.clone();
        thread::spawn(move || {
            let res: Result<(String, PathBuf), String> = if batch.is_empty() {
                let opts = ConversionOptions {
                    input,
                    output: explicit_output,
                    profile_code,
                    format,
                    crop_margins,
                    crop_dark_margins,
                    grayscale,
                    eink_16,
                    auto_contrast,
                    pad_to_screen,
                    gamma,
                    spread_mode,
                    manga_style,
                    filter,
                    jpeg_quality,
                };
                let tx_p = tx.clone();
                let ctx_p = ctx_clone.clone();
                convert_with_progress(&opts, Some(&cancel), move |done, total| {
                    let frac = if total == 0 {
                        0.0
                    } else {
                        done as f32 / total as f32
                    };
                    let _ = tx_p.send(WorkerMessage::Progress {
                        fraction: frac,
                        text: format!("Processing page {done}/{total}..."),
                    });
                    ctx_p.request_repaint();
                })
                .map(|r: ConversionReport| {
                    let out_dir = r
                        .output_path
                        .parent()
                        .map(|p| p.to_path_buf())
                        .unwrap_or_else(|| r.output_path.clone());
                    let msg = format!(
                        "Done! \"{}\" ({} -> {} pages) [{}]\nSaved to: {}",
                        r.title,
                        r.input_pages,
                        r.output_pages,
                        r.profile_code,
                        r.output_path.display()
                    );
                    (msg, out_dir)
                })
                .map_err(|e| e.to_string())
            } else {
                let total_vols = batch.len();
                let mut total_pages = 0usize;
                let out_dir = explicit_output.clone().unwrap_or_else(|| input.clone());
                let mut err_msg = None;

                for (i, archive_path) in batch.iter().enumerate() {
                    if cancel.load(Ordering::Relaxed) {
                        err_msg = Some("conversion cancelled".to_string());
                        break;
                    }
                    let label = archive_path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("archive")
                        .to_string();

                    let out_file = explicit_output.as_ref().map(|dir| {
                        let stem = archive_path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("output");
                        let ext = match format {
                            OutputFormat::Epub => "epub",
                            OutputFormat::Cbz => "cbz",
                        };
                        dir.join(format!("{stem}_{profile_code}.{ext}"))
                    });

                    let opts = ConversionOptions {
                        input: archive_path.clone(),
                        output: out_file,
                        profile_code: profile_code.clone(),
                        format,
                        crop_margins,
                        crop_dark_margins,
                        grayscale,
                        eink_16,
                        auto_contrast,
                        pad_to_screen,
                        gamma,
                        spread_mode,
                        manga_style,
                        filter,
                        jpeg_quality,
                    };

                    let tx_p = tx.clone();
                    let ctx_p = ctx_clone.clone();
                    let label_p = label.clone();
                    let vol_num = i + 1;
                    match convert_with_progress(&opts, Some(&cancel), move |done, total| {
                        let local = if total == 0 {
                            0.0
                        } else {
                            done as f32 / total as f32
                        };
                        let overall = (i as f32 + local) / total_vols as f32;
                        let _ = tx_p.send(WorkerMessage::Progress {
                            fraction: overall,
                            text: format!("Volume {vol_num}/{total_vols}: {label_p} ({done}/{total} pages)"),
                        });
                        ctx_p.request_repaint();
                    }) {
                        Ok(r) => total_pages += r.output_pages,
                        Err(e) => {
                            err_msg = Some(format!("Failed on {label}: {e}"));
                            break;
                        }
                    }
                }

                if let Some(e) = err_msg {
                    Err(e)
                } else {
                    let msg = format!(
                        "Batch done! Converted {total_vols} volumes ({total_pages} pages total) [{profile_code}]\nSaved in: {}",
                        out_dir.display()
                    );
                    Ok((msg, out_dir))
                }
            };

            let _ = tx.send(WorkerMessage::Done(res));
            ctx_clone.request_repaint();
        });
    }

    fn poll_worker(&mut self) {
        let Some(ref rx) = self.rx else {
            return;
        };
        while let Ok(msg) = rx.try_recv() {
            match msg {
                WorkerMessage::Progress { fraction, text } => {
                    self.progress = fraction.clamp(0.0, 1.0);
                    self.status = text;
                }
                WorkerMessage::Done(result) => {
                    self.converting = false;
                    self.rx = None;
                    self.cancel_flag = None;
                    match result {
                        Ok((msg, out_dir)) => {
                            self.progress = 1.0;
                            self.last_error = false;
                            self.status = msg;
                            self.last_output_dir = Some(out_dir);
                        }
                        Err(err) => {
                            self.last_error = true;
                            self.status = format!("Error: {err}");
                        }
                    }
                    break;
                }
            }
        }
    }
}

impl eframe::App for SnowApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker();

        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(first) = dropped.first() {
            if let Some(ref p) = first.path {
                self.input_path = p.display().to_string();
                self.last_error = false;
                let batch = discover_batch_archives(p);
                if !batch.is_empty() {
                    self.status = format!(
                        "Loaded folder with {} CBZ/ZIP archives ready for batch conversion.",
                        batch.len()
                    );
                } else {
                    self.status = format!("Loaded: {}", p.display());
                }
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if let Some(ref tex) = self.logo_texture {
                    ui.add(
                        egui::Image::new(tex)
                            .fit_to_exact_size(egui::vec2(42.0, 42.0))
                            .rounding(egui::Rounding::same(8.0)),
                    );
                    ui.add_space(6.0);
                }
                ui.vertical(|ui| {
                    ui.heading(
                        egui::RichText::new("Snow's Comic Converter")
                            .size(24.0)
                            .strong(),
                    );
                    ui.label(
                        egui::RichText::new("Fast native Rust comic & manga converter (EPUB / CBZ)")
                            .weak(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(egui::RichText::new("v0.1.0").weak());
                });
            });
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(10.0);

            let label_w = 104.0;
            let row_w = ui.available_width();

            ui.horizontal(|ui| {
                ui.add_sized([label_w, 24.0], egui::Label::new("Input:"));
                let btn_space = 135.0;
                let edit_w = (row_w - label_w - btn_space - 16.0).max(200.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.input_path)
                        .desired_width(edit_w)
                        .hint_text("Drop .cbz / .zip / folder here..."),
                );
                if ui.button("File...").clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Comic Archives", &["cbz", "zip"])
                        .pick_file()
                    {
                        self.input_path = path.display().to_string();
                    }
                }
                if ui.button("Folder...").clicked() {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        let batch = discover_batch_archives(&path);
                        self.input_path = path.display().to_string();
                        if !batch.is_empty() {
                            self.status = format!(
                                "Found {} CBZ/ZIP archives in folder — ready to batch convert.",
                                batch.len()
                            );
                            self.last_error = false;
                        }
                    }
                }
            });
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.add_sized([label_w, 24.0], egui::Label::new("Output:"));
                let btn_space = 82.0;
                let edit_w = (row_w - label_w - btn_space - 16.0).max(200.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.output_path)
                        .desired_width(edit_w)
                        .hint_text("Optional (defaults next to input)"),
                );
                if ui.button("Save As...").clicked() {
                    let ext = match self.format {
                        OutputFormat::Epub => "epub",
                        OutputFormat::Cbz => "cbz",
                    };
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("Output", &[ext])
                        .save_file()
                    {
                        self.output_path = path.display().to_string();
                    }
                }
            });
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.add_sized([label_w, 24.0], egui::Label::new("Device Profile:"));
                let selected_profile = &PROFILES[self.profile_idx];
                let combo_w = (row_w - label_w - 16.0).max(260.0);
                egui::ComboBox::from_id_salt("profile_combo")
                    .width(combo_w)
                    .selected_text(format!(
                        "{} — {} ({}×{})",
                        selected_profile.code,
                        selected_profile.label,
                        selected_profile.width,
                        selected_profile.height
                    ))
                    .show_ui(ui, |ui| {
                        for (idx, p) in PROFILES.iter().enumerate() {
                            let text = format!(
                                "{} — {} ({}×{}{})",
                                p.code,
                                p.label,
                                p.width,
                                p.height,
                                if p.supports_color { ", color" } else { "" }
                            );
                            ui.selectable_value(&mut self.profile_idx, idx, text);
                        }
                    });
            });
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.add_sized([label_w, 24.0], egui::Label::new("Format:"));
                ui.radio_value(&mut self.format, OutputFormat::Epub, "EPUB (Fixed-Layout)");
                ui.radio_value(&mut self.format, OutputFormat::Cbz, "CBZ");
            });

            ui.add_space(10.0);
            ui.group(|ui| {
                ui.set_min_width(ui.available_width());
                ui.label(egui::RichText::new("Image & Layout Options").strong());
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label("Spreads:");
                    ui.radio_value(&mut self.spread_mode, SpreadMode::Keep, "Keep");
                    ui.radio_value(&mut self.spread_mode, SpreadMode::Split, "Split");
                    ui.radio_value(&mut self.spread_mode, SpreadMode::Rotate, "Rotate 90°");
                    ui.add_space(20.0);
                    ui.label("Scaling:");
                    ui.radio_value(&mut self.filter, ResizeFilter::Lanczos3, "High (Lanczos3)");
                    ui.radio_value(&mut self.filter, ResizeFilter::Fast, "Fast");
                });
                ui.add_space(6.0);

                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.crop_margins, "Crop white margins");
                    ui.add_enabled(
                        self.crop_margins,
                        egui::Checkbox::new(&mut self.crop_dark_margins, "Crop dark margins"),
                    );
                    ui.checkbox(&mut self.manga_style, "Manga style (RTL)");
                    ui.checkbox(&mut self.pad_to_screen, "Pad to screen");
                });
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut self.force_grayscale, "Force grayscale");
                    ui.checkbox(&mut self.eink_16, "16-level E-Ink palette");
                    ui.checkbox(&mut self.auto_contrast, "Auto-contrast");
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("JPEG Quality:");
                    ui.add(egui::Slider::new(&mut self.jpeg_quality, 1..=100));
                });
                ui.horizontal(|ui| {
                    ui.checkbox(&mut self.override_gamma, "Custom gamma:");
                    ui.add_enabled(
                        self.override_gamma,
                        egui::Slider::new(&mut self.gamma, 0.5..=3.0).step_by(0.1),
                    );
                });
            });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let btn = egui::Button::new(
                    egui::RichText::new(if self.converting {
                        "Converting..."
                    } else {
                        "Convert"
                    })
                    .size(16.0)
                    .strong(),
                )
                .min_size(egui::vec2(160.0, 38.0));

                if ui.add_enabled(!self.converting, btn).clicked() {
                    self.start_conversion(ctx);
                }

                if self.converting {
                    if ui.button("Cancel").clicked() {
                        if let Some(ref flag) = self.cancel_flag {
                            flag.store(true, Ordering::Relaxed);
                        }
                    }
                    ui.add(egui::Spinner::new().size(22.0));
                }

                if let Some(ref out_dir) = self.last_output_dir {
                    if ui.button("Open Output Folder").clicked() {
                        let _ = Command::new("explorer").arg(out_dir).spawn();
                    }
                }
            });

            if self.converting || self.progress > 0.0 {
                ui.add_space(8.0);
                ui.add(
                    egui::ProgressBar::new(self.progress)
                        .show_percentage()
                        .animate(self.converting),
                );
            }

            ui.add_space(10.0);
            let status_color = if self.last_error {
                egui::Color32::from_rgb(255, 110, 110)
            } else if self.last_output_dir.is_some() {
                egui::Color32::from_rgb(120, 225, 140)
            } else {
                ui.visuals().text_color()
            };
            ui.group(|ui| {
                ui.set_min_width(ui.available_width());
                ui.add(egui::Label::new(egui::RichText::new(&self.status).color(status_color)).wrap());
            });
        });
    }
}
