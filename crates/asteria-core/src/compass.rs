//! Compass views: view state, ENU basis geometry, auto-altitude and ground test.
//! A horizontal view stores {az, alt, fov}; equatorial coordinates are derived
//! each frame from the current Julian Date so the sky moves as time advances.
use crate::coords::{jd_utc_to_tt, last_deg, precession_matrix_iau06, DEG2RAD, RAD2DEG};
use crate::observing::HorizonProfile;
use crate::projection::{Orientation, Projection, ProjectionKind};
use crate::Observer;
use glam::DVec3;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ViewFrame {
    Equatorial { ra_deg: f64, dec_deg: f64 },
    Horizontal { az_deg: f64, alt_deg: f64 },
}

impl Default for ViewFrame {
    fn default() -> Self {
        Self::Equatorial {
            ra_deg: 83.85,
            dec_deg: -5.4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ViewState {
    pub frame: ViewFrame,
    /// Vertical FOV in equatorial mode, horizontal FOV in compass/horizontal mode.
    pub fov_deg: f64,
    pub orientation: Orientation,
    pub projection: ProjectionKind,
}

impl Default for ViewState {
    fn default() -> Self {
        Self {
            frame: ViewFrame::default(),
            fov_deg: 60.0,
            orientation: Orientation::Normal,
            projection: ProjectionKind::Auto,
        }
    }
}

/// ENU basis for azimuth A (clockwise from North) and altitude h.
/// Facing North, East is on the right and West on the left. Defined at the zenith.
pub fn enu_basis(az_deg: f64, alt_deg: f64) -> (DVec3, DVec3, DVec3) {
    let a = az_deg * DEG2RAD;
    let h = alt_deg * DEG2RAD;
    let (sa, ca) = a.sin_cos();
    let (sh, ch) = h.sin_cos();
    let forward = DVec3::new(sa * ch, ca * ch, sh);
    let right = DVec3::new(ca, -sa, 0.0);
    let up = DVec3::new(-sa * sh, -ca * sh, ch);
    (forward, right, up)
}

/// ENU unit axes expressed in the mean equatorial frame of date:
/// East, North, Up.
pub fn enu_axes_of_date(lst_deg: f64, lat_deg: f64) -> (DVec3, DVec3, DVec3) {
    let th = lst_deg * DEG2RAD;
    let ph = lat_deg * DEG2RAD;
    let (st, ct) = th.sin_cos();
    let (sp, cp) = ph.sin_cos();
    let east = DVec3::new(-st, ct, 0.0);
    let north = DVec3::new(-sp * ct, -sp * st, cp);
    let up = DVec3::new(cp * ct, cp * st, sp);
    (east, north, up)
}

/// Convert an ENU vector (east, north, up) to a J2000 unit vector.
pub fn enu_to_j2000(v: DVec3, jd_utc: f64, obs: &Observer) -> DVec3 {
    let lst = last_deg(jd_utc, obs.longitude_deg);
    let (east, north, up) = enu_axes_of_date(lst, obs.latitude_deg);
    let of_date = east * v.x + north * v.y + up * v.z;
    (precession_matrix_iau06(jd_utc_to_tt(jd_utc)).transpose() * of_date).normalize()
}

/// Auto altitude for compass views: places the horizon 10% above the bottom edge.
pub fn auto_altitude_deg(fov_horizontal_deg: f64, width_px: f64, height_px: f64) -> f64 {
    if width_px <= 0.0 || height_px <= 0.0 {
        return 21.0;
    }
    let t = (fov_horizontal_deg * 0.25 * DEG2RAD).tan();
    2.0 * (0.8 * (height_px / width_px) * t).atan() * RAD2DEG
}

/// Shortest signed angular delta from `from` to `to` in degrees, in [-180, 180).
pub fn shortest_az_delta(from_deg: f64, to_deg: f64) -> f64 {
    (to_deg - from_deg + 540.0).rem_euclid(360.0) - 180.0
}

/// Grid spacing (degrees) for the given horizontal FOV.
pub fn grid_step_deg(fov_deg: f64) -> f64 {
    if fov_deg > 60.0 {
        30.0
    } else if fov_deg > 20.0 {
        10.0
    } else if fov_deg > 5.0 {
        5.0
    } else {
        1.0
    }
}

/// RA grid spacing (hours) for the given horizontal FOV.
pub fn ra_grid_step_hours(fov_deg: f64) -> f64 {
    if fov_deg > 60.0 {
        2.0
    } else if fov_deg > 20.0 {
        1.0
    } else if fov_deg > 5.0 {
        1.0 / 3.0
    } else {
        1.0 / 15.0
    }
}

impl ViewState {
    pub fn horizontal(az_deg: f64, alt_deg: f64, fov_deg: f64) -> Self {
        Self {
            frame: ViewFrame::Horizontal { az_deg, alt_deg },
            fov_deg,
            orientation: Orientation::Normal,
            projection: ProjectionKind::Stereographic,
        }
    }

    /// Build the projection for a viewport, deriving equatorial coordinates each frame.
    pub fn projection(
        &self,
        width_px: f64,
        height_px: f64,
        jd_utc: f64,
        obs: &Observer,
    ) -> Projection {
        let kind = match self.projection {
            ProjectionKind::Auto => ProjectionKind::default_for_fov(self.fov_deg),
            k => k,
        };
        match self.frame {
            ViewFrame::Equatorial { ra_deg, dec_deg } => Projection::new(
                kind,
                self.orientation,
                crate::coords::radec_to_xyz(ra_deg, dec_deg),
                DVec3::Z,
                self.fov_deg,
                height_px,
            ),
            ViewFrame::Horizontal { az_deg, alt_deg } => {
                let (forward, right, up) = enu_basis(az_deg, alt_deg);
                Projection::horizontal_basis(
                    kind,
                    self.orientation,
                    enu_to_j2000(forward, jd_utc, obs),
                    enu_to_j2000(right, jd_utc, obs),
                    enu_to_j2000(up, jd_utc, obs),
                    self.fov_deg,
                    width_px,
                    height_px,
                )
            }
        }
    }

    /// Equatorial (J2000) center vector for HEALPix cone queries.
    pub fn center_j2000(&self, jd_utc: f64, obs: &Observer) -> DVec3 {
        match self.frame {
            ViewFrame::Equatorial { ra_deg, dec_deg } => {
                crate::coords::radec_to_xyz(ra_deg, dec_deg)
            }
            ViewFrame::Horizontal { az_deg, alt_deg } => {
                enu_to_j2000(enu_basis(az_deg, alt_deg).0, jd_utc, obs)
            }
        }
    }
}

/// True (unrefracted) Alt/Az of a J2000 unit vector.
pub fn altaz_of_j2000(v: DVec3, jd_utc: f64, obs: &Observer) -> (f64, f64) {
    let of_date = precession_matrix_iau06(jd_utc_to_tt(jd_utc)) * v;
    crate::coords::equatorial_frame_to_horizontal(
        of_date,
        last_deg(jd_utc, obs.longitude_deg),
        obs.latitude_deg,
    )
}

/// Whether a J2000 direction is above the local horizon (or true horizon if empty).
pub fn is_above_ground(
    v_j2000: DVec3,
    jd_utc: f64,
    obs: &Observer,
    horizon: &HorizonProfile,
) -> bool {
    let (az, alt) = altaz_of_j2000(v_j2000, jd_utc, obs);
    alt >= horizon.altitude_at(az)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enu_basis_facing_north_has_east_right() {
        let (f, r, u) = enu_basis(0.0, 0.0);
        assert!((f - DVec3::new(0.0, 1.0, 0.0)).length() < 1e-9);
        assert!((r - DVec3::new(1.0, 0.0, 0.0)).length() < 1e-9);
        assert!((u - DVec3::Z).length() < 1e-9);
        let (f, r, u) = enu_basis(0.0, 90.0);
        assert!((f - DVec3::Z).length() < 1e-9);
        assert!(f.dot(r).abs() < 1e-9 && f.dot(u).abs() < 1e-9 && r.dot(u).abs() < 1e-9);
    }

    #[test]
    fn auto_altitude_matches_spec() {
        let h = auto_altitude_deg(100.0, 1000.0, 500.0);
        let expected = 2.0 * (0.8 * 0.5 * (25.0_f64.to_radians()).tan()).atan() * RAD2DEG;
        assert!((h - expected).abs() < 1e-9);
        assert!((h - 21.11).abs() < 0.2, "h={h}");
    }

    #[test]
    fn auto_altitude_places_horizon_10_percent_above_bottom() {
        let w = 1000.0;
        let h = 500.0;
        let h0 = auto_altitude_deg(100.0, w, h);
        let obs = Observer {
            latitude_deg: 40.0,
            longitude_deg: -105.0,
            elevation_m: 0.0,
        };
        let view = ViewState::horizontal(0.0, h0, 100.0);
        let proj = view.projection(w, h, 2461041.0, &obs);
        let horizon_at_center = proj
            .project(enu_to_j2000(enu_basis(0.0, 0.0).0, 2461041.0, &obs))
            .unwrap();
        let above_bottom = (h * 0.5 + horizon_at_center.1) / h;
        assert!(
            (above_bottom - 0.10).abs() < 0.002,
            "horizon is {:.3} above bottom",
            above_bottom
        );
    }

    #[test]
    fn shortest_az_delta_wraps() {
        assert_eq!(shortest_az_delta(350.0, 10.0), 20.0);
        assert_eq!(shortest_az_delta(10.0, 350.0), -20.0);
        assert_eq!(shortest_az_delta(0.0, 180.0), -180.0);
    }

    #[test]
    fn compass_projection_east_right_and_az45_right_of_center() {
        let obs = Observer {
            latitude_deg: 40.0,
            longitude_deg: -105.0,
            elevation_m: 0.0,
        };
        let jd = 2461041.0;
        let h0 = auto_altitude_deg(100.0, 1000.0, 500.0);
        let view = ViewState::horizontal(0.0, h0, 100.0);
        let proj = view.projection(1000.0, 500.0, jd, &obs);
        assert!(proj.center.length().is_finite());
        let (x, _) = proj
            .project(enu_to_j2000(enu_basis(45.0, h0).0, jd, &obs))
            .unwrap();
        assert!(
            x > 0.0,
            "Az 45° must appear right of center when facing North, got {x}"
        );
        let (x_e, _) = proj
            .project(enu_to_j2000(enu_basis(90.0, h0).0, jd, &obs))
            .unwrap();
        assert!(x_e > x, "East (90°) must be further right than NE (45°)");
    }

    #[test]
    fn zenith_view_has_finite_coordinates() {
        let obs = Observer {
            latitude_deg: 40.0,
            longitude_deg: -105.0,
            elevation_m: 0.0,
        };
        let view = ViewState::horizontal(270.0, 90.0, 180.0);
        let proj = view.projection(1000.0, 500.0, 2461041.0, &obs);
        assert!(proj.center.x.is_finite() && proj.right.x.is_finite() && proj.up.x.is_finite());
        assert!(proj.scale.is_finite() && proj.scale > 0.0);
        let down = enu_to_j2000(enu_basis(270.0, 21.0).0, 2461041.0, &obs);
        let (x, y) = proj.project(down).unwrap();
        assert!(x.is_finite() && y.is_finite() && y < 0.0);
    }

    #[test]
    fn grid_steps_follow_fov() {
        assert_eq!(grid_step_deg(100.0), 30.0);
        assert_eq!(grid_step_deg(50.0), 10.0);
        assert_eq!(grid_step_deg(10.0), 5.0);
        assert_eq!(grid_step_deg(2.0), 1.0);
        assert_eq!(ra_grid_step_hours(100.0), 2.0);
        assert_eq!(ra_grid_step_hours(50.0), 1.0);
        assert!((ra_grid_step_hours(10.0) - 1.0 / 3.0).abs() < 1e-9);
        assert!((ra_grid_step_hours(2.0) - 1.0 / 15.0).abs() < 1e-9);
    }
}
