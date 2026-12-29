//! ATHYG (Hipparcos + Tycho-2 + Gaia cross-match) star ingestion.
use crate::container::write_container;
use crate::meta::MetaPool;
use asteria_core::catalog::vec3_to_f32;
use asteria_core::coords::{radec_to_xyz, DEG2RAD};
use asteria_core::schema::{
    pack_tyc, unpack_tyc, StarRecord, META_FLAG_BAYER, META_FLAG_PROPER_NAME, META_FLAG_SPECTRAL,
    STAR_MAGIC, UNKNOWN_MAG,
};
use cdshealpix::nested::hash;
use flate2::read::GzDecoder;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;

/// Propagate J2000 RA/Dec by proper motion (μ_α* and μ_δ in mas/yr) over `years`.
pub fn propagate_j2000(
    ra_deg: f64,
    dec_deg: f64,
    pm_ra_star: f64,
    pm_dec: f64,
    years: f64,
) -> (f64, f64) {
    let cosd = dec_deg.to_radians().cos().max(1e-8);
    let dra = pm_ra_star * years / (3_600_000.0 * cosd);
    let ddec = pm_dec * years / 3_600_000.0;
    (
        (ra_deg + dra).rem_euclid(360.0),
        (dec_deg + ddec).clamp(-90.0, 90.0),
    )
}

fn parse_tyc(s: &str) -> Option<u32> {
    let p: Vec<u32> = s.split('-').filter_map(|x| x.trim().parse().ok()).collect();
    if p.len() == 3 {
        Some(pack_tyc(p[0], p[1], p[2]))
    } else {
        None
    }
}

fn clean(s: &str) -> &str {
    s.trim().trim_matches('"').trim()
}

pub struct StarBuildResult {
    pub counts: [usize; 3],
    pub hip_to_meta: HashMap<u32, u32>,
}

pub fn build_stars(raw: &Path, out: &Path, pool: &mut MetaPool) -> Result<StarBuildResult, String> {
    let path = raw.join("athyg_32_classic_ids.csv.gz");
    let file = File::open(&path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let reader = BufReader::new(GzDecoder::new(file));

    // Extra designations from d3-celestial starnames.json, keyed by HIP.
    let sn_path = raw.join("starnames.json");
    let sn_text = std::fs::read_to_string(&sn_path)
        .map_err(|e| format!("read {}: {e}", sn_path.display()))?;
    let sn: serde_json::Value =
        serde_json::from_str(&sn_text).map_err(|e| format!("starnames JSON: {e}"))?;

    let mut tiers: [Vec<(u64, StarRecord)>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let mut hip_to_meta = HashMap::new();
    let mut seen_ids = std::collections::HashSet::new();
    let mut lines = reader.lines();
    let header = lines
        .next()
        .ok_or("empty ATHYG file")?
        .map_err(|e| e.to_string())?;
    let names: Vec<String> = header
        .trim()
        .trim_matches('\u{feff}')
        .split(',')
        .map(|s| clean(s).to_string())
        .collect();
    let idx = |key: &str| -> usize { names.iter().position(|n| n == key).unwrap_or(usize::MAX) };
    let (
        i_tyc,
        i_hip,
        i_hd,
        i_hr,
        i_gl,
        i_bayer,
        i_flam,
        i_con,
        i_proper,
        i_ra,
        i_dec,
        i_dist,
        i_mag,
        i_ci,
        i_pmra,
        i_pmdec,
        i_spect,
    ) = (
        idx("tyc"),
        idx("hip"),
        idx("hd"),
        idx("hr"),
        idx("gl"),
        idx("bayer"),
        idx("flam"),
        idx("con"),
        idx("proper"),
        idx("ra"),
        idx("dec"),
        idx("dist"),
        idx("mag"),
        idx("ci"),
        idx("pm_ra"),
        idx("pm_dec"),
        idx("spect"),
    );
    assert_ne!(i_ra, usize::MAX, "ATHYG missing ra column");

    for line in lines {
        let line = line.map_err(|e| e.to_string())?;
        if line.is_empty() {
            continue;
        }
        let fields: Vec<String> = split_csv(&line);
        let f = |i: usize| -> &str {
            if i < fields.len() {
                clean(&fields[i])
            } else {
                ""
            }
        };
        let hip: u32 = f(i_hip).parse().unwrap_or(0);
        let tyc = parse_tyc(f(i_tyc));
        let catalog_id = if hip != 0 {
            hip
        } else if let Some(t) = tyc {
            t
        } else {
            continue;
        };
        if !seen_ids.insert(catalog_id) {
            continue;
        }

        let ra0: f64 = match f(i_ra).parse::<f64>() {
            Ok(v) => v * 15.0,
            Err(_) => continue,
        };
        let dec0: f64 = match f(i_dec).parse() {
            Ok(v) => v,
            Err(_) => continue,
        };
        let pmra: f64 = f(i_pmra).parse().unwrap_or(0.0);
        let pmdec: f64 = f(i_pmdec).parse().unwrap_or(0.0);
        // ATHYG positions are already J2000.0, so propagation delta is 0 years.
        let (ra, dec) = propagate_j2000(ra0, dec0, pmra, pmdec, 0.0);
        let mag: f64 = match f(i_mag).parse() {
            Ok(v) if (-30.0..=30.0).contains(&v) => v,
            _ => continue,
        };
        let ci: f64 = f(i_ci).parse().unwrap_or(0.0);
        let bv_milli = (ci.clamp(-5.0, 5.0) * 1000.0).round() as i16;
        let v_mag_milli = (mag.clamp(-30.0, 30.0) * 1000.0).round() as i16;

        let mut proper = f(i_proper).to_string();
        let mut bayer = String::new();
        let b = f(i_bayer);
        let fl = f(i_flam);
        if !b.is_empty() {
            bayer.push_str(b);
            if !f(i_con).is_empty() {
                bayer.push(' ');
                bayer.push_str(f(i_con));
            }
        } else if !fl.is_empty() {
            bayer.push_str(fl);
            bayer.push(' ');
            bayer.push_str(f(i_con));
        }
        let mut desig = String::new();
        for id in [f(i_hd), f(i_hr), f(i_gl)] {
            if !id.is_empty() {
                if !desig.is_empty() {
                    desig.push(' ');
                }
                desig.push_str(id);
            }
        }
        let mut extra = f(i_spect).to_string();
        let con = f(i_con);
        if !con.is_empty() {
            if !extra.is_empty() {
                extra.push_str(" | ");
            }
            extra.push_str(con);
        }
        if let Some((a, b, c)) = tyc.and_then(unpack_tyc) {
            if !extra.is_empty() {
                extra.push_str(" | ");
            }
            extra.push_str(&format!("TYC {a}-{b}-{c}"));
        }
        // Enrich from d3-celestial starnames.json for HIP stars.
        if hip != 0 {
            if let Some(sn_entry) = sn.get(hip.to_string()) {
                if proper.is_empty() {
                    proper = sn_entry
                        .get("name")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_string();
                }
                if bayer.is_empty() {
                    if let Some(d) = sn_entry.get("desig").and_then(|v| v.as_str()) {
                        bayer = d.to_string();
                    }
                }
                if let Some(var) = sn_entry.get("var").and_then(|v| v.as_str()) {
                    if !var.is_empty() && !extra.contains(var) {
                        if !extra.is_empty() {
                            extra.push(' ');
                        }
                        extra.push_str(var);
                    }
                }
            }
        }
        let mut flags = 0u16;
        if !proper.is_empty() {
            flags |= META_FLAG_PROPER_NAME;
        }
        if !bayer.is_empty() {
            flags |= META_FLAG_BAYER;
        }
        if !f(i_spect).is_empty() {
            flags |= META_FLAG_SPECTRAL;
        }
        let parallax = f(i_dist)
            .parse::<f64>()
            .ok()
            .filter(|&d| d > 0.0 && d.is_finite())
            .map(|d| (1000.0 / d) as f32)
            .unwrap_or(f32::NAN);

        let meta_offset = pool.intern(flags, parallax, &proper, &bayer, &extra);
        if hip != 0 {
            hip_to_meta.insert(hip, meta_offset);
        }

        let xyz = radec_to_xyz(ra, dec);
        let rec = StarRecord {
            xyz: vec3_to_f32(xyz),
            v_mag_milli,
            bv_color_milli: bv_milli,
            catalog_id,
            meta_offset,
        };
        let tier = if mag <= 6.5 {
            0
        } else if mag <= 9.0 {
            1
        } else {
            2
        };
        let depth = [0u8, 3, 5][tier];
        let cell = if depth == 0 {
            0
        } else {
            hash(depth, ra * DEG2RAD, dec * DEG2RAD)
        };
        tiers[tier].push((cell, rec));
    }

    let files = ["stars_t0.stardb", "stars_t1.stardb", "stars_t2.stardb"];
    let depths = [0u8, 3, 5];
    let mut counts = [0usize; 3];
    for t in 0..3 {
        let mag_of = |r: &StarRecord| {
            if r.v_mag_milli == UNKNOWN_MAG {
                i16::MAX
            } else {
                r.v_mag_milli
            }
        };
        counts[t] = write_container(
            &out.join(files[t]),
            STAR_MAGIC,
            depths[t],
            std::mem::take(&mut tiers[t]),
            mag_of,
        )?;
    }
    Ok(StarBuildResult {
        counts,
        hip_to_meta,
    })
}

/// Minimal CSV line splitter for unquoted/hygienic ATHYG rows.
fn split_csv(line: &str) -> Vec<String> {
    let mut out = Vec::with_capacity(36);
    let mut cur = String::new();
    let mut in_quotes = false;
    for ch in line.chars() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                out.push(std::mem::take(&mut cur));
            }
            _ => cur.push(ch),
        }
    }
    out.push(cur);
    out
}
