//! OpenNGC deep-sky catalog and Messier/Caldwell/Sharpless cross-identifications.
use crate::container::write_container;
use crate::meta::MetaPool;
use asteria_core::catalog::vec3_to_f32;
use asteria_core::coords::{radec_to_xyz, DEG2RAD};
use asteria_core::schema::{
    DsoRecord, DsoType, DSO_MAGIC, META_FLAG_CALDWELL, META_FLAG_MESSIER, META_FLAG_RASC, NO_META,
    UNKNOWN_MAG,
};
use cdshealpix::nested::hash;
use std::collections::HashMap;
use std::path::Path;

/// Parse an OpenNGC sexagesimal RA (`HH:MM:SS.ss`) to degrees.
pub fn parse_ra_hms(s: &str) -> Option<f64> {
    let p: Vec<f64> = s
        .split(':')
        .map(|x| x.trim().parse().ok())
        .collect::<Option<_>>()?;
    if p.len() != 3 {
        return None;
    }
    Some((p[0] + p[1] / 60.0 + p[2] / 3600.0) * 15.0)
}

/// Parse an OpenNGC sexagesimal Dec (`±DD:MM:SS.s`) to degrees.
pub fn parse_dec_dms(s: &str) -> Option<f64> {
    let neg = s.starts_with('-');
    let s = s.trim_start_matches(['+', '-']);
    let p: Vec<f64> = s
        .split(':')
        .map(|x| x.trim().parse().ok())
        .collect::<Option<_>>()?;
    if p.len() != 3 {
        return None;
    }
    let v = p[0] + p[1] / 60.0 + p[2] / 3600.0;
    Some(if neg { -v } else { v })
}

fn split_semicolon(line: &str) -> Vec<&str> {
    let mut out = Vec::with_capacity(34);
    let mut in_q = false;
    let mut start = 0;
    for (i, ch) in line.char_indices() {
        if ch == '"' {
            in_q = !in_q;
        } else if ch == ';' && !in_q {
            out.push(&line[start..i]);
            start = i + 1;
        }
    }
    out.push(&line[start..]);
    out
}

fn f(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        t.parse().ok()
    }
}
fn s<'a>(fields: &'a [&'a str], i: usize) -> &'a str {
    fields.get(i).copied().unwrap_or("").trim()
}

#[derive(Clone, Debug)]
pub struct NamedDso {
    pub desig: String,
    pub name: String,
    pub ra_deg: f64,
    pub dec_deg: f64,
}

pub fn build_dsos(
    raw: &Path,
    out: &Path,
    pool: &mut MetaPool,
    hip_to_meta: &HashMap<u32, u32>,
) -> Result<Vec<NamedDso>, String> {
    let path = raw.join("NGC.csv");
    let text =
        std::fs::read_to_string(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut lines = text.lines();
    let header = lines.next().ok_or("empty NGC.csv")?;
    let cols: Vec<&str> = split_semicolon(header);
    let idx = |name: &str| {
        cols.iter()
            .position(|c| c.trim() == name)
            .unwrap_or(usize::MAX)
    };

    let mut records: Vec<(u64, DsoRecord)> = Vec::with_capacity(14_000);
    let mut named = Vec::new();

    for line in lines {
        if line.is_empty() {
            continue;
        }
        let v = split_semicolon(line);
        let ra = match parse_ra_hms(s(&v, idx("RA"))) {
            Some(x) => x,
            None => continue,
        };
        let dec = match parse_dec_dms(s(&v, idx("Dec"))) {
            Some(x) => x,
            None => continue,
        };
        let name_col = s(&v, idx("Name"));
        let desig = name_col.to_uppercase();
        let type_str = s(&v, idx("Type"));
        // OpenNGC type from the M/Catalog identifier column when Type is empty (e.g. NGC 869).
        let type_str = if type_str.is_empty() {
            let mc = s(&v, idx("M"));
            if mc == "C" {
                "OCl"
            } else {
                ""
            }
        } else {
            type_str
        };
        let obj_type = DsoType::from_opengnc(type_str) as u8;
        let mag = f(s(&v, idx("V-Mag"))).or_else(|| f(s(&v, idx("B-Mag"))));
        let maj = f(s(&v, idx("MajAx"))).unwrap_or(0.0);
        let min = f(s(&v, idx("MinAx"))).unwrap_or(0.0);
        let pa = f(s(&v, idx("PosAng"))).unwrap_or(0.0).rem_euclid(360.0);

        let mut flags = 0u16;
        let mut extra = String::new();
        if !type_str.is_empty() {
            extra.push_str(&format!("Type: {}", type_str));
        }
        let hubble = s(&v, idx("Hubble"));
        if !hubble.is_empty() {
            if !extra.is_empty() {
                extra.push_str(" | ");
            }
            extra.push_str(hubble);
        }
        let common = s(&v, idx("Common names")).replace("|", ", ");
        let con = s(&v, idx("Const"));
        let mut label = common.clone();
        let mut id_desig = desig.clone();

        // Attach Messier / Caldwell / Sharpless aliases from Identifiers and Common names.
        let identifiers = s(&v, idx("Identifiers"));
        let notes = s(&v, idx("OpenNGC notes"));
        // OpenNGC encodes Messier numbers as "M 31" in Common names and as "M031" in Identifiers.
        let mut messier = None;
        let mut caldwell = None;
        let mut sharpless = None;
        for tok in common
            .split([',', '|'])
            .chain(std::iter::once(label.as_str()))
            .chain(std::iter::once(label.as_str()))
        {
            let t = tok.trim();
            let u = t.to_uppercase();
            if let Some(rest) = u.strip_prefix("MESSIER ") {
                if let Ok(n) = rest.trim().parse::<u32>() {
                    messier = Some(n);
                }
            } else if u.len() >= 2
                && u.starts_with('M')
                && u[1..].trim().parse::<u32>().is_ok()
                && (starts_with_word(identifiers, t) || u.len() <= 4)
            {
                if let Ok(n) = u[1..].trim().parse::<u32>() {
                    if (1..=110).contains(&n) {
                        messier = Some(n);
                    }
                }
            } else if let Some(rest) = u.strip_prefix("CALDWELL ") {
                if let Ok(n) = rest.trim().parse::<u32>() {
                    caldwell = Some(n);
                }
            } else if let Some(rest) = u.strip_prefix("SHARpless ") {
                if let Ok(n) = rest.trim().parse::<u32>() {
                    sharpless = Some(n);
                }
            } else if let Some(rest) = u.strip_prefix("SH2-") {
                if let Ok(n) = rest.trim().parse::<u32>() {
                    sharpless = Some(n);
                }
            }
        }
        // OpenNGC "Common names" field is pipe-separated descriptive names.
        if label.is_empty() {
            label = s(&v, idx("Common names")).replace('|', ", ");
        }
        if messier.is_none() {
            // Check the M;NNN form in OpenNGC notes / identifiers.
            for tok in identifiers.split([',', '|']) {
                let t = tok.trim().to_uppercase();
                if let Some(rest) = t.strip_prefix('M') {
                    if let Ok(n) = rest.trim().parse::<u32>() {
                        if (1..=110).contains(&n) {
                            messier = Some(n);
                        }
                    }
                }
            }
        }
        if let Some(n) = messier {
            flags |= META_FLAG_MESSIER;
            let m = format!("M{}", n);
            if !id_desig.contains(&m) {
                id_desig = format!("{} {}", m, id_desig);
            }
            if label.is_empty() {
                label = m;
            }
        }
        if let Some(n) = caldwell {
            flags |= META_FLAG_CALDWELL;
            let c = format!("Caldwell {}", n);
            if !extra.contains(&c) {
                if !extra.is_empty() {
                    extra.push_str(" | ");
                }
                extra.push_str(&c);
            }
        }
        if let Some(n) = sharpless {
            flags |= META_FLAG_RASC;
            let sh = format!("Sharpless {}", n);
            if !extra.contains(&sh) {
                if !extra.is_empty() {
                    extra.push_str(" | ");
                }
                extra.push_str(&sh);
            }
        }
        if !con.is_empty() && !extra.contains(con) {
            if !extra.is_empty() {
                extra.push_str(" | ");
            }
            extra.push_str(con);
        }
        let surfbr = s(&v, idx("SurfBr"));
        if !surfbr.is_empty() {
            if !extra.is_empty() {
                extra.push_str(" | ");
            }
            extra.push_str(&format!("SB {surfbr}"));
        }
        let _ = notes;

        let v_mag_milli = match mag {
            Some(m) if (-30.0..=30.0).contains(&m) => (m * 1000.0).round() as i16,
            _ => UNKNOWN_MAG,
        };
        let rec = DsoRecord {
            xyz: vec3_to_f32(radec_to_xyz(ra, dec)),
            v_mag_milli,
            major_arcsec: (maj * 60.0).clamp(0.0, 65535.0) as u16,
            minor_arcsec: (min * 60.0).clamp(0.0, 65535.0) as u16,
            pos_angle_deg: (pa * 10.0).clamp(0.0, 3599.0) as u16,
            obj_type,
            _pad: [0; 3],
            meta_offset: NO_META,
        };
        let cell = hash(3, ra * DEG2RAD, dec * DEG2RAD);
        records.push((cell, rec));
        if flags != 0 || !label.is_empty() || desig.starts_with('M') || desig.starts_with("NGC") {
            let off = pool.intern(flags, f32::NAN, &label, &id_desig, &extra);
            // Patch meta offset on the just-pushed record.
            if let Some((_, record)) = records.last_mut() {
                record.meta_offset = off;
            }
            named.push(NamedDso {
                desig: id_desig,
                name: label,
                ra_deg: ra,
                dec_deg: dec,
            });
        }
    }

    let count = write_container(&out.join("dso.dsodb"), DSO_MAGIC, 3, records, |r| {
        if r.v_mag_milli == UNKNOWN_MAG {
            i16::MAX
        } else {
            r.v_mag_milli
        }
    })?;
    eprintln!("DSOs: {} records, {} named", count, named.len());
    let _ = hip_to_meta;
    Ok(named)
}

fn starts_with_word(haystack: &str, needle: &str) -> bool {
    haystack
        .split([',', '|', ' '])
        .any(|w| w.eq_ignore_ascii_case(needle))
}
