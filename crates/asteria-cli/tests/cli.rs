//! Integration tests for the `asteria-cli` user surface.
//!
//! Offline: fixtures are the repository's committed catalogs (`data/catalogs/`),
//! and every run writes into a fresh temporary directory, removed on drop.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The committed catalog fixture, resolved relative to this crate.
const CATALOGS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../data/catalogs");

/// A fresh empty directory for one test, removed when the guard is dropped.
struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "asteria-cli-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Run the CLI with `args`, returning (exit code, stdout, stderr).
fn run(args: &[String]) -> (i32, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_asteria-cli"))
        .args(args)
        .output()
        .expect("asteria-cli binary runs");
    (
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// `chart` arguments exporting `format` into `out`.
fn chart_args(out: &Path, format: &str) -> Vec<String> {
    vec![
        "chart".into(),
        "--catalogs".into(),
        CATALOGS.into(),
        "--out".into(),
        out.to_string_lossy().into_owned(),
        "--format".into(),
        format.into(),
    ]
}

/// `info` arguments, optionally with a search term.
fn info_args(search: Option<&str>) -> Vec<String> {
    let mut args = vec!["info".into(), "--catalogs".into(), CATALOGS.into()];
    if let Some(term) = search {
        args.push("--search".into());
        args.push(term.into());
    }
    args
}

#[test]
fn chart_svg_writes_document_and_reports_output() {
    let dir = TempDir::new("svg");
    let out = dir.path().join("chart.svg");
    let (code, stdout, stderr) = run(&chart_args(&out, "svg"));
    assert_eq!(code, 0, "svg export failed: {stderr}");
    assert!(
        stdout.contains("Wrote"),
        "stdout must report output: {stdout}"
    );
    let bytes = fs::read(&out).expect("chart.svg must exist");
    assert!(!bytes.is_empty(), "chart.svg must not be empty");
    assert!(
        bytes.starts_with(b"<svg"),
        "svg output must start with <svg"
    );
    assert!(
        String::from_utf8_lossy(&bytes).contains("</svg>"),
        "svg output must be a complete document"
    );
}

#[test]
fn chart_pdf_writes_pdf_document() {
    let dir = TempDir::new("pdf");
    let out = dir.path().join("chart.pdf");
    let (code, _stdout, stderr) = run(&chart_args(&out, "pdf"));
    assert_eq!(code, 0, "pdf export failed: {stderr}");
    let bytes = fs::read(&out).expect("chart.pdf must exist");
    assert!(
        bytes.starts_with(b"%PDF-"),
        "pdf output must start with the %PDF header"
    );
    assert!(
        bytes.len() > 1000,
        "pdf output suspiciously small: {} bytes",
        bytes.len()
    );
}

#[test]
fn chart_rejects_unsupported_format() {
    let dir = TempDir::new("docx");
    let out = dir.path().join("chart.docx");
    let (code, stdout, stderr) = run(&chart_args(&out, "docx"));
    assert_ne!(code, 0, "docx export must fail");
    assert!(stdout.is_empty(), "no stdout expected on error: {stdout}");
    assert!(
        stderr.contains("unsupported chart format"),
        "stderr must name the problem: {stderr}"
    );
    assert!(
        !out.exists(),
        "failed export must not create the output file"
    );
}

#[test]
fn chart_rejects_missing_catalogs() {
    let dir = TempDir::new("no-catalogs");
    let out = dir.path().join("chart.svg");
    let missing = dir.path().join("absent-catalogs");
    let args = vec![
        "chart".into(),
        "--catalogs".into(),
        missing.to_string_lossy().into_owned(),
        "--out".into(),
        out.to_string_lossy().into_owned(),
    ];
    let (code, _stdout, stderr) = run(&args);
    assert_ne!(code, 0, "missing catalogs must fail");
    assert!(!stderr.trim().is_empty(), "stderr must explain the failure");
}

#[test]
fn chart_rejects_unwritable_output_path() {
    let dir = TempDir::new("bad-out");
    let out = dir.path().join("no-such-dir").join("chart.svg");
    let (code, _stdout, stderr) = run(&chart_args(&out, "svg"));
    assert_ne!(code, 0, "unwritable output path must fail");
    assert!(
        stderr.contains("write"),
        "stderr must name the write failure: {stderr}"
    );
}

#[test]
fn info_prints_catalog_summary() {
    let (code, stdout, stderr) = run(&info_args(None));
    assert_eq!(code, 0, "info failed: {stderr}");
    assert!(
        stdout.trim_start().starts_with("Stars:"),
        "info must print a catalog summary: {stdout}"
    );
}

#[test]
fn info_search_prints_result_lines() {
    let (code, stdout, stderr) = run(&info_args(Some("orion")));
    assert_eq!(code, 0, "search failed: {stderr}");
    assert!(
        stdout.contains("  [") && stdout.contains("Orion"),
        "search must print indexed result lines: {stdout}"
    );
}
