#![allow(clippy::field_reassign_with_default)]
//! Asteria catalog builder: compiles public astronomical datasets into Asteria's
//! memory-mappable binary format. Run `asteria-cli build --raw data/raw --out data/catalogs`.
mod catalog_lists;
mod container;
mod dso;
mod enrich;
mod meta;
mod stars;

use asteria_core::catalog::vec3_to_f32;
use asteria_core::coords::radec_to_xyz;
use asteria_core::schema::{align8, ConstellationEntry, ConstellationHeader, CONST_MAGIC};
use bytemuck::bytes_of;
use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(
    name = "asteria-cli",
    about = "Asteria catalog builder and diagnostics"
)]
struct Args {
    #[command(subcommand)]
    cmd: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build catalogs into --out from downloaded datasets in --raw.
    Build {
        #[arg(long, default_value = "data/raw")]
        raw: PathBuf,
        #[arg(long, default_value = "data/catalogs")]
        out: PathBuf,
    },
    /// Export a printable SVG or PDF finder chart.
    Chart {
        #[arg(long, default_value = "data/catalogs")]
        catalogs: PathBuf,
        #[arg(long, default_value = "83.85")]
        ra: f64,
        #[arg(long, default_value = "-5.4")]
        dec: f64,
        #[arg(long, default_value = "5.0")]
        fov: f64,
        #[arg(long, default_value = "10.5")]
        star_mag: f64,
        #[arg(long, default_value = "11.0")]
        dso_mag: f64,
        #[arg(long, default_value = "svg")]
        format: String,
        #[arg(long, default_value = "chart.svg")]
        out: PathBuf,
        #[arg(long)]
        title: Option<String>,
        #[arg(long)]
        location: Option<String>,
    },
    /// Print catalog summary and run a cone/search query.
    Info {
        #[arg(long, default_value = "data/catalogs")]
        catalogs: PathBuf,
        #[arg(long)]
        search: Option<String>,
    },
}

fn main() -> Result<(), String> {
    let args = Args::parse();
    match args.cmd {
        Command::Build { raw, out } => build_all(&raw, &out),
        Command::Chart {
            catalogs,
            ra,
            dec,
            fov,
            star_mag,
            dso_mag,
            format,
            out,
            title,
            location,
        } => {
            let cat = asteria_core::CatalogSet::open(&catalogs)?;
            let mut scene = asteria_render::chart::ChartScene::default();
            scene.view = asteria_core::ViewState {
                frame: asteria_core::ViewFrame::Equatorial {
                    ra_deg: ra,
                    dec_deg: dec,
                },
                fov_deg: fov,
                ..Default::default()
            };
            scene.star_mag_limit = star_mag;
            scene.dso_mag_limit = dso_mag;
            scene.theme = asteria_render::theme::ThemeKind::Print;
            scene.show_frame = true;
            scene.title = title.unwrap_or_else(|| "Asteria Finder Chart".into());
            scene.location_label = location.unwrap_or_default();
            scene.jd_utc = asteria_core::coords::julian_date(chrono::Utc::now());
            let bytes = match format.to_lowercase().as_str() {
                "svg" => asteria_render::export_svg(&cat, &scene, 612.0, 792.0)?.into_bytes(),
                "pdf" => asteria_render::export_pdf(&cat, &scene, 612.0, 792.0)?,
                other => {
                    return Err(format!(
                        "unsupported chart format: {other} (use svg or pdf)"
                    ))
                }
            };
            std::fs::write(&out, &bytes).map_err(|e| format!("write {}: {e}", out.display()))?;
            println!("Wrote {} ({} bytes)", out.display(), bytes.len());
            Ok(())
        }
        Command::Info { catalogs, search } => {
            let c = asteria_core::CatalogSet::open(&catalogs)?;
            println!("{}", c.summary());
            if let Some(q) = search {
                for h in c.search(&q, 10) {
                    println!("  [{:>3}] {:<28} {}", h.score, h.label, h.kind);
                }
            }
            Ok(())
        }
    }
}

fn build_all(raw: &Path, out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("create {}: {e}", out.display()))?;
    let mut pool = meta::MetaPool::new();

    let star_res = stars::build_stars(raw, out, &mut pool)?;
    eprintln!("Stars: {:?}", star_res.counts);

    let named = dso::build_dsos(raw, out, &mut pool, &star_res.hip_to_meta)?;

    // Attach Messier/Caldwell flags and names to DSO metadata where designations match.
    enrich::enrich_catalog_lists(out, &mut pool, &named)?;
    build_constellations(raw, out)?;

    let count = pool.finish(&out.join("catalog.meta"))?;
    eprintln!("Metadata entries: {}", count);

    // Sanity check: reopen everything with the core library.
    let c = asteria_core::CatalogSet::open(out)?;
    println!("{}", c.summary());
    Ok(())
}

fn build_constellations(raw: &Path, out: &Path) -> Result<(), String> {
    let lines_text = std::fs::read_to_string(raw.join("constellations.lines.json"))
        .map_err(|e| format!("read lines: {e}"))?;
    let bounds_text = std::fs::read_to_string(raw.join("constellations.bounds.json"))
        .map_err(|e| format!("read bounds: {e}"))?;
    let lines_json: serde_json::Value =
        serde_json::from_str(&lines_text).map_err(|e| e.to_string())?;
    let bounds_json: serde_json::Value =
        serde_json::from_str(&bounds_text).map_err(|e| e.to_string())?;

    let mut lines: Vec<[f32; 3]> = Vec::new();
    let mut bounds: Vec<[f32; 3]> = Vec::new();
    let mut entries: Vec<ConstellationEntry> = Vec::new();

    for feat in lines_json["features"]
        .as_array()
        .ok_or("lines: no features")?
    {
        let abbrev = feat["properties"]["id"]
            .as_str()
            .or_else(|| feat["properties"]["name"].as_str())
            .or_else(|| feat["id"].as_str())
            .unwrap_or("");
        if abbrev.len() != 3 {
            continue;
        }
        let line_start = lines.len() as u32;
        let mut pairs = 0u16;
        let mut sum = glam::DVec3::ZERO;
        let mut n = 0usize;
        // MultiLineString: each polyline is a list of [ra, dec] vertices;
        // emit every consecutive vertex pair so full stick figures are preserved.
        for polyline in feat["geometry"]["coordinates"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let Some(pts) = polyline.as_array() else {
                continue;
            };
            let mut prev: Option<glam::DVec3> = None;
            for pt in pts {
                let (Some(ra), Some(dec)) = (
                    pt.get(0).and_then(|x| x.as_f64()),
                    pt.get(1).and_then(|x| x.as_f64()),
                ) else {
                    prev = None;
                    continue;
                };
                let v = radec_to_xyz(ra, dec);
                if let Some(a) = prev {
                    lines.push(vec3_to_f32(a));
                    lines.push(vec3_to_f32(v));
                    sum += a + v;
                    n += 2;
                    pairs += 1;
                }
                prev = Some(v);
            }
        }
        let bound_start = bounds.len() as u32;
        let mut bound_count = 0u16;
        if let Some(bf) = bounds_json["features"].as_array() {
            for bfeat in bf {
                let bid = bfeat["properties"]["id"]
                    .as_str()
                    .or_else(|| bfeat["properties"]["name"].as_str())
                    .or_else(|| bfeat["id"].as_str())
                    .unwrap_or("");
                if bid.eq_ignore_ascii_case(abbrev) {
                    for ring in bfeat["geometry"]["coordinates"]
                        .as_array()
                        .into_iter()
                        .flatten()
                    {
                        if let Some(arr) = ring.as_array() {
                            for pt in arr {
                                if let (Some(ra), Some(dec)) = (
                                    pt.get(0).and_then(|x| x.as_f64()),
                                    pt.get(1).and_then(|x| x.as_f64()),
                                ) {
                                    bounds.push(vec3_to_f32(radec_to_xyz(ra, dec)));
                                    bound_count += 1;
                                }
                            }
                        }
                    }
                    break;
                }
            }
        }
        let centroid = if n > 0 {
            sum / n as f64
        } else {
            glam::DVec3::Z
        };
        let mut ab = [0u8; 3];
        ab.copy_from_slice(&abbrev.as_bytes()[..3]);
        entries.push(ConstellationEntry {
            iau_abbrev: ab,
            _pad0: 0,
            centroid_xyz: vec3_to_f32(centroid),
            line_start,
            line_count: pairs,
            _pad1: 0,
            bound_start,
            bound_count,
            _pad2: 0,
        });
    }
    let header = ConstellationHeader {
        magic: *CONST_MAGIC,
        entry_count: entries.len() as u16,
        _pad0: 0,
        total_line_pairs: (lines.len() / 2) as u32,
        total_bound_verts: bounds.len() as u32,
        _pad: [0; 12],
    };
    let table_end = 32 + entries.len() * 32;
    let lines_off = align8(table_end);
    let bounds_off = align8(lines_off + lines.len() * 12);
    let mut outbytes = Vec::with_capacity(bounds_off + bounds.len() * 12);
    outbytes.extend_from_slice(bytes_of(&header));
    for e in &entries {
        outbytes.extend_from_slice(bytes_of(e));
    }
    while outbytes.len() < lines_off {
        outbytes.push(0);
    }
    for v in &lines {
        outbytes.extend_from_slice(bytes_of(v));
    }
    while outbytes.len() < bounds_off {
        outbytes.push(0);
    }
    for v in &bounds {
        outbytes.extend_from_slice(bytes_of(v));
    }
    std::fs::write(out.join("constellations.bin"), &outbytes).map_err(|e| e.to_string())?;
    eprintln!(
        "Constellations: {} entries, {} line pairs, {} bound vertices",
        entries.len(),
        lines.len() / 2,
        bounds.len()
    );
    Ok(())
}
