//! Attach Messier / Caldwell designations to DSO metadata by sky position.
use crate::{catalog_lists, meta::MetaPool};
use asteria_core::coords::{angular_sep_deg, radec_to_xyz};
use asteria_core::schema::{align8, DsoRecord};
use bytemuck::bytes_of;
use std::path::Path;

pub fn enrich_catalog_lists(out: &Path, pool: &mut MetaPool) -> Result<(), String> {
    let path = out.join("dso.dsodb");
    let bytes = std::fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
    if bytes.len() < 32 {
        return Err(format!("{}: truncated header", path.display()));
    }
    let depth = bytes[8];
    let cell_table = u64::from_le_bytes(
        bytes[16..24]
            .try_into()
            .map_err(|_| format!("{}: invalid cell table offset", path.display()))?,
    );
    let rec_off = usize::try_from(u64::from_le_bytes(
        bytes[24..32]
            .try_into()
            .map_err(|_| format!("{}: invalid records offset", path.display()))?,
    ))
    .map_err(|_| format!("{}: records offset overflow", path.display()))?;
    let count = u32::from_le_bytes(
        bytes[12..16]
            .try_into()
            .map_err(|_| format!("{}: invalid record count", path.display()))?,
    ) as usize;
    let record_bytes = count
        .checked_mul(std::mem::size_of::<DsoRecord>())
        .ok_or_else(|| format!("{}: record size overflow", path.display()))?;
    let record_end = rec_off
        .checked_add(record_bytes)
        .ok_or_else(|| format!("{}: records end overflow", path.display()))?;
    if depth > 29 || cell_table as usize > bytes.len() || record_end > bytes.len() {
        return Err(format!(
            "{}: invalid catalog offsets or count",
            path.display()
        ));
    }
    let mut recs: Vec<DsoRecord> = Vec::new();
    recs.try_reserve(count)
        .map_err(|_| format!("{}: record count cannot be allocated", path.display()))?;
    for i in 0..count {
        let s = rec_off + i * std::mem::size_of::<DsoRecord>();
        recs.push(bytemuck::pod_read_unaligned(
            &bytes[s..s + std::mem::size_of::<DsoRecord>()],
        ));
    }
    let positions: Vec<glam::DVec3> = recs
        .iter()
        .map(|r| glam::DVec3::from_array(r.xyz.map(|x| x as f64)).normalize())
        .collect();

    // Read the pre-enrichment meta store fully once; pool.intern appends new entries
    // so all previous offsets remain valid during the patch loop.
    let prev_entries: std::collections::HashMap<u32, asteria_core::schema::MetaEntry> = {
        let path = out.join("catalog.meta");
        let bytes = std::fs::read(&path).map_err(|e| format!("read {}: {e}", path.display()))?;
        std::iter::successors(Some(16u32), |&p| {
            let s = p as usize;
            if s + 9 > bytes.len() {
                return None;
            }
            let total = 9 + bytes[s + 6] as usize + bytes[s + 7] as usize + bytes[s + 8] as usize;
            Some(p + total as u32)
        })
        .filter_map(|p| asteria_core::schema::MetaEntry::from_le_bytes(&bytes[p as usize..], p))
        .map(|e| (e.offset, e))
        .collect()
    };

    // Index designations and common names by `recs` index (HEALPix container order).
    let mut by_desig: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut by_name: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (i, r) in recs.iter().enumerate() {
        let Some(m) = prev_entries.get(&r.meta_offset) else {
            continue;
        };
        if !m.name.is_empty() {
            by_name.entry(m.name.to_uppercase()).or_insert(i);
        }
        for tok in m.desig.split_whitespace() {
            let t = tok.to_uppercase();
            if (t.starts_with("NGC") || t.starts_with("IC"))
                && t[3..].chars().all(|c| c.is_ascii_digit())
            {
                by_desig
                    .entry(format!("{:0>4}", t[3..].trim_start_matches('0')))
                    .or_insert(i);
            }
        }
    }

    // Match a designation or a sky position to the nearest DSO within `max_sep_deg`.
    let mut patch: std::collections::HashMap<usize, (u16, String, String, String)> =
        std::collections::HashMap::new();
    let nearest = |v: glam::DVec3, max_sep_deg: f64| -> Option<usize> {
        let mut best = None;
        for (i, &p) in positions.iter().enumerate() {
            let sep = angular_sep_deg(v, p);
            if sep <= max_sep_deg && best.is_none_or(|(_, b)| sep < b) {
                best = Some((i, sep));
            }
        }
        best.map(|(i, _)| i)
    };

    // (flags, label, designation, extra, match quality)
    // Cross-identification from Messier / Caldwell catalog numbers to OpenNGC names.
    let messier_alias: &[(u32, &str, &str)] = &[
        (1, "NGC1952", "Crab Nebula"),
        (2, "NGC7089", ""),
        (3, "NGC5272", ""),
        (4, "NGC6121", ""),
        (5, "NGC5904", ""),
        (6, "NGC6405", "Butterfly Cluster"),
        (7, "NGC6475", "Ptolemy Cluster"),
        (8, "NGC6523", "Lagoon Nebula"),
        (9, "NGC6333", ""),
        (10, "NGC6254", ""),
        (11, "NGC6705", "Wild Duck Cluster"),
        (12, "NGC6218", ""),
        (13, "NGC6205", "Great Hercules Cluster"),
        (14, "NGC6694", ""),
        (15, "NGC7662", "Blue Snowball"),
        (16, "NGC6611", "Eagle Nebula"),
        (17, "NGC6618", "Omega Nebula"),
        (18, "NGC6613", ""),
        (19, "IC4665", ""),
        (20, "NGC6514", "Trifid Nebula"),
        (21, "NGC6531", ""),
        (22, "NGC6656", "Sagittarius Cluster"),
        (23, "NGC6494", ""),
        (24, "IC4715", "Small Sagittarius Star Cloud"),
        (25, "IC4725", ""),
        (26, "IC4716", ""),
        (27, "NGC6853", "Dumbbell Nebula"),
        (28, "NGC6626", ""),
        (29, "NGC6913", ""),
        (30, "NGC7099", ""),
        (31, "NGC0224", "Andromeda Galaxy"),
        (32, "NGC0221", ""),
        (33, "NGC0598", "Triangulum Galaxy"),
        (34, "NGC1039", ""),
        (35, "NGC2168", ""),
        (36, "NGC2158", ""),
        (37, "NGC2099", ""),
        (38, "NGC1912", ""),
        (39, "NGC7092", ""),
        (40, "Winnecke 4", ""),
        (41, "NGC2287", ""),
        (42, "NGC1976", "Orion Nebula"),
        (43, "NGC1982", "De Mairan's Nebula"),
        (44, "NGC2632", "Beehive Cluster"),
        (45, "PLEIADES", "Pleiades"),
        (46, "NGC7000", "North America Nebula"),
        (47, "NGC2422", ""),
        (48, "NGC2548", ""),
        (49, "NGC4472", ""),
        (50, "NGC2323", ""),
        (51, "NGC5194", "Whirlpool Galaxy"),
        (52, "NGC7654", ""),
        (53, "NGC5024", ""),
        (54, "NGC6715", ""),
        (55, "NGC6809", ""),
        (56, "NGC6779", ""),
        (57, "NGC6720", "Ring Nebula"),
        (58, "NGC4579", ""),
        (59, "NGC4621", ""),
        (60, "NGC4649", ""),
        (61, "NGC4303", ""),
        (62, "NGC6266", ""),
        (63, "NGC5055", "Sunflower Galaxy"),
        (64, "NGC4826", "Black Eye Galaxy"),
        (65, "NGC3623", ""),
        (66, "NGC3627", ""),
        (67, "NGC2682", ""),
        (68, "NGC4590", ""),
        (69, "NGC6637", ""),
        (70, "NGC6681", ""),
        (71, "NGC6838", ""),
        (72, "NGC6981", ""),
        (73, "NGC6994", ""),
        (74, "NGC628", "Phantom Galaxy"),
        (75, "NGC6864", ""),
        (76, "NGC650", "Little Dumbbell Nebula"),
        (77, "NGC2068", ""),
        (78, "NGC2064", ""),
        (79, "NGC1904", ""),
        (80, "NGC6093", ""),
        (81, "NGC3031", "Bode's Galaxy"),
        (82, "NGC3034", "Cigar Galaxy"),
        (83, "NGC5236", "Southern Pinwheel Galaxy"),
        (84, "NGC4374", ""),
        (85, "NGC4382", ""),
        (86, "NGC4406", ""),
        (87, "NGC4486", "Virgo A"),
        (88, "NGC4501", ""),
        (89, "NGC4552", ""),
        (90, "NGC4569", ""),
        (91, "NGC4548", ""),
        (92, "NGC6341", ""),
        (93, "NGC281", ""),
        (94, "NGC4736", "Cat's Eye Galaxy"),
        (95, "NGC3351", ""),
        (96, "NGC3368", ""),
        (97, "NGC3587", "Owl Nebula"),
        (98, "NGC4192", ""),
        (99, "NGC4254", ""),
        (100, "NGC4321", "Pinwheel Galaxy"),
        (101, "NGC5457", "Pinwheel Galaxy"),
        (102, "NGC5866", "Spindle Galaxy"),
        (103, "NGC581", ""),
        (104, "NGC104", "47 Tucanae"),
        (105, "NGC3379", ""),
        (106, "NGC4258", ""),
        (107, "NGC6171", ""),
        (108, "NGC3556", ""),
        (109, "NGC6992", "Eastern Veil Nebula"),
        (110, "NGC205", ""),
    ];
    let caldwell_extra: &[(u32, u32)] = &[(14, 869), (14, 884)];

    const MESSIER_TAG: u16 = 1;
    const CALDWELL_TAG: u16 = 2;
    for &(num, cross_id, common) in messier_alias {
        let target = (|| -> Option<usize> {
            let target_name = cross_id
                .trim_start_matches("NGC")
                .trim_start_matches("IC")
                .trim_start_matches('0');
            if let Some(&i) = by_name.get(&target_name.to_uppercase()) {
                return Some(i);
            }
            let canonical = format!("{:0>4}", target_name);
            by_desig.get(&canonical).copied().filter(|&i| {
                catalog_lists::MESSIER_POS
                    .iter()
                    .find(|(id, _, _)| {
                        id.strip_prefix('M').and_then(|s| s.parse::<u32>().ok()) == Some(num)
                    })
                    .is_none_or(|&(_, mra, mdec)| {
                        angular_sep_deg(positions[i], radec_to_xyz(mra, mdec)) < 1.0
                    })
            })
        })()
        .or_else(|| {
            catalog_lists::MESSIER_POS
                .iter()
                .find(|(id, _, _)| {
                    id.strip_prefix('M').and_then(|s| s.parse::<u32>().ok()) == Some(num)
                })
                .and_then(|&(_, ra, dec)| nearest(radec_to_xyz(ra, dec), 0.45))
        });
        if let Some(i) = target {
            let e = patch
                .entry(i)
                .or_insert((0, String::new(), String::new(), String::new()));
            e.0 |= MESSIER_TAG;
            if !common.is_empty() && e.1.is_empty() {
                e.1 = (*common).to_string();
            }
            let mdesig = format!("M{}", num);
            if !e.2.is_empty() {
                e.2.insert(0, ' ');
            }
            e.2.insert_str(0, &mdesig);
        }
    }
    // Caldwell catalog RA values in EN_LANG_database are approximate (~0.1°); match within 1.5°.
    for (n, desig, common, ra_h, dec) in catalog_lists::CALDWELL {
        let ra = ra_h * 15.0;
        let mut candidates = vec![nearest(radec_to_xyz(ra, *dec), 1.5)];
        for &(cn, ngc) in caldwell_extra {
            if cn == *n {
                candidates.push(by_desig.get(&format!("{:0>4}", ngc)).copied());
            }
        }
        let idx = candidates.into_iter().flatten().next();
        if let Some(i) = idx {
            let e = patch
                .entry(i)
                .or_insert((0, String::new(), String::new(), String::new()));
            e.0 |= CALDWELL_TAG;
            if !common.is_empty() && common != desig && e.1.is_empty() && !e.1.contains("NGC") {
                e.1 = (*common).to_string();
            }
            let c = format!("Caldwell {}", n);
            if !e.3.contains(&c) {
                if !e.3.is_empty() {
                    e.3.push_str(" | ");
                }
                e.3.push_str(&c);
            }
        }
    }

    let patch_count = patch.len();
    for (i, (tags, name, desig, extra)) in patch {
        let prev = prev_entries
            .get(&recs[i].meta_offset)
            .cloned()
            .unwrap_or_default();
        let mut flags = prev.flags;
        if tags & MESSIER_TAG != 0 {
            flags |= asteria_core::schema::META_FLAG_MESSIER;
        }
        if tags & CALDWELL_TAG != 0 {
            flags |= asteria_core::schema::META_FLAG_CALDWELL;
        }
        let label = if !name.is_empty() { name } else { prev.name };
        let d = if desig.is_empty() {
            prev.desig
        } else {
            format!("{desig} {}", prev.desig).trim().to_string()
        };
        let ex = if prev.extra.is_empty() {
            extra
        } else if extra.is_empty() {
            prev.extra
        } else {
            format!("{} | {}", prev.extra, extra)
        };
        let off = pool.intern(flags, prev.parallax_mas, &label, &d, &ex);
        recs[i].meta_offset = off;
    }

    // Rewrite container preserving cell grouping.
    let ncells = asteria_core::schema::num_healpix_cells(depth);
    let mut offsets = Vec::with_capacity(ncells + 1);
    let mut flat = Vec::with_capacity(count);
    for i in 0..ncells {
        let s = cell_table as usize + i * 4;
        let start = u32::from_le_bytes(bytes[s..s + 4].try_into().unwrap()) as usize;
        let end = u32::from_le_bytes(bytes[s + 4..s + 8].try_into().unwrap()) as usize;
        offsets.push(flat.len() as u32);
        flat.extend_from_slice(&recs[start..end]);
    }
    offsets.push(flat.len() as u32);
    let new_rec_off = align8(32 + (ncells + 1) * 4);
    let mut outb = Vec::with_capacity(new_rec_off + flat.len() * std::mem::size_of::<DsoRecord>());
    outb.extend_from_slice(&asteria_core::catalog::write_container_header(
        depth,
        flat.len() as u32,
        32,
        new_rec_off as u64,
        asteria_core::schema::DSO_MAGIC,
    ));
    for o in &offsets {
        outb.extend_from_slice(&o.to_le_bytes());
    }
    while outb.len() < new_rec_off {
        outb.push(0);
    }
    for r in &flat {
        outb.extend_from_slice(bytes_of(r));
    }
    std::fs::write(&path, &outb).map_err(|e| format!("write {}: {e}", path.display()))?;
    eprintln!(
        "Enriched {} DSO records with Messier/Caldwell flags",
        patch_count
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{container::write_container, meta::MetaPool};
    use asteria_core::catalog::{vec3_to_f32, DsoDb, MetaStore};
    use asteria_core::coords::radec_to_xyz;
    use asteria_core::schema::{DsoRecord, DSO_MAGIC, META_FLAG_MESSIER, UNKNOWN_MAG};
    use cdshealpix::nested::hash;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[test]
    fn messier_tags_follow_container_order_and_preserve_metadata() {
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "asteria-enrich-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let (m42_ra, m42_dec): (f64, f64) = (83.85, -5.45);
        let (other_ra, other_dec): (f64, f64) = (151.414, 80.2857);
        let c42 = hash(3, m42_ra.to_radians(), m42_dec.to_radians());
        let cother = hash(3, other_ra.to_radians(), other_dec.to_radians());
        let mut order = [(c42, "M42"), (cother, "other")];
        order.sort_by_key(|(cell, _)| *cell);

        let mut pool = MetaPool::new();
        // Intern in the reverse of HEALPix record order so metadata indices
        // cannot accidentally coincide with `recs` indices.
        let mut offsets = std::collections::HashMap::new();
        for &(_, key) in order.iter().rev() {
            let off = if key == "M42" {
                pool.intern(0, f32::NAN, "Orion Nebula", "NGC1976", "Type: Cl+N | Ori")
            } else {
                pool.intern(0, f32::NAN, "", "NGC3057", "Type: G | Sd | Dra | SB 22.73")
            };
            offsets.insert(key, off);
        }
        let rec = |ra: f64, dec: f64, mag: i16, off: u32| DsoRecord {
            xyz: vec3_to_f32(radec_to_xyz(ra, dec)),
            v_mag_milli: mag,
            major_arcsec: 0,
            minor_arcsec: 0,
            pos_angle_deg: 0,
            obj_type: 0,
            _pad: [0; 3],
            meta_offset: off,
        };
        write_container(
            &dir.join("dso.dsodb"),
            DSO_MAGIC,
            3,
            vec![
                (c42, rec(m42_ra, m42_dec, 4000, offsets["M42"])),
                (cother, rec(other_ra, other_dec, 13090, offsets["other"])),
            ],
            |r| {
                if r.v_mag_milli == UNKNOWN_MAG {
                    i16::MAX
                } else {
                    r.v_mag_milli
                }
            },
        )
        .unwrap();
        pool.finish(&dir.join("catalog.meta")).unwrap();

        enrich_catalog_lists(&dir, &mut pool).unwrap();
        pool.finish(&dir.join("catalog.meta")).unwrap();

        let db = DsoDb::open(&dir.join("dso.dsodb")).unwrap();
        let meta = MetaStore::open(&dir.join("catalog.meta")).unwrap();
        assert_eq!(db.len(), 2);
        let m42 = db
            .records()
            .iter()
            .find(|r| r.meta_offset != offsets["other"])
            .unwrap();
        let m42_meta = meta.get(m42.meta_offset).unwrap();
        assert_eq!(m42_meta.name, "Orion Nebula");
        assert!(m42_meta.desig.contains("M42 NGC1976"), "{}", m42_meta.desig);
        assert_eq!(m42_meta.extra, "Type: Cl+N | Ori");
        assert_ne!(m42_meta.flags & META_FLAG_MESSIER, 0);
        assert!(m42.v_mag_milli == 4000);

        let other = db
            .records()
            .iter()
            .find(|r| r.meta_offset != m42.meta_offset)
            .unwrap();
        let other_meta = meta.get(other.meta_offset).unwrap();
        assert_eq!(other_meta.desig, "NGC3057");
        assert_eq!(other_meta.extra, "Type: G | Sd | Dra | SB 22.73");
        assert_eq!(other_meta.flags & META_FLAG_MESSIER, 0);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
