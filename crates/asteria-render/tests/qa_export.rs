//! Automated QA export & rendering tests for SVG and PDF finder charts.
use asteria_core::compass::ViewFrame;
use asteria_core::projection::{Orientation, ProjectionKind};
use asteria_core::{CatalogSet, ViewState};
use asteria_render::chart::ChartScene;
use asteria_render::theme::ThemeKind;
use asteria_render::{export_pdf, export_svg, query_visible, render_chart, SvgCanvas};
use chrono::{DateTime, Utc};
use std::path::PathBuf;

fn catalog_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/catalogs")
}

#[test]
fn export_svg_and_pdf_across_orientations_projections_and_crowded_regions() {
    let cat = CatalogSet::open(&catalog_dir()).expect("catalogs must exist");

    // Test crowded Cygnus / Veil Nebula region & Sagittarius core
    for (title, ra, dec, fov) in [
        ("Veil Nebula", 312.0, 30.7, 5.0),
        ("Sagittarius Core", 270.0, -24.0, 15.0),
    ] {
        for orient in [
            Orientation::Normal,
            Orientation::Mirrored,
            Orientation::Rotated180,
        ] {
            let scene = ChartScene {
                title: title.into(),
                view: ViewState {
                    frame: ViewFrame::Equatorial {
                        ra_deg: ra,
                        dec_deg: dec,
                    },
                    fov_deg: fov,
                    orientation: orient,
                    projection: ProjectionKind::Auto,
                },
                star_mag_limit: 9.0,
                dso_mag_limit: 11.0,
                theme: ThemeKind::Print,
                show_frame: true,
                ..Default::default()
            };

            let svg = export_svg(&cat, &scene, 792.0, 612.0).unwrap();
            assert!(svg.starts_with("<svg") && svg.ends_with("</svg>\n"));
            assert!(
                svg.contains("<clipPath"),
                "SVG must clip vectors to chart border"
            );
            assert!(
                svg.contains("#ffffff"),
                "Print mode must have white background"
            );
            assert!(
                svg.contains("#000000"),
                "Print mode must have black foreground"
            );

            let pdf = export_pdf(&cat, &scene, 792.0, 612.0).unwrap();
            assert!(pdf.starts_with(b"%PDF-") && pdf.windows(5).any(|w| w == b"%%EOF"));
            assert!(pdf.len() > 2000);
        }
    }
}

#[test]
fn svg_chart_frame_header_and_footer_fit_within_page() {
    let cat = CatalogSet::open(&catalog_dir()).expect("catalogs must exist");
    let scene = ChartScene {
        title: "M42".into(),
        view: ViewState {
            frame: ViewFrame::Equatorial {
                ra_deg: 83.85,
                dec_deg: -5.4,
            },
            fov_deg: 5.0,
            orientation: Orientation::Normal,
            projection: ProjectionKind::Gnomonic,
        },
        theme: ThemeKind::Print,
        show_frame: true,
        ..Default::default()
    };

    let sky = query_visible(&cat, &scene, 700.0, 700.0);
    let mut canvas = SvgCanvas::new(700.0, 700.0);
    let stats = render_chart(
        &mut canvas,
        (0.0, 0.0, 700.0, 700.0),
        &cat,
        &sky,
        &scene,
        &[],
    );
    assert!(stats.stars > 0 && stats.labels > 0);
    let svg = canvas.finish();
    // Ensure no <text> element has negative y (clipped above top of page)
    for line in svg.lines() {
        if line.starts_with("<text ") {
            if let Some(y_str) = line.split("y=\"").nth(1).and_then(|s| s.split('"').next()) {
                let y: f32 = y_str.parse().unwrap();
                assert!(
                    (0.0..=700.0).contains(&y),
                    "text outside page bounds: {line}"
                );
            }
        }
    }
}

#[test]
fn nadir_180_fov_ground_tint_stays_inside_horizon_circle() {
    let cat = CatalogSet::open(&catalog_dir()).expect("catalogs must exist");
    let mut scene = ChartScene {
        view: ViewState::horizontal(266.0, -81.0, 180.0),
        width_px: 1000.0,
        height_px: 600.0,
        theme: ThemeKind::Screen,
        star_mag_limit: 5.0,
        dso_mag_limit: 7.0,
        ..Default::default()
    };
    scene.layers.horizon_mask = true;
    scene.layers.horizon_line = true;
    let svg = export_svg(&cat, &scene, 1000.0, 600.0).unwrap();
    // Ground tint (#0a1912) must be present for the interior of the nadir horizon circle,
    // and must NOT fill the top-left corner (0, 0) which is above the horizon (Alt > 0°).
    assert!(svg.contains("#0a1912"), "ground tint missing in nadir view");
    assert!(
        !svg.contains(
            "<rect x=\"0.00\" y=\"0.00\" width=\"1000.00\" height=\"600.00\" fill=\"#0a1912\""
        ),
        "ground tint must not cover the entire viewport"
    );
}

#[test]
fn exports_include_time_and_location_with_white_label_backgrounds() {
    let cat = CatalogSet::open(&catalog_dir()).expect("catalogs must exist");
    let scene = ChartScene {
        title: "M42".into(),
        location_label: "La Serena, CL".into(),
        jd_utc: asteria_core::coords::julian_date(
            DateTime::parse_from_rfc3339("2026-12-28T23:38:28Z")
                .unwrap()
                .with_timezone(&Utc),
        ),
        observer: asteria_core::coords::Observer {
            latitude_deg: -29.9094,
            longitude_deg: -71.2519,
            elevation_m: 28.0,
        },
        theme: ThemeKind::Screen,
        show_frame: true,
        ..Default::default()
    };
    let svg = export_svg(&cat, &scene, 700.0, 700.0).unwrap();
    assert!(
        svg.contains("2026-12-28 23:38:28 UTC"),
        "missing export time"
    );
    assert!(svg.contains("La Serena, CL"), "missing export location");
    assert!(
        svg.contains("fill=\"#ffffff\""),
        "missing white label background"
    );
    let label_rects = svg
        .lines()
        .filter(|l| {
            l.starts_with("<rect ")
                && l.contains("fill=\"#ffffff\"")
                && !l.contains("width=\"700.00\"")
        })
        .count();
    assert!(
        label_rects > 5,
        "expected white label boxes, got {label_rects}"
    );
    let pdf = export_pdf(&cat, &scene, 700.0, 700.0).unwrap();
    assert!(pdf.starts_with(b"%PDF") && pdf.len() > 1000);
}
