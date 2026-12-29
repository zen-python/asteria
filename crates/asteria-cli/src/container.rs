//! Generic writer for HEALPix-grouped, aligned binary containers.
use asteria_core::schema::{align8, num_healpix_cells};
use bytemuck::Pod;

pub fn write_container<T: Pod + Copy>(
    path: &std::path::Path,
    magic: &[u8; 8],
    depth: u8,
    mut entries: Vec<(u64, T)>,
    mag_of: impl Fn(&T) -> i16,
) -> Result<usize, String> {
    let ncells = num_healpix_cells(depth);
    let mut buckets: Vec<Vec<T>> = vec![Vec::new(); ncells];
    for (cell, rec) in entries.drain(..) {
        if (cell as usize) < ncells {
            buckets[cell as usize].push(rec);
        }
    }
    let mut offsets = Vec::with_capacity(ncells + 1);
    let mut records: Vec<T> = Vec::new();
    for mut bucket in buckets {
        bucket.sort_by_key(|r| match mag_of(r) {
            i16::MAX => i32::MAX,
            m => m as i32,
        });
        offsets.push(records.len() as u32);
        records.extend(bucket);
    }
    offsets.push(records.len() as u32);
    debug_assert_eq!(offsets.len(), ncells + 1);

    let header_size = 32usize;
    let cell_table_offset = header_size as u64;
    let records_offset = align8(header_size + (ncells + 1) * 4) as u64;

    let mut out =
        Vec::with_capacity(records_offset as usize + records.len() * std::mem::size_of::<T>());
    out.extend_from_slice(&asteria_core::catalog::write_container_header(
        depth,
        records.len() as u32,
        cell_table_offset,
        records_offset,
        magic,
    ));
    for off in &offsets {
        out.extend_from_slice(&off.to_le_bytes());
    }
    while out.len() < records_offset as usize {
        out.push(0);
    }
    for r in &records {
        out.extend_from_slice(bytemuck::bytes_of(r));
    }

    std::fs::write(path, &out).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(records.len())
}
