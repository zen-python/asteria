//! Zero-copy memory-mapped catalogs, HEALPix cone queries and name/ID search.
use crate::coords::{xyz_to_radec, DEG2RAD, RAD2DEG};
use crate::schema::*;
use bytemuck::{bytes_of, pod_read_unaligned};
use cdshealpix::nested;
use glam::DVec3;
use memmap2::Mmap;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};

pub struct StarDb {
    _mmap: Mmap,
    depth: u8,
    record_count: usize,
    cell_offsets: Vec<u32>,
    records_ptr: *const StarRecord,
}

// Mmap's mapping address stays fixed even if the Mmap handle moves.
unsafe impl Send for StarDb {}
unsafe impl Sync for StarDb {}

fn validate_container<T>(
    mmap: &Mmap,
    path: &Path,
    expected_magic: &[u8; 8],
) -> Result<(u8, usize, Vec<u32>, *const T), String> {
    if mmap.len() < 32 {
        return Err(format!("{}: truncated header", path.display()));
    }
    let header: ContainerHeader = pod_read_unaligned(&mmap[..32]);
    if &header.magic != expected_magic {
        return Err(format!("{}: bad magic", path.display()));
    }
    let depth = header.healpix_depth;
    if depth > 29 {
        return Err(format!("{}: invalid healpix depth {depth}", path.display()));
    }
    let ncells = num_healpix_cells(depth);
    let table_off = usize::try_from(header.cell_table_offset)
        .map_err(|_| format!("{}: cell_table_offset overflow", path.display()))?;
    let table_bytes = (ncells + 1)
        .checked_mul(4)
        .ok_or_else(|| format!("{}: cell table size overflow", path.display()))?;
    let table_end = table_off
        .checked_add(table_bytes)
        .ok_or_else(|| format!("{}: cell table end overflow", path.display()))?;

    let rec_off = usize::try_from(header.records_offset)
        .map_err(|_| format!("{}: records_offset overflow", path.display()))?;
    let rec_count = header.record_count as usize;
    let rec_bytes = rec_count
        .checked_mul(std::mem::size_of::<T>())
        .ok_or_else(|| format!("{}: records size overflow", path.display()))?;
    let rec_end = rec_off
        .checked_add(rec_bytes)
        .ok_or_else(|| format!("{}: records end overflow", path.display()))?;

    if table_end > mmap.len() || rec_end > mmap.len() {
        return Err(format!("{}: file too small", path.display()));
    }
    let records_ptr = unsafe { mmap.as_ptr().add(rec_off) };
    if (records_ptr as usize) % std::mem::align_of::<T>() != 0 {
        return Err(format!("{}: unaligned records offset", path.display()));
    }
    let mut cell_offsets = Vec::with_capacity(ncells + 1);
    let mut prev = 0u32;
    for i in 0..=ncells {
        let off_bytes: [u8; 4] = mmap[table_off + i * 4..][..4]
            .try_into()
            .map_err(|_| format!("{}: corrupt cell_offsets", path.display()))?;
        let off = u32::from_le_bytes(off_bytes);
        if off < prev || (off as usize) > rec_count {
            return Err(format!("{}: corrupt cell_offsets", path.display()));
        }
        prev = off;
        cell_offsets.push(off);
    }
    Ok((depth, rec_count, cell_offsets, records_ptr as *const T))
}

fn coverage_cells(depth: u8, cell_count: usize, center: DVec3, radius_deg: f64) -> Vec<usize> {
    if depth == 0 || radius_deg >= 179.9 {
        return (0..cell_count.saturating_sub(1)).collect();
    }
    let (ra, dec) = xyz_to_radec(center);
    nested::cone_coverage_approx_flat(
        depth,
        ra * DEG2RAD,
        dec * DEG2RAD,
        radius_deg.clamp(0.0, 179.9) * DEG2RAD,
    )
    .iter()
    .map(|&h| h as usize)
    .collect()
}

impl StarDb {
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let mmap =
            unsafe { Mmap::map(&file) }.map_err(|e| format!("mmap {}: {e}", path.display()))?;
        let (depth, record_count, cell_offsets, records_ptr) =
            validate_container::<StarRecord>(&mmap, path, STAR_MAGIC)?;
        Ok(Self {
            _mmap: mmap,
            depth,
            record_count,
            cell_offsets,
            records_ptr,
        })
    }

    pub fn depth(&self) -> u8 {
        self.depth
    }
    pub fn len(&self) -> usize {
        self.record_count
    }
    pub fn is_empty(&self) -> bool {
        self.record_count == 0
    }

    pub fn records(&self) -> &[StarRecord] {
        unsafe { std::slice::from_raw_parts(self.records_ptr, self.record_count) }
    }

    /// Cone query with early exit on the limiting magnitude within each HEALPix cell.
    pub fn query_cone(&self, center: DVec3, radius_deg: f64, mag_limit: f64) -> Vec<StarRecord> {
        let mut out = Vec::new();
        let cos_r = radius_deg.to_radians().cos();
        let limit_milli = (mag_limit * 1000.0).round() as i16;
        let cells = self.coverage_cells(center, radius_deg);
        let recs = self.records();
        for cell in cells {
            if cell >= self.cell_offsets.len() - 1 {
                continue;
            }
            let start = self.cell_offsets[cell] as usize;
            let end = (self.cell_offsets[cell + 1] as usize).min(recs.len());
            if start >= end {
                continue;
            }
            for r in &recs[start..end] {
                if r.v_mag_milli > limit_milli {
                    break;
                } // sorted brightest -> faintest
                let v = DVec3::from_array(r.xyz.map(|x| x as f64));
                if v.dot(center) >= cos_r {
                    out.push(*r);
                }
            }
        }
        out
    }

    fn coverage_cells(&self, center: DVec3, radius_deg: f64) -> Vec<usize> {
        coverage_cells(self.depth, self.cell_offsets.len(), center, radius_deg)
    }

    pub fn mag_range(&self) -> (f64, f64) {
        let r = self.records();
        if r.is_empty() {
            return (99.0, 99.0);
        }
        (
            r.iter()
                .map(|x| x.v_mag_milli as f64 / 1000.0)
                .fold(f64::INFINITY, f64::min),
            r.iter()
                .map(|x| x.v_mag_milli as f64 / 1000.0)
                .fold(f64::NEG_INFINITY, f64::max),
        )
    }
}

pub struct DsoDb {
    _mmap: Mmap,
    depth: u8,
    record_count: usize,
    cell_offsets: Vec<u32>,
    records_ptr: *const DsoRecord,
}

unsafe impl Send for DsoDb {}
unsafe impl Sync for DsoDb {}

impl DsoDb {
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let mmap =
            unsafe { Mmap::map(&file) }.map_err(|e| format!("mmap {}: {e}", path.display()))?;
        let (depth, record_count, cell_offsets, records_ptr) =
            validate_container::<DsoRecord>(&mmap, path, DSO_MAGIC)?;
        Ok(Self {
            _mmap: mmap,
            depth,
            record_count,
            cell_offsets,
            records_ptr,
        })
    }

    pub fn len(&self) -> usize {
        self.record_count
    }
    pub fn is_empty(&self) -> bool {
        self.record_count == 0
    }
    pub fn records(&self) -> &[DsoRecord] {
        unsafe { std::slice::from_raw_parts(self.records_ptr, self.record_count) }
    }

    /// Unknown-magnitude DSOs (UNKNOWN_MAG) are never cut off by the magnitude limit;
    /// `include_unknown` controls whether they are returned.
    pub fn query_cone(
        &self,
        center: DVec3,
        radius_deg: f64,
        mag_limit: f64,
        include_unknown: bool,
    ) -> Vec<DsoRecord> {
        let mut out = Vec::new();
        let cos_r = radius_deg.to_radians().cos();
        let limit_milli = (mag_limit * 1000.0).round() as i16;
        let cells = coverage_cells(self.depth, self.cell_offsets.len(), center, radius_deg);
        let recs = self.records();
        for cell in cells {
            if cell >= self.cell_offsets.len() - 1 {
                continue;
            }
            let start = self.cell_offsets[cell] as usize;
            let end = (self.cell_offsets[cell + 1] as usize).min(recs.len());
            if start >= end {
                continue;
            }
            let bucket = &recs[start..end];
            let mut broke_early = false;
            for r in bucket {
                if r.v_mag_milli == UNKNOWN_MAG {
                    if !include_unknown {
                        continue;
                    }
                } else if r.v_mag_milli > limit_milli {
                    broke_early = true;
                    break;
                }
                let v = DVec3::from_array(r.xyz.map(|x| x as f64));
                if v.dot(center) >= cos_r {
                    out.push(*r);
                }
            }
            // UNKNOWN_MAG (i16::MAX) is sorted at the tail of each bucket; collect it if we broke early.
            if broke_early && include_unknown {
                for r in bucket.iter().rev() {
                    if r.v_mag_milli != UNKNOWN_MAG {
                        break;
                    }
                    let v = DVec3::from_array(r.xyz.map(|x| x as f64));
                    if v.dot(center) >= cos_r {
                        out.push(*r);
                    }
                }
            }
        }
        out
    }
}

pub struct MetaStore {
    _mmap: Mmap,
    entry_count: usize,
}

impl MetaStore {
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let mmap =
            unsafe { Mmap::map(&file) }.map_err(|e| format!("mmap {}: {e}", path.display()))?;
        if mmap.len() < 16 {
            return Err(format!("{}: truncated header", path.display()));
        }
        let header: MetaHeader = pod_read_unaligned(&mmap[..16]);
        if &header.magic != META_MAGIC {
            return Err(format!("{}: bad magic", path.display()));
        }
        let declared = header.entry_count as usize;
        let minimum_bytes = mmap.len().saturating_sub(16);
        if declared > minimum_bytes / 9 {
            return Err(format!("{}: entry_count exceeds file size", path.display()));
        }
        let mut pos = 16;
        let mut parsed = 0usize;
        while pos < mmap.len() {
            let Some(entry) = MetaEntry::from_le_bytes(&mmap[pos..], pos as u32) else {
                return Err(format!("{}: corrupt metadata entry", path.display()));
            };
            pos = pos
                .checked_add(9 + entry.name.len() + entry.desig.len() + entry.extra.len())
                .ok_or_else(|| format!("{}: metadata offset overflow", path.display()))?;
            parsed += 1;
        }
        if parsed != declared {
            return Err(format!(
                "{}: entry_count {declared} does not match {parsed} entries",
                path.display()
            ));
        }
        Ok(Self {
            _mmap: mmap,
            entry_count: declared,
        })
    }

    pub fn entry_count(&self) -> usize {
        self.entry_count
    }
    pub fn as_bytes(&self) -> &[u8] {
        &self._mmap
    }

    pub fn get(&self, offset: u32) -> Option<MetaEntry> {
        let start = offset as usize;
        if start < 16 || start >= self._mmap.len() {
            return None;
        }
        MetaEntry::from_le_bytes(&self._mmap[start..], offset)
    }

    /// Iterate all entries in file order.
    pub fn iter(&self) -> Vec<MetaEntry> {
        let mut out = Vec::new();
        let mut pos = 16;
        while pos + 9 <= self._mmap.len() {
            match MetaEntry::from_le_bytes(&self._mmap[pos..], pos as u32) {
                Some(e) => {
                    pos += 9 + e.name.len() + e.desig.len() + e.extra.len();
                    out.push(e);
                }
                None => break,
            }
        }
        out
    }
}

pub struct ConstellationDb {
    _mmap: Mmap,
    pub entries: Vec<ConstellationEntry>,
    lines_ptr: *const [f32; 3],
    line_count: usize,
    bounds_ptr: *const [f32; 3],
    bound_count: usize,
}

unsafe impl Send for ConstellationDb {}
unsafe impl Sync for ConstellationDb {}

impl ConstellationDb {
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
        let mmap =
            unsafe { Mmap::map(&file) }.map_err(|e| format!("mmap {}: {e}", path.display()))?;
        if mmap.len() < 32 {
            return Err(format!("{}: truncated header", path.display()));
        }
        let header: ConstellationHeader = pod_read_unaligned(&mmap[..32]);
        if &header.magic != CONST_MAGIC {
            return Err(format!("{}: bad magic", path.display()));
        }
        let table_bytes = (header.entry_count as usize)
            .checked_mul(32)
            .ok_or_else(|| format!("{}: entry_count overflow", path.display()))?;
        let table_end = 32usize
            .checked_add(table_bytes)
            .ok_or_else(|| format!("{}: table_end overflow", path.display()))?;
        let lines_off = align8(table_end);
        let line_verts = (header.total_line_pairs as usize)
            .checked_mul(2)
            .ok_or_else(|| format!("{}: line_pairs overflow", path.display()))?;
        let lines_bytes = line_verts
            .checked_mul(12)
            .ok_or_else(|| format!("{}: lines_bytes overflow", path.display()))?;
        let lines_end = lines_off
            .checked_add(lines_bytes)
            .ok_or_else(|| format!("{}: lines_end overflow", path.display()))?;
        let bounds_off = align8(lines_end);
        let bounds_bytes = (header.total_bound_verts as usize)
            .checked_mul(12)
            .ok_or_else(|| format!("{}: bounds_bytes overflow", path.display()))?;
        let bounds_end = bounds_off
            .checked_add(bounds_bytes)
            .ok_or_else(|| format!("{}: bounds_end overflow", path.display()))?;
        if bounds_end > mmap.len() {
            return Err(format!("{}: file too small", path.display()));
        }
        let entries = (0..header.entry_count as usize)
            .map(|i| pod_read_unaligned::<ConstellationEntry>(&mmap[32 + i * 32..][..32]))
            .collect();
        let lines_ptr = unsafe { mmap.as_ptr().add(lines_off) as *const [f32; 3] };
        let bounds_ptr = unsafe { mmap.as_ptr().add(bounds_off) as *const [f32; 3] };
        if (lines_ptr as usize) % std::mem::align_of::<[f32; 3]>() != 0
            || (bounds_ptr as usize) % std::mem::align_of::<[f32; 3]>() != 0
        {
            return Err(format!("{}: unaligned constellation data", path.display()));
        }
        Ok(Self {
            _mmap: mmap,
            entries,
            lines_ptr,
            line_count: line_verts,
            bounds_ptr,
            bound_count: header.total_bound_verts as usize,
        })
    }

    pub fn lines(&self) -> &[[f32; 3]] {
        unsafe { std::slice::from_raw_parts(self.lines_ptr, self.line_count) }
    }
    pub fn boundaries(&self) -> &[[f32; 3]] {
        unsafe { std::slice::from_raw_parts(self.bounds_ptr, self.bound_count) }
    }
    pub fn line_pairs(&self, e: &ConstellationEntry) -> &[[f32; 3]] {
        let s = (e.line_start as usize).min(self.line_count);
        let n = e.line_count as usize * 2;
        &self.lines()[s..s.saturating_add(n).min(self.line_count)]
    }
    pub fn boundary_loop(&self, e: &ConstellationEntry) -> &[[f32; 3]] {
        let s = (e.bound_start as usize).min(self.bound_count);
        let n = e.bound_count as usize;
        &self.boundaries()[s..s.saturating_add(n).min(self.bound_count)]
    }
}

#[derive(Clone, Debug)]
pub struct SearchHit {
    pub label: String,
    pub kind: &'static str,
    pub star: Option<StarRecord>,
    pub dso: Option<DsoRecord>,
    pub meta: Option<MetaEntry>,
    pub score: u8,
}

pub struct CatalogSet {
    pub dir: PathBuf,
    pub tier0: StarDb,
    pub tier1: StarDb,
    pub tier2: StarDb,
    pub dsos: DsoDb,
    pub meta: MetaStore,
    pub constellations: ConstellationDb,
    /// Lowercase name/desig -> meta offset.
    name_index: Vec<(String, u32)>,
    /// Catalog ID (HIP/TYC packed) -> (tier, meta_offset).
    star_id_index: HashMap<u32, (u8, u32)>,
    /// Uppercase DSO designation -> record index.
    dso_id_index: HashMap<String, usize>,
}

impl CatalogSet {
    pub fn open(dir: &Path) -> Result<Self, String> {
        let mut s = Self {
            dir: dir.to_path_buf(),
            tier0: StarDb::open(&dir.join("stars_t0.stardb"))?,
            tier1: StarDb::open(&dir.join("stars_t1.stardb"))?,
            tier2: StarDb::open(&dir.join("stars_t2.stardb"))?,
            dsos: DsoDb::open(&dir.join("dso.dsodb"))?,
            meta: MetaStore::open(&dir.join("catalog.meta"))?,
            constellations: ConstellationDb::open(&dir.join("constellations.bin"))?,
            name_index: Vec::new(),
            star_id_index: HashMap::new(),
            dso_id_index: HashMap::new(),
        };
        s.build_index();
        Ok(s)
    }

    fn build_index(&mut self) {
        for e in self.meta.iter() {
            if !e.name.is_empty() {
                self.name_index.push((e.name.to_lowercase(), e.offset));
            }
            if !e.desig.is_empty() {
                self.name_index.push((e.desig.to_lowercase(), e.offset));
            }
        }
        self.name_index.sort_by(|a, b| a.0.cmp(&b.0));
        for (tier, db) in [(0u8, &self.tier0), (1, &self.tier1), (2, &self.tier2)] {
            for r in db.records() {
                self.star_id_index
                    .entry(r.catalog_id)
                    .or_insert((tier, r.meta_offset));
            }
        }
        // Map meta_offset -> tier in O(N) so TYC identifiers recorded in metadata
        // can be indexed without rescanning every star record.
        let mut meta_tier: HashMap<u32, u8> = HashMap::with_capacity(320_000);
        for (tier, db) in [(0u8, &self.tier0), (1, &self.tier1), (2, &self.tier2)] {
            for r in db.records() {
                meta_tier.insert(r.meta_offset, tier);
            }
        }
        for e in self.meta.iter() {
            for part in e.extra.split('|') {
                let Some(rest) = part.trim().strip_prefix("TYC ") else {
                    continue;
                };
                let p: Vec<u32> = rest
                    .split('-')
                    .filter_map(|x| x.trim().parse().ok())
                    .collect();
                if p.len() != 3 {
                    continue;
                }
                let id = pack_tyc(p[0], p[1], p[2]);
                if let Some(&tier) = meta_tier.get(&e.offset) {
                    self.star_id_index.entry(id).or_insert((tier, e.offset));
                }
            }
        }
        for (i, r) in self.dsos.records().iter().enumerate() {
            if let Some(m) = self.meta.get(r.meta_offset) {
                // Messier / Caldwell number aliases come from flags so they work for every flagged DSO.
                if m.flags & META_FLAG_MESSIER != 0 {
                    for tok in m.desig.split_whitespace() {
                        if let Some(rest) = tok.to_uppercase().strip_prefix('M') {
                            if let Ok(n) = rest.parse::<u32>() {
                                self.dso_id_index.entry(format!("M{}", n)).or_insert(i);
                            }
                        }
                    }
                }
                if m.flags & META_FLAG_CALDWELL != 0 {
                    let mut it = m.extra.split_whitespace();
                    while let Some(tok) = it.next() {
                        if tok.eq_ignore_ascii_case("caldwell") {
                            if let Some(n) = it.next().and_then(|s| s.parse::<u32>().ok()) {
                                self.dso_id_index.entry(format!("C{}", n)).or_insert(i);
                            }
                        }
                    }
                }
                for token in m.desig.split_whitespace().chain(m.name.split_whitespace()) {
                    let t = token.to_uppercase();
                    let digits = if let Some(rest) = t.strip_prefix("NGC") {
                        Some(rest)
                    } else {
                        t.strip_prefix("IC")
                    };
                    if let Some(d) =
                        digits.filter(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
                    {
                        let key = format!("{:0>4}", d.trim_start_matches('0'));
                        self.dso_id_index.entry(key).or_insert(i);
                    }
                }
            }
        }
    }

    /// Query all star tiers and the DSO catalog within a cone.
    pub fn query_cone(
        &self,
        center: DVec3,
        radius_deg: f64,
        star_mag: f64,
        dso_mag: f64,
        include_unknown_dso: bool,
    ) -> (Vec<StarRecord>, Vec<DsoRecord>) {
        let mut stars = Vec::with_capacity(2048);
        stars.extend(self.tier0.query_cone(center, radius_deg, star_mag));
        stars.extend(self.tier1.query_cone(center, radius_deg, star_mag));
        stars.extend(self.tier2.query_cone(center, radius_deg, star_mag));
        let dsos = self
            .dsos
            .query_cone(center, radius_deg, dso_mag, include_unknown_dso);
        (stars, dsos)
    }

    pub fn star_by_id(&self, id: u32) -> Option<StarRecord> {
        let (tier, meta_off) = *self.star_id_index.get(&id)?;
        let db = match tier {
            0 => &self.tier0,
            1 => &self.tier1,
            _ => &self.tier2,
        };
        db.records()
            .iter()
            .find(|r| r.catalog_id == id || (meta_off != NO_META && r.meta_offset == meta_off))
            .copied()
    }

    pub fn dso_by_meta_offset(&self, offset: u32) -> Option<DsoRecord> {
        if offset == NO_META {
            return None;
        }
        self.dsos
            .records()
            .iter()
            .find(|r| r.meta_offset == offset)
            .copied()
    }

    /// Search by proper name, Bayer/Flamsteed, Messier/NGC/IC designation, HIP or TYC ID.
    pub fn search(&self, query: &str, limit: usize) -> Vec<SearchHit> {
        let q = query.trim();
        if q.is_empty() {
            return Vec::new();
        }
        let ql = q.to_lowercase();
        let mut hits: Vec<SearchHit> = Vec::new();

        // Exact / prefix name matches.
        for (name, offset) in &self.name_index {
            let score = if name == &ql {
                100
            } else if name.starts_with(&ql) {
                80
            } else if name.contains(&ql) {
                50
            } else {
                continue;
            };
            if let Some(m) = self.meta.get(*offset) {
                let star = if m.flags & (META_FLAG_PROPER_NAME | META_FLAG_BAYER) != 0 {
                    self.find_star_by_meta(*offset)
                } else {
                    None
                };
                let dso = if star.is_none() {
                    self.dso_by_meta_offset(*offset)
                } else {
                    None
                };
                if star.is_none() && dso.is_none() {
                    continue;
                }
                let kind = if star.is_some() {
                    "Star"
                } else {
                    dso.as_ref()
                        .map(|d| DsoType::from_u8(d.obj_type).label())
                        .unwrap_or("DSO")
                };
                let label = if !m.name.is_empty() {
                    m.name.clone()
                } else {
                    m.desig.clone()
                };
                hits.push(SearchHit {
                    label,
                    kind,
                    star,
                    dso,
                    meta: Some(m),
                    score,
                });
            }
        }
        hits.sort_by(|a, b| b.score.cmp(&a.score).then(a.label.cmp(&b.label)));
        hits.dedup_by(|a, b| {
            a.star.map(|s| s.catalog_id) == b.star.map(|s| s.catalog_id)
                && a.dso.map(|d| d.meta_offset) == b.dso.map(|d| d.meta_offset)
        });
        hits.truncate(limit);

        // Exact catalog ID search: HIP nnnnn, TYC a-b-c, Mnn, NGC nnnn, IC nnnn.
        let qu = q.to_uppercase();
        if let Some(rest) = qu.strip_prefix("HIP ") {
            if let Ok(id) = rest.trim().parse::<u32>() {
                if let Some(r) = self.star_by_id(id) {
                    hits.insert(0, self.star_hit(r, 110));
                }
            }
        } else if let Some(rest) = qu.strip_prefix("TYC ") {
            let p: Vec<u32> = rest
                .split(['-', ' '])
                .filter_map(|s| s.trim().parse().ok())
                .collect();
            if p.len() == 3 {
                if let Some(r) = self.star_by_id(pack_tyc(p[0], p[1], p[2])) {
                    hits.insert(0, self.star_hit(r, 110));
                }
            }
        } else {
            let compact = qu.replace(' ', "");
            let key = if let Some(rest) = compact.strip_prefix("NGC") {
                Some(format!("{:0>4}", rest.trim_start_matches('0')))
            } else if let Some(rest) = compact.strip_prefix("IC") {
                Some(format!("{:0>4}", rest.trim_start_matches('0')))
            } else if let Some(rest) = compact.strip_prefix('C') {
                Some(format!("C{}", rest.trim_start_matches('0')))
            } else {
                compact
                    .strip_prefix('M')
                    .map(|rest| format!("M{}", rest.trim_start_matches('0')))
            };
            if let Some(idx) = key.and_then(|k| self.dso_id_index.get(&k)) {
                let r = self.dsos.records()[*idx];
                hits.insert(0, self.dso_hit(r, 110));
            }
        }
        hits.dedup_by_key(|h| {
            (
                h.star.map(|s| s.catalog_id),
                h.dso.map(|d| d.meta_offset),
                h.meta.as_ref().map(|m| m.offset),
            )
        });
        hits.truncate(limit);
        hits
    }

    fn find_star_by_meta(&self, offset: u32) -> Option<StarRecord> {
        for db in [&self.tier0, &self.tier1, &self.tier2] {
            if let Some(r) = db.records().iter().find(|r| r.meta_offset == offset) {
                return Some(*r);
            }
        }
        None
    }

    pub fn star_hit(&self, r: StarRecord, score: u8) -> SearchHit {
        let meta = self.meta.get(r.meta_offset);
        let label = meta
            .as_ref()
            .filter(|m| !m.name.is_empty())
            .map(|m| m.name.clone())
            .unwrap_or_else(|| format_catalog_id(r.catalog_id));
        SearchHit {
            label,
            kind: "Star",
            star: Some(r),
            dso: None,
            meta,
            score,
        }
    }

    pub fn dso_hit(&self, r: DsoRecord, score: u8) -> SearchHit {
        let meta = self.meta.get(r.meta_offset);
        let label = meta
            .as_ref()
            .map(|m| {
                if !m.name.is_empty() {
                    m.name.clone()
                } else if !m.desig.is_empty() {
                    m.desig.clone()
                } else {
                    format!("DSO {}", DsoType::from_u8(r.obj_type).label())
                }
            })
            .unwrap_or_else(|| "Unnamed DSO".into());
        SearchHit {
            label,
            kind: DsoType::from_u8(r.obj_type).label(),
            star: None,
            dso: Some(r),
            meta,
            score,
        }
    }

    /// Best match for an exact designation or name (used by the inspector).
    pub fn resolve_target(&self, target: &str) -> Option<SearchHit> {
        self.search(target, 1).into_iter().next()
    }

    pub fn star_meta_by_id(&self, id: u32) -> Option<(StarRecord, MetaEntry)> {
        let r = self.star_by_id(id)?;
        let m = self.meta.get(r.meta_offset)?;
        Some((r, m))
    }

    pub fn summary(&self) -> String {
        format!(
            "Stars: {} / {} / {}; DSOs: {}; Metadata: {}; Constellations: {}",
            self.tier0.len(),
            self.tier1.len(),
            self.tier2.len(),
            self.dsos.len(),
            self.meta.entry_count(),
            self.constellations.entries.len()
        )
    }
}

/// Resolve the catalog directory from an executable directory and a working
/// directory, preferring the executable's portable `data/catalogs` folder.
pub fn resolve_catalog_dir(exe_dir: &Path, cwd: &Path) -> Option<PathBuf> {
    for base in [exe_dir, cwd] {
        let candidate = base.join("data").join("catalogs");
        if candidate.join("catalog.meta").is_file() {
            return Some(candidate);
        }
    }
    None
}

/// Find the catalog directory for the running binary: `ASTERIA_CATALOGS`,
/// then `<exe_dir>/data/catalogs`, then `./data/catalogs`.
pub fn find_catalog_dir() -> Option<PathBuf> {
    if let Ok(dir) = std::env::var("ASTERIA_CATALOGS") {
        let p = PathBuf::from(dir);
        if p.join("catalog.meta").is_file() {
            return Some(p);
        }
    }
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    let cwd = std::env::current_dir().ok()?;
    resolve_catalog_dir(&exe_dir, &cwd)
}

pub fn write_container_header(
    depth: u8,
    record_count: u32,
    cell_table_offset: u64,
    records_offset: u64,
    magic: &[u8; 8],
) -> [u8; 32] {
    let h = ContainerHeader {
        magic: *magic,
        healpix_depth: depth,
        _reserved: [0; 3],
        record_count,
        cell_table_offset,
        records_offset,
    };
    let mut buf = [0u8; 32];
    buf.copy_from_slice(bytes_of(&h));
    buf
}

pub fn vec3_to_f32(v: DVec3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

pub fn angular_size_arcsec(major_arcsec: u16, minor_arcsec: u16) -> f64 {
    major_arcsec.max(minor_arcsec) as f64
}

pub fn surface_brightness(mag: f64, major_arcsec: f64, minor_arcsec: f64) -> f64 {
    if major_arcsec <= 0.0 || minor_arcsec <= 0.0 {
        return f64::NAN;
    }
    mag + 2.5 * (std::f64::consts::PI * 0.25 * major_arcsec * minor_arcsec).log10()
}

pub fn deg_to_hms(deg: f64) -> String {
    crate::coords::format_ra(deg)
}
pub fn deg_to_dms(deg: f64) -> String {
    crate::coords::format_dec(deg)
}
pub fn rad_to_deg(rad: f64) -> f64 {
    rad * RAD2DEG
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_dir_prefers_executable_over_cwd() {
        let root = std::env::temp_dir().join(format!("asteria_catdir_{}", std::process::id()));
        let exe = root.join("bin");
        let cwd = root.join("work");
        let exe_cat = exe.join("data").join("catalogs");
        let cwd_cat = cwd.join("data").join("catalogs");
        std::fs::create_dir_all(&exe_cat).unwrap();
        std::fs::create_dir_all(&cwd_cat).unwrap();
        std::fs::write(cwd_cat.join("catalog.meta"), b"x").unwrap();
        assert_eq!(resolve_catalog_dir(&exe, &cwd), Some(cwd_cat.clone()));
        std::fs::write(exe_cat.join("catalog.meta"), b"x").unwrap();
        assert_eq!(resolve_catalog_dir(&exe, &cwd), Some(exe_cat.clone()));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn constellation_lines_include_full_cygnus_stick_figure() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/catalogs");
        let db = ConstellationDb::open(&dir.join("constellations.bin"))
            .expect("constellations.bin missing; run asteria-cli build");
        let cyg = db
            .entries
            .iter()
            .find(|e| &e.iau_abbrev == b"Cyg")
            .expect("Cyg entry");
        assert_eq!(
            cyg.line_count, 8,
            "Cygnus Northern Cross should have 8 line segments"
        );
        let pairs = db.line_pairs(cyg);
        assert_eq!(pairs.len(), 16);
        let deneb = crate::coords::radec_to_xyz(310.3579, 45.2803);
        let sadr = crate::coords::radec_to_xyz(305.5571, 40.2567);
        let has = pairs.chunks_exact(2).any(|c| {
            let a = DVec3::from_array(c[0].map(|x| x as f64)).normalize();
            let b = DVec3::from_array(c[1].map(|x| x as f64)).normalize();
            (a.distance(deneb) < 0.02 && b.distance(sadr) < 0.02)
                || (b.distance(deneb) < 0.02 && a.distance(sadr) < 0.02)
        });
        assert!(has, "Deneb-Sadr segment missing from Cygnus lines");
    }
}
