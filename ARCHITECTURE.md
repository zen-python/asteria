# Asteria Architecture

## 1. High-Level Overview

Asteria is a desktop planetarium and printable finder-chart application written in Rust. It renders sky data from memory-mapped binary catalogs, computes Solar System positions and horizon/transit events, and uses shared scene-rendering code for the interactive canvas and exported SVG/PDF charts.

The workspace has four crates:

| Crate           | Role |
| :-------------- | :--- |
| `asteria-core`  | Catalog formats, mmap + HEALPix cone queries, coordinate transforms, projections, ephemerides, observing calculations |
| `asteria-render` | Shared vector `Canvas` backends (egui, SVG, PDF), themes, sky scene and label collision solving |
| `asteria-cli`   | Builds binary catalogs from downloaded public datasets; exports headless SVG/PDF charts |
| `asteria-app`   | eframe/egui desktop UI: menus, toolbar, docks, compass views, inspector, dialogs, persisted settings |

## 2. Technical Stack

- **Rust** edition 2021, workspace version 1.0.1, minimum supported Rust 1.95 (`eframe`/`egui` 0.38).
- **Windowing/UI**: `eframe` + `egui` 0.38, `egui_extras` (`svg` feature) for bundled 20×20 SVG dock icons loaded via `include_image!` and `install_image_loaders`.
- **Rendering**: custom `Canvas` trait; `EguiCanvas` for live display, `SvgCanvas` for export/print preview, `PdfCanvas` backed by `krilla` 0.8.
- **Math/geometry**: `glam` `DVec3`/`DMat3`, `cdshealpix` 0.10 nested HEALPix indexing.
- **Data**: `memmap2` zero-copy file mapping, `bytemuck` POD record layouts, `serde`/`toml` for settings, `chrono` for UTC/Julian Date conversions, `csv` + `flate2` for raw gzip ingestion, `clap` for the CLI.
- **Tooling**: `rustfmt.toml`, `clippy.toml`, `.github/workflows/ci.yml` and `.github/workflows/release.yml`.

## 3. Astronomical Data & Algorithms

### 3.1 Catalogs (`data/catalogs/`, ~19 MB)

Generated once by `asteria-cli build --raw data/raw --out data/catalogs`:

| File                 | Content |
| :------------------- | :------ |
| `stars_t0.stardb`    | Stars V ≤ 6.5 (HEALPix depth 0), 8,883 records |
| `stars_t1.stardb`    | 6.5 < V ≤ 9.0 (depth 3), 93,417 records |
| `stars_t2.stardb`    | 9.0 < V ≤ 12.0 (depth 5), 213,898 records |
| `dso.dsodb`          | 13,309 deep-sky objects (depth 3) |
| `catalog.meta`       | Deduplicated UTF-8 metadata pool (name, designations, flags, parallax) |
| `constellations.bin` | 89 IAU constellation entries, 743 stick-figure line pairs, boundaries |

`ContainerHeader` is 32 bytes and stores the format identifier, HEALPix depth, record count, cell-table offset, and record offset. The cell table contains `12·nside² + 1` cumulative `u32` offsets. Records in each cell are ordered by brightness, allowing cone queries to stop once the configured magnitude limit is reached. `StarRecord` is 24 bytes; `DsoRecord` is 28 bytes. HIP/TYC identifiers are packed in `catalog_id` or stored in metadata.

`asteria-cli build` skips OpenNGC `Dup`/`NonEx` cross-reference rows and interns a designation for every remaining DSO so every drawn object can be labelled. `catalog.meta` is written before `enrich.rs` runs; Messier/Caldwell lookups index the HEALPix-ordered `dso.dsodb` records and append new metadata entries at stable byte offsets.

**Sources and credits**
- **ATHYG v3.2** (Hipparcos / Tycho-2 / Gaia cross-match), CC BY-SA 4.0 — star positions, V mag, B−V, parallax, proper names, Bayer/Flamsteed and TYC IDs.
- **OpenNGC `NGC.csv`**, CC BY-SA 4.0 — deep-sky positions, types, sizes, position angles, magnitudes and surface brightness.
- **d3-celestial**, BSD-3-Clause — `starnames.json` designations, `constellations.lines.json`/`bounds.json` (MultiLineString stick figures, every consecutive vertex pair preserved), `messier.json`.
- **Caldwell list** and generated series — public-domain VSOP87D / ELP2000-82B.

`tools/gen_ephemeris.py`, `tools/gen_moon.py` and `tools/gen_catlists.py` regenerate the compiled ephemeris tables and Messier/Caldwell metadata; truncation error is verified < 1 arcmin over 1900–2100.

### 3.2 Astrometry (`asteria-core/src/coords.rs`, `compass.rs`, `projection.rs`)

- UTC ↔ Julian Date; GMST/LMST (IAU 1982).
- IAU 2006 bias-precession `eraPmat06` Fukushima–Williams column-vector matrix (verified against `liberfa/erfa`).
- Equatorial ↔ horizontal (Alt/Az) transforms with Sæmundsson atmospheric refraction (true ↔ apparent).
- ENU basis for compass views: `forward = (sin A cos h, cos A cos h, sin h)`, `right = (cos A, −sin A, 0)`, `up = (−sin A sin h, −cos A sin h, cos h)`; `auto_altitude_deg = 2 atan(0.8·(H/W)·tan(FOV/4))`.
- Stereographic projection for FOV ≥ 15° (or horizontal/compass views), gnomonic below; `Projection::horizontal_basis` takes an explicit orthonormal basis with horizontal FOV.
- `ViewState { frame, fov_deg, orientation, projection }` stores horizontal `{az, alt}` for compass views and derives equatorial J2000 coordinates from the current JD each frame, so the view stays facing the same direction while the sky moves.

### 3.3 Ephemerides & Observing (`asteria-core/src/ephemeris.rs`, `observing.rs`)

- **VSOP87D** (truncated, sorted largest terms) for Sun and planets; **ELP2000-82B** main problem + planetary perturbations for the Moon; ΔT (Espenak & Meeus).
- Body magnitude, illumination fraction, phase angle, angular diameter; lunar phase; sunrise/sunset/twilight crossings by bisection.
- `rise_transit_set` over 10-minute samples; `tonights_best` scores DSOs by altitude, surface brightness, moon interference and catalog popularity; `magnitude_limit(aperture, naked_eye)`.
- Custom `HorizonProfile` parsed from `horizon.txt` (azimuth/altitude pairs, wrapping at 360°).

## 4. System Components & Module Map

```text
data/raw/* ──> asteria-cli (ingest/index) ──> data/catalogs/*
                                                   │ mmap + HEALPix
                                                   v
                                  asteria-core (ViewState, Observer, JD)
                                       │             │
                                       v             v
                          query_visible()      ephemeris / observing
                                       │             │
                                       +------+------+
                                              v
                                asteria-render::render_chart()
                                ├─ sky gradient & horizon tints (before content)
                                ├─ Alt/Az & RA/Dec grids, ecliptic, galactic, constellations
                                ├─ DSOs, stars, bodies, markers
                                ├─ astronomical horizon + compass labels
                                └─ greedy label collision solver
                                       │
                     ┌─────────────────┼─────────────────┐
                     v                 v                 v
              EguiCanvas          SvgCanvas          PdfCanvas
                     │                 │                 │
          asteria-app live UI    chart export       PDF export
```

- **`asteria-core`**: `schema.rs` (POD layouts, `MetaEntry`, `DsoType`), `catalog.rs` (`StarDb`, `DsoDb`, `MetaStore`, `ConstellationDb`, `CatalogSet`, `find_catalog_dir`), `compass.rs`, `coords.rs`, `projection.rs`, `ephemeris.rs`, `observing.rs`, `elp_data.rs`, `ephemeris_data.rs`.
- **`asteria-render`**: `canvas.rs` (`Color`, `Point`, `Canvas` trait, `local_to_painter`), `theme.rs` (`Theme`, `ThemeKind` with Screen / Night Vision / Print palettes), `chart.rs` (`ChartScene`, `LayerFlags`, `VisibleSky`, `render_chart`, `export_svg`, `export_pdf`).
- **`asteria-cli`**: `main.rs` (build/info/chart commands, constellation ingestion), `meta.rs` (deduplicating pool), `container.rs`, `stars.rs` (ATHYG), `dso.rs` (OpenNGC), `enrich.rs` (Messier/Caldwell), `catalog_lists.rs`.
- **`asteria-app`**: `main.rs` (centered and maximized viewport via eframe, image loaders), `config.rs` (`Prefs`, `ConfigDir`, default locations, migrations), `app.rs` (`AsteriaApp`, compass views, animation, docks, pointer hit-testing, status bar), `ui.rs` (dialogs, inspector, notes), `help.rs` (embedded guide and keyboard reference).

The desktop application reads its release version from `Cargo.toml` at compile time through `CARGO_PKG_VERSION`. `build.rs` supplies the short Git commit and Rust compiler version displayed in the About dialog.

Portable data resolution (`catalog::find_catalog_dir`) checks `ASTERIA_CATALOGS`, then `<exe_dir>/data/catalogs`, then `./data/catalogs` (requiring `catalog.meta` in each), returning `None` if no catalog directory is found. User settings live in `%APPDATA%/asteria` (or `dirs::config_dir()/asteria`) and never need to be bundled.

## 5. Release & CI

- `.github/workflows/ci.yml`: on Linux, Windows, and macOS runs `cargo fmt --all -- --check`, `cargo clippy --all-targets --all-features -- -D warnings`, `cargo test --workspace`.
- `.github/workflows/release.yml`: on `v*` tags builds Linux x86_64, Windows x86_64, macOS Apple Silicon, and macOS Intel archives and attaches them to the GitHub Release. Platform archives contain the application binaries, `data/catalogs/`, `data/raw/`, `README.md`, `ARCHITECTURE.md`, `LICENSE-APACHE`, and `LICENSE-MIT`. Separate `data-catalogs.tar.gz` and `data-catalogs.zip` archives contain the `data/catalogs/` directory for catalog-only distribution.
