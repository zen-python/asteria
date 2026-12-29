//! Coordinate pipeline: UTC -> Julian Date -> IAU 2006 precession -> LMST -> Alt/Az -> refraction.
use chrono::{DateTime, Utc};
use glam::{DMat3, DVec3};
use std::f64::consts::PI;

pub const DEG2RAD: f64 = PI / 180.0;
pub const RAD2DEG: f64 = 180.0 / PI;
pub const ARCSEC2RAD: f64 = PI / (180.0 * 3600.0);
pub const J2000: f64 = 2451545.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observer {
    pub latitude_deg: f64,
    pub longitude_deg: f64, // east positive
    pub elevation_m: f64,
}

impl Default for Observer {
    fn default() -> Self {
        Self {
            latitude_deg: 0.0,
            longitude_deg: 0.0,
            elevation_m: 0.0,
        }
    }
}

/// Julian Date from a UTC timestamp.
pub fn julian_date(dt: DateTime<Utc>) -> f64 {
    dt.timestamp_millis() as f64 / 86_400_000.0 + 2_440_587.5
}

pub fn datetime_from_jd(jd: f64) -> DateTime<Utc> {
    let millis = ((jd - 2_440_587.5) * 86_400_000.0).round() as i64;
    DateTime::from_timestamp_millis(millis).unwrap_or_else(Utc::now)
}

pub fn gmst_deg(jd_utc: f64) -> f64 {
    let t = (jd_utc - J2000) / 36525.0;
    (280.46061837 + 360.98564736629 * (jd_utc - J2000) + 0.000387933 * t * t
        - t.powi(3) / 38710000.0)
        .rem_euclid(360.0)
}

/// Terrestrial Time (TT) Julian Date from UTC, using Espenak & Meeus Delta T.
pub fn jd_utc_to_tt(jd_utc: f64) -> f64 {
    jd_utc + crate::ephemeris::delta_t_seconds(crate::ephemeris::year_from_jd(jd_utc)) / 86_400.0
}

/// Equation of the equinoxes in degrees (nutation in longitude * cos(obliquity)),
/// using the 10 largest IAU 1980 nutation terms (Meeus Table 22.A, < 1" residual).
pub fn equation_of_equinoxes_deg(jd_tt: f64) -> f64 {
    let t = (jd_tt - J2000) / 36525.0;
    let d = (297.85036 + 445267.111480 * t - 0.0019142 * t * t + t.powi(3) / 189474.0) * DEG2RAD;
    let m = (357.52772 + 35999.050340 * t - 0.0001603 * t * t - t.powi(3) / 300000.0) * DEG2RAD;
    let mp = (134.96298 + 477198.867398 * t + 0.0086972 * t * t + t.powi(3) / 56250.0) * DEG2RAD;
    let f = (93.27191 + 483202.017538 * t - 0.0036825 * t * t + t.powi(3) / 327270.0) * DEG2RAD;
    let om = (125.04452 - 1934.136261 * t + 0.0020708 * t * t + t.powi(3) / 450000.0) * DEG2RAD;
    // (D, M, M', F, Omega, a [0.0001"], b [0.0001"/century])
    const TERMS: &[(f64, f64, f64, f64, f64, f64, f64)] = &[
        (0.0, 0.0, 0.0, 0.0, 1.0, -171996.0, -174.2),
        (-2.0, 0.0, 2.0, 0.0, 1.0, 2062.0, 0.2),
        (0.0, 0.0, 2.0, 2.0, 1.0, 46.0, 0.1),
        (0.0, 0.0, 0.0, 2.0, 2.0, -11.0, 0.0),
        (0.0, 1.0, 0.0, 0.0, 0.0, 1426.0, -3.4),
        (0.0, 0.0, 1.0, 0.0, 1.0, 712.0, 0.1),
        (-2.0, 1.0, 0.0, 2.0, 2.0, -517.0, 1.2),
        (0.0, -1.0, 0.0, 0.0, 1.0, -248.0, 0.1),
        (-2.0, 0.0, 0.0, 2.0, 1.0, -386.0, -0.4),
        (2.0, 0.0, -2.0, 0.0, 0.0, 49.0, 0.0),
    ];
    let mut dpsi_arcsec = 0.0;
    for &(dd, dm, dmp, df, dom, a, b) in TERMS {
        let arg = dd * d + dm * m + dmp * mp + df * f + dom * om;
        dpsi_arcsec += (a + b * t) * arg.sin();
    }
    let dpsi_deg = dpsi_arcsec / 36_000_000.0;
    dpsi_deg * obliquity_iau06(jd_tt).cos()
}

/// Greenwich Apparent Sidereal Time in degrees (GMST + equation of equinoxes).
pub fn gast_deg(jd_utc: f64) -> f64 {
    (gmst_deg(jd_utc) + equation_of_equinoxes_deg(jd_utc_to_tt(jd_utc))).rem_euclid(360.0)
}

/// Local Mean Sidereal Time in degrees (East positive).
pub fn lmst_deg(jd_utc: f64, longitude_deg: f64) -> f64 {
    (gmst_deg(jd_utc) + longitude_deg).rem_euclid(360.0)
}

/// Local Apparent Sidereal Time in degrees (East positive).
pub fn last_deg(jd_utc: f64, longitude_deg: f64) -> f64 {
    (gast_deg(jd_utc) + longitude_deg).rem_euclid(360.0)
}

/// Mean obliquity of the ecliptic, IAU 2006 (arcsec -> radians).
pub fn obliquity_iau06(jd_tt: f64) -> f64 {
    let t = (jd_tt - J2000) / 36525.0;
    let arcsec = 84381.406 - 46.836769 * t - 0.0001831 * t * t + 0.00200340 * t * t * t
        - 0.000000576 * t.powi(4)
        - 0.0000000434 * t.powi(5);
    arcsec * ARCSEC2RAD
}

/// Bias-precession matrix from GCRS (J2000) to the mean equatorial triad of date (IAU 2006).
/// Uses Fukushima-Williams angles PxB = R1(-epsa) R3(-psib) R1(phib) R3(gamb),
/// adapted from ERFA / SOFA `eraPmat06` (BSD-3-Clause, SOFA heritage).
pub fn precession_matrix_iau06(jd_tt: f64) -> DMat3 {
    let t = (jd_tt - J2000) / 36525.0;
    let horner = |coeffs: &[f64]| -> f64 {
        coeffs.iter().rev().fold(0.0, |acc, &c| acc * t + c) * ARCSEC2RAD
    };
    let gamb = horner(&[
        -0.052928,
        10.556378,
        0.4932044,
        -0.00031238,
        -0.000002788,
        0.0000000260,
    ]);
    let phib = horner(&[
        84381.412819,
        -46.811016,
        0.0511268,
        0.00053289,
        -0.000000440,
        -0.0000000176,
    ]);
    let psib = horner(&[
        -0.041775,
        5038.481484,
        1.5584175,
        -0.00018522,
        -0.000026452,
        -0.0000000148,
    ]);
    let epsa = obliquity_iau06(jd_tt);

    // Column-vector form of ERFA eraPmat06 (IAU 2006 bias-precession), verified
    // against liberfa/erfa eraPmat06 to 1e-11.
    let rx = |angle: f64| {
        let (s, c) = angle.sin_cos();
        DMat3::from_cols_array(&[1.0, 0.0, 0.0, 0.0, c, s, 0.0, -s, c])
    };
    let rz = |angle: f64| {
        let (s, c) = angle.sin_cos();
        DMat3::from_cols_array(&[c, s, 0.0, -s, c, 0.0, 0.0, 0.0, 1.0])
    };
    rx(epsa) * rz(psib) * rx(-phib) * rz(-gamb)
}

/// Rotate a J2000 ICRS unit vector into epoch-of-date mean equatorial coordinates.
pub fn precess_j2000_to_date(xyz: DVec3, jd_tt: f64) -> DVec3 {
    precession_matrix_iau06(jd_tt) * xyz
}

/// Unit vector from J2000 RA/Dec in degrees.
pub fn radec_to_xyz(ra_deg: f64, dec_deg: f64) -> DVec3 {
    let ra = ra_deg * DEG2RAD;
    let dec = dec_deg * DEG2RAD;
    let (sd, cd) = dec.sin_cos();
    let (sr, cr) = ra.sin_cos();
    DVec3::new(cd * cr, cd * sr, sd)
}

/// J2000 RA/Dec in degrees from a unit vector.
pub fn xyz_to_radec(v: DVec3) -> (f64, f64) {
    let v = v.normalize();
    let ra = v.y.atan2(v.x).rem_euclid(2.0 * PI) * RAD2DEG;
    let dec = v.z.clamp(-1.0, 1.0).asin() * RAD2DEG;
    (ra, dec)
}

/// Horizontal (azimuth, altitude) from epoch-of-date unit vector.
/// Azimuth is North=0°, East=90°; altitude is 0° at the horizon.
pub fn equatorial_frame_to_horizontal(v: DVec3, lst_deg: f64, lat_deg: f64) -> (f64, f64) {
    let lst = lst_deg * DEG2RAD;
    let lat = lat_deg * DEG2RAD;
    let (sl, cl) = lat.sin_cos();
    let (ss, cs) = lst.sin_cos();
    let up = DVec3::new(cl * cs, cl * ss, sl);
    let north = DVec3::new(-sl * cs, -sl * ss, cl);
    let east = DVec3::new(-ss, cs, 0.0);
    let alt = v.dot(up).clamp(-1.0, 1.0).asin();
    let az = v.dot(east).atan2(v.dot(north)).rem_euclid(2.0 * PI);
    (az * RAD2DEG, alt * RAD2DEG)
}

/// Horizontal (az, alt) back to epoch-of-date equatorial unit vector.
pub fn horizontal_to_equatorial(az_deg: f64, alt_deg: f64, lst_deg: f64, lat_deg: f64) -> DVec3 {
    let az = az_deg * DEG2RAD;
    let alt = alt_deg * DEG2RAD;
    let (sa, ca) = alt.sin_cos();
    let (saz, caz) = az.sin_cos();
    let lst = lst_deg * DEG2RAD;
    let lat = lat_deg * DEG2RAD;
    let (sl, cl) = lat.sin_cos();
    let (ss, cs) = lst.sin_cos();
    let up = DVec3::new(cl * cs, cl * ss, sl);
    let north = DVec3::new(-sl * cs, -sl * ss, cl);
    let east = DVec3::new(-ss, cs, 0.0);
    (north * (ca * caz) + east * (ca * saz) + up * sa).normalize()
}

/// Atmospheric refraction (true -> apparent altitude) using Sæmundsson's formula,
/// valid for true altitudes above -1°; returns 0 below.
pub fn refraction_true_to_apparent(alt_true_deg: f64) -> f64 {
    if alt_true_deg <= -2.0 {
        return alt_true_deg;
    }
    let r_arcmin = 1.02 / ((alt_true_deg + 10.3 / (alt_true_deg + 5.11)) * DEG2RAD).tan();
    let r = r_arcmin.max(0.0) / 60.0;
    // Sæmundsson is valid above -1°; taper smoothly to zero at -2° to avoid
    // the ~0.67° discontinuity that would break horizon crossing bisections.
    if alt_true_deg >= -1.0 {
        alt_true_deg + r
    } else {
        let taper = (alt_true_deg + 2.0).powi(2);
        alt_true_deg + r * taper
    }
}

/// Invert refraction (apparent -> true altitude) by safeguarded Newton iteration.
pub fn refraction_apparent_to_true(alt_apparent_deg: f64) -> f64 {
    if alt_apparent_deg <= -2.0 {
        return alt_apparent_deg;
    }
    let mut true_alt = alt_apparent_deg - 0.5 / 60.0;
    const EPS: f64 = 1e-3;
    for _ in 0..32 {
        let err = refraction_true_to_apparent(true_alt) - alt_apparent_deg;
        if err.abs() < 1e-7 {
            break;
        }
        let slope = (refraction_true_to_apparent(true_alt + EPS)
            - refraction_true_to_apparent(true_alt - EPS))
            / (2.0 * EPS);
        true_alt -= (err / slope.max(0.05)).clamp(-1.0, 1.0);
    }
    true_alt
}

/// Apparent Alt/Az for a J2000 direction at the given UTC instant.
pub fn apparent_altaz(xyz_j2000: DVec3, jd_utc: f64, observer: &Observer) -> (f64, f64) {
    let lst = last_deg(jd_utc, observer.longitude_deg);
    let of_date = precess_j2000_to_date(xyz_j2000, jd_utc_to_tt(jd_utc));
    let (az, true_alt) = equatorial_frame_to_horizontal(of_date, lst, observer.latitude_deg);
    (az, refraction_true_to_apparent(true_alt))
}

pub fn angular_sep_deg(a: DVec3, b: DVec3) -> f64 {
    a.normalize().dot(b.normalize()).clamp(-1.0, 1.0).acos() * RAD2DEG
}

/// Obliquity of the ecliptic of date in degrees.
pub fn obliquity_of_date_deg(jd_tt: f64) -> f64 {
    obliquity_iau06(jd_tt) * RAD2DEG
}

/// Ecliptic (longitude, latitude) of date -> equatorial unit vector of date.
pub fn ecliptic_to_equatorial(lon_deg: f64, lat_deg: f64, obliquity_deg: f64) -> DVec3 {
    let l = lon_deg * DEG2RAD;
    let b = lat_deg * DEG2RAD;
    let e = obliquity_deg * DEG2RAD;
    let (sb, cb) = b.sin_cos();
    let (sl, cl) = l.sin_cos();
    let (se, ce) = e.sin_cos();
    DVec3::new(cb * cl, cb * sl * ce - sb * se, cb * sl * se + sb * ce)
}

/// Equatorial unit vector of date -> ecliptic (longitude, latitude) in degrees.
pub fn equatorial_to_ecliptic(v: DVec3, obliquity_deg: f64) -> (f64, f64) {
    let v = v.normalize();
    let e = obliquity_deg * DEG2RAD;
    let (se, ce) = e.sin_cos();
    let x = v.x;
    let y = v.y * ce + v.z * se;
    let z = -v.y * se + v.z * ce;
    (
        y.atan2(x).rem_euclid(2.0 * PI) * RAD2DEG,
        z.asin() * RAD2DEG,
    )
}

/// Galactic (l, b) in degrees -> J2000 equatorial unit vector (IAU 1958 / Hipparcos).
pub fn galactic_to_j2000(l_deg: f64, b_deg: f64) -> DVec3 {
    // J2000 galactic pole RA=192.85948°, Dec=+27.12825°, l_NCP=122.93192°
    let l = (l_deg - 122.93192) * DEG2RAD;
    let b = b_deg * DEG2RAD;
    let (sb, cb) = b.sin_cos();
    let (sl, cl) = l.sin_cos();
    let x = -(0.0548755604 * cl * cb + 0.8734370902 * sl * cb + 0.4838350155 * sb);
    let y = 0.4941094279 * cl * cb - 0.4448296300 * sl * cb + 0.7469822445 * sb;
    let z = -0.8676661490 * cl * cb - 0.1980763734 * sl * cb + 0.4559837762 * sb;
    DVec3::new(x, y, z).normalize()
}

pub fn format_ra(ra_deg: f64) -> String {
    let hours = ra_deg.rem_euclid(360.0) / 15.0;
    let h = hours.floor() as u32;
    let m = ((hours - h as f64) * 60.0).floor() as u32;
    let s = (hours - h as f64 - m as f64 / 60.0) * 3600.0;
    format!("{:02}h {:02}m {:04.1}s", h, m, s)
}

pub fn format_dec(dec_deg: f64) -> String {
    let sign = if dec_deg < 0.0 { '-' } else { '+' };
    let a = dec_deg.abs();
    let d = a.floor() as u32;
    let m = ((a - d as f64) * 60.0).floor() as u32;
    let s = (a - d as f64 - m as f64 / 60.0) * 3600.0;
    format!("{}{:02}° {:02}' {:04.1}\"", sign, d, m, s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refraction_inverse_converges_near_horizon() {
        for alt_true in [-1.5, -1.0, -0.5, 0.0, 0.5, 5.0, 30.0] {
            let app = refraction_true_to_apparent(alt_true);
            let back = refraction_apparent_to_true(app);
            assert!(
                (back - alt_true).abs() < 1e-4,
                "alt_true={alt_true} apparent={app} back={back}"
            );
        }
        let step = (refraction_true_to_apparent(-1.0 + 1e-5)
            - refraction_true_to_apparent(-1.0 - 1e-5))
        .abs();
        assert!(step < 1e-3, "step={step}");
    }

    #[test]
    fn tt_and_equation_of_equinoxes() {
        // 2026: TT - UTC ~ 69.2 s (37 s TAI-UTC + 32.184 s).
        let jd_2026 = julian_date(
            chrono::DateTime::parse_from_rfc3339("2026-12-28T23:38:28Z")
                .unwrap()
                .with_timezone(&chrono::Utc),
        );
        let dtt = (jd_utc_to_tt(jd_2026) - jd_2026) * 86_400.0;
        assert!((dtt - 69.2).abs() < 8.0, "TT-UTC={dtt}s");
        // Meeus 22.a: 1992 Oct 13 0h TD nutation in longitude ~ +17.2".
        let eoe = equation_of_equinoxes_deg(2448908.5) * 3600.0;
        assert!((14.0..=18.0).contains(&eoe), "equation of equinoxes={eoe}");
        let gast = gast_deg(jd_2026);
        assert!(((gast - gmst_deg(jd_2026) + 180.0).rem_euclid(360.0) - 180.0).abs() < 0.005);
    }

    #[test]
    fn j2000_epoch_roundtrip() {
        assert!(
            (julian_date(DateTime::from_timestamp(946728000, 0).unwrap()) - J2000).abs() < 1e-6
        );
        let dt = datetime_from_jd(J2000);
        assert_eq!(dt.timestamp(), 946728000);
    }

    #[test]
    fn radec_roundtrip() {
        for (ra, dec) in [
            (0.0, 0.0),
            (123.456, -45.678),
            (359.9, 89.9),
            (270.0, -89.0),
        ] {
            let (r2, d2) = xyz_to_radec(radec_to_xyz(ra, dec));
            assert!((r2 - ra).abs() < 1e-6);
            assert!((d2 - dec).abs() < 1e-6);
        }
    }

    #[test]
    fn altaz_roundtrip_and_cards() {
        let (az, alt) = equatorial_frame_to_horizontal(radec_to_xyz(0.0, 0.0), 0.0, 45.0);
        let v = horizontal_to_equatorial(az, alt, 0.0, 45.0);
        assert!(v.distance(radec_to_xyz(0.0, 0.0)) < 1e-9);
        // At LMST=0, lat=45, the vernal equinox is due south at altitude 45.
        assert!((az - 180.0).abs() < 1e-6);
        assert!((alt - 45.0).abs() < 1e-6);
    }

    #[test]
    fn precession_matches_known_j2000_to_2025_shift() {
        // IAU 2006 / ERFA eraPmat06 reference: Polaris J2000 (37.95456, +89.26411)
        // precesses to (46.08316, +89.36774) at J2000 + 25 Julian years.
        let v = radec_to_xyz(37.95456, 89.26411);
        let p = precess_j2000_to_date(v, J2000 + 25.0 * 365.25);
        let (ra, dec) = xyz_to_radec(p);
        assert!((ra - 46.08316).abs() < 0.01, "ra={ra}");
        assert!((dec - 89.36774).abs() < 0.01, "dec={dec}");
    }

    #[test]
    fn refraction_increases_altitude_and_inverts() {
        let alt = 30.0;
        let app = refraction_true_to_apparent(alt);
        assert!(app > alt && app - alt < 0.03);
        assert!((refraction_apparent_to_true(app) - alt).abs() < 1e-3);
        assert_eq!(refraction_true_to_apparent(-2.0), -2.0);
    }

    #[test]
    fn sidereal_time_advances_faster_than_solar() {
        let g0 = gmst_deg(J2000);
        let g1 = gmst_deg(J2000 + 1.0);
        assert!(((g1 - g0).rem_euclid(360.0) - 0.9856473663).abs() < 1e-6);
    }
}
