//! Tangent-plane projections and optical orientation.
//! Screen coordinates here are centered, +x right, +y up, in pixels.
use crate::coords::{DEG2RAD, RAD2DEG};
use glam::DVec3;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectionKind {
    Auto,
    Stereographic,
    Gnomonic,
}

impl ProjectionKind {
    /// Stereographic for FOV >= 15°, gnomonic below.
    pub fn default_for_fov(fov_deg: f64) -> Self {
        if fov_deg >= 15.0 {
            Self::Stereographic
        } else {
            Self::Gnomonic
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Orientation {
    Normal,
    Mirrored,   // star diagonal
    Rotated180, // Newtonian
}

impl Orientation {
    pub fn apply(self, x: f64, y: f64) -> (f64, f64) {
        match self {
            Self::Normal => (x, y),
            Self::Mirrored => (-x, y),
            Self::Rotated180 => (-x, -y),
        }
    }
    pub fn invert(self, x: f64, y: f64) -> (f64, f64) {
        self.apply(x, y)
    }
}

#[derive(Clone, Debug)]
pub struct Projection {
    pub kind: ProjectionKind,
    pub orientation: Orientation,
    pub center: DVec3,
    pub right: DVec3,
    pub up: DVec3,
    /// FOV (vertical angular diameter) in degrees.
    pub fov_deg: f64,
    /// Viewport height in pixels.
    pub height_px: f64,
    pub scale: f64,
}

impl Projection {
    /// Create a projection centered on `center` with `up_hint` selecting the up direction.
    /// `right` is chosen so that increasing `up_hint` (north) is up and east is left
    /// when `up_hint` is the celestial north pole.
    pub fn new(
        kind: ProjectionKind,
        orientation: Orientation,
        center: DVec3,
        up_hint: DVec3,
        fov_deg: f64,
        height_px: f64,
    ) -> Self {
        let kind = match kind {
            ProjectionKind::Auto => ProjectionKind::default_for_fov(fov_deg),
            k => k,
        };
        let center = center.normalize();
        let proj_up = up_hint - center * up_hint.dot(center);
        let up = if proj_up.length_squared() < 1e-12 {
            // Degenerate at pole: pick an arbitrary tangent direction.
            let alt = if center.z.abs() < 0.9 {
                DVec3::Z
            } else {
                DVec3::X
            };
            (alt - center * alt.dot(center)).normalize()
        } else {
            proj_up.normalize()
        };
        // East = up x center; East is screen-left, so right = center x up.
        let right = center.cross(up).normalize();
        let half = fov_deg.clamp(0.05, 179.0) * 0.5 * DEG2RAD;
        let tangent_radius = match kind {
            ProjectionKind::Gnomonic => half.tan(),
            ProjectionKind::Stereographic => 2.0 * (half * 0.5).tan(),
            ProjectionKind::Auto => unreachable!(),
        };
        let scale = (height_px * 0.5) / tangent_radius.max(1e-12);
        Self {
            kind,
            orientation,
            center,
            right,
            up,
            fov_deg,
            height_px,
            scale,
        }
    }

    /// Build a projection from an explicit orthonormal basis, with FOV measured
    /// horizontally across `width_px` (used by compass views).
    pub fn horizontal_basis(
        kind: ProjectionKind,
        orientation: Orientation,
        center: DVec3,
        right: DVec3,
        up: DVec3,
        fov_horizontal_deg: f64,
        width_px: f64,
        height_px: f64,
    ) -> Self {
        let kind = match kind {
            ProjectionKind::Auto => ProjectionKind::default_for_fov(fov_horizontal_deg),
            k => k,
        };
        let half = fov_horizontal_deg.clamp(0.05, 179.0) * 0.5 * DEG2RAD;
        let tangent_radius = match kind {
            ProjectionKind::Gnomonic => half.tan(),
            ProjectionKind::Stereographic => 2.0 * (half * 0.5).tan(),
            ProjectionKind::Auto => unreachable!(),
        };
        let scale = (width_px * 0.5) / tangent_radius.max(1e-12);
        Self {
            kind,
            orientation,
            center: center.normalize(),
            right: right.normalize(),
            up: up.normalize(),
            fov_deg: fov_horizontal_deg,
            height_px,
            scale,
        }
    }

    /// Equatorial projection with North up and East left.
    pub fn equatorial(
        center_ra_deg: f64,
        center_dec_deg: f64,
        fov_deg: f64,
        height_px: f64,
        orientation: Orientation,
    ) -> Self {
        Self::new(
            ProjectionKind::default_for_fov(fov_deg),
            orientation,
            crate::coords::radec_to_xyz(center_ra_deg, center_dec_deg),
            DVec3::Z,
            fov_deg,
            height_px,
        )
    }

    pub fn resolved_kind(&self) -> ProjectionKind {
        match self.kind {
            ProjectionKind::Auto => ProjectionKind::default_for_fov(self.fov_deg),
            k => k,
        }
    }

    /// Project a unit vector to centered pixel coordinates (None if outside the projection hemisphere).
    pub fn project(&self, v: DVec3) -> Option<(f64, f64)> {
        let cosc = self.center.dot(v);
        let factor = match self.resolved_kind() {
            ProjectionKind::Gnomonic => {
                if cosc <= 1e-6 {
                    return None;
                }
                1.0 / cosc
            }
            ProjectionKind::Stereographic => {
                if cosc <= -0.999 {
                    return None;
                }
                2.0 / (1.0 + cosc)
            }
            ProjectionKind::Auto => unreachable!(),
        };
        let x = self.scale * factor * v.dot(self.right);
        let y = self.scale * factor * v.dot(self.up);
        Some(self.orientation.apply(x, y))
    }

    /// Inverse projection from centered pixel coordinates.
    pub fn unproject(&self, x: f64, y: f64) -> DVec3 {
        let (x, y) = self.orientation.invert(x, y);
        let u = x / self.scale;
        let v = y / self.scale;
        match self.resolved_kind() {
            ProjectionKind::Gnomonic => (self.center + self.right * u + self.up * v).normalize(),
            ProjectionKind::Auto => unreachable!(),
            ProjectionKind::Stereographic => {
                let q = u * u + v * v;
                let d = 1.0 + q * 0.25;
                let z = (1.0 - q * 0.25) / d;
                (self.center * z + (self.right * u + self.up * v) / d).normalize()
            }
        }
    }

    /// Angular separation in degrees corresponding to `pixels` near the center.
    pub fn degrees_per_pixel(&self) -> f64 {
        // d(theta)/d(r_tangent) at center = 1 for gnomonic, 0.5 for stereographic
        let k = match self.resolved_kind() {
            ProjectionKind::Gnomonic => 1.0,
            ProjectionKind::Stereographic => 0.5,
            ProjectionKind::Auto => unreachable!(),
        };
        (k / self.scale) * RAD2DEG
    }

    /// Re-center the projection (used for drag-to-pan).
    pub fn pan_by_pixels(&mut self, dx: f64, dy: f64) {
        let new_center = self.unproject(-dx, -dy);
        let up_hint = self.up;
        *self = Self::new(
            self.kind,
            self.orientation,
            new_center,
            up_hint,
            self.fov_deg,
            self.height_px,
        );
    }

    /// Angular radius (degrees) of a circle of `pixels` radius at the center.
    pub fn pixels_to_deg(&self, pixels: f64) -> f64 {
        let r = pixels / self.scale;
        match self.resolved_kind() {
            ProjectionKind::Gnomonic => r.atan() * RAD2DEG,
            ProjectionKind::Stereographic => (2.0 * (r * 0.5).atan()) * RAD2DEG,
            ProjectionKind::Auto => unreachable!(),
        }
    }

    /// Half-diagonal radius of the viewport (for cone queries).
    pub fn viewport_radius_deg(&self, width_px: f64, height_px: f64) -> f64 {
        let r = (width_px.hypot(height_px) * 0.5) / self.scale;
        match self.resolved_kind() {
            ProjectionKind::Gnomonic => r.atan() * RAD2DEG,
            ProjectionKind::Stereographic => (2.0 * (r * 0.5).atan()) * RAD2DEG,
            ProjectionKind::Auto => unreachable!(),
        }
    }

    /// True if a tangent-plane distance `r` exceeds 180° in stereographic.
    pub fn max_tangent_radius(&self) -> f64 {
        match self.resolved_kind() {
            ProjectionKind::Gnomonic => (PI * 0.49).tan(),
            ProjectionKind::Stereographic => 2.0 * (PI * 0.499).tan(),
            ProjectionKind::Auto => unreachable!(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coords::radec_to_xyz;

    #[test]
    fn east_left_north_up() {
        let p = Projection::equatorial(0.0, 0.0, 60.0, 600.0, Orientation::Normal);
        let east = p.project(radec_to_xyz(1.0, 0.0)).unwrap();
        let north = p.project(radec_to_xyz(0.0, 1.0)).unwrap();
        assert!(east.0 < 0.0, "east must be left, got {}", east.0);
        assert!(north.1 > 0.0, "north must be up, got {}", north.1);
        assert!(east.1.abs() < 1e-9 && north.0.abs() < 1e-9);
    }

    #[test]
    fn mirror_and_rotate() {
        let p = Projection::equatorial(0.0, 0.0, 60.0, 600.0, Orientation::Mirrored);
        assert!(p.project(radec_to_xyz(1.0, 0.0)).unwrap().0 > 0.0);
        let p = Projection::equatorial(0.0, 0.0, 60.0, 600.0, Orientation::Rotated180);
        let n = p.project(radec_to_xyz(0.0, 1.0)).unwrap();
        assert!(n.1 < 0.0);
    }

    #[test]
    fn projection_unprojection_roundtrip() {
        for kind in [ProjectionKind::Gnomonic, ProjectionKind::Stereographic] {
            for orient in [
                Orientation::Normal,
                Orientation::Mirrored,
                Orientation::Rotated180,
            ] {
                let mut p = Projection::equatorial(120.0, 30.0, 5.0, 800.0, orient);
                p.kind = kind;
                p.scale = (p.height_px * 0.5)
                    / match kind {
                        ProjectionKind::Gnomonic => (2.5 * DEG2RAD).tan(),
                        ProjectionKind::Stereographic => 2.0 * (1.25 * DEG2RAD).tan(),
                        ProjectionKind::Auto => unreachable!(),
                    };
                for (x, y) in [(0.0, 0.0), (123.0, -45.0), (-300.0, 200.0)] {
                    let v = p.unproject(x, y);
                    let (rx, ry) = p.project(v).unwrap();
                    assert!((rx - x).abs() < 1e-6 && (ry - y).abs() < 1e-6);
                }
            }
        }
    }

    #[test]
    fn default_projection_threshold() {
        assert_eq!(
            ProjectionKind::default_for_fov(15.0),
            ProjectionKind::Stereographic
        );
        assert_eq!(
            ProjectionKind::default_for_fov(14.9),
            ProjectionKind::Gnomonic
        );
    }
}
