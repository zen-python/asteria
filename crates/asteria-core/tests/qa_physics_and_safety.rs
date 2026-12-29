//! Automated QA suite for Asteria physics, astrometry, spatial indexing, and binary catalog safety.
use asteria_core::catalog::{write_container_header, ConstellationDb, DsoDb, MetaStore, StarDb};
use asteria_core::coords::{
    apparent_altaz, datetime_from_jd, equatorial_frame_to_horizontal, gmst_deg,
    horizontal_to_equatorial, julian_date, lmst_deg, precess_j2000_to_date, radec_to_xyz,
    refraction_apparent_to_true, refraction_true_to_apparent, xyz_to_radec, Observer, J2000,
};
use asteria_core::ephemeris::{body_position, delta_t_seconds, solar_events, Body};
use asteria_core::observing::{rise_transit_set, HorizonProfile};
use asteria_core::projection::{Orientation, Projection};
use asteria_core::schema::{
    ConstellationHeader, DsoRecord, StarRecord, CONST_MAGIC, DSO_MAGIC, META_MAGIC, NO_META,
    STAR_MAGIC, UNKNOWN_MAG,
};
use asteria_core::CatalogSet;
use bytemuck::bytes_of;
use chrono::{DateTime, Utc};
use glam::DVec3;
use std::path::PathBuf;

fn catalog_dir() -> PathBuf {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    here.join("../../data/catalogs")
}

fn temp_file(name: &str, bytes: &[u8]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("asteria_qa_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, bytes).unwrap();
    p
}

// ---------------------------------------------------------------------------
// 1. Physics & Astrometry Reference Tests
// ---------------------------------------------------------------------------

#[test]
fn j2000_epoch_sun_and_planets_reference() {
    // J2000.0 = 2000-01-01T12:00:00Z (JD 2451545.0)
    let dt = DateTime::parse_from_rfc3339("2000-01-01T12:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let jd = julian_date(dt);
    assert!((jd - J2000).abs() < 1e-9);
    assert!((gmst_deg(jd) - 280.46061837).abs() < 1e-6);

    // Sun at J2000.0: RA ~ 281.28°, Dec ~ -23.02°, R ~ 0.98333 AU
    let sun = body_position(Body::Sun, jd);
    assert!((sun.ra_deg - 281.28).abs() < 0.05, "Sun RA={}", sun.ra_deg);
    assert!(
        (sun.dec_deg + 23.02).abs() < 0.05,
        "Sun Dec={}",
        sun.dec_deg
    );
    assert!((sun.distance_au - 0.98333).abs() < 0.001);

    // All major bodies have finite J2000 coordinates and plausible angular diameters
    for b in Body::ALL {
        let p = body_position(b, jd);
        assert!(p.ra_deg.is_finite() && p.dec_deg.is_finite());
        assert!(p.angular_diameter_arcsec > 0.0 && p.angular_diameter_arcsec.is_finite());
    }
}

#[test]
fn la_serena_2026_12_28_ephemeris_and_altaz() {
    // 2026-12-28T20:43:02Z from La Serena (-29.9094°, -71.2519°, 28 m)
    let dt = DateTime::parse_from_rfc3339("2026-12-28T20:43:02Z")
        .unwrap()
        .with_timezone(&Utc);
    let jd = julian_date(dt);
    let obs = Observer {
        latitude_deg: -29.9094,
        longitude_deg: -71.2519,
        elevation_m: 28.0,
    };

    // Espenak & Meeus 2005-2050 polynomial predicts ~75.7s in late 2026 (actual ~69.2s)
    let dt_sec = delta_t_seconds(2026.99);
    assert!((65.0..=78.0).contains(&dt_sec), "delta_t={dt_sec}");

    // Longitude sign convention: West is negative, so LMST < GMST
    let g = gmst_deg(jd);
    let l = lmst_deg(jd, obs.longitude_deg);
    assert!(((g - l).rem_euclid(360.0) - 71.2519).abs() < 1e-6);

    // Sun on Dec 28: RA ~ 277.6° (18h 30m), Dec ~ -23.25°
    let sun = body_position(Body::Sun, jd);
    assert!((sun.ra_deg - 277.6).abs() < 0.5, "Sun RA={}", sun.ra_deg);
    assert!((sun.dec_deg + 23.25).abs() < 0.2, "Sun Dec={}", sun.dec_deg);

    // At 20:43 UTC (17:43 CLST, ~3h before summer sunset), Sun is ~37° up in the West-Southwest
    let (az, alt) = apparent_altaz(sun.xyz_j2000, jd, &obs);
    assert!(az > 230.0 && az < 270.0, "Sun Az={az}");
    assert!(alt > 30.0 && alt < 45.0, "Sun Alt={alt}");

    // Solar events around 2026-12-28
    let ev = solar_events(jd - 0.5, 1.5, &obs);
    assert!(ev.sunrise.is_some() && ev.sunset.is_some());
    assert!(ev.sunset.unwrap() > jd, "sunset should be after 20:43 UTC");
}

#[test]
fn rise_transit_set_matches_apparent_altaz_without_double_precession() {
    // At a far-from-J2000 epoch (e.g. year 2100), double precession would shift
    // declination by ~0.55° (2000"), causing max_alt_deg in rise_transit_set to
    // disagree with apparent_altaz at transit.
    let dt = DateTime::parse_from_rfc3339("2100-06-21T00:00:00Z")
        .unwrap()
        .with_timezone(&Utc);
    let jd = julian_date(dt);
    let obs = Observer {
        latitude_deg: 40.0,
        longitude_deg: 0.0,
        elevation_m: 0.0,
    };
    // Star at RA=0°, Dec=0° (J2000): precesses ~1.39° in RA and ~0.55° in Dec by 2100
    let v_j2000 = radec_to_xyz(0.0, 0.0);
    let rts = rise_transit_set(v_j2000, jd, &obs, &HorizonProfile::default());
    let transit_jd = rts.transit.unwrap();
    let (_az, alt_at_transit) = apparent_altaz(v_j2000, transit_jd, &obs);
    assert!(
        (rts.max_alt_deg - alt_at_transit).abs() < 0.05,
        "max_alt_deg={} vs apparent_altaz={}",
        rts.max_alt_deg,
        alt_at_transit
    );
}

#[test]
fn extreme_latitudes_and_zenith_nadir_singularities() {
    let jd = J2000 + 9500.0;
    for lat in [90.0, -90.0, 0.0] {
        for (ra, dec) in [(0.0, 90.0), (0.0, -90.0), (123.4, 0.0), (359.9, -45.0)] {
            let v = precess_j2000_to_date(radec_to_xyz(ra, dec), jd);
            let (az, alt) = equatorial_frame_to_horizontal(v, 45.0, lat);
            assert!(az.is_finite() && (0.0..360.0).contains(&az), "az={az}");
            assert!(
                alt.is_finite() && (-90.0..=90.0).contains(&alt),
                "alt={alt}"
            );
            let back = horizontal_to_equatorial(az, alt, 45.0, lat);
            assert!(back.is_finite() && (back.length() - 1.0).abs() < 1e-9);
        }
    }
    // Refraction near horizon: Sæmundsson's formula at 0° true altitude gives ~29.0' (~0.483°)
    let app0 = refraction_true_to_apparent(0.0);
    assert!((app0 - 0.483).abs() < 0.02, "app0={app0}");
    assert!((refraction_apparent_to_true(app0) - 0.0).abs() < 0.02);
    // L2 fix: smooth taper across -1°, zero at -2°, and accurate inverse.
    let above = refraction_true_to_apparent(-1.0 + 1e-4);
    let below = refraction_true_to_apparent(-1.0 - 1e-4);
    assert!(
        (above - below).abs() < 0.001,
        "discontinuity: {above} vs {below}"
    );
    assert_eq!(refraction_true_to_apparent(-2.0), -2.0);
    assert!((refraction_apparent_to_true(below) - (-1.0 - 1e-4)).abs() < 1e-4);
}

// ---------------------------------------------------------------------------
// 2. Spatial Indexing, Projection & Boundary Tests
// ---------------------------------------------------------------------------

#[test]
fn cone_query_ra_wrap_poles_fov_extremes_and_unknown_mag_dsos() {
    let cat = CatalogSet::open(&catalog_dir()).expect("catalogs must exist");

    // RA = 0° / 360° seam crossing
    let seam = radec_to_xyz(0.0, 0.0);
    let (stars_seam, _) = cat.query_cone(seam, 10.0, 6.5, 10.0, true);
    assert!(!stars_seam.is_empty());
    let has_low_ra = stars_seam.iter().any(|s| {
        let (ra, _) = xyz_to_radec(DVec3::from_array(s.xyz.map(|x| x as f64)));
        ra < 10.0
    });
    let has_high_ra = stars_seam.iter().any(|s| {
        let (ra, _) = xyz_to_radec(DVec3::from_array(s.xyz.map(|x| x as f64)));
        ra > 350.0
    });
    assert!(
        has_low_ra && has_high_ra,
        "cone query must cross RA=0/360 seam"
    );

    // Celestial poles
    for dec in [90.0, -90.0] {
        let pole = radec_to_xyz(0.0, dec);
        let (stars_pole, _) = cat.query_cone(pole, 5.0, 7.0, 10.0, true);
        assert!(!stars_pole.is_empty(), "stars missing near dec={dec}");
    }

    // FOV extremes (0.1° to 180°) in Projection & query_cone (centered on Polaris)
    for fov in [0.1, 15.0, 180.0] {
        let p = Projection::equatorial(37.95456, 89.26411, fov, 800.0, Orientation::Normal);
        assert!(p.scale.is_finite() && p.scale > 0.0);
        let r = p.viewport_radius_deg(1000.0, 800.0).min(180.0);
        let (s, _) = cat.query_cone(p.center, r, 4.0, 8.0, true);
        assert!(!s.is_empty(), "fov={fov} returned no stars");
    }

    // Unknown-magnitude DSOs must be returned when include_unknown = true, even with strict mag_limit
    let all_with_unknown = cat
        .dsos
        .query_cone(radec_to_xyz(83.85, -5.4), 30.0, 5.0, true);
    let has_unknown = all_with_unknown
        .iter()
        .any(|d| d.v_mag_milli == UNKNOWN_MAG);
    assert!(
        has_unknown,
        "include_unknown=true must return UNKNOWN_MAG DSOs even when mag_limit=5.0"
    );
    let without_unknown = cat
        .dsos
        .query_cone(radec_to_xyz(83.85, -5.4), 30.0, 5.0, false);
    assert!(without_unknown.iter().all(|d| d.v_mag_milli != UNKNOWN_MAG));
}

// ---------------------------------------------------------------------------
// 3. Malformed Catalog Safety Tests (No Panics, No UB)
// ---------------------------------------------------------------------------

#[test]
fn malformed_catalogs_return_err_without_panic_or_ub() {
    // 1. Truncated file
    let p_trunc = temp_file("trunc.stardb", b"ASTSTAR1short");
    assert!(StarDb::open(&p_trunc).is_err());

    // 2. Bad healpix_depth = 255 (must not panic in cdshealpix::nside)
    let hdr_bad_depth = write_container_header(255, 0, 32, 32, STAR_MAGIC);
    let p_depth = temp_file("bad_depth.stardb", &hdr_bad_depth);
    assert!(StarDb::open(&p_depth).is_err());

    // 3. Unaligned records_offset (33 is not 4-byte aligned for StarRecord / DsoRecord)
    let mut buf_unaligned = vec![0u8; 4096];
    let hdr_unaligned = write_container_header(0, 1, 32, 33, STAR_MAGIC);
    buf_unaligned[..32].copy_from_slice(&hdr_unaligned);
    let p_unaligned = temp_file("unaligned.stardb", &buf_unaligned);
    assert!(
        StarDb::open(&p_unaligned).is_err(),
        "unaligned records_offset must be rejected"
    );

    let mut buf_dso_unaligned = vec![0u8; 4096];
    let hdr_dso = write_container_header(0, 1, 32, 33, DSO_MAGIC);
    buf_dso_unaligned[..32].copy_from_slice(&hdr_dso);
    let p_dso_unaligned = temp_file("unaligned.dsodb", &buf_dso_unaligned);
    assert!(
        DsoDb::open(&p_dso_unaligned).is_err(),
        "unaligned DSO records_offset must be rejected"
    );

    // 4. Integer overflow in cell_table_offset / records_offset
    let hdr_overflow = write_container_header(0, u32::MAX, u64::MAX - 8, u64::MAX - 4, STAR_MAGIC);
    let p_overflow = temp_file("overflow.stardb", &hdr_overflow);
    assert!(StarDb::open(&p_overflow).is_err());

    // 5. Inverted / out-of-bounds cell_offsets
    let mut buf_bad_cells = vec![0u8; 4096];
    let hdr_bad_cells = write_container_header(0, 2, 32, 96, STAR_MAGIC);
    buf_bad_cells[..32].copy_from_slice(&hdr_bad_cells);
    // 12 cells for depth 0 -> 13 u32 offsets; set cell 0 start=5, end=1 (inverted & > record_count=2)
    buf_bad_cells[32..36].copy_from_slice(&5u32.to_le_bytes());
    buf_bad_cells[36..40].copy_from_slice(&1u32.to_le_bytes());
    let p_bad_cells = temp_file("bad_cells.stardb", &buf_bad_cells);
    if let Ok(db) = StarDb::open(&p_bad_cells) {
        // If open allows it, query_cone must not panic!
        let _ = db.query_cone(DVec3::Z, 90.0, 6.0);
    }

    // 6. Malformed ConstellationDb (unaligned / overflowing)
    let bad_const = ConstellationHeader {
        magic: *CONST_MAGIC,
        entry_count: u16::MAX,
        _pad0: 0,
        total_line_pairs: u32::MAX,
        total_bound_verts: u32::MAX,
        _pad: [0; 12],
    };
    let p_const = temp_file("bad.const", bytes_of(&bad_const));
    assert!(ConstellationDb::open(&p_const).is_err());

    // 7. Malformed MetaStore
    let p_meta = temp_file("bad.meta", META_MAGIC);
    assert!(MetaStore::open(&p_meta).is_err());

    let _ = (
        std::mem::size_of::<StarRecord>(),
        std::mem::size_of::<DsoRecord>(),
        NO_META,
        datetime_from_jd(J2000),
    );
}
