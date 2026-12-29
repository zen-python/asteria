//! User configuration files in dirs::config_dir()/asteria/ (SPEC §1, §6.3, §6.6).
use crate::timezone::MachineTz;
use asteria_core::observing::HorizonProfile;
use asteria_render::chart::Marker;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Location {
    pub name: String,
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub elevation_m: f64,
    #[serde(default)]
    pub timezone: String,
}

impl Location {}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Telescope {
    pub name: String,
    pub aperture_mm: f64,
    pub focal_length_mm: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Eyepiece {
    pub name: String,
    pub focal_length_mm: f64,
    pub apparent_fov_deg: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Optics {
    #[serde(default)]
    pub telescopes: Vec<Telescope>,
    #[serde(default)]
    pub eyepieces: Vec<Eyepiece>,
    #[serde(default = "default_finder")]
    pub finder_fov_deg: f64,
    #[serde(default = "default_telrad_fov")]
    pub telrad_fov_deg: f64,
}
fn default_finder() -> f64 {
    2.0
}
fn default_telrad_fov() -> f64 {
    4.0
}

impl Optics {
    pub fn eyepiece_true_fov(&self, telescope: &Telescope, eyepiece: &Eyepiece) -> f64 {
        if telescope.focal_length_mm <= 0.0 {
            return 1.0;
        }
        eyepiece.apparent_fov_deg * eyepiece.focal_length_mm / telescope.focal_length_mm
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Note {
    pub id: uuid::Uuid,
    pub target_id: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub eyepiece: String,
    #[serde(default)]
    pub seeing_rating: u8,
    #[serde(default)]
    pub observed_utc: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct Annotations {
    #[serde(default)]
    pub marker: Vec<Marker>,
    #[serde(default)]
    pub note: Vec<Note>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Prefs {
    pub location_name: String,
    pub latitude_deg: f64,
    pub longitude_deg: f64,
    pub elevation_m: f64,
    pub jd_utc: f64,
    pub time_rate: f64,
    pub star_mag_limit: f64,
    pub dso_mag_limit: f64,
    pub theme: String,
    #[serde(default)]
    pub view: asteria_core::ViewState,
    pub step_amount: f64,
    pub step_unit: String,
    pub naked_eye_limit: f64,
    pub aperture_mm: f64,
    #[serde(default = "default_timezone")]
    pub timezone: String,
    #[serde(default)]
    pub machine_tz: MachineTz,
}

fn default_timezone() -> String {
    crate::timezone::FOLLOW_LOCATION.into()
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            location_name: "La Serena, CL".into(),
            latitude_deg: -29.9094,
            longitude_deg: -71.2519,
            elevation_m: 28.0,
            jd_utc: asteria_core::coords::julian_date(chrono::Utc::now()),
            time_rate: 0.0,
            star_mag_limit: 6.5,
            dso_mag_limit: 9.0,
            theme: "Screen".into(),
            view: asteria_core::ViewState::default(),
            step_amount: 1.0,
            step_unit: "hour".into(),
            naked_eye_limit: 6.0,
            aperture_mm: 100.0,
            timezone: default_timezone(),
            machine_tz: MachineTz::default(),
        }
    }
}

#[derive(Clone)]
pub struct ConfigDir {
    pub root: PathBuf,
}

impl ConfigDir {
    pub fn resolve() -> Self {
        let root = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("asteria");
        let _ = std::fs::create_dir_all(&root);
        Self { root }
    }
    pub fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    pub fn load_prefs(&self) -> Prefs {
        let path = self.path("prefs.toml");
        let mut p = match read_toml(&path) {
            Ok(p) => p,
            Err(error) => {
                if path.exists() {
                    match backup_bad_file(&path) {
                        Ok(backup) => eprintln!(
                            "Could not read preferences ({}); backed them up to {} and using defaults",
                            error,
                            backup.display()
                        ),
                        Err(backup_error) => eprintln!(
                            "Could not read preferences ({error}); backup failed: {backup_error}"
                        ),
                    }
                }
                Prefs::default()
            }
        };
        // Migrate legacy view fields from pre-compass prefs.toml.
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(v) = text.parse::<toml::Value>() {
                let ra = v.get("center_ra_deg").and_then(|x| x.as_float());
                let dec = v.get("center_dec_deg").and_then(|x| x.as_float());
                if let (Some(ra), Some(dec)) = (ra, dec) {
                    p.view.frame = asteria_core::ViewFrame::Equatorial {
                        ra_deg: ra,
                        dec_deg: dec,
                    };
                }
                if let Some(fov) = v.get("fov_deg").and_then(|x| x.as_float()) {
                    p.view.fov_deg = fov;
                }
            }
        }
        // Sync the selected site's coordinates from the canonical list, repairing
        // stale prefs (e.g. La Serena saved as 0/0/0, or a removed default site).
        let sites = self.load_locations();
        let canonical = default_locations();
        if p.location_name == "Berlin, Germany" {
            p.location_name = "Berlin, DE".into();
        }
        let removed = p.location_name == "Boulder, CO" || p.location_name == "Santiago, CL";
        if removed || p.latitude_deg == 0.0 && p.longitude_deg == 0.0 && p.elevation_m == 0.0 {
            let ls = &canonical[0];
            p.location_name = ls.name.clone();
            p.latitude_deg = ls.latitude_deg;
            p.longitude_deg = ls.longitude_deg;
            p.elevation_m = ls.elevation_m;
            self.save_prefs(&p);
        } else if let Some(site) = sites.iter().find(|s| s.name == p.location_name) {
            if (site.latitude_deg - p.latitude_deg).abs() > 1e-6
                || (site.longitude_deg - p.longitude_deg).abs() > 1e-6
                || (site.elevation_m - p.elevation_m).abs() > 1e-6
            {
                p.latitude_deg = site.latitude_deg;
                p.longitude_deg = site.longitude_deg;
                p.elevation_m = site.elevation_m;
                self.save_prefs(&p);
            }
        }
        p
    }
    pub fn save_prefs(&self, p: &Prefs) {
        write_toml(&self.path("prefs.toml"), p);
    }
    pub fn load_locations(&self) -> Vec<Location> {
        let path = self.path("locations.toml");
        let persisted = read_toml::<LocationsFile>(&path)
            .map(|f| f.locations)
            .unwrap_or_default();
        let merged = merge_locations(persisted);
        self.save_locations(&merged);
        merged
    }
    pub fn save_locations(&self, locations: &[Location]) {
        write_toml(
            &self.path("locations.toml"),
            &LocationsFile {
                locations: locations.to_vec(),
            },
        );
    }
    pub fn load_optics(&self) -> Optics {
        read_toml(&self.path("optics.toml")).unwrap_or_else(|_| default_optics())
    }
    pub fn save_optics(&self, o: &Optics) {
        write_toml(&self.path("optics.toml"), o);
    }
    pub fn load_horizon(&self) -> HorizonProfile {
        std::fs::read_to_string(self.path("horizon.txt"))
            .ok()
            .and_then(|s| HorizonProfile::parse(&s).ok())
            .unwrap_or_default()
    }
    pub fn save_horizon(&self, h: &HorizonProfile) {
        let text = h
            .points
            .iter()
            .map(|(az, alt)| format!("{az:.1} {alt:.1}"))
            .collect::<Vec<_>>()
            .join("\n");
        let _ = std::fs::write(self.path("horizon.txt"), text);
    }
    pub fn load_annotations(&self) -> Annotations {
        read_toml(&self.path("annotations.toml")).unwrap_or_default()
    }
    pub fn save_annotations(&self, a: &Annotations) {
        write_toml(&self.path("annotations.toml"), a);
    }
}

#[derive(Serialize, Deserialize)]
struct LocationsFile {
    locations: Vec<Location>,
}

fn read_toml<T: serde::de::DeserializeOwned>(p: &Path) -> Result<T, String> {
    let s = std::fs::read_to_string(p).map_err(|e| e.to_string())?;
    toml::from_str(&s).map_err(|e| e.to_string())
}
fn write_toml<T: Serialize>(p: &Path, v: &T) {
    match toml::to_string_pretty(v)
        .map_err(|e| e.to_string())
        .and_then(|s| write_atomic(p, s.as_bytes()))
    {
        Ok(()) => {}
        Err(error) => eprintln!("Could not save {}: {error}", p.display()),
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "missing parent directory".to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| format!("create directory: {e}"))?;
    let temp = path.with_extension(format!(
        "{}.tmp",
        path.extension().and_then(|e| e.to_str()).unwrap_or("toml")
    ));
    std::fs::write(&temp, bytes).map_err(|e| format!("write temporary file: {e}"))?;
    if std::fs::rename(&temp, path).is_err() {
        #[cfg(windows)]
        {
            std::fs::remove_file(path).map_err(|e| format!("replace target: {e}"))?;
            std::fs::rename(&temp, path).map_err(|e| format!("replace target: {e}"))?;
        }
        #[cfg(not(windows))]
        return Err("replace target failed".to_string());
    }
    Ok(())
}

fn backup_bad_file(path: &Path) -> Result<PathBuf, String> {
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let backup = path.with_extension(format!(
        "{}.bad-{timestamp}",
        path.extension().and_then(|e| e.to_str()).unwrap_or("toml")
    ));
    std::fs::copy(path, &backup)
        .map(|_| backup)
        .map_err(|e| e.to_string())
}

/// Canonical built-in sites; La Serena is the default.
pub fn default_locations() -> Vec<Location> {
    vec![
        Location {
            name: "La Serena, CL".into(),
            latitude_deg: -29.9094,
            longitude_deg: -71.2519,
            elevation_m: 28.0,
            timezone: "America/Santiago".into(),
        },
        Location {
            name: "Mauna Kea, HI".into(),
            latitude_deg: 19.8207,
            longitude_deg: -155.4681,
            elevation_m: 4207.0,
            timezone: "Pacific/Honolulu".into(),
        },
        Location {
            name: "Flagstaff, AZ".into(),
            latitude_deg: 35.1983,
            longitude_deg: -111.6513,
            elevation_m: 2106.0,
            timezone: "America/Phoenix".into(),
        },
        Location {
            name: "London, UK".into(),
            latitude_deg: 51.5074,
            longitude_deg: -0.1278,
            elevation_m: 11.0,
            timezone: "Europe/London".into(),
        },
        Location {
            name: "Sydney, AU".into(),
            latitude_deg: -33.8688,
            longitude_deg: 151.2093,
            elevation_m: 58.0,
            timezone: "Australia/Sydney".into(),
        },
        Location {
            name: "Tokyo, JP".into(),
            latitude_deg: 35.6762,
            longitude_deg: 139.6503,
            elevation_m: 40.0,
            timezone: "Asia/Tokyo".into(),
        },
        Location {
            name: "Reykjavik, IS".into(),
            latitude_deg: 64.1466,
            longitude_deg: -21.9426,
            elevation_m: 15.0,
            timezone: "Atlantic/Reykjavik".into(),
        },
        Location {
            name: "Amsterdam, NL".into(),
            latitude_deg: 52.3676,
            longitude_deg: 4.9041,
            elevation_m: 2.0,
            timezone: "Europe/Amsterdam".into(),
        },
        Location {
            name: "Berlin, DE".into(),
            latitude_deg: 52.5200,
            longitude_deg: 13.4050,
            elevation_m: 34.0,
            timezone: "Europe/Berlin".into(),
        },
    ]
}

/// Reconcile a persisted location list with the canonical defaults: drop removed
/// sites, repair blank 0/0/0 entries of canonical sites, and add missing defaults.
pub fn merge_locations(persisted: Vec<Location>) -> Vec<Location> {
    let defaults = default_locations();
    let persisted: Vec<Location> = persisted
        .into_iter()
        .map(|mut l| {
            if l.name == "Berlin, Germany" {
                l.name = "Berlin, DE".into();
            }
            l
        })
        .collect();
    let mut out = Vec::new();
    let used: Vec<String> = persisted.iter().map(|l| l.name.clone()).collect();
    for d in defaults {
        let loc = match persisted.iter().find(|l| l.name == d.name) {
            Some(l) if l.latitude_deg == 0.0 && l.longitude_deg == 0.0 && l.elevation_m == 0.0 => {
                d.clone()
            }
            Some(l) => l.clone(),
            None => d.clone(),
        };
        out.push(loc);
    }
    for l in persisted {
        if l.name != "Boulder, CO"
            && l.name != "Santiago, CL"
            && !used.contains(&l.name)
            && !out.iter().any(|x| x.name == l.name)
        {
            out.push(l);
        }
    }
    out
}

fn default_optics() -> Optics {
    Optics {
        telescopes: vec![
            Telescope {
                name: "125mm refractor".into(),
                aperture_mm: 125.0,
                focal_length_mm: 925.0,
            },
            Telescope {
                name: "250mm Dobsonian".into(),
                aperture_mm: 250.0,
                focal_length_mm: 1200.0,
            },
        ],
        eyepieces: vec![
            Eyepiece {
                name: "24mm Panoptic".into(),
                focal_length_mm: 24.0,
                apparent_fov_deg: 68.0,
            },
            Eyepiece {
                name: "9mm DeLite".into(),
                focal_length_mm: 9.0,
                apparent_fov_deg: 62.0,
            },
        ],
        finder_fov_deg: 2.0,
        telrad_fov_deg: 4.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_sites_match_request() {
        let sites = default_locations();
        assert_eq!(sites[0].name, "La Serena, CL");
        assert!((sites[0].latitude_deg + 29.9094).abs() < 1e-4);
        assert!((sites[0].longitude_deg + 71.2519).abs() < 1e-4);
        assert!(sites.iter().any(|s| s.name == "Amsterdam, NL"));
        assert!(sites.iter().any(|s| s.name == "Berlin, DE"));
        assert!(!sites
            .iter()
            .any(|s| s.name == "Boulder, CO" || s.name == "Santiago, CL"));
    }

    #[test]
    fn merge_removes_old_and_repairs_blank_la_serena() {
        let old = vec![
            Location {
                name: "Boulder, CO".into(),
                latitude_deg: 40.015,
                longitude_deg: -105.2705,
                elevation_m: 1655.0,
                timezone: "MST".into(),
            },
            Location {
                name: "Santiago, CL".into(),
                latitude_deg: -33.4489,
                longitude_deg: -70.6693,
                elevation_m: 570.0,
                timezone: "CLT".into(),
            },
            Location {
                name: "La Serena, CL".into(),
                latitude_deg: 0.0,
                longitude_deg: 0.0,
                elevation_m: 0.0,
                timezone: String::new(),
            },
        ];
        let merged = merge_locations(old);
        assert!(!merged
            .iter()
            .any(|s| s.name == "Boulder, CO" || s.name == "Santiago, CL"));
        let ls = merged.iter().find(|s| s.name == "La Serena, CL").unwrap();
        assert!((ls.latitude_deg + 29.9094).abs() < 1e-4);
        assert!((ls.longitude_deg + 71.2519).abs() < 1e-4);
        assert_eq!(merged[0].name, "La Serena, CL");
        assert!(merged.iter().any(|s| s.name == "Amsterdam, NL"));
        assert!(merged.iter().any(|s| s.name == "Berlin, DE"));
    }

    #[test]
    fn default_prefs_start_at_la_serena() {
        let p = Prefs::default();
        assert_eq!(p.location_name, "La Serena, CL");
        assert!((p.latitude_deg + 29.9094).abs() < 1e-4);
        assert!((p.longitude_deg + 71.2519).abs() < 1e-4);
    }
}
