#![allow(clippy::field_reassign_with_default)]
//! Asteria rendering: shared vector scene drawn to egui, SVG and PDF.
pub mod canvas;
pub mod chart;
pub mod theme;

pub use canvas::{Canvas, Color, EguiCanvas, PdfCanvas, Point, SvgCanvas};
pub use chart::{
    query_visible, render_chart, ChartScene, LayerFlags, Marker, ReticleSet, VisibleSky,
};
pub use theme::{Theme, ThemeKind};

use asteria_core::ephemeris::{body_position, Body, BodyPosition};
use asteria_core::CatalogSet;

pub fn solar_system_bodies(jd_utc: f64) -> Vec<BodyPosition> {
    Body::ALL
        .iter()
        .map(|&b| body_position(b, jd_utc))
        .collect()
}

pub fn export_svg(
    catalog: &CatalogSet,
    scene: &ChartScene,
    width_px: f32,
    height_px: f32,
) -> Result<String, String> {
    let sky = query_visible(catalog, scene, width_px as f64, height_px as f64);
    let bodies = if scene.layers.bodies {
        solar_system_bodies(scene.jd_utc)
    } else {
        Vec::new()
    };
    let mut canvas = SvgCanvas::new(width_px, height_px);
    render_chart(
        &mut canvas,
        (0.0, 0.0, width_px, height_px),
        catalog,
        &sky,
        scene,
        &bodies,
    );
    Ok(canvas.finish())
}

pub fn export_pdf(
    catalog: &CatalogSet,
    scene: &ChartScene,
    width_px: f32,
    height_px: f32,
) -> Result<Vec<u8>, String> {
    let sky = query_visible(catalog, scene, width_px as f64, height_px as f64);
    let bodies = if scene.layers.bodies {
        solar_system_bodies(scene.jd_utc)
    } else {
        Vec::new()
    };
    let mut document = krilla::Document::new();
    {
        let mut page = document
            .start_page_with(krilla::page::PageSettings::from_wh(width_px, height_px).unwrap());
        {
            let mut surface = page.surface();
            let mut canvas = PdfCanvas::new(&mut surface, width_px, height_px);
            render_chart(
                &mut canvas,
                (0.0, 0.0, width_px, height_px),
                catalog,
                &sky,
                scene,
                &bodies,
            );
            surface.finish();
        }
        page.finish();
    }
    document.finish().map_err(|e| format!("PDF finish: {e:?}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use asteria_core::compass::{auto_altitude_deg, enu_basis, enu_to_j2000, ViewFrame};
    use asteria_core::coords::{radec_to_xyz, xyz_to_radec, Observer};
    use asteria_core::observing::HorizonProfile;
    use asteria_core::projection::{Orientation, ProjectionKind};
    use asteria_core::ViewState;

    fn test_catalog() -> String {
        if let Ok(v) = std::env::var("ASTERIA_CATALOGS") {
            return v;
        }
        let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for p in [
            here.join("../../data/catalogs"),
            here.join("../../../data/catalogs"),
        ] {
            if p.join("stars_t0.stardb").exists() {
                return p.to_string_lossy().into_owned();
            }
        }
        "data/catalogs".into()
    }

    fn m42_scene() -> ChartScene {
        let mut scene = ChartScene::default();
        scene.view = ViewState {
            frame: ViewFrame::Equatorial {
                ra_deg: 83.85,
                dec_deg: -5.4,
            },
            fov_deg: 5.0,
            orientation: Orientation::Normal,
            projection: ProjectionKind::Gnomonic,
        };
        scene.star_mag_limit = 8.0;
        scene.dso_mag_limit = 10.0;
        scene.theme = ThemeKind::Print;
        scene.title = "M42".into();
        scene.show_frame = true;
        scene
    }

    #[test]
    fn svg_export_contains_stars_and_header() {
        let cat = CatalogSet::open(std::path::Path::new(&test_catalog())).unwrap();
        let svg = export_svg(&cat, &m42_scene(), 700.0, 700.0).unwrap();
        assert!(svg.starts_with("<svg"));
        assert!(svg.ends_with(
            "</svg>
"
        ));
        assert!(svg.contains("<circle"), "no stars rendered");
        assert!(svg.contains("M42"), "no title");
        assert!(svg.contains("Orion Nebula"), "no DSO label");
        assert!(svg.contains("<text"), "no text at all");
    }

    #[test]
    fn pdf_export_is_valid_pdf() {
        let cat = CatalogSet::open(std::path::Path::new(&test_catalog())).unwrap();
        let pdf = export_pdf(&cat, &m42_scene(), 612.0, 792.0).unwrap();
        assert!(pdf.starts_with(b"%PDF-"), "bad PDF header");
        assert!(pdf.len() > 2000, "PDF too small: {}", pdf.len());
        assert!(pdf.windows(5).any(|w| w == b"%%EOF"), "missing EOF");
    }

    #[test]
    fn projection_defaults_and_orientations() {
        let mut scene = m42_scene();
        scene.view.projection = ProjectionKind::Auto;
        assert_eq!(scene.projection().resolved_kind(), ProjectionKind::Gnomonic);
        scene.view.orientation = Orientation::Mirrored;
        scene.width_px = 700.0;
        scene.height_px = 700.0;
        let proj = scene.projection();
        let east = proj.project(radec_to_xyz(83.85 + 1.0, -5.4)).unwrap();
        assert!(east.0 > 0.0, "mirrored view must put east right");
        let (ra, dec) = xyz_to_radec(proj.unproject(0.0, 0.0));
        assert!((ra - 83.85).abs() < 1e-6 && (dec + 5.4).abs() < 1e-6);
    }

    #[test]
    fn horizon_mask_and_night_vision_export() {
        let cat = CatalogSet::open(std::path::Path::new(&test_catalog())).unwrap();
        let mut scene = m42_scene();
        // Fixed below-horizon view so the ground tint does not depend on wall-clock time.
        scene.view = ViewState::horizontal(0.0, -10.0, 60.0);
        scene.jd_utc = 2461041.0;
        scene.observer = Observer {
            latitude_deg: 40.0,
            longitude_deg: -105.0,
            elevation_m: 0.0,
        };
        scene.theme = ThemeKind::NightVision;
        scene.layers.horizon_mask = true;
        scene.layers.grid_az = true;
        scene.show_frame = true;
        let svg = export_svg(&cat, &scene, 600.0, 600.0).unwrap();
        assert!(svg.contains("#0e0000"), "below-horizon tint missing");
        assert!(svg.contains("#ff2020"), "night vision stars missing");
    }

    #[test]
    fn night_vision_theme_is_monochrome_red() {
        let nv = Theme::new(ThemeKind::NightVision);
        let c = nv.star_color(0.0);
        assert_eq!(c.r, 255);
        assert_eq!(c.g, 32);
        assert_eq!(c.b, 32);
        let screen = Theme::new(ThemeKind::Screen);
        assert_ne!(screen.star_color(-0.2), screen.star_color(1.8));
        // Dock contrast >= 4.5:1 in Screen and Night Vision.
        for kind in [ThemeKind::Screen, ThemeKind::NightVision] {
            let t = Theme::new(kind);
            assert!(
                contrast(t.dock_bg, t.dock_text) >= 4.5,
                "dock contrast for {kind:?}"
            );
        }
    }

    fn rel_lum(c: Color) -> f64 {
        let f = |v: u8| {
            let x = v as f64 / 255.0;
            if x <= 0.03928 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r) + 0.7152 * f(c.g) + 0.0722 * f(c.b)
    }
    fn contrast(a: Color, b: Color) -> f64 {
        let (x, y) = (rel_lum(a), rel_lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn compass_horizon_over_local_horizon_and_independent_grids() {
        let cat = CatalogSet::open(std::path::Path::new(&test_catalog())).unwrap();
        let obs = Observer {
            latitude_deg: 40.0,
            longitude_deg: -105.0,
            elevation_m: 1600.0,
        };
        let h0 = auto_altitude_deg(100.0, 1000.0, 500.0);
        let mut scene = ChartScene::default();
        scene.view = ViewState::horizontal(0.0, h0, 100.0);
        scene.width_px = 1000.0;
        scene.height_px = 500.0;
        scene.jd_utc = 2461041.0;
        scene.observer = obs;
        scene.horizon = HorizonProfile::parse(
            "0 10
90 10
180 10
270 10
",
        )
        .unwrap();
        scene.layers.horizon_mask = true;
        scene.layers.horizon_line = true;
        scene.layers.grid_az = true;
        scene.layers.compass_labels = true;
        scene.star_mag_limit = 5.5;
        scene.dso_mag_limit = 8.0;
        let svg = export_svg(&cat, &scene, 1000.0, 500.0).unwrap();
        assert!(svg.contains("#0a1912"), "below-horizon tint missing");
        assert!(
            !svg.contains("#14251c"),
            "no tint should appear above the true horizon when horizon.txt is higher"
        );
        assert!(
            svg.contains("#e8e8e8"),
            "astronomical horizon line missing over 10 deg local horizon"
        );
        // Stars and labels below the horizon are still drawn (never hidden).
        assert!(
            svg.matches("<circle").count() > 100,
            "stars below horizon should remain visible"
        );
        assert!(svg.contains("#4a7a5a"), "Alt/Az grid missing");
        let texts: Vec<&str> = svg
            .split("<text")
            .skip(1)
            .map(|t| {
                t.split('>')
                    .nth(1)
                    .unwrap_or("")
                    .split('<')
                    .next()
                    .unwrap_or("")
            })
            .collect();
        assert!(
            texts.contains(&"NE") && texts.contains(&"E") && texts.contains(&"W"),
            "compass direction labels missing: {:?}",
            texts
        );
        assert!(!svg.contains("#5a5a8a"), "Eq grid should be off");
        scene.layers.grid_eq = true;
        let svg2 = export_svg(&cat, &scene, 1000.0, 500.0).unwrap();
        assert!(svg2.contains("#5a5a8a"), "Eq grid should be on");
        assert!(svg2.contains("#4a7a5a"), "Az grid should remain on");
    }

    #[test]
    fn below_horizon_stars_are_visible_and_labelled() {
        let cat = CatalogSet::open(std::path::Path::new(&test_catalog())).unwrap();
        let mut scene = m42_scene();
        scene.view = asteria_core::ViewState::horizontal(
            0.0,
            auto_altitude_deg(100.0, 1000.0, 500.0),
            100.0,
        );
        scene.width_px = 1000.0;
        scene.height_px = 500.0;
        scene.jd_utc = 2461041.0;
        scene.observer = Observer {
            latitude_deg: 40.0,
            longitude_deg: -105.0,
            elevation_m: 1600.0,
        };
        scene.horizon = HorizonProfile::parse(
            "0 10
90 10
180 10
270 10
",
        )
        .unwrap();
        scene.theme = ThemeKind::Screen;
        scene.layers.horizon_mask = true;
        scene.layers.horizon_line = true;
        scene.star_mag_limit = 5.5;
        scene.dso_mag_limit = 8.0;
        let sky = query_visible(&cat, &scene, 1000.0, 500.0);
        let low_count = sky
            .stars
            .iter()
            .filter(|(s, _)| {
                let v = glam::DVec3::from_array(s.xyz.map(|x| x as f64)).normalize();
                let (_, alt) =
                    asteria_core::compass::altaz_of_j2000(v, scene.jd_utc, &scene.observer);
                alt < 0.0
            })
            .count();
        assert!(
            low_count > 0,
            "expected stars below horizon in query_visible"
        );
        let svg = export_svg(&cat, &scene, 1000.0, 500.0).unwrap();
        assert!(svg.contains("#0a1912"), "below-horizon tint missing");
        assert!(!svg.contains("#14251c"), "no tint above true horizon");
        assert!(svg.contains("#e8e8e8"), "astronomical horizon line missing");
        // Stars below the horizon must still be drawn (no hiding / clipping).
        assert!(
            svg.matches("<circle").count() > low_count,
            "below-horizon stars missing from render"
        );
    }

    #[test]
    fn star_aligns_with_both_grids_in_compass_view() {
        let obs = Observer {
            latitude_deg: 40.0,
            longitude_deg: -105.0,
            elevation_m: 1600.0,
        };
        let jd = 2461041.0;
        let h0 = auto_altitude_deg(100.0, 1000.0, 500.0);
        let scene = ChartScene {
            view: ViewState::horizontal(0.0, h0, 100.0),
            width_px: 1000.0,
            height_px: 500.0,
            jd_utc: jd,
            observer: obs,
            ..ChartScene::default()
        };
        let proj = scene.projection();
        // A direction on the Alt 30 deg / Az 45 deg grid intersection must project to its
        // ENU basis direction; the same J2000 vector is what stars use.
        let v = scene.altaz_j2000(45.0, 30.0);
        let expected = enu_to_j2000(enu_basis(45.0, 30.0).0, jd, &obs);
        assert!((v - expected).length() < 1e-9);
        let (x, y) = proj.project(v).unwrap();
        assert!(
            x > 0.0 && y > 0.0,
            "NE at Alt 30 deg projects right and up when facing N"
        );
    }
}
