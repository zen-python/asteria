<h1>Asteria</h1>

[![CI](https://github.com/zen-python/asteria/actions/workflows/ci.yml/badge.svg)](https://github.com/zen-python/asteria/actions/workflows/ci.yml)
[![Tests](https://github.com/zen-python/asteria/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/zen-python/asteria/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)
[![Rust](https://img.shields.io/badge/rust-1.95%2B-orange.svg)](https://www.rust-lang.org/)

A desktop planetarium and printable finder-chart application written in Rust.

<img src="crates/asteria-app/assets/help/ui_overview.png" alt="Asteria interface" width="900">

See [ARCHITECTURE.md](ARCHITECTURE.md) for the system design, module layout, data pipeline, and astronomical algorithms.

## Features

- Memory-mapped catalog access for 316,198 stars across three magnitude tiers and 13,309 deep-sky objects.
- Solar System ephemerides based on VSOP87D and ELP2000-82B, with lunar phase, rise/transit/set, twilight, and observing-plan calculations.
- Compass views, Alt/Az and RA/Dec grids, horizon rendering, azimuth ticks, and direction labels.
- Screen, Night Vision, and Print Preview themes.
- Object inspection and finder-chart export to SVG or PDF, including eyepiece reticles, coordinate ticks, and label-collision handling.
- Persistent locations, optics, custom horizons, observing notes, and markers.

## Minimum Requirements

Common hardware: 64-bit CPU, 4 GB RAM (typical usage ~200 MB), and ~120 MB free disk for the portable archive (binaries ~28 MB, catalogs ~19 MB, bundled raw datasets ~71 MB). Building from source requires Rust 1.95+ (required by `eframe`/`egui` 0.38). Asteria renders through `wgpu` (DirectX 12, Metal, Vulkan, or OpenGL ES 3.0).

| Platform | Minimum OS | Supported architectures | Graphics and system requirements |
| :--- | :--- | :--- | :--- |
| Windows | Windows 10, 64-bit | x86_64 | DirectX 12 or Vulkan GPU driver |
| macOS | macOS 12 Monterey | Apple Silicon (arm64), Intel (x86_64) | Metal-capable GPU |
| Linux | 64-bit Linux with X11 or Wayland | x86_64 | Vulkan or OpenGL ES 3.0 driver; `libx11`, `libxkbcommon`, `libxcursor`, `libxi`, `libxrandr`, `libgl`, `libegl`, `libwayland` |

## Portable Usage

Download the archive for your platform from [GitHub Releases](https://github.com/zen-python/asteria/releases), extract it, and run:

```sh
# Linux
./asteria

# Windows
asteria.exe

# macOS
./asteria
```

The releases also include separate `data-catalogs.tar.gz` and `data-catalogs.zip` archives. Extract either archive at the application root so the catalogs remain under `data/catalogs/`.

The application searches for `data/catalogs/` beside the executable and in the working directory, requiring `catalog.meta` in the chosen directory. Set `ASTERIA_CATALOGS=/path/to/catalogs` to select a catalog directory explicitly. User settings are stored in `dirs::config_dir()/asteria` (`%APPDATA%\asteria` on Windows, `~/Library/Application Support/asteria` on macOS, and `~/.config/asteria` on Linux).

Headless chart export with `asteria-cli`:

```sh
# Simple finder chart (SVG or PDF)
./asteria-cli chart --catalogs data/catalogs --ra=83.85 --dec=-5.4 --fov=5 --title=M42 --format svg --out m42.svg
./asteria-cli chart --catalogs data/catalogs --ra=83.85 --dec=-5.4 --fov=5 --title=M42 --format pdf --out m42.pdf

# Reproduce the bundled M42 chart (UTC time, observer, Alt/Az grid, page size)
./asteria-cli chart --catalogs data/catalogs \
  --ra=83.82 --dec=-5.3897 --fov=14.12 \
  --star-mag=5.5 --dso-mag=8.0 \
  --title=M42 --location="La Serena, CL" \
  --date="2026-12-30 02:01:34" \
  --lat=-29.91 --lon=-71.25 --elev=28 \
  --grid-az --width=723.97 --height=543.97 \
  --format svg --out m42.svg
```

![M42](crates/asteria-app/assets/help/m42.svg)

Use `--ra=...` and `--dec=...` with `=` for negative angles in POSIX shells. `--date` accepts `YYYY-MM-DD HH:MM:SS` (UTC) or RFC 3339. The `--format` option accepts `svg` or `pdf`; default page size is 612 × 792 unless `--width` and `--height` are given.

## Building from Source

```sh
cargo build --release --workspace
cargo test --workspace
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --all -- --check
```

To rebuild the compiled catalogs from the bundled raw datasets:

```sh
cargo run --release -p asteria-cli -- build --raw data/raw --out data/catalogs
```

## Controls

- `E`, `S`, `W`, `Z`: compass views (North via the left dock); `N`: reset time to Now; `Backspace`: restore previous view.
- Left dock: compass buttons, location (`◎`), date/time (`◷`), zoom box (`▣`), pan arrows, back, play/pause.
- Right dock: Sun/Moon centering, ephemeris, DSO/constellation/grid/horizon/label toggles; all buttons have tooltips.
- Toolbar: location presets, UTC time and step controls, speed, zoom, mirror/invert, magnitude limits, `Eq`/`Az`/`Hor` grid toggles, theme.
- `Ctrl+F` quick find, `Ctrl+P` finder chart, `Space` play/pause, `+/-` zoom, arrow keys pan, `Esc` close dialog; keys are ignored while a text field is focused.

## License

Licensed under either of

* Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or http://www.apache.org/licenses/LICENSE-2.0)
* MIT license ([LICENSE-MIT](LICENSE-MIT) or http://opensource.org/licenses/MIT)

at your option.

### Data & Ephemerides Attribution

**ATHYG v3.2** (Hipparcos / Tycho-2 / Gaia), CC BY-SA 4.0.
- **OpenNGC `NGC.csv`**, CC BY-SA 4.0.
- **d3-celestial** (star names, constellations, Messier), BSD-3-Clause.
- **VSOP87D** (Bureau des Longitudes / IMCCE) and **ELP2000-82B** (Chapront-Touzé & Chapront), public domain analytical theories.
- **Caldwell catalog** list data (public compilation).

* Star and deep-sky object catalogs retain their respective upstream data attributions (see [ARCHITECTURE.md](ARCHITECTURE.md) for catalog sources and preprocessing details).

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.

Bundled astronomical datasets carry their own licenses:

- **ATHYG v3.2** (Hipparcos / Tycho-2 / Gaia), CC BY-SA 4.0.
- **OpenNGC `NGC.csv`**, CC BY-SA 4.0.
- **d3-celestial** (star names, constellations, Messier), BSD-3-Clause.
- **VSOP87D** (Bureau des Longitudes / IMCCE) and **ELP2000-82B** (Chapront-Touzé & Chapront), public domain analytical theories.
- **Caldwell catalog** list data (public compilation).
