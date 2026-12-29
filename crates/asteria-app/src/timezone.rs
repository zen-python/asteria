//! Timezone selection and UTC/local time display for the observer.
use crate::config::{Location, Prefs};
use chrono::{FixedOffset, Offset, TimeZone, Utc};
use chrono_tz::OffsetName;
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};
use std::str::FromStr;

pub const FOLLOW_LOCATION: &str = "Follow location";
pub const MACHINE: &str = "Machine";
pub const UTC: &str = "UTC";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MachineTz {
    pub abbrev: String,
    pub offset_secs: i32,
}

impl Default for MachineTz {
    fn default() -> Self {
        Self {
            abbrev: "UTC".into(),
            offset_secs: 0,
        }
    }
}

/// Capture the machine's current local timezone abbreviation and UTC offset.
pub fn machine_timezone() -> MachineTz {
    let now = chrono::Local::now();
    MachineTz {
        abbrev: now.format("%Z").to_string(),
        offset_secs: now.offset().local_minus_utc(),
    }
}

/// IANA timezone options offered in the date/time picker.
pub fn timezone_options(locations: &[Location]) -> Vec<String> {
    let mut out = vec![
        FOLLOW_LOCATION.to_string(),
        UTC.to_string(),
        MACHINE.to_string(),
    ];
    for l in locations {
        if l.timezone.contains('/') && !out.contains(&l.timezone) {
            out.push(l.timezone.clone());
        }
    }
    for tz in [
        "America/Santiago",
        "Europe/Berlin",
        "Europe/Amsterdam",
        "Europe/London",
        "America/New_York",
        "America/Los_Angeles",
        "Asia/Tokyo",
        "Australia/Sydney",
    ] {
        if !out.contains(&tz.to_string()) {
            out.push(tz.to_string());
        }
    }
    out
}

/// Resolve the active timezone for display.
fn resolved_tz<'a>(prefs: &'a Prefs, locations: &'a [Location]) -> (String, i32, Option<Tz>) {
    let choice = prefs.timezone.as_str();
    if choice == UTC {
        return ("UTC".into(), 0, None);
    }
    if choice == MACHINE {
        return (
            prefs.machine_tz.abbrev.clone(),
            prefs.machine_tz.offset_secs,
            None,
        );
    }
    let iana = if choice == FOLLOW_LOCATION {
        locations
            .iter()
            .find(|l| l.name == prefs.location_name)
            .map(|l| l.timezone.as_str())
            .unwrap_or("UTC")
    } else {
        choice
    };
    if let Ok(tz) = Tz::from_str(iana) {
        return (iana.to_string(), 0, Some(tz));
    }
    (
        prefs.machine_tz.abbrev.clone(),
        prefs.machine_tz.offset_secs,
        None,
    )
}

/// Abbreviation for a well-known timezone when chrono-tz omits the offset's name.
fn tz_abbrev(tz: Tz, offset_secs: i32, iana: &str) -> String {
    use chrono_tz::America::Santiago;
    if tz == Santiago {
        return if offset_secs == -3 * 3600 {
            "CLST"
        } else {
            "CLT"
        }
        .into();
    }
    iana.into()
}

/// Format `YYYY-MM-DD HH:MM:SS UTC (YYYY-MM-DD HH:MM:SS <TZ>)`.
pub fn format_utc_and_local(jd: f64, prefs: &Prefs, locations: &[Location]) -> String {
    let utc = Utc
        .timestamp_millis_opt(((jd - 2_440_587.5) * 86_400_000.0).round() as i64)
        .single()
        .unwrap_or_else(Utc::now);
    let (iana, offset_secs, tz) = resolved_tz(prefs, locations);
    let abbrev: String;
    let local = if let Some(tz) = tz {
        let l = utc.with_timezone(&tz);
        abbrev = l
            .offset()
            .abbreviation()
            .map(|s| s.to_string())
            .unwrap_or_else(|| tz_abbrev(tz, l.offset().fix().local_minus_utc(), &iana));
        l.format("%Y-%m-%d %H:%M:%S").to_string()
    } else {
        let off = FixedOffset::east_opt(offset_secs)
            .unwrap_or_else(|| FixedOffset::east_opt(0).expect("zero offset is valid"));
        let l = utc.with_timezone(&off);
        abbrev = prefs.machine_tz.abbrev.clone();
        l.format("%Y-%m-%d %H:%M:%S").to_string()
    };
    format!(
        "{} UTC ({} {})",
        utc.format("%Y-%m-%d %H:%M:%S"),
        local,
        abbrev
    )
}

/// Short local time `HH:MM <TZ>` for rise/transit/set lines.
pub fn format_local_short(jd: f64, prefs: &Prefs, locations: &[Location]) -> String {
    let utc = Utc
        .timestamp_millis_opt(((jd - 2_440_587.5) * 86_400_000.0).round() as i64)
        .single()
        .unwrap_or_else(Utc::now);
    let (iana, offset_secs, tz) = resolved_tz(prefs, locations);
    if let Some(tz) = tz {
        let l = utc.with_timezone(&tz);
        format!(
            "{} {}",
            l.format("%H:%M"),
            l.offset()
                .abbreviation()
                .map(|s| s.to_string())
                .unwrap_or_else(|| tz_abbrev(tz, l.offset().fix().local_minus_utc(), &iana))
        )
    } else {
        let off = FixedOffset::east_opt(offset_secs)
            .unwrap_or_else(|| FixedOffset::east_opt(0).expect("zero offset is valid"));
        let l = utc.with_timezone(&off);
        format!("{} {}", l.format("%H:%M"), prefs.machine_tz.abbrev)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{default_locations, Prefs};

    #[test]
    fn la_serena_summer_is_clst_and_winter_is_clt() {
        let prefs = Prefs {
            timezone: FOLLOW_LOCATION.into(),
            ..Default::default()
        };
        let sites = default_locations();
        // 2026-12-28 23:38:28 UTC -> 20:38:28 CLST (UTC-3)
        let jd = asteria_core::coords::julian_date(
            chrono::DateTime::parse_from_rfc3339("2026-12-28T23:38:28Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        let s = format_utc_and_local(jd, &prefs, &sites);
        assert_eq!(s, "2026-12-28 23:38:28 UTC (2026-12-28 20:38:28 CLST)");
        // 2026-07-15 16:45 UTC -> 12:45 CLT (UTC-4)
        let jd2 = asteria_core::coords::julian_date(
            chrono::DateTime::parse_from_rfc3339("2026-07-15T16:45:00Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        assert_eq!(
            format_utc_and_local(jd2, &prefs, &sites),
            "2026-07-15 16:45:00 UTC (2026-07-15 12:45:00 CLT)"
        );
    }

    #[test]
    fn machine_and_utc_modes() {
        let mut prefs = Prefs::default();
        let sites = default_locations();
        let jd = asteria_core::coords::julian_date(
            chrono::DateTime::parse_from_rfc3339("2026-12-28T23:38:28Z")
                .unwrap()
                .with_timezone(&Utc),
        );
        prefs.timezone = UTC.into();
        assert_eq!(
            format_utc_and_local(jd, &prefs, &sites),
            "2026-12-28 23:38:28 UTC (2026-12-28 23:38:28 UTC)"
        );
        prefs.timezone = MACHINE.into();
        prefs.machine_tz = MachineTz {
            abbrev: "CLST".into(),
            offset_secs: -3 * 3600,
        };
        assert_eq!(
            format_utc_and_local(jd, &prefs, &sites),
            "2026-12-28 23:38:28 UTC (2026-12-28 20:38:28 CLST)"
        );
    }

    #[test]
    fn timezone_options_include_location_zones() {
        let opts = timezone_options(&crate::config::default_locations());
        assert!(opts.contains(&"America/Santiago".to_string()));
        assert!(opts.contains(&"Europe/Berlin".to_string()));
        assert!(opts.contains(&FOLLOW_LOCATION.to_string()));
        assert!(opts.contains(&MACHINE.to_string()));
    }
}
