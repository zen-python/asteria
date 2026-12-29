//! Deduplicating metadata pool for catalog.meta.
use asteria_core::schema::{MetaHeader, META_MAGIC};
use std::collections::HashMap;

pub struct MetaPool {
    bytes: Vec<u8>,
    index: HashMap<(u16, u32, String, String, String), u32>,
    count: u32,
}

impl MetaPool {
    pub fn new() -> Self {
        let mut bytes = Vec::with_capacity(16);
        let h = MetaHeader {
            magic: *META_MAGIC,
            entry_count: 0,
            _reserved: 0,
        };
        bytes.extend_from_slice(bytemuck::bytes_of(&h));
        Self {
            bytes,
            index: HashMap::new(),
            count: 0,
        }
    }

    pub fn intern(
        &mut self,
        flags: u16,
        parallax_mas: f32,
        name: &str,
        desig: &str,
        extra: &str,
    ) -> u32 {
        if flags == 0 && name.is_empty() && desig.is_empty() && extra.is_empty() {
            return asteria_core::schema::NO_META;
        }
        let pbits = if parallax_mas.is_nan() {
            u32::MAX
        } else {
            parallax_mas.to_bits()
        };
        let key = (
            flags,
            pbits,
            name.to_string(),
            desig.to_string(),
            extra.to_string(),
        );
        if let Some(&off) = self.index.get(&key) {
            return off;
        }
        let off = self.bytes.len() as u32;
        let n = name.len().min(255);
        let d = desig.len().min(255);
        let e = extra.len().min(255);
        self.bytes.extend_from_slice(&flags.to_le_bytes());
        self.bytes.extend_from_slice(&parallax_mas.to_le_bytes());
        self.bytes.push(n as u8);
        self.bytes.push(d as u8);
        self.bytes.push(e as u8);
        self.bytes.extend_from_slice(&name.as_bytes()[..n]);
        self.bytes.extend_from_slice(&desig.as_bytes()[..d]);
        self.bytes.extend_from_slice(&extra.as_bytes()[..e]);
        self.index.insert(key, off);
        self.count += 1;
        off
    }

    pub fn finish(&mut self, path: &std::path::Path) -> Result<u32, String> {
        let off = 0usize;
        self.bytes[off + 8..off + 12].copy_from_slice(&self.count.to_le_bytes());
        std::fs::write(path, &self.bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
        Ok(self.count)
    }
}
