# Changelog

## [1.0.1] - 2026-12-29

### Fixed

- Package both Apache-2.0 and MIT license files in release archives.
- Reject null Windows procedure addresses before creating function pointers.
- Focus the Quick Find search field when opened via Ctrl+F or the Search menu.
- Report corrupt preferences, preserve bad files with backups, and write preferences atomically.
- Reject malformed catalog counts and offsets before allocating or reading records.
- Prevent the catalog enrichment CLI from panicking on truncated or invalid DSO files.
- Share cone coverage selection logic between star and deep-sky catalogs.
- Center and clamp the maximized window using eframe's monitor detection inside its single event loop, avoiding a `RecreationAttempt` error at startup.
- Correct the README license badge and link.
- Fix Messier/Caldwell cross-identification in catalog enrichment so tags follow HEALPix record order and preserve existing DSO metadata; M42 now resolves to NGC 1976 instead of NGC 3057.
- Flush metadata before enrichment so clean catalog builds retain pre-enrichment names, designations and extra fields.
- Intern a designation for every deep-sky record and skip OpenNGC `Dup`/`NonEx` placeholder rows so DSOs are labelled and duplicate circles are not drawn.

### Added

- Run CI tests on Windows, and macOS.
- `asteria-cli chart` options `--date`, `--lat`/`--lon`/`--elev`, `--grid-az`, and `--width`/`--height` to reproduce app finder charts headlessly.

### Changed

- Release and CI metadata now target version 1.0.1.
