//! Custom horizon, rise/transit/set, twilight windows and "Tonight's Best" scoring.
use crate::catalog::{surface_brightness, CatalogSet};
use crate::coords::{apparent_altaz, Observer, DEG2RAD};
use crate::ephemeris::{body_position, solar_events, Body, SolarEvents};
use crate::schema::{DsoRecord, META_FLAG_CALDWELL, META_FLAG_MESSIER, META_FLAG_RASC};
use chrono::{DateTime, Utc};
use glam::DVec3;

#[derive(Clone, Debug, Default)]
pub struct HorizonProfile {
    /// Azimuth/altitude pairs in degrees, sorted by azimuth.
    pub points: Vec<(f64, f64)>,
}

impl HorizonProfile {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut pts = Vec::new();
        for (i, line) in text.lines().enumerate() {
            let s = line.trim();
            if s.is_empty() || s.starts_with('#') {
                continue;
            }
            let mut it = s.split_whitespace();
            let az: f64 = it
                .next()
                .ok_or_else(|| format!("line {}: missing azimuth", i + 1))?
                .parse()
                .map_err(|_| format!("line {}: bad azimuth", i + 1))?;
            let alt: f64 = it
                .next()
                .ok_or_else(|| format!("line {}: missing altitude", i + 1))?
                .parse()
                .map_err(|_| format!("line {}: bad altitude", i + 1))?;
            if !(0.0..=360.0).contains(&az) || !(-90.0..=90.0).contains(&alt) {
                return Err(format!("line {}: azimuth/altitude out of range", i + 1));
            }
            pts.push((az.rem_euclid(360.0), alt));
        }
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(Self { points: pts })
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Interpolated horizon altitude (degrees) at azimuth, wrapping at 360°.
    pub fn altitude_at(&self, az_deg: f64) -> f64 {
        let pts = &self.points;
        if pts.is_empty() {
            return 0.0;
        }
        if pts.len() == 1 {
            return pts[0].1;
        }
        let az = az_deg.rem_euclid(360.0);
        let n = pts.len();
        let (a0, h0, a1, h1, x) = if az >= pts[n - 1].0 {
            (pts[n - 1].0, pts[n - 1].1, pts[0].0 + 360.0, pts[0].1, az)
        } else {
            let idx = pts.partition_point(|p| p.0 <= az);
            if idx == 0 {
                (
                    pts[n - 1].0 - 360.0,
                    pts[n - 1].1,
                    pts[0].0,
                    pts[0].1,
                    az - 360.0,
                )
            } else {
                (pts[idx - 1].0, pts[idx - 1].1, pts[idx].0, pts[idx].1, az)
            }
        };
        if (a1 - a0).abs() < 1e-9 {
            h0
        } else {
            h0 + (h1 - h0) * ((x - a0) / (a1 - a0))
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct RiseTransitSet {
    pub rise: Option<f64>,
    pub transit: Option<f64>,
    pub set: Option<f64>,
    pub max_alt_deg: f64,
    pub circumpolar: bool,
    pub never_rises: bool,
}

/// Rise, transit and set Julian Dates within the 24 hours following `start_jd`.
/// `position_at` supplies the J2000 direction at each trial instant, so moving
/// Solar System bodies are evaluated at their actual position. `alt_offset_deg`
/// shifts the horizon threshold (e.g. -0.833° for the Sun/Moon upper limb).
pub fn rise_transit_set_with<F>(
    position_at: F,
    start_jd: f64,
    obs: &Observer,
    horizon: &HorizonProfile,
    alt_offset_deg: f64,
) -> RiseTransitSet
where
    F: Fn(f64) -> DVec3,
{
    let mut out = RiseTransitSet::default();
    let steps = 144; // 10-minute samples
    let dt = 1.0 / steps as f64;
    let altaz = |t: f64| apparent_altaz(position_at(t), t, obs);
    let margin = |t: f64| {
        let (az, alt) = altaz(t);
        alt - horizon.altitude_at(az) - alt_offset_deg
    };
    let mut prev_alt = f64::NAN;
    let mut prev_above = false;
    let mut max_alt = -90.0;
    let mut max_jd = start_jd;
    let mut above_samples = 0usize;

    for i in 0..=steps {
        let jd = start_jd + i as f64 * dt;
        let (_, alt) = altaz(jd);
        let above = margin(jd) >= 0.0;
        if above {
            above_samples += 1;
        }
        if alt > max_alt {
            max_alt = alt;
            max_jd = jd;
        }
        if i > 0 && prev_alt.is_finite() {
            if !prev_above && above && out.rise.is_none() {
                let (mut lo, mut hi) = (jd - dt, jd);
                for _ in 0..24 {
                    let mid = (lo + hi) * 0.5;
                    if margin(mid) <= 0.0 {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                out.rise = Some((lo + hi) * 0.5);
            } else if prev_above && !above && out.set.is_none() {
                let (mut lo, mut hi) = (jd - dt, jd);
                for _ in 0..24 {
                    let mid = (lo + hi) * 0.5;
                    if margin(mid) > 0.0 {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                out.set = Some((lo + hi) * 0.5);
            }
        }
        prev_alt = alt;
        prev_above = above;
    }
    out.max_alt_deg = max_alt;
    out.transit = Some(max_jd);
    out.circumpolar = above_samples == steps + 1;
    out.never_rises = above_samples == 0;
    out
}

/// Rise, transit and set Julian Dates for a fixed J2000 direction.
pub fn rise_transit_set(
    xyz_j2000: DVec3,
    start_jd: f64,
    obs: &Observer,
    horizon: &HorizonProfile,
) -> RiseTransitSet {
    rise_transit_set_with(|_| xyz_j2000, start_jd, obs, horizon, 0.0)
}

/// Limiting magnitude from aperture (mm); D = 7 mm is naked eye.
pub fn magnitude_limit(aperture_mm: f64, naked_eye_limit: f64) -> f64 {
    if aperture_mm <= 7.0 {
        naked_eye_limit
    } else {
        naked_eye_limit + 5.0 * (aperture_mm / 7.0).log10()
    }
}

/// Night window from evening twilight to following morning twilight.
#[derive(Clone, Debug)]
pub struct NightWindow {
    pub start_jd: f64,
    pub end_jd: f64,
    pub used_nautical_twilight: bool,
}

pub fn tonight_window(start_of_evening_jd: f64, obs: &Observer) -> Option<NightWindow> {
    let ev: SolarEvents = solar_events(start_of_evening_jd - 0.25, 2.0, obs);
    if let (Some(e), Some(m)) = (ev.evening_twilight_18, ev.morning_twilight_18) {
        if m > e {
            return Some(NightWindow {
                start_jd: e,
                end_jd: m,
                used_nautical_twilight: false,
            });
        }
    }
    if let (Some(e), Some(m)) = (ev.evening_twilight_12, ev.morning_twilight_12) {
        if m > e {
            return Some(NightWindow {
                start_jd: e,
                end_jd: m,
                used_nautical_twilight: true,
            });
        }
    }
    None
}

#[derive(Clone, Debug)]
pub struct BestObject {
    pub name: String,
    pub designation: String,
    pub record: DsoRecord,
    pub score: f64,
    pub f_alt: f64,
    pub f_sb: f64,
    pub f_moon: f64,
    pub f_pop: f64,
    pub max_alt_deg: f64,
    pub surface_brightness: f64,
    pub rise: Option<DateTime<Utc>>,
    pub set: Option<DateTime<Utc>>,
}

/// Score a DSO against the observing window per SPEC §6.5.
pub fn score_dso(
    record: &DsoRecord,
    name: &str,
    desig: &str,
    flags: u16,
    window: &NightWindow,
    obs: &Observer,
    mag_lim: f64,
    horizon: &HorizonProfile,
) -> Option<BestObject> {
    let mag = record.v_mag_milli as f64 / 1000.0;
    if record.v_mag_milli == crate::schema::UNKNOWN_MAG
        || record.major_arcsec == 0
        || record.minor_arcsec == 0
    {
        return None;
    }
    if mag > mag_lim {
        return None;
    }
    let sb = surface_brightness(mag, record.major_arcsec as f64, record.minor_arcsec as f64);
    let v = DVec3::from_array(record.xyz.map(|x| x as f64)).normalize();

    // Sample every 15 minutes; require >= 60 consecutive minutes above max(20°, horizon).
    let dt = 15.0 / 1440.0;
    let n = ((window.end_jd - window.start_jd) / dt).ceil() as usize;
    let mut streak = 0usize;
    let mut best_alt = -90.0;
    let mut best_jd = window.start_jd;
    let mut gate_passed = false;
    for i in 0..=n {
        let jd = (window.start_jd + i as f64 * dt).min(window.end_jd);
        let (az, alt) = apparent_altaz(v, jd, obs);
        let ok = alt >= 20.0 && alt >= horizon.altitude_at(az);
        if ok {
            streak += 1;
            if streak >= 4 {
                gate_passed = true;
            } // 4 * 15 min = 60 min
            if alt > best_alt {
                best_alt = alt;
                best_jd = jd;
            }
        } else {
            streak = 0;
        }
        if jd >= window.end_jd {
            break;
        }
    }
    if !gate_passed {
        return None;
    }

    let (moon_az, moon_alt) =
        apparent_altaz(body_position(Body::Moon, best_jd).xyz_j2000, best_jd, obs);
    let f_moon = if moon_alt <= horizon.altitude_at(moon_az) {
        1.0
    } else {
        let moon = body_position(Body::Moon, best_jd);
        let theta = crate::coords::angular_sep_deg(v, moon.xyz_j2000);
        1.0 - moon.illuminated_fraction * (-theta / 30.0).exp()
    };
    let f_alt = (best_alt * DEG2RAD).sin().clamp(0.0, 1.0);
    let f_sb = ((24.0 - sb) / 8.0).clamp(0.0, 1.0);
    let f_pop = if flags & META_FLAG_MESSIER != 0 {
        1.0
    } else if flags & (META_FLAG_CALDWELL | META_FLAG_RASC) != 0 {
        0.5
    } else {
        0.0
    };
    let score = 35.0 * f_alt + 30.0 * f_sb + 20.0 * f_moon + 15.0 * f_pop;
    let rts = rise_transit_set(v, window.start_jd - 0.5, obs, horizon);
    Some(BestObject {
        name: name.to_string(),
        designation: desig.to_string(),
        record: *record,
        score,
        f_alt,
        f_sb,
        f_moon,
        f_pop,
        max_alt_deg: best_alt,
        surface_brightness: sb,
        rise: rts.rise.map(crate::coords::datetime_from_jd),
        set: rts.set.map(crate::coords::datetime_from_jd),
    })
}

pub fn tonights_best(
    catalog: &CatalogSet,
    start_of_evening_jd: f64,
    obs: &Observer,
    aperture_mm: f64,
    naked_eye_limit: f64,
    horizon: &HorizonProfile,
    limit: usize,
) -> (Option<NightWindow>, Vec<BestObject>) {
    let Some(window) = tonight_window(start_of_evening_jd, obs) else {
        return (None, Vec::new());
    };
    let mag_lim = magnitude_limit(aperture_mm, naked_eye_limit);
    let mut out = Vec::new();
    for r in catalog.dsos.records() {
        let m = catalog.meta.get(r.meta_offset);
        let flags = m.as_ref().map(|x| x.flags).unwrap_or(0);
        let name = m.as_ref().map(|x| x.name.clone()).filter(|s| !s.is_empty());
        let desig = m.as_ref().map(|x| x.desig.clone()).unwrap_or_default();
        let label = name.as_deref().unwrap_or(&desig);
        if let Some(b) = score_dso(r, label, &desig, flags, &window, obs, mag_lim, horizon) {
            out.push(b);
        }
    }
    out.sort_by(|a, b| b.score.total_cmp(&a.score));
    out.truncate(limit);
    (Some(window), out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn horizon_interpolation_wraps() {
        let h = HorizonProfile::parse("0 5\n45 12\n180 0\n").unwrap();
        assert_eq!(h.points.len(), 3);
        assert!((h.altitude_at(22.5) - 8.5).abs() < 1e-6);
        // 357.5 lies between 180 (0 deg) and 360==0 (5 deg), so 0 + 5*(177.5/180)
        assert!((h.altitude_at(357.5) - 4.930555556).abs() < 1e-5);
        assert!((h.altitude_at(45.0) - 12.0).abs() < 1e-6);
        assert!(HorizonProfile::parse("400 5\n").is_err());
    }

    #[test]
    fn moving_body_rise_set_uses_position_at_and_limb_threshold() {
        use crate::ephemeris::{body_position, Body};
        use chrono::{DateTime, Utc};
        let jd = crate::coords::julian_date(
            DateTime::parse_from_rfc3339("2026-12-28T20:43:02Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        let obs = Observer {
            latitude_deg: -29.9094,
            longitude_deg: -71.2519,
            elevation_m: 28.0,
        };
        let horizon = HorizonProfile::default();
        // Sun: moving body + -0.833° upper-limb depression matches solar_events.
        let rts_sun = rise_transit_set_with(
            |t| body_position(Body::Sun, t).xyz_j2000,
            jd - 0.5,
            &obs,
            &horizon,
            -0.833,
        );
        let ev = solar_events(jd - 0.5, 1.5, &obs);
        if let (Some(a), Some(b)) = (rts_sun.set, ev.sunset) {
            assert!((a - b).abs() * 1440.0 < 2.0, "sunset mismatch: {a} vs {b}");
        }
        // Moon moves ~13°/day: dynamic rise/set must differ from a static J2000 vector.
        let moon_jd = body_position(Body::Moon, jd - 0.5);
        let static_rts = rise_transit_set(moon_jd.xyz_j2000, jd - 0.5, &obs, &horizon);
        let dynamic_rts = rise_transit_set_with(
            |t| body_position(Body::Moon, t).xyz_j2000,
            jd - 0.5,
            &obs,
            &horizon,
            -0.833,
        );
        let diff_min = match (static_rts.rise, dynamic_rts.rise) {
            (Some(a), Some(b)) => (a - b).abs() * 1440.0,
            _ => 0.0,
        };
        assert!(
            diff_min > 10.0 || static_rts.rise.is_none(),
            "moon rise diff={diff_min} min"
        );
    }

    #[test]
    fn magnitude_limit_formula() {
        assert!((magnitude_limit(7.0, 6.0) - 6.0).abs() < 1e-9);
        assert!((magnitude_limit(70.0, 6.0) - 11.0).abs() < 1e-9); // 5*log10(10)=5
    }

    #[test]
    fn rise_transit_set_for_sun() {
        let obs = Observer {
            latitude_deg: 40.0,
            longitude_deg: -105.0,
            elevation_m: 1600.0,
        };
        let jd = crate::coords::julian_date(DateTime::from_timestamp(1798416000, 0).unwrap());
        let sun = body_position(Body::Sun, jd - 0.5);
        let rts = rise_transit_set(sun.xyz_j2000, jd - 0.5, &obs, &HorizonProfile::default());
        assert!(rts.rise.is_some() && rts.set.is_some() && rts.transit.is_some());
        assert!(rts.max_alt_deg > 20.0);
    }

    #[test]
    fn tonight_window_dark_at_midlatitudes() {
        let obs = Observer {
            latitude_deg: 40.0,
            longitude_deg: -105.0,
            elevation_m: 1600.0,
        };
        let jd = crate::coords::julian_date(DateTime::from_timestamp(1798416000, 0).unwrap());
        let w = tonight_window(jd - 0.25, &obs);
        assert!(w.is_some());
        let w = w.unwrap();
        assert!(w.end_jd - w.start_jd > 0.25 && w.end_jd - w.start_jd < 0.6);
    }
}
