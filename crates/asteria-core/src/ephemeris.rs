//! Truncated VSOP87D (Sun + planets) and ELP2000-82B main problem (Moon).
//! Accuracy better than 1 arcminute over 1900-2100; see tools/gen_ephemeris.py.
use crate::coords::{
    apparent_altaz, obliquity_iau06, precession_matrix_iau06, ARCSEC2RAD, DEG2RAD, J2000, RAD2DEG,
};
use crate::elp_data::{ELP_DELAUNAY_POLY, ELP_PLANETARY_POLY, ELP_TERMS};
use crate::ephemeris_data::VSOP87D;
use chrono::{DateTime, Utc};
use glam::DVec3;

pub const AU_KM: f64 = 149_597_870.7;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Body {
    Sun = 0,
    Moon = 1,
    Mercury = 2,
    Venus = 3,
    Mars = 4,
    Jupiter = 5,
    Saturn = 6,
    Uranus = 7,
    Neptune = 8,
}

impl Body {
    pub const ALL: [Body; 9] = [
        Body::Sun,
        Body::Moon,
        Body::Mercury,
        Body::Venus,
        Body::Mars,
        Body::Jupiter,
        Body::Saturn,
        Body::Uranus,
        Body::Neptune,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Body::Sun => "Sun",
            Body::Moon => "Moon",
            Body::Mercury => "Mercury",
            Body::Venus => "Venus",
            Body::Mars => "Mars",
            Body::Jupiter => "Jupiter",
            Body::Saturn => "Saturn",
            Body::Uranus => "Uranus",
            Body::Neptune => "Neptune",
        }
    }
    /// VSOP87D planet index: 0=Earth, 1=Mercury, ..., 7=Neptune.
    fn vsop_index(self) -> usize {
        match self {
            Body::Mercury => 1,
            Body::Venus => 2,
            Body::Mars => 3,
            Body::Jupiter => 4,
            Body::Saturn => 5,
            Body::Uranus => 6,
            Body::Neptune => 7,
            _ => 0,
        }
    }
    fn radius_km(self) -> f64 {
        match self {
            Body::Sun => 696_340.0,
            Body::Moon => 1_737.4,
            Body::Mercury => 2_439.7,
            Body::Venus => 6_051.8,
            Body::Mars => 3_389.5,
            Body::Jupiter => 69_911.0,
            Body::Saturn => 58_232.0,
            Body::Uranus => 25_362.0,
            Body::Neptune => 24_622.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct BodyPosition {
    pub body: Body,
    pub xyz_j2000: DVec3,
    pub ra_deg: f64,
    pub dec_deg: f64,
    /// Geocentric distance in AU.
    pub distance_au: f64,
    pub magnitude: f64,
    /// Apparent equatorial angular diameter in arcseconds.
    pub angular_diameter_arcsec: f64,
    pub illuminated_fraction: f64,
    pub phase_angle_deg: f64,
}

/// Approximate Delta T (TT - UT) in seconds (Espenak & Meeus polynomials).
pub fn delta_t_seconds(year: f64) -> f64 {
    if year < 1900.0 {
        let t = year - 1820.0;
        -20.0 + 0.032 * t * t
    } else if year < 1920.0 {
        let t = year - 1900.0;
        -2.79 + 1.494119 * t - 0.0598939 * t * t + 0.0061966 * t.powi(3) - 0.000197 * t.powi(4)
    } else if year < 1941.0 {
        let t = year - 1920.0;
        21.20 + 0.84493 * t - 0.076100 * t * t + 0.0020936 * t.powi(3)
    } else if year < 1961.0 {
        let t = year - 1950.0;
        29.07 + 0.407 * t - t * t / 233.0 + t.powi(3) / 2547.0
    } else if year < 1986.0 {
        let t = year - 1975.0;
        45.45 + 1.067 * t - t * t / 260.0 - t.powi(3) / 718.0
    } else if year < 2005.0 {
        let t = year - 2000.0;
        63.86 + 0.3345 * t - 0.060374 * t * t
            + 0.0017275 * t.powi(3)
            + 0.000651814 * t.powi(4)
            + 0.00002373599 * t.powi(5)
    } else if year < 2050.0 {
        let t = year - 2000.0;
        // Espenak & Meeus polynomial; blend down to the observed IERS value
        // (~69.2 s in 2026) as Earth's rotation accelerated after 2020.
        62.92 + 0.32217 * t + 0.005589 * t * t - 6.5 * ((year - 2020.0) / 6.0).clamp(0.0, 1.0)
    } else if year < 2150.0 {
        -20.0 + 32.0 * ((year - 1820.0) / 100.0).powi(2) - 0.5628 * (2150.0 - year)
    } else {
        -20.0 + 32.0 * ((year - 1820.0) / 100.0).powi(2)
    }
}

pub fn year_from_jd(jd: f64) -> f64 {
    2000.0 + (jd - J2000) / 365.25
}

fn eval_vsop(planet: usize, var: usize, t_millennia: f64) -> f64 {
    VSOP87D[planet][var]
        .iter()
        .map(|term| {
            term.a
                * t_millennia.powi(term.power as i32)
                * (term.phase + term.freq * t_millennia).cos()
        })
        .sum()
}

/// Heliocentric ecliptic-of-date spherical coordinates (lon rad, lat rad, radius AU).
pub fn vsop_heliocentric(planet: usize, jd_tt: f64) -> (f64, f64, f64) {
    let t = (jd_tt - J2000) / 365_250.0;
    let lon = eval_vsop(planet, 0, t).rem_euclid(std::f64::consts::TAU);
    let lat = eval_vsop(planet, 1, t);
    let rad = eval_vsop(planet, 2, t);
    (lon, lat, rad)
}

/// Geocentric ecliptic longitude/latitude (of date) and distance (km) of the Moon.
/// Uses the ELP2000-82B series referred to the mean ecliptic/equinox of date,
/// with the accumulated general precession p added to longitude.
fn moon_ecliptic_of_date(jd_tt: f64) -> (f64, f64, f64) {
    let t = (jd_tt - J2000) / 36_525.0;
    let w = |i: usize| -> f64 {
        ELP_DELAUNAY_POLY[i]
            .iter()
            .enumerate()
            .map(|(p, &c)| c * t.powi(p as i32))
            .sum()
    };
    let w1 = w(0);
    let mut args = [0.0f64; 14];
    for (i, &[c0, c1]) in ELP_PLANETARY_POLY.iter().enumerate() {
        args[i] = c0 + c1 * t;
    }
    let w_lin = |i: usize| ELP_DELAUNAY_POLY[i][0] + ELP_DELAUNAY_POLY[i][1] * t;
    // ELP2000-82B: main problem uses linear Delaunay arguments; perturbations use full W1, W2, W3, T.
    let mut args_main = [0.0f64; 14];
    args_main[8] = w_lin(0) - w_lin(3) + 648_000.0;
    args_main[9] = w_lin(3) - w_lin(4);
    args_main[10] = w_lin(0) - w_lin(1);
    args_main[11] = w_lin(0) - w_lin(2);
    args[8] = w1 - w(3) + 648_000.0; // D
    args[9] = w(3) - w(4); // l'
    args[10] = w1 - w(1); // l
    args[11] = w1 - w(2); // F
    args[12] = w_lin(0) + 5029.0966 * t; // zeta

    let mut out = [w1, 0.0, 0.0];
    for (key, terms) in ELP_TERMS.iter().enumerate() {
        let main_n = [130usize, 90, 70][key];
        let mut acc = 0.0;
        for (idx, term) in terms.iter().enumerate() {
            let a = if idx < main_n { &args_main } else { &args };
            let mut ang = term.phase;
            for (i, &k) in term.mult.iter().enumerate() {
                if k != 0 {
                    ang += k as f64 * a[i];
                }
            }
            let v = ang * ARCSEC2RAD;
            acc +=
                term.amp * if key == 2 { v.cos() } else { v.sin() } * t.powi(term.t_power as i32);
        }
        out[key] += acc;
    }
    let p_arcsec = 5029.0966 * t + 1.1120 * t * t + 0.000077 * t.powi(3) - 0.00002353 * t.powi(4);
    (
        (out[0] + p_arcsec) * ARCSEC2RAD,
        out[1] * ARCSEC2RAD,
        out[2],
    )
}

fn ecliptic_of_date_to_j2000(lon: f64, lat: f64, r: f64, jd_tt: f64) -> DVec3 {
    let eps = obliquity_iau06(jd_tt);
    let (sb, cb) = lat.sin_cos();
    let (sl, cl) = lon.sin_cos();
    let (se, ce) = eps.sin_cos();
    let v = DVec3::new(cb * cl, cb * sl * ce - sb * se, cb * sl * se + sb * ce) * r;
    precession_matrix_iau06(jd_tt).transpose() * v
}

fn magnitude(body: Body, r_au: f64, delta_au: f64, phase_deg: f64) -> f64 {
    let p = phase_deg;
    let base = match body {
        Body::Sun => return -26.74 + 5.0 * delta_au.log10(),
        Body::Moon => return -12.74 + 5.0 * (delta_au * AU_KM / 384_400.0).log10() + 0.026 * p,
        Body::Mercury => -0.42 + 0.0380 * p - 0.000273 * p * p + 0.000002 * p.powi(3),
        Body::Venus => -4.40 + 0.0130 * p + 0.00042 * p * p,
        Body::Mars => -1.52 + 0.0160 * p + 0.000013 * p * p,
        Body::Jupiter => -9.40 + 0.0050 * p,
        Body::Saturn => -8.88 + 0.0440 * p,
        Body::Uranus => -7.19,
        Body::Neptune => -6.87,
    };
    base + 5.0 * (r_au * delta_au).log10()
}

/// Speed of light in AU/day.
const C_AU_PER_DAY: f64 = 173.144632674;

fn earth_xyz_j2000(jd_tt: f64) -> DVec3 {
    let (lon, lat, r) = vsop_heliocentric(0, jd_tt);
    ecliptic_of_date_to_j2000(lon, lat, r, jd_tt)
}

/// Earth's barycentric velocity in AU/day, used for annual aberration.
fn earth_velocity_j2000(jd_tt: f64) -> DVec3 {
    const H: f64 = 0.01;
    (earth_xyz_j2000(jd_tt + H) - earth_xyz_j2000(jd_tt - H)) / (2.0 * H)
}

/// Geometric geocentric vector (AU) at emission epoch `jd_body_tt` and reception
/// epoch `jd_earth_tt`, plus distance, heliocentric radius and phase angle.
fn geometric_body_position(
    body: Body,
    jd_body_tt: f64,
    jd_earth_tt: f64,
) -> (DVec3, f64, f64, f64) {
    match body {
        Body::Sun => {
            // Heliocentric frame: the Sun sits at the origin, so the photon arriving
            // at Earth at jd_earth_tt travels along -Earth(jd_earth_tt).
            let earth = earth_xyz_j2000(jd_earth_tt);
            (-earth, earth.length(), 0.0, 0.0)
        }
        Body::Moon => {
            let (lon, lat, dist_km) = moon_ecliptic_of_date(jd_body_tt);
            let v = ecliptic_of_date_to_j2000(lon, lat, dist_km / AU_KM, jd_body_tt);
            let sun = -earth_xyz_j2000(jd_earth_tt).normalize();
            let elongation = v.normalize().dot(sun).clamp(-1.0, 1.0).acos();
            let phase = (std::f64::consts::PI - elongation) * RAD2DEG;
            (v, dist_km / AU_KM, 1.0, phase)
        }
        _ => {
            let earth = earth_xyz_j2000(jd_earth_tt);
            let er = earth.length();
            let (plon, plat, pr) = vsop_heliocentric(body.vsop_index(), jd_body_tt);
            let planet = ecliptic_of_date_to_j2000(plon, plat, pr, jd_body_tt);
            let geo = planet - earth;
            let delta = geo.length();
            let cos_phase =
                ((pr * pr + delta * delta - er * er) / (2.0 * pr * delta)).clamp(-1.0, 1.0);
            let phase = cos_phase.acos() * RAD2DEG;
            (geo, delta, pr, phase)
        }
    }
}

/// Compute a Solar System body's apparent J2000 direction and photometric properties at UTC.
/// Evaluates the body at emission (`t - Delta/c`) and the observer at reception `t`,
/// then applies annual aberration (~20.5") for the Sun and planets.
pub fn body_position(body: Body, jd_utc: f64) -> BodyPosition {
    let year = year_from_jd(jd_utc);
    let jd_tt = jd_utc + delta_t_seconds(year) / 86_400.0;

    let (_, delta0, _, _) = geometric_body_position(body, jd_tt, jd_tt);
    let jd_light = jd_tt - delta0 / C_AU_PER_DAY;
    let (xyz_j2000, distance_au, r_au, phase_deg) = geometric_body_position(body, jd_light, jd_tt);
    let mut unit = xyz_j2000.normalize();
    // Annual aberration: apparent direction is deflected by +v_earth/c projected
    // perpendicular to the line of sight (~20.5", -20.4898"/R in solar longitude).
    // The Moon shares Earth's heliocentric motion.
    if body != Body::Moon {
        let beta = earth_velocity_j2000(jd_tt) / C_AU_PER_DAY;
        unit = (unit + beta - unit.dot(beta) * unit).normalize();
    }
    let (ra_deg, dec_deg) = crate::coords::xyz_to_radec(unit);
    let illuminated_fraction = (1.0 + (phase_deg * DEG2RAD).cos()) * 0.5;
    let angular_diameter_arcsec =
        (2.0 * (body.radius_km() / (distance_au * AU_KM)).asin() * RAD2DEG * 3600.0).max(0.0);
    BodyPosition {
        body,
        xyz_j2000: unit,
        ra_deg,
        dec_deg,
        distance_au,
        magnitude: magnitude(body, r_au, distance_au, phase_deg),
        angular_diameter_arcsec,
        illuminated_fraction,
        phase_angle_deg: phase_deg,
    }
}

pub fn sun_xyz_j2000(jd_utc: f64) -> DVec3 {
    body_position(Body::Sun, jd_utc).xyz_j2000
}
pub fn moon_xyz_j2000(jd_utc: f64) -> DVec3 {
    body_position(Body::Moon, jd_utc).xyz_j2000
}

/// Sun apparent altitude in degrees.
pub fn sun_altitude_deg(jd_utc: f64, observer: &crate::coords::Observer) -> f64 {
    apparent_altaz(sun_xyz_j2000(jd_utc), jd_utc, observer).1
}

/// Lunar phase information at a UTC instant.
#[derive(Clone, Copy, Debug)]
pub struct LunarPhase {
    pub illuminated_fraction: f64,
    pub age_days: f64,
    pub waxing: bool,
    pub name: &'static str,
}

pub fn lunar_phase(jd_utc: f64) -> LunarPhase {
    let sun = body_position(Body::Sun, jd_utc);
    let moon = body_position(Body::Moon, jd_utc);
    let sep = crate::coords::angular_sep_deg(sun.xyz_j2000, moon.xyz_j2000);
    let waxing = (moon.ra_deg - sun.ra_deg).rem_euclid(360.0) < 180.0;
    let age_days = if waxing {
        sep / 360.0
    } else {
        (360.0 - sep) / 360.0
    } * 29.530_588_853;
    let name = if sep < 8.0 {
        "New Moon"
    } else if sep < 82.0 {
        if waxing {
            "Waxing Crescent"
        } else {
            "Waning Crescent"
        }
    } else if sep < 98.0 {
        if waxing {
            "First Quarter"
        } else {
            "Last Quarter"
        }
    } else if sep < 172.0 {
        if waxing {
            "Waxing Gibbous"
        } else {
            "Waning Gibbous"
        }
    } else {
        "Full Moon"
    };
    LunarPhase {
        illuminated_fraction: moon.illuminated_fraction,
        age_days,
        waxing,
        name,
    }
}

/// Find the UTC Julian Date of an apparent solar altitude crossing near `guess_jd`.
pub fn solar_altitude_crossing(
    guess_jd: f64,
    target_alt_deg: f64,
    observer: &crate::coords::Observer,
) -> Option<f64> {
    let f = |jd| sun_altitude_deg(jd, observer) - target_alt_deg;
    let mut lo = guess_jd - 0.55;
    let mut hi = guess_jd + 0.55;
    let flo = f(lo);
    let fhi = f(hi);
    if flo * fhi > 0.0 {
        // Widen to a full day to catch high-latitude cases.
        lo -= 0.6;
        hi += 0.6;
        if f(lo) * f(hi) > 0.0 {
            return None;
        }
    }
    for _ in 0..48 {
        let mid = (lo + hi) * 0.5;
        if f(lo) * f(mid) <= 0.0 {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    Some((lo + hi) * 0.5)
}

/// Sunrise / sunset / twilight crossing times within [start_jd, start_jd + span_days].
#[derive(Clone, Debug, Default)]
pub struct SolarEvents {
    pub sunrise: Option<f64>,
    pub sunset: Option<f64>,
    pub evening_twilight_12: Option<f64>,
    pub morning_twilight_12: Option<f64>,
    pub evening_twilight_18: Option<f64>,
    pub morning_twilight_18: Option<f64>,
}

pub fn solar_events(
    start_jd: f64,
    span_days: f64,
    observer: &crate::coords::Observer,
) -> SolarEvents {
    let mut ev = SolarEvents::default();
    let steps = (span_days * 24.0).ceil() as usize;
    let dt = span_days / steps.max(1) as f64;
    let mut prev = sun_altitude_deg(start_jd, observer);
    for i in 1..=steps {
        let jd = start_jd + i as f64 * dt;
        let cur = sun_altitude_deg(jd, observer);
        let crossings: [(f64, &mut Option<f64>, &mut Option<f64>); 3] = [
            (-0.833, &mut ev.sunrise, &mut ev.sunset),
            (
                -12.0,
                &mut ev.morning_twilight_12,
                &mut ev.evening_twilight_12,
            ),
            (
                -18.0,
                &mut ev.morning_twilight_18,
                &mut ev.evening_twilight_18,
            ),
        ];
        for (alt, rising, setting) in crossings {
            let (before, after) = (prev - alt, cur - alt);
            if before <= 0.0 && after > 0.0 && rising.is_none() {
                *rising = solar_altitude_crossing(jd - dt * 0.5, alt, observer);
            } else if before > 0.0 && after <= 0.0 && setting.is_none() {
                *setting = solar_altitude_crossing(jd - dt * 0.5, alt, observer);
            }
        }
        prev = cur;
    }
    ev
}

pub fn format_jd_utc(jd: f64) -> DateTime<Utc> {
    crate::coords::datetime_from_jd(jd)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delta_t_matches_recent_iers_observations() {
        // IERS: TAI-UTC=37 s + 32.184 s = 69.184 s in late 2026.
        assert!((delta_t_seconds(2026.99) - 69.18).abs() < 0.5);
        assert!(delta_t_seconds(2019.0).is_finite() && delta_t_seconds(2050.0).is_finite());
    }

    #[test]
    fn light_time_and_aberration_are_applied() {
        // Meeus 25.a: aberration in solar longitude is -20.4898"/R ~ -20.5".
        let jd_tt = 2448908.5;
        let jd_utc = jd_tt - delta_t_seconds(1992.78) / 86_400.0;
        let apparent = body_position(Body::Sun, jd_utc);
        let geometric = -earth_xyz_j2000(jd_tt);
        let (lon_g, _) = crate::coords::equatorial_to_ecliptic(
            crate::coords::precess_j2000_to_date(geometric, jd_tt),
            crate::coords::obliquity_of_date_deg(jd_tt),
        );
        let (lon_a, _) = crate::coords::equatorial_to_ecliptic(
            crate::coords::precess_j2000_to_date(apparent.xyz_j2000 * apparent.distance_au, jd_tt),
            crate::coords::obliquity_of_date_deg(jd_tt),
        );
        let shift_arcsec = (lon_a - lon_g) * 3600.0;
        assert!(
            (-22.0..=-19.0).contains(&shift_arcsec),
            "solar aberration={shift_arcsec}"
        );
        // Planet aberration is of the same order and finite for all bodies.
        for b in Body::ALL {
            let p = body_position(b, jd_utc);
            assert!(p.ra_deg.is_finite() && p.dec_deg.is_finite() && p.distance_au > 0.0);
        }
    }

    #[test]
    fn sun_position_meeus_25a() {
        // Meeus Astronomical Algorithms Example 25.a: 1992 Oct 13 0h TD (JD 2448908.5)
        // apparent geocentric lambda = 199.90895 deg, R = 0.99760775 AU
        let jd_tt = 2448908.5;
        let jd_utc = jd_tt - delta_t_seconds(1992.78) / 86_400.0;
        let sun = body_position(Body::Sun, jd_utc);
        let v = crate::coords::precess_j2000_to_date(sun.xyz_j2000 * sun.distance_au, jd_tt);
        let (lon, lat) =
            crate::coords::equatorial_to_ecliptic(v, crate::coords::obliquity_of_date_deg(jd_tt));
        assert!((lon - 199.90895).abs() < 0.01, "lambda={lon}");
        assert!(lat.abs() < 0.01, "beta={lat}");
        assert!(
            (sun.distance_au - 0.99760775).abs() < 1e-5,
            "R={}",
            sun.distance_au
        );
    }

    #[test]
    fn moon_position_meeus_47a() {
        // Meeus Example 47.a: 1992 Apr 13 0h TD (JD 2448724.5)
        // ELP2000-based lambda = 133.162655 deg, beta = -3.229126 deg, dist = 368409.7 km
        let jd_tt = 2448724.5;
        let jd_utc = jd_tt - delta_t_seconds(1992.28) / 86_400.0;
        let moon = body_position(Body::Moon, jd_utc);
        let v = crate::coords::precess_j2000_to_date(moon.xyz_j2000 * moon.distance_au, jd_tt);
        let (lon, lat) =
            crate::coords::equatorial_to_ecliptic(v, crate::coords::obliquity_of_date_deg(jd_tt));
        assert!((lon - 133.162655).abs() < 0.01, "lambda={lon}");
        assert!((lat + 3.229126).abs() < 0.01, "beta={lat}");
        assert!(
            (moon.distance_au * AU_KM - 368409.7).abs() < 10.0,
            "dist={}",
            moon.distance_au * AU_KM
        );
    }

    #[test]
    fn planets_plausible_distances_and_magnitudes() {
        let jd = crate::coords::julian_date(Utc::now());
        for b in [
            Body::Mercury,
            Body::Venus,
            Body::Mars,
            Body::Jupiter,
            Body::Saturn,
            Body::Uranus,
            Body::Neptune,
        ] {
            let p = body_position(b, jd);
            assert!(
                p.distance_au > 0.2 && p.distance_au < 35.0,
                "{:?} dist={}",
                b,
                p.distance_au
            );
            assert!(
                (0.0..=1.0).contains(&p.illuminated_fraction),
                "{:?} illum={}",
                b,
                p.illuminated_fraction
            );
            assert!(
                p.magnitude > -5.0 && p.magnitude < 10.0,
                "{:?} mag={}",
                b,
                p.magnitude
            );
        }
    }

    #[test]
    fn lunar_phase_new_and_full() {
        // Total solar eclipse new moon 2026-08-12 17:37 UTC; total lunar eclipse full moon 2026-03-03 11:38 UTC.
        let new = crate::coords::julian_date(DateTime::from_timestamp(1786551420, 0).unwrap());
        let full = crate::coords::julian_date(DateTime::from_timestamp(1772533080, 0).unwrap());
        let pn = lunar_phase(new);
        let pf = lunar_phase(full);
        assert!(pn.illuminated_fraction < 0.05, "{:?}", pn);
        assert!(pf.illuminated_fraction > 0.95, "{:?}", pf);
    }

    #[test]
    fn twilight_and_sunrise_order() {
        let obs = crate::coords::Observer {
            latitude_deg: 40.0,
            longitude_deg: -105.0,
            elevation_m: 1600.0,
        };
        let jd = crate::coords::julian_date(DateTime::from_timestamp(1798416000, 0).unwrap());
        let ev = solar_events(jd - 0.5, 2.0, &obs);
        assert!(ev.sunrise.is_some() && ev.sunset.is_some());
        assert!(ev.evening_twilight_18.unwrap() > ev.sunset.unwrap());
        assert!(ev.morning_twilight_18.unwrap() < ev.sunrise.unwrap());
    }
}
