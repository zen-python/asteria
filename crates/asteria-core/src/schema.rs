//! Binary on-disk formats for Asteria catalogs (little-endian, 8-byte aligned).
use bytemuck::{Pod, Zeroable};

pub const STAR_MAGIC: &[u8; 8] = b"ASTSTAR1";
pub const DSO_MAGIC: &[u8; 8] = b"ASTDSO01";
pub const META_MAGIC: &[u8; 8] = b"ASTMETA1";
pub const CONST_MAGIC: &[u8; 8] = b"ASTCON01";

pub const NO_META: u32 = u32::MAX;
pub const UNKNOWN_MAG: i16 = i16::MAX;

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct ContainerHeader {
    pub magic: [u8; 8],
    pub healpix_depth: u8,
    pub _reserved: [u8; 3],
    pub record_count: u32,
    pub cell_table_offset: u64,
    pub records_offset: u64,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct StarRecord {
    pub xyz: [f32; 3],
    pub v_mag_milli: i16,
    pub bv_color_milli: i16,
    pub catalog_id: u32,
    pub meta_offset: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct DsoRecord {
    pub xyz: [f32; 3],
    pub v_mag_milli: i16,
    pub major_arcsec: u16,
    pub minor_arcsec: u16,
    pub pos_angle_deg: u16,
    pub obj_type: u8,
    pub _pad: [u8; 3],
    pub meta_offset: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct MetaHeader {
    pub magic: [u8; 8],
    pub entry_count: u32,
    pub _reserved: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct ConstellationHeader {
    pub magic: [u8; 8],
    pub entry_count: u16,
    pub _pad0: u16,
    pub total_line_pairs: u32,
    pub total_bound_verts: u32,
    pub _pad: [u8; 12],
}

#[repr(C)]
#[derive(Copy, Clone, Debug, Pod, Zeroable)]
pub struct ConstellationEntry {
    pub iau_abbrev: [u8; 3],
    pub _pad0: u8,
    pub centroid_xyz: [f32; 3],
    pub line_start: u32,
    pub line_count: u16,
    pub _pad1: u16,
    pub bound_start: u32,
    pub bound_count: u16,
    pub _pad2: u16,
}

pub const META_FLAG_PROPER_NAME: u16 = 0x0001;
pub const META_FLAG_BAYER: u16 = 0x0002;
pub const META_FLAG_MESSIER: u16 = 0x0004;
pub const META_FLAG_SPECTRAL: u16 = 0x0008;
pub const META_FLAG_DOUBLE: u16 = 0x0010;
pub const META_FLAG_VARIABLE: u16 = 0x0020;
pub const META_FLAG_CALDWELL: u16 = 0x0040;
pub const META_FLAG_RASC: u16 = 0x0080;

/// Parsed metadata entry; `meta_offset` is an absolute byte offset into `catalog.meta`.
#[derive(Clone, Debug, Default)]
pub struct MetaEntry {
    pub offset: u32,
    pub flags: u16,
    pub parallax_mas: f32,
    pub name: String,
    pub desig: String,
    pub extra: String,
}

impl MetaEntry {
    /// Read a 9-byte prefix followed by UTF-8 name, designation and extra payload.
    pub fn from_le_bytes(bytes: &[u8], offset: u32) -> Option<Self> {
        if bytes.len() < 9 {
            return None;
        }
        let flags = u16::from_le_bytes([bytes[0], bytes[1]]);
        let parallax_mas = f32::from_le_bytes([bytes[2], bytes[3], bytes[4], bytes[5]]);
        let name_len = bytes[6] as usize;
        let desig_len = bytes[7] as usize;
        let extra_len = bytes[8] as usize;
        let total = 9 + name_len + desig_len + extra_len;
        if bytes.len() < total {
            return None;
        }
        let mut pos = 9;
        let name = String::from_utf8_lossy(&bytes[pos..pos + name_len]).into_owned();
        pos += name_len;
        let desig = String::from_utf8_lossy(&bytes[pos..pos + desig_len]).into_owned();
        pos += desig_len;
        let extra = String::from_utf8_lossy(&bytes[pos..pos + extra_len]).into_owned();
        Some(Self {
            offset,
            flags,
            parallax_mas,
            name,
            desig,
            extra,
        })
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(9 + self.name.len() + self.desig.len() + self.extra.len());
        out.extend_from_slice(&self.flags.to_le_bytes());
        out.extend_from_slice(&self.parallax_mas.to_le_bytes());
        out.push(self.name.len().min(255) as u8);
        out.push(self.desig.len().min(255) as u8);
        out.push(self.extra.len().min(255) as u8);
        out.extend_from_slice(&self.name.as_bytes()[..self.name.len().min(255)]);
        out.extend_from_slice(&self.desig.as_bytes()[..self.desig.len().min(255)]);
        out.extend_from_slice(&self.extra.as_bytes()[..self.extra.len().min(255)]);
        out
    }
}

/// Pack a Tycho-2 TYC1-TYC2-TYC3 identifier (bit 31 set).
pub fn pack_tyc(tyc1: u32, tyc2: u32, tyc3: u32) -> u32 {
    0x8000_0000 | ((tyc1 & 0x3FFF) << 16) | ((tyc2 & 0x3FFF) << 2) | (tyc3 & 3)
}

pub fn unpack_tyc(id: u32) -> Option<(u32, u32, u32)> {
    if id & 0x8000_0000 == 0 {
        return None;
    }
    Some(((id >> 16) & 0x3FFF, (id >> 2) & 0x3FFF, id & 3))
}

pub fn format_catalog_id(id: u32) -> String {
    match unpack_tyc(id) {
        Some((a, b, c)) => format!("TYC {a}-{b}-{c}"),
        None => format!("HIP {id}"),
    }
}

/// Deep-sky object classifications (OpenNGC types mapped to u8).
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DsoType {
    Galaxy = 0,
    OpenCluster = 1,
    Globular = 2,
    PlanetaryNebula = 3,
    DiffuseNebula = 4,
    DarkNebula = 5,
    SupernovaRemnant = 6,
    Other = 7,
}

impl DsoType {
    pub fn from_u8(v: u8) -> Self {
        match v {
            0 => Self::Galaxy,
            1 => Self::OpenCluster,
            2 => Self::Globular,
            3 => Self::PlanetaryNebula,
            4 => Self::DiffuseNebula,
            5 => Self::DarkNebula,
            6 => Self::SupernovaRemnant,
            _ => Self::Other,
        }
    }

    /// Map an OpenNGC type abbreviation to our symbology class.
    pub fn from_opengnc(s: &str) -> Self {
        let s = s.trim();
        if s.contains('+') {
            if s.contains("SNR") {
                return Self::SupernovaRemnant;
            }
            if s.contains("GlC") {
                return Self::Globular;
            }
            if s.contains("OCl") {
                return Self::OpenCluster;
            }
            if s.contains("PN") {
                return Self::PlanetaryNebula;
            }
            if s.starts_with("Cl") {
                return Self::OpenCluster;
            }
            if s.contains("HII") || s.contains('N') {
                return Self::DiffuseNebula;
            }
        }
        match s {
            "G" | "GX" | "AGN" | "QSO" => Self::Galaxy,
            "OC" | "OCl" => Self::OpenCluster,
            "GC" | "GlC" => Self::Globular,
            "PN" => Self::PlanetaryNebula,
            "DN" | "EN" | "RN" | "HII" => Self::DiffuseNebula,
            "DkN" | "DG" => Self::DarkNebula,
            "SNR" | "SN" => Self::SupernovaRemnant,
            _ => Self::Other,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Galaxy => "Galaxy",
            Self::OpenCluster => "Open cluster",
            Self::Globular => "Globular cluster",
            Self::PlanetaryNebula => "Planetary nebula",
            Self::DiffuseNebula => "Diffuse nebula",
            Self::DarkNebula => "Dark nebula",
            Self::SupernovaRemnant => "Supernova remnant",
            Self::Other => "Deep-sky object",
        }
    }
}

pub fn num_healpix_cells(depth: u8) -> usize {
    12usize * (cdshealpix::nside(depth) as usize).pow(2)
}

pub fn align8(len: usize) -> usize {
    (len + 7) & !7
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytemuck::{bytes_of, bytes_of_mut};

    #[test]
    fn record_sizes_and_alignment() {
        assert_eq!(std::mem::size_of::<ContainerHeader>(), 32);
        assert_eq!(std::mem::size_of::<StarRecord>(), 24);
        assert_eq!(std::mem::size_of::<DsoRecord>(), 28);
        assert_eq!(std::mem::size_of::<MetaHeader>(), 16);
        assert_eq!(std::mem::size_of::<ConstellationHeader>(), 32);
        assert_eq!(std::mem::size_of::<ConstellationEntry>(), 32);
    }

    #[test]
    fn tyc_packing_roundtrip() {
        let cases = [(1, 2, 3), (1234, 567, 1), (16383, 16383, 3)];
        for (a, b, c) in cases {
            let id = pack_tyc(a, b, c);
            assert_eq!(unpack_tyc(id), Some((a, b, c)));
            assert!(id & 0x8000_0000 != 0);
            assert_eq!(unpack_tyc(32349), None);
        }
    }

    #[test]
    fn meta_entry_roundtrip() {
        let e = MetaEntry {
            offset: 1234,
            flags: META_FLAG_PROPER_NAME | META_FLAG_BAYER,
            parallax_mas: 0.123,
            name: "Capella".into(),
            desig: "α Aur".into(),
            extra: "G8III".into(),
        };
        let bytes = e.to_bytes();
        assert_eq!(bytes.len(), 9 + 7 + 6 + 5);
        let got = MetaEntry::from_le_bytes(&bytes, 1234).unwrap();
        assert_eq!(got.name, "Capella");
        assert_eq!(got.desig, "α Aur");
        assert_eq!(got.extra, "G8III");
        assert!((got.parallax_mas - 0.123).abs() < 1e-6);
        assert_eq!(got.flags, e.flags);
    }

    #[test]
    fn pod_header_bytes() {
        let mut h = ContainerHeader {
            magic: *STAR_MAGIC,
            healpix_depth: 3,
            _reserved: [0; 3],
            record_count: 9000,
            cell_table_offset: 32,
            records_offset: 32 + 4 * 769,
        };
        let mut buf = [0u8; 32];
        buf.copy_from_slice(bytes_of(&h));
        assert_eq!(&buf[0..8], b"ASTSTAR1");
        assert_eq!(u32::from_le_bytes(buf[12..16].try_into().unwrap()), 9000);
        let back: ContainerHeader = bytemuck::pod_read_unaligned(&buf);
        assert_eq!(back.records_offset, h.records_offset);
        bytes_of_mut(&mut h)[8] = 5;
        assert_eq!(h.healpix_depth, 5);
    }
}
