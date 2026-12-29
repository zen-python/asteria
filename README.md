<h1>Asteria</h1>

[![CI](https://github.com/zen-python/asteria/actions/workflows/ci.yml/badge.svg)](https://github.com/zen-python/asteria/actions/workflows/ci.yml)
[![Tests](https://github.com/zen-python/asteria/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/zen-python/asteria/actions/workflows/ci.yml)
[![License](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.85%2B-orange.svg)](https://www.rust-lang.org/)

A desktop planetarium and printable finder-chart application written in Rust.

<img src="crates/asteria-app/assets/help/ui_overview.png" alt="Asteria interface" width="900">

See [ARCHITECTURE.md](ARCHITECTURE.md) for the system design, module layout, data pipeline, and astronomical algorithms.

## Features

- Memory-mapped catalog access for 316,198 stars across three magnitude tiers and 13,963 deep-sky objects.
- Solar System ephemerides based on VSOP87D and ELP2000-82B, with lunar phase, rise/transit/set, twilight, and observing-plan calculations.
- Compass views, Alt/Az and RA/Dec grids, horizon rendering, azimuth ticks, and direction labels.
- Screen, Night Vision, and Print Preview themes.
- Object inspection and finder-chart export to SVG or PDF, including eyepiece reticles, coordinate ticks, and label-collision handling.
- Persistent locations, optics, custom horizons, observing notes, and markers.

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

The application searches for `data/catalogs/` beside the executable, in the working directory, and in the user configuration directory. Set `ASTERIA_CATALOGS=/path/to/catalogs` to select a catalog directory explicitly. User settings are stored in `dirs::config_dir()/asteria` (`%APPDATA%\asteria` on Windows and `~/.config/asteria` on Linux).

Headless chart export with `asteria-cli`:

```sh
./asteria-cli chart --catalogs data/catalogs --ra=83.85 --dec=-5.4 --fov=5 --title=M42 --format svg --out m42.svg
./asteria-cli chart --catalogs data/catalogs --ra=83.85 --dec=-5.4 --fov=5 --title=M42 --format pdf --out m42.pdf
```

Use `--ra=...` and `--dec=...` with `=` for negative angles in POSIX shells. The `--format` option accepts `svg` or `pdf`.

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

- `N`, `E`, `S`, `W`, `Z`: compass views; `Backspace` or `↩`: restore previous view.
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
