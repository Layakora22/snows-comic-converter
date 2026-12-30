# Snow's Comic Converter

> **Attribution & Origin:** This project is an independent native Rust reimplementation inspired by and based on **[Kindle Comic Converter (KCC) v12.1.1](https://github.com/ciromattia/kcc)** (ISC License), originally created by **Ciro Mattia Gonano** ([@ciromattia](https://github.com/ciromattia)) and **Paweł Jastrzębski** ([@AcidWeb](https://github.com/AcidWeb)), along with the KCC maintainers and contributors.
>
> All credit for the original design, device profile concepts, and comic conversion workflow belongs to the upstream KCC team. This repository simply compiles a native Rust version modeled after KCC v12.1.1 for faster startup and parallel processing. It is **not** an official KCC release.

A fast, lightweight native Rust comic and manga converter targeting Kindle, Kobo, and reMarkable e-readers.

Built as a clean multi-crate Cargo workspace with **zero Python/Qt runtime overhead** and all-core parallel image processing via `rayon`.

## Features

- **Native Speed:** ~6.3 MB standalone GUI executable (vs. ~85 MB PyInstaller bundle) with instant startup and in-process ZIP/CBZ I/O.
- **Batch Conversion:** Drop or select a single `.cbz`/`.zip`, an image folder, or an entire folder of `.cbz`/`.zip` volumes — automatically detected and converted in natural order.
- **E-Reader Profiles:** Built-in display presets for Kindle (`KPW5`, `KPW`, `KO`, `KS`, `KCS`, `KV`, `K11`), Kobo (`KoLC`, `KoL`, `KoS`, `KoC`), and reMarkable (`RM2`).
- **Image Pipeline:**
  - `Lanczos3` (high quality for manga screentones & text) or `Fast` (bilinear) resampling
  - Outer **white & dark margin cropping**
  - **Double-page spread handling:** Keep, Split (LTR/RTL aware), or Rotate 90°
  - **16-level E-Ink grayscale quantization**
  - **Auto-contrast** (0.5% percentile stretch)
  - **Gamma correction** via precomputed 256-entry LUT
  - **Pad to exact screen resolution**
  - Quality-controlled JPEG encoding (1–100) for both grayscale and color
- **Outputs:**
  - Fixed-layout **EPUB3** (`mimetype` uncompressed first entry, `ComicInfo.xml` metadata, RTL/LTR spine progression, `nav.xhtml`, `content.opf`)
  - Optimized **CBZ**
- **GUI & CLI:**
  - `snow-gui` (`eframe` / `egui`): drag-and-drop, native file/folder dialogs, live progress bar, and cancel support
  - `kcc-cli` (`clap`): scriptable CLI supporting every option

## Workspace Structure

```text
kcc-rs/
├── Cargo.toml
├── crates/
│   ├── kcc-core/   # Profiles, metadata, archive I/O, image pipeline, EPUB/CBZ packagers
│   ├── kcc-cli/    # Command-line interface (`kcc-rs`)
│   └── snow-gui/   # Native desktop GUI (`Snow's Comic Converter`)
```

## Build from Source

Requires Rust (stable) and platform build tools (MSVC on Windows).

```bash
# Run unit tests
cargo test

# Build optimized GUI and CLI binaries
cargo build --release
```

Outputs:
- `target/release/snows-comic-converter.exe` (GUI)
- `target/release/kcc-rs.exe` (CLI)

## CLI Usage

```bash
# List all supported device profiles
kcc-rs --list-profiles

# Convert a single CBZ or a folder of CBZ volumes to fixed-layout EPUB
kcc-rs path/to/manga_or_folder \
  --profile KPW5 \
  --format epub \
  --manga-style \
  --spread split \
  --filter lanczos3 \
  --eink-16 \
  --auto-contrast \
  --quality 85
```

## Credits & License

- Original project: **[ciromattia/kcc](https://github.com/ciromattia/kcc)** (Kindle Comic Converter v12.1.1)
  - Created by **Ciro Mattia Gonano** ([@ciromattia](https://github.com/ciromattia)) and **Paweł Jastrzębski** ([@AcidWeb](https://github.com/AcidWeb))
  - Maintained by the [KCC contributors](https://github.com/ciromattia/kcc/graphs/contributors)
- License: **ISC** (matching upstream KCC).
