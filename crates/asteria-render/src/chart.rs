//! Shared sky renderer for the interactive canvas and SVG/PDF finder charts.
use crate::canvas::{Canvas, Color, Point};
use crate::theme::{Theme, ThemeKind};
use asteria_core::compass::{
    enu_basis, enu_to_j2000, grid_step_deg, ra_grid_step_hours, ViewFrame, ViewState,
};
use asteria_core::coords::{precession_matrix_iau06, radec_to_xyz};
use asteria_core::ephemeris::BodyPosition;
use asteria_core::observing::HorizonProfile;
use asteria_core::projection::Projection;
use asteria_core::schema::{
    DsoRecord, DsoType, MetaEntry, StarRecord, META_FLAG_MESSIER, UNKNOWN_MAG,
};
use asteria_core::{CatalogSet, Observer};
use glam::DVec3;

#[derive(Clone, Copy, Debug)]
pub struct LayerFlags {
    pub stars: bool,
    pub dsos: bool,
    pub constellation_lines: bool,
    pub constellation_boundaries: bool,
    pub constellation_labels: bool,
    pub star_labels: bool,
    pub dso_labels: bool,
    pub grid_eq: bool,
    pub grid_az: bool,
    pub ecliptic: bool,
    pub galactic: bool,
    pub bodies: bool,
    pub horizon_mask: bool,
    pub horizon_line: bool,
    pub compass_labels: bool,
    pub reticles: bool,
    pub ticks: bool,
    pub compass_key: bool,
}

impl Default for LayerFlags {
    fn default() -> Self {
        Self {
            stars: true,
            dsos: true,
            constellation_lines: true,
            constellation_boundaries: false,
            constellation_labels: true,
            star_labels: true,
            dso_labels: true,
            grid_eq: false,
            grid_az: false,
            ecliptic: false,
            galactic: false,
            bodies: true,
            horizon_mask: false,
            horizon_line: false,
            compass_labels: false,
            reticles: true,
            ticks: true,
            compass_key: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ReticleSet {
    pub telrad: bool,
    pub eyepiece: bool,
    pub eyepiece_fov_deg: f64,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Marker {
    pub id: String,
    pub label: String,
    pub ra_j2000_deg: f64,
    pub dec_j2000_deg: f64,
    pub symbol: String,
    pub color_hex: String,
    pub show_on_print: bool,
}

#[derive(Clone, Debug)]
pub struct ChartScene {
    pub title: String,
    pub view: ViewState,
    pub width_px: f64,
    pub height_px: f64,
    pub star_mag_limit: f64,
    pub dso_mag_limit: f64,
    pub theme: ThemeKind,
    pub layers: LayerFlags,
    pub reticles: ReticleSet,
    pub jd_utc: f64,
    pub observer: Observer,
    pub horizon: HorizonProfile,
    pub markers: Vec<Marker>,
    pub show_frame: bool,
    pub date_label: String,
    /// Observer location name (e.g. "La Serena, CL") printed on exported charts.
    pub location_label: String,
}

impl Default for ChartScene {
    fn default() -> Self {
        Self {
            title: String::new(),
            view: ViewState::default(),
            width_px: 800.0,
            height_px: 600.0,
            star_mag_limit: 6.5,
            dso_mag_limit: 9.0,
            theme: ThemeKind::Screen,
            layers: LayerFlags::default(),
            reticles: ReticleSet::default(),
            jd_utc: asteria_core::coords::julian_date(chrono::Utc::now()),
            observer: Observer::default(),
            horizon: HorizonProfile::default(),
            markers: Vec::new(),
            show_frame: false,
            date_label: String::new(),
            location_label: String::new(),
        }
    }
}

impl ChartScene {
    pub fn projection(&self) -> Projection {
        self.view
            .projection(self.width_px, self.height_px, self.jd_utc, &self.observer)
    }
    pub fn altaz_j2000(&self, az: f64, alt: f64) -> DVec3 {
        enu_to_j2000(enu_basis(az, alt).0, self.jd_utc, &self.observer)
    }
    pub fn radec_date_j2000(&self, ra_deg: f64, dec_deg: f64) -> DVec3 {
        (precession_matrix_iau06(self.jd_utc).transpose() * radec_to_xyz(ra_deg, dec_deg))
            .normalize()
    }
}

#[derive(Clone, Debug, Default)]
pub struct VisibleSky {
    pub stars: Vec<(StarRecord, Option<MetaEntry>)>,
    pub dsos: Vec<(DsoRecord, Option<MetaEntry>)>,
}

pub fn query_visible(
    catalog: &CatalogSet,
    scene: &ChartScene,
    width: f64,
    height: f64,
) -> VisibleSky {
    let mut scene = scene.clone();
    scene.width_px = width;
    scene.height_px = height;
    let proj = scene.projection();
    let radius = proj.viewport_radius_deg(width, height).min(180.0);
    let (stars, dsos) = catalog.query_cone(
        proj.center,
        radius,
        scene.star_mag_limit,
        scene.dso_mag_limit,
        true,
    );
    let mut out = VisibleSky::default();
    let half_w = width * 0.5 + 24.0;
    let half_h = height * 0.5 + 24.0;
    for r in stars {
        let v = DVec3::from_array(r.xyz.map(|x| x as f64)).normalize();
        if let Some((x, y)) = proj.project(v) {
            if x.abs() <= half_w && y.abs() <= half_h {
                out.stars.push((r, catalog.meta.get(r.meta_offset)));
            }
        }
    }
    for r in dsos {
        let v = DVec3::from_array(r.xyz.map(|x| x as f64)).normalize();
        if let Some((x, y)) = proj.project(v) {
            if x.abs() <= half_w && y.abs() <= half_h {
                out.dsos.push((r, catalog.meta.get(r.meta_offset)));
            }
        }
    }
    out.stars.sort_by_key(|a| (a.0.v_mag_milli, a.0.catalog_id));
    out.dsos.sort_by(|a, b| {
        (a.0.v_mag_milli, a.0.meta_offset).cmp(&(b.0.v_mag_milli, b.0.meta_offset))
    });
    out
}

#[derive(Clone, Debug, Default)]
pub struct RenderStats {
    pub stars: usize,
    pub dsos: usize,
    pub labels: usize,
}

#[derive(Clone, Copy)]
struct LabelBox {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

fn label_fits(boxes: &[LabelBox], cand: LabelBox) -> bool {
    !boxes.iter().any(|b| {
        cand.x < b.x + b.w + 2.0
            && cand.x + cand.w + 2.0 > b.x
            && cand.y < b.y + b.h + 2.0
            && cand.y + cand.h + 2.0 > b.y
    })
}

pub fn render_chart(
    canvas: &mut dyn Canvas,
    rect: (f32, f32, f32, f32), // x, y, width, height
    catalog: &CatalogSet,
    sky: &VisibleSky,
    scene: &ChartScene,
    bodies: &[BodyPosition],
) -> RenderStats {
    let (_, _, w, h) = rect;
    let mut scene = scene.clone();
    scene.width_px = w as f64;
    scene.height_px = h as f64;
    let theme = Theme::new(scene.theme);
    let proj = scene.projection();
    let to_local = |p: (f64, f64)| -> Point {
        Point::new((w as f64 * 0.5 + p.0) as f32, (h as f64 * 0.5 - p.1) as f32)
    };
    let inside = |p: Point| p.x >= -2.0 && p.x <= w + 2.0 && p.y >= -2.0 && p.y <= h + 2.0;
    canvas.push_clip_rect(0.0, 0.0, w, h);

    // Smooth vertical sky gradient (SPEC §5.4: #000838 -> #000018).
    let strips = 32;
    for i in 0..strips {
        let t = i as f32 / strips as f32;
        let col = Color::rgb(
            (theme.sky_top.r as f32 * (1.0 - t) + theme.sky_bottom.r as f32 * t) as u8,
            (theme.sky_top.g as f32 * (1.0 - t) + theme.sky_bottom.g as f32 * t) as u8,
            (theme.sky_top.b as f32 * (1.0 - t) + theme.sky_bottom.b as f32 * t) as u8,
        );
        canvas.fill_rect(
            0.0,
            h * i as f32 / strips as f32,
            w,
            h / strips as f32 + 1.0,
            col,
        );
    }
    // Tint the ground regions BEFORE all sky content so stars, objects, lines and
    // labels stay visible, labelled and clickable everywhere.
    if scene.layers.horizon_mask {
        draw_ground_tints(canvas, rect, &proj, &to_local, &scene, &theme);
    }

    // Coordinate grids (drawn before ground so ground hides them).
    let mut edge_labels: Vec<(Point, String, Color)> = Vec::new();
    let mut stats = RenderStats::default();
    if scene.layers.grid_eq {
        draw_eq_grid(
            canvas,
            &proj,
            &to_local,
            inside,
            &scene,
            &theme,
            &mut edge_labels,
        );
    }
    if scene.layers.grid_az {
        draw_az_grid(
            canvas,
            &proj,
            &to_local,
            inside,
            &scene,
            &theme,
            &mut edge_labels,
        );
    }
    let mut boxes = Vec::new();
    place_edge_labels(canvas, rect, &edge_labels, &mut boxes, &mut stats);
    if scene.layers.ecliptic {
        draw_ecliptic(canvas, &proj, &to_local, inside, &theme, scene.jd_utc);
    }
    if scene.layers.galactic {
        draw_galactic_equator(canvas, &proj, &to_local, inside, &theme);
    }

    // Constellation boundaries and lines.
    if scene.layers.constellation_boundaries {
        draw_constellation_boundaries(canvas, catalog, &proj, &to_local, inside, &theme);
    }
    if scene.layers.constellation_lines {
        draw_constellation_lines(canvas, catalog, &proj, &to_local, inside, &theme);
    }

    let is_print = scene.theme == ThemeKind::Print;

    // DSOs (before stars so stars draw on top).
    if scene.layers.dsos {
        for (r, m) in &sky.dsos {
            let v = DVec3::from_array(r.xyz.map(|x| x as f64)).normalize();
            let Some((px, py)) = proj.project(v) else {
                continue;
            };
            let pt = to_local((px, py));
            if !inside(pt) {
                continue;
            }
            stats.dsos += 1;
            let mag = if r.v_mag_milli == UNKNOWN_MAG {
                12.0
            } else {
                r.v_mag_milli as f64 / 1000.0
            };
            let base = dso_radius_px(
                DsoType::from_u8(r.obj_type),
                mag,
                scene.view.fov_deg,
                h as f64,
            );
            let dpp = proj.degrees_per_pixel().max(1e-6);
            let color = theme.dso;
            let stroke = if mag > scene.dso_mag_limit - 0.5 {
                0.7
            } else {
                1.0
            };
            match DsoType::from_u8(r.obj_type) {
                DsoType::Galaxy => {
                    let major = if r.major_arcsec > 0 {
                        (r.major_arcsec as f64 / 3600.0 / dpp).clamp(base * 0.8, 80.0)
                    } else {
                        base
                    };
                    let minor = if r.minor_arcsec > 0 {
                        (r.minor_arcsec as f64 / 3600.0 / dpp).clamp(major * 0.15, major)
                    } else {
                        major * 0.5
                    };
                    let pa = -(r.pos_angle_deg as f64 / 10.0) as f32;
                    canvas.ellipse(pt, major as f32, minor as f32, pa, color, stroke);
                }
                DsoType::PlanetaryNebula => {
                    canvas.circle(
                        pt,
                        base as f32,
                        color,
                        stroke,
                        Some(if is_print {
                            theme.sky_top
                        } else {
                            Color::rgba(112, 216, 200, 40)
                        }),
                    );
                    canvas.circle(pt, (base * 0.28) as f32, color, 0.8, None);
                }
                DsoType::OpenCluster => {
                    canvas.circle(pt, (base * 1.15) as f32, color, stroke, None);
                    for i in 0..4 {
                        let a = i as f64 * std::f64::consts::FRAC_PI_2 + 0.4;
                        canvas.circle(
                            Point::new(
                                pt.x + (base as f32 * 0.6) * a.cos() as f32,
                                pt.y + (base as f32 * 0.6) * a.sin() as f32,
                            ),
                            0.7,
                            color,
                            0.0,
                            Some(color),
                        );
                    }
                }
                DsoType::Globular => {
                    canvas.circle(
                        pt,
                        (base * 1.15) as f32,
                        color,
                        stroke,
                        Some(color.with_alpha(if is_print { 30 } else { 50 })),
                    );
                    canvas.line(
                        Point::new(pt.x - base as f32, pt.y),
                        Point::new(pt.x + base as f32, pt.y),
                        color,
                        stroke,
                    );
                    canvas.line(
                        Point::new(pt.x, pt.y - base as f32),
                        Point::new(pt.x, pt.y + base as f32),
                        color,
                        stroke,
                    );
                }
                DsoType::DiffuseNebula | DsoType::DarkNebula | DsoType::SupernovaRemnant => {
                    let s = base as f32;
                    let segs = [
                        (pt.x - s, pt.y - s, pt.x + s, pt.y - s),
                        (pt.x + s, pt.y - s, pt.x + s, pt.y + s),
                        (pt.x + s, pt.y + s, pt.x - s, pt.y + s),
                        (pt.x - s, pt.y + s, pt.x - s, pt.y - s),
                    ];
                    for &(x0, y0, x1, y1) in &segs {
                        for k in 0..4 {
                            let t0 = k as f32 / 4.0;
                            let t1 = (k as f32 + 0.6) / 4.0;
                            canvas.line(
                                Point::new(x0 + (x1 - x0) * t0, y0 + (y1 - y0) * t0),
                                Point::new(x0 + (x1 - x0) * t1, y0 + (y1 - y0) * t1),
                                color,
                                stroke,
                            );
                        }
                    }
                }
                DsoType::Other => canvas.circle(pt, base as f32, color, stroke, None),
            }
            let _ = m;
        }
    }

    // Stars.
    if scene.layers.stars {
        let mut star_pts: Vec<(Point, f32, Color)> = Vec::with_capacity(sky.stars.len());
        for (r, _m) in &sky.stars {
            let v = DVec3::from_array(r.xyz.map(|x| x as f64)).normalize();
            let Some((px, py)) = proj.project(v) else {
                continue;
            };
            let pt = to_local((px, py));
            if !inside(pt) {
                continue;
            }
            stats.stars += 1;
            let mag = r.v_mag_milli as f64 / 1000.0;
            let radius = star_radius_px(mag, scene.view.fov_deg, h as f64);
            let col = theme.star_color(r.bv_color_milli as f64 / 1000.0);
            star_pts.push((pt, radius.max(0.55), col));
        }
        for (pt, radius, col) in star_pts {
            canvas.circle(pt, radius, col.with_alpha(0), 0.0, Some(col));
        }
    }

    // Solar System bodies.
    if scene.layers.bodies {
        for b in bodies {
            let Some((px, py)) = proj.project(b.xyz_j2000) else {
                continue;
            };
            let pt = to_local((px, py));
            if !inside(pt) {
                continue;
            }
            let radius = (b.angular_diameter_arcsec / 3600.0 / proj.degrees_per_pixel().max(1e-6)
                * 0.5)
                .clamp(2.0, 28.0) as f32;
            if b.body == asteria_core::ephemeris::Body::Moon {
                canvas.circle(
                    pt,
                    radius,
                    theme.label,
                    0.8,
                    Some(if is_print {
                        theme.sky_top
                    } else {
                        Color::hex(0x888888)
                    }),
                );
                let k = (b.illuminated_fraction.clamp(0.0, 1.0)) as f32;
                let inner = ((1.0 - 2.0 * k).abs() * radius).max(0.5);
                let fill = if is_print {
                    theme.sky_top
                } else {
                    Color::BLACK
                };
                let ox = if k > 0.5 {
                    radius - inner
                } else {
                    -(radius - inner)
                };
                canvas.circle(
                    Point::new(pt.x + ox, pt.y),
                    inner,
                    fill.with_alpha(0),
                    0.0,
                    Some(fill),
                );
            } else if b.body == asteria_core::ephemeris::Body::Sun {
                canvas.circle(
                    pt,
                    radius,
                    theme.star,
                    1.0,
                    Some(if is_print {
                        theme.sky_top
                    } else {
                        Color::hex(0xFFD860)
                    }),
                );
                for i in 0..8 {
                    let a = i as f32 * std::f32::consts::FRAC_PI_4;
                    canvas.line(
                        pt,
                        Point::new(
                            pt.x + (radius * 1.5 * a.cos()),
                            pt.y + (radius * 1.5 * a.sin()),
                        ),
                        theme.star,
                        0.8,
                    );
                }
            } else {
                canvas.circle(
                    pt,
                    radius,
                    theme.label,
                    0.8,
                    Some(if is_print {
                        theme.sky_top
                    } else {
                        Color::hex(0xC8D0E0)
                    }),
                );
            }
        }
    }

    // Markers / annotations.
    for m in &scene.markers {
        if is_print && !m.show_on_print {
            continue;
        }
        let v = radec_to_xyz(m.ra_j2000_deg, m.dec_j2000_deg);
        let Some((px, py)) = proj.project(v) else {
            continue;
        };
        let pt = to_local((px, py));
        if !inside(pt) {
            continue;
        }
        let col = if is_print {
            Color::BLACK
        } else {
            parse_hex(&m.color_hex).unwrap_or(theme.reticle)
        };
        let s = 6.0f32;
        match m.symbol.to_lowercase().as_str() {
            "circle" => canvas.circle(pt, s, col, 1.2, None),
            "diamond" => canvas.polyline(
                &[
                    Point::new(pt.x, pt.y - s),
                    Point::new(pt.x + s, pt.y),
                    Point::new(pt.x, pt.y + s),
                    Point::new(pt.x - s, pt.y),
                ],
                col,
                1.2,
                true,
            ),
            "flag" => canvas.polyline(
                &[
                    Point::new(pt.x, pt.y + s),
                    Point::new(pt.x, pt.y - s),
                    Point::new(pt.x + s, pt.y - s * 0.4),
                    Point::new(pt.x, pt.y - s * 0.1),
                ],
                col,
                1.2,
                false,
            ),
            _ => {
                canvas.circle(pt, s, col, 1.0, None);
                canvas.line(
                    Point::new(pt.x - s * 1.6, pt.y),
                    Point::new(pt.x + s * 1.6, pt.y),
                    col,
                    1.0,
                );
                canvas.line(
                    Point::new(pt.x, pt.y - s * 1.6),
                    Point::new(pt.x, pt.y + s * 1.6),
                    col,
                    1.0,
                );
            }
        }
    }

    if scene.layers.reticles || scene.reticles.telrad || scene.reticles.eyepiece {
        draw_reticles(canvas, &proj, &to_local, &scene, &theme);
    }

    // Astronomical horizon (Alt 0°) stays a solid line over the ground tint.
    if scene.layers.horizon_line {
        draw_astronomical_horizon(canvas, &proj, &to_local, &scene, &theme);
    }

    // Direction labels and ticks on the astronomical horizon (over the ground).
    if scene.layers.compass_labels {
        draw_compass_labels(canvas, rect, &proj, &to_local, &scene, &theme, &mut boxes);
        stats.labels += 8;
    }
    // Labels with greedy collision solver.
    let mut labels: Vec<(f32, String, Point, Color, f32)> = Vec::new();

    if scene.layers.constellation_labels {
        for e in &catalog.constellations.entries {
            let v = DVec3::from_array(e.centroid_xyz.map(|x| x as f64)).normalize();
            if let Some((px, py)) = proj.project(v) {
                let pt = to_local((px, py));
                if inside(pt) {
                    let name = std::str::from_utf8(&e.iau_abbrev).unwrap_or("").to_string();
                    if !name.is_empty() {
                        labels.push((10.0, name, pt, theme.label_dim.with_alpha(130), 10.0));
                    }
                }
            }
        }
    }
    if scene.layers.bodies {
        for b in bodies {
            if let Some((px, py)) = proj.project(b.xyz_j2000) {
                let pt = to_local((px, py));
                if inside(pt) {
                    labels.push((
                        200.0,
                        b.body.name().to_string(),
                        Point::new(pt.x + 10.0, pt.y - 8.0),
                        theme.label,
                        11.0,
                    ));
                }
            }
        }
    }
    if scene.layers.dso_labels {
        for (r, m) in &sky.dsos {
            let name = dso_label_text(m.as_ref(), r);
            if name.is_empty() {
                continue;
            }
            let v = DVec3::from_array(r.xyz.map(|x| x as f64)).normalize();
            let Some((px, py)) = proj.project(v) else {
                continue;
            };
            let pt = to_local((px, py));
            if !inside(pt) {
                continue;
            }
            let mag = if r.v_mag_milli == UNKNOWN_MAG {
                12.0
            } else {
                r.v_mag_milli as f64 / 1000.0
            };
            let prio = (60.0 + (16.0 - mag).clamp(0.0, 16.0)) as f32
                + if m.as_ref().is_some_and(|x| x.flags & META_FLAG_MESSIER != 0) {
                    20.0
                } else {
                    0.0
                };
            labels.push((
                prio,
                name,
                Point::new(pt.x + 7.0, pt.y - 6.0),
                theme.label,
                10.0,
            ));
        }
    }
    if scene.layers.star_labels {
        for (r, m) in &sky.stars {
            let Some(name) = m.as_ref().map(|x| x.name.clone()).filter(|s| !s.is_empty()) else {
                continue;
            };
            let v = DVec3::from_array(r.xyz.map(|x| x as f64)).normalize();
            let Some((px, py)) = proj.project(v) else {
                continue;
            };
            let pt = to_local((px, py));
            if !inside(pt) {
                continue;
            }
            let mag = r.v_mag_milli as f64 / 1000.0;
            if mag > scene.star_mag_limit.min(7.5) {
                continue;
            }
            let prio = (50.0 + (9.0 - mag).clamp(0.0, 9.0) * 2.0) as f32;
            labels.push((
                prio,
                name,
                Point::new(pt.x + 5.0, pt.y - 5.0),
                theme.label,
                10.0,
            ));
        }
    }
    for m in &scene.markers {
        if is_print && !m.show_on_print {
            continue;
        }
        if m.label.is_empty() {
            continue;
        }
        let v = radec_to_xyz(m.ra_j2000_deg, m.dec_j2000_deg);
        if let Some((px, py)) = proj.project(v) {
            let pt = to_local((px, py));
            if inside(pt) {
                let col = if is_print {
                    Color::BLACK
                } else {
                    parse_hex(&m.color_hex).unwrap_or(theme.reticle)
                };
                labels.push((
                    300.0,
                    m.label.clone(),
                    Point::new(pt.x + 9.0, pt.y - 6.0),
                    col,
                    10.0,
                ));
            }
        }
    }
    labels.sort_by(|a, b| b.0.total_cmp(&a.0));
    let char_w = 6.2f32;
    for (_prio, text, mut pos, col, size) in labels {
        let bw = text.chars().count() as f32 * char_w * (size / 10.0) + 4.0;
        let bh = size + 3.0;
        let mut placed = false;
        for (dx, dy) in [
            (0.0f32, 0.0f32),
            (0.0, -bh),
            (0.0, bh),
            (-bw, 0.0),
            (bw, 0.0),
            (0.0, -2.0 * bh),
        ] {
            let cand = LabelBox {
                x: pos.x + dx,
                y: pos.y + dy,
                w: bw,
                h: bh,
            };
            if cand.x < 0.0 || cand.x + cand.w > w || cand.y < 0.0 || cand.y + cand.h > h {
                continue;
            }
            if !label_fits(&boxes, cand) {
                continue;
            }
            boxes.push(cand);
            pos.x += dx;
            pos.y += dy;
            placed = true;
            break;
        }
        if placed {
            draw_label(canvas, pos, &text, size, col, false, bw, bh);
            stats.labels += 1;
        }
    }

    if scene.layers.compass_key {
        draw_compass_overlay(canvas, rect, &scene, &theme, &proj);
    }

    canvas.pop_clip();
    if scene.show_frame {
        draw_frame(canvas, rect, &scene, &theme, &stats);
    }
    stats
}

fn star_radius_px(mag: f64, fov_deg: f64, height_px: f64) -> f32 {
    let zoom = (60.0 / fov_deg.max(0.2)).sqrt();
    let r = 2.6 - 0.42 * mag;
    (r * zoom.clamp(0.6, 3.5) * (height_px / 700.0).clamp(0.6, 2.0)).clamp(0.5, 10.0) as f32
}

fn dso_radius_px(typ: DsoType, mag: f64, fov_deg: f64, height_px: f64) -> f64 {
    let zoom = (60.0 / fov_deg.max(0.2)).sqrt().clamp(0.6, 4.0);
    let base = match typ {
        DsoType::Galaxy => 4.5,
        DsoType::OpenCluster => 4.0,
        DsoType::Globular => 3.8,
        DsoType::PlanetaryNebula => 3.2,
        DsoType::DiffuseNebula | DsoType::DarkNebula => 5.0,
        _ => 3.5,
    };
    let mag_term = ((16.0 - mag).max(0.0) * 0.12).min(1.5);
    (base + mag_term) * zoom * (height_px / 700.0).clamp(0.6, 2.0)
}

fn parse_hex(s: &str) -> Option<Color> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    Some(Color::hex(u32::from_str_radix(s, 16).ok()?))
}

fn draw_curve(
    c: &mut dyn Canvas,
    pts: &[Option<Point>],
    color: Color,
    width: f32,
    inside: impl Fn(Point) -> bool,
) -> Option<Point> {
    let mut run: Vec<Point> = Vec::new();
    let mut edge = None;
    for p in pts {
        match *p {
            Some(q) if inside(q) => {
                if edge.is_none() {
                    edge = Some(q);
                }
                run.push(q);
            }
            _ => {
                if run.len() > 1 {
                    c.polyline(&run, color, width, false);
                }
                run.clear();
            }
        }
    }
    if run.len() > 1 {
        c.polyline(&run, color, width, false);
    }
    edge
}

fn format_ra_hours(hours: f64) -> String {
    let h = hours.rem_euclid(24.0);
    let hh = h.floor() as u32;
    let mm = ((h - hh as f64) * 60.0).round() as u32 % 60;
    if mm == 0 {
        format!("{hh:02}h")
    } else {
        format!("{hh:02}h{mm:02}m")
    }
}

fn place_edge_labels(
    c: &mut dyn Canvas,
    rect: (f32, f32, f32, f32),
    labels: &[(Point, String, Color)],
    boxes: &mut Vec<LabelBox>,
    stats: &mut RenderStats,
) {
    let (_, _, w, h) = rect;
    for (pos, text, col) in labels {
        let bw = text.chars().count() as f32 * 5.6 + 4.0;
        let bh = 12.0;
        let x = pos.x.clamp(2.0, w - bw - 2.0);
        let y = pos.y.clamp(2.0, h - bh - 2.0);
        let cand = LabelBox { x, y, w: bw, h: bh };
        if label_fits(boxes, cand) {
            boxes.push(cand);
            draw_label(c, Point::new(x, y), text, 9.0, *col, false, bw, bh);
            stats.labels += 1;
        }
    }
}

fn draw_az_grid(
    c: &mut dyn Canvas,
    proj: &Projection,
    to_local: &impl Fn((f64, f64)) -> Point,
    inside: impl Fn(Point) -> bool,
    scene: &ChartScene,
    theme: &Theme,
    edge: &mut Vec<(Point, String, Color)>,
) {
    let step = grid_step_deg(scene.view.fov_deg);
    let n = (360.0 / step).round() as usize;
    let az0 = if let ViewFrame::Horizontal { az_deg, .. } = scene.view.frame {
        (az_deg / step).floor() * step
    } else {
        0.0
    };
    for i in 0..n {
        let az = (az0 + i as f64 * step).rem_euclid(360.0);
        let pts: Vec<Option<Point>> = (0..=90)
            .map(|alt| {
                proj.project(scene.altaz_j2000(az, alt as f64))
                    .map(to_local)
            })
            .collect();
        if let Some(p) = draw_curve(c, &pts, theme.grid_az, 1.0, &inside) {
            edge.push((p, format!("{az:.0}°"), theme.grid_az));
        }
    }
    for i in 1..=(90.0 / step).floor() as usize {
        let alt = i as f64 * step;
        let pts: Vec<Option<Point>> = (0..=360)
            .map(|az| {
                proj.project(scene.altaz_j2000(az as f64, alt))
                    .map(to_local)
            })
            .collect();
        if let Some(p) = draw_curve(c, &pts, theme.grid_az, 1.0, &inside) {
            edge.push((p, format!("{alt:.0}°"), theme.grid_az));
        }
    }
}

fn draw_eq_grid(
    c: &mut dyn Canvas,
    proj: &Projection,
    to_local: &impl Fn((f64, f64)) -> Point,
    inside: impl Fn(Point) -> bool,
    scene: &ChartScene,
    theme: &Theme,
    edge: &mut Vec<(Point, String, Color)>,
) {
    let dec_step = grid_step_deg(scene.view.fov_deg);
    let ra_step_deg = ra_grid_step_hours(scene.view.fov_deg) * 15.0;
    let n = (360.0 / ra_step_deg).round() as usize;
    for i in 0..n {
        let ra = i as f64 * ra_step_deg;
        let pts: Vec<Option<Point>> = (0..=90)
            .map(|dec| {
                let d = dec as f64 - 90.0;
                proj.project(scene.radec_date_j2000(ra, d)).map(to_local)
            })
            .collect();
        if let Some(p) = draw_curve(c, &pts, theme.grid_eq, 1.0, &inside) {
            edge.push((p, format_ra_hours(ra / 15.0), theme.grid_eq));
        }
    }
    for i in 1..((180.0 / dec_step).round() as usize) {
        let dec = -90.0 + i as f64 * dec_step;
        let pts: Vec<Option<Point>> = (0..=360)
            .map(|ra| {
                proj.project(scene.radec_date_j2000(ra as f64, dec))
                    .map(to_local)
            })
            .collect();
        if let Some(p) = draw_curve(c, &pts, theme.grid_eq, 1.0, &inside) {
            edge.push((p, format!("{dec:+.0}°"), theme.grid_eq));
        }
    }
}

fn draw_ecliptic(
    c: &mut dyn Canvas,
    proj: &Projection,
    to_local: &impl Fn((f64, f64)) -> Point,
    inside: impl Fn(Point) -> bool,
    theme: &Theme,
    jd: f64,
) {
    let p = precession_matrix_iau06(jd).transpose();
    let eps = asteria_core::coords::obliquity_of_date_deg(jd);
    let pts: Vec<Option<Point>> = (0..=360)
        .map(|lon| {
            proj.project(
                (p * asteria_core::coords::ecliptic_to_equatorial(lon as f64, 0.0, eps))
                    .normalize(),
            )
            .map(to_local)
        })
        .collect();
    draw_curve(c, &pts, theme.reticle, 0.9, inside);
}

fn draw_galactic_equator(
    c: &mut dyn Canvas,
    proj: &Projection,
    to_local: &impl Fn((f64, f64)) -> Point,
    inside: impl Fn(Point) -> bool,
    theme: &Theme,
) {
    let pts: Vec<Option<Point>> = (0..=360)
        .map(|l| {
            proj.project(asteria_core::coords::galactic_to_j2000(l as f64, 0.0))
                .map(to_local)
        })
        .collect();
    draw_curve(c, &pts, theme.reticle, 0.9, inside);
}

fn draw_constellation_lines(
    c: &mut dyn Canvas,
    catalog: &CatalogSet,
    proj: &Projection,
    to_local: &impl Fn((f64, f64)) -> Point,
    inside: impl Fn(Point) -> bool,
    theme: &Theme,
) {
    for chunk in catalog.constellations.lines().chunks_exact(2) {
        let a = DVec3::from_array(chunk[0].map(|x| x as f64));
        let b = DVec3::from_array(chunk[1].map(|x| x as f64));
        let (Some(pa), Some(pb)) = (proj.project(a), proj.project(b)) else {
            continue;
        };
        let (qa, qb) = (to_local(pa), to_local(pb));
        if inside(qa) || inside(qb) {
            c.line(qa, qb, theme.constellation, 0.7);
        }
    }
}

fn draw_constellation_boundaries(
    c: &mut dyn Canvas,
    catalog: &CatalogSet,
    proj: &Projection,
    to_local: &impl Fn((f64, f64)) -> Point,
    inside: impl Fn(Point) -> bool,
    theme: &Theme,
) {
    for e in &catalog.constellations.entries {
        let pts: Vec<Point> = catalog
            .constellations
            .boundary_loop(e)
            .iter()
            .filter_map(|v| {
                proj.project(DVec3::from_array(v.map(|x| x as f64)))
                    .map(to_local)
            })
            .collect();
        if pts.iter().any(|p| inside(*p)) {
            c.polyline(&pts, theme.constellation_bound, 0.6, true);
        }
    }
}

fn draw_reticles(
    c: &mut dyn Canvas,
    proj: &Projection,
    to_local: &impl Fn((f64, f64)) -> Point,
    scene: &ChartScene,
    theme: &Theme,
) {
    let center = to_local((0.0, 0.0));
    if scene.reticles.telrad {
        for deg in [0.5, 2.0, 4.0] {
            let px = (deg / proj.degrees_per_pixel()) as f32;
            c.circle(center, px, theme.reticle, 1.0, None);
        }
    }
    if scene.reticles.eyepiece && scene.reticles.eyepiece_fov_deg > 0.0 {
        let px = (scene.reticles.eyepiece_fov_deg * 0.5 / proj.degrees_per_pixel()) as f32;
        c.circle(center, px, theme.reticle, 1.3, None);
        c.line(
            Point::new(center.x - px * 0.1, center.y),
            Point::new(center.x + px * 0.1, center.y),
            theme.reticle,
            0.8,
        );
        c.line(
            Point::new(center.x, center.y - px * 0.1),
            Point::new(center.x, center.y + px * 0.1),
            theme.reticle,
            0.8,
        );
    }
}

/// Draw a label with an opaque white background on export canvases.
fn draw_label(
    c: &mut dyn Canvas,
    pos: Point,
    text: &str,
    size: f32,
    color: Color,
    bold: bool,
    bw: f32,
    bh: f32,
) {
    if let Some(bg) = c.label_bg() {
        c.fill_rect(pos.x - 2.0, pos.y - 1.0, bw, bh, bg);
    }
    c.text(pos, text, size, color, bold);
}

fn draw_frame(
    c: &mut dyn Canvas,
    rect: (f32, f32, f32, f32),
    scene: &ChartScene,
    theme: &Theme,
    stats: &RenderStats,
) {
    let (_, _, w, h) = rect;
    c.stroke_rect(0.0, 0.0, w, h, theme.foreground, 1.0);
    let date = if scene.date_label.is_empty() {
        asteria_core::coords::datetime_from_jd(scene.jd_utc)
            .format("%Y-%m-%d %H:%M:%S UTC")
            .to_string()
    } else {
        scene.date_label.clone()
    };
    let loc = if scene.location_label.is_empty() {
        format!(
            "{:.2}°, {:.2}°, {:.0} m",
            scene.observer.latitude_deg, scene.observer.longitude_deg, scene.observer.elevation_m
        )
    } else {
        format!(
            "{} ({:.2}°, {:.2}°, {:.0} m)",
            scene.location_label,
            scene.observer.latitude_deg,
            scene.observer.longitude_deg,
            scene.observer.elevation_m
        )
    };
    let meta = format!("{}  |  {}", date, loc);
    draw_label(
        c,
        Point::new(8.0, (h - 28.0).max(2.0)),
        &meta,
        9.0,
        theme.label_dim,
        false,
        meta.chars().count() as f32 * 5.6 + 4.0,
        12.0,
    );
    let footer = format!(
        "Stars {:.1} | DSO {:.1} | FOV {:.2}° | Asteria",
        scene.star_mag_limit, scene.dso_mag_limit, scene.view.fov_deg
    );
    draw_label(
        c,
        Point::new(8.0, (h - 15.0).max(2.0)),
        &footer,
        9.0,
        theme.label_dim,
        false,
        footer.chars().count() as f32 * 5.6 + 4.0,
        12.0,
    );
    let hdr = format!(
        "{}  FOV {:.2}°  ({} stars, {} DSOs)",
        scene.title, scene.view.fov_deg, stats.stars, stats.dsos
    );
    draw_label(
        c,
        Point::new(8.0, 6.0),
        &hdr,
        11.0,
        theme.foreground,
        true,
        hdr.chars().count() as f32 * 6.2 + 4.0,
        14.0,
    );
}

/// Unit screen direction (+x right, +y down) from the view center toward the
/// observer's true north horizon point.
fn compass_direction(scene: &ChartScene, proj: &Projection) -> Option<(f64, f64)> {
    let north = enu_to_j2000(enu_basis(0.0, 0.0).0, scene.jd_utc, &scene.observer);
    let dir = proj
        .project(north)
        .filter(|(x, y)| x.hypot(*y) > 1e-6)
        .unwrap_or((north.dot(proj.right), north.dot(proj.up)));
    let norm = dir.0.hypot(dir.1);
    (norm > 1e-6).then_some((dir.0 / norm, -(dir.1 / norm)))
}

/// Bottom-right compass overlay: points toward the observer's true north
/// horizon direction in the current projected view, labelled "N" only.
fn draw_compass_overlay(
    c: &mut dyn Canvas,
    rect: (f32, f32, f32, f32),
    scene: &ChartScene,
    theme: &Theme,
    proj: &Projection,
) {
    let (_, _, w, h) = rect;
    let Some((ux, uy)) = compass_direction(scene, proj) else {
        return;
    };
    let radius = 11.0f32;
    let cx = w - 24.0;
    let cy = h - 24.0;
    let col = theme.compass;
    c.circle(Point::new(cx, cy), radius, col, 1.0, None);
    c.circle(Point::new(cx, cy), 1.5, col, 0.0, Some(col));
    c.line(
        Point::new(cx + 3.0 * ux as f32, cy + 3.0 * uy as f32),
        Point::new(
            cx + (radius - 1.0) * ux as f32,
            cy + (radius - 1.0) * uy as f32,
        ),
        col,
        1.6,
    );
    c.text(
        Point::new(
            cx + (radius + 3.0) * ux as f32 - 3.0,
            cy + (radius + 3.0) * uy as f32 - 5.0,
        ),
        "N",
        9.0,
        col,
        true,
    );
}

pub fn dso_label_text(m: Option<&MetaEntry>, _r: &DsoRecord) -> String {
    m.map(|x| {
        if !x.name.is_empty() {
            x.name.clone()
        } else {
            x.desig.clone()
        }
    })
    .unwrap_or_default()
}

fn fill_tri_below_zero(c: &mut dyn Canvas, pts: [(Point, f64); 3], color: Color) {
    let mut inside = [false; 3];
    let mut count = 0usize;
    for (i, &(_, v)) in pts.iter().enumerate() {
        if v < 0.0 {
            inside[i] = true;
            count += 1;
        }
    }
    let lerp = |a: (Point, f64), b: (Point, f64)| -> Point {
        let t = (a.1 / (a.1 - b.1)).clamp(0.0, 1.0) as f32;
        Point::new(a.0.x + (b.0.x - a.0.x) * t, a.0.y + (b.0.y - a.0.y) * t)
    };
    match count {
        0 => {}
        3 => c.fill_polygon(&[pts[0].0, pts[1].0, pts[2].0], color),
        1 => {
            let Some(i) = inside.iter().position(|&b| b) else {
                return;
            };
            let j = (i + 1) % 3;
            let k = (i + 2) % 3;
            c.fill_polygon(
                &[pts[i].0, lerp(pts[i], pts[j]), lerp(pts[i], pts[k])],
                color,
            );
        }
        2 => {
            let Some(o) = inside.iter().position(|&b| !b) else {
                return;
            };
            let i = (o + 1) % 3;
            let j = (o + 2) % 3;
            c.fill_polygon(
                &[
                    pts[i].0,
                    pts[j].0,
                    lerp(pts[j], pts[o]),
                    lerp(pts[i], pts[o]),
                ],
                color,
            );
        }
        _ => {}
    }
}

/// Fill every region of the viewport where `scalar(dir_j2000) < 0.0` using a
/// screen-space triangle-clipped grid. Works for any projection, FOV (up to 180°),
/// orientation, and viewing angle (including zenith and nadir views).
fn fill_field_below_zero(
    c: &mut dyn Canvas,
    rect: (f32, f32, f32, f32),
    proj: &Projection,
    color: Color,
    scalar: impl Fn(DVec3) -> f64,
) {
    let (_, _, w, h) = rect;
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let nx = 64usize;
    let ny = 48usize;
    let dx = w / nx as f32;
    let dy = h / ny as f32;
    let hw = w as f64 * 0.5;
    let hh = h as f64 * 0.5;

    let mut grid = Vec::with_capacity((nx + 1) * (ny + 1));
    for iy in 0..=ny {
        let py = iy as f32 * dy;
        let cy = hh - py as f64;
        for ix in 0..=nx {
            let px = ix as f32 * dx;
            let cx = px as f64 - hw;
            let v = proj.unproject(cx, cy);
            grid.push((Point::new(px, py), scalar(v)));
        }
    }

    let stride = nx + 1;
    for iy in 0..ny {
        let mut run_start: Option<usize> = None;
        for ix in 0..nx {
            let p00 = grid[iy * stride + ix];
            let p10 = grid[iy * stride + ix + 1];
            let p01 = grid[(iy + 1) * stride + ix];
            let p11 = grid[(iy + 1) * stride + ix + 1];
            let all_in = p00.1 < 0.0 && p10.1 < 0.0 && p01.1 < 0.0 && p11.1 < 0.0;
            if all_in {
                if run_start.is_none() {
                    run_start = Some(ix);
                }
                continue;
            }
            if let Some(sx) = run_start.take() {
                c.fill_rect(
                    sx as f32 * dx,
                    iy as f32 * dy,
                    (ix - sx) as f32 * dx + 0.5,
                    dy + 0.5,
                    color,
                );
            }
            let all_out = p00.1 >= 0.0 && p10.1 >= 0.0 && p01.1 >= 0.0 && p11.1 >= 0.0;
            if !all_out {
                fill_tri_below_zero(c, [p00, p10, p11], color);
                fill_tri_below_zero(c, [p00, p11, p01], color);
            }
        }
        if let Some(sx) = run_start.take() {
            c.fill_rect(
                sx as f32 * dx,
                iy as f32 * dy,
                (nx - sx) as f32 * dx,
                dy + 0.5,
                color,
            );
        }
    }
}

fn draw_ground_tints(
    c: &mut dyn Canvas,
    rect: (f32, f32, f32, f32),
    proj: &Projection,
    to_local: &impl Fn((f64, f64)) -> Point,
    scene: &ChartScene,
    theme: &Theme,
) {
    let (_, _, w, h) = rect;
    let zenith_j2000 = scene.altaz_j2000(0.0, 90.0);
    // Below the astronomical horizon (Alt 0°): v.dot(zenith) < 0.
    fill_field_below_zero(c, rect, proj, theme.ground_below, |v| v.dot(zenith_j2000));
    // Where horizon.txt dips below Alt 0°, tint the band down to the local horizon.
    if scene.horizon.points.iter().any(|(_, alt)| *alt < 0.0) {
        fill_field_below_zero(c, rect, proj, theme.ground_between, |v| {
            let (az, alt) = asteria_core::compass::altaz_of_j2000(v, scene.jd_utc, &scene.observer);
            alt - scene.horizon.altitude_at(az).clamp(-90.0, 0.0)
        });
    }
    // Local horizon outline (horizon.txt), distinct from the Alt 0° line.
    if !scene.horizon.is_empty() {
        let pts: Vec<Option<Point>> = (0..=360)
            .step_by(2)
            .map(|az| {
                proj.project(scene.altaz_j2000(az as f64, scene.horizon.altitude_at(az as f64)))
                    .map(to_local)
            })
            .collect();
        draw_curve(c, &pts, theme.label_dim, 1.0, |p| {
            p.x >= 0.0 && p.x <= w && p.y >= 0.0 && p.y <= h
        });
    }
}

fn draw_astronomical_horizon(
    c: &mut dyn Canvas,
    proj: &Projection,
    to_local: &impl Fn((f64, f64)) -> Point,
    scene: &ChartScene,
    theme: &Theme,
) {
    let pts: Vec<Option<Point>> = (0..=360)
        .map(|az| {
            proj.project(scene.altaz_j2000(az as f64, 0.0))
                .map(to_local)
        })
        .collect();
    draw_curve(c, &pts, theme.horizon_line, 2.0, |_| true);
}

fn draw_compass_labels(
    c: &mut dyn Canvas,
    rect: (f32, f32, f32, f32),
    proj: &Projection,
    to_local: &impl Fn((f64, f64)) -> Point,
    scene: &ChartScene,
    theme: &Theme,
    boxes: &mut Vec<LabelBox>,
) {
    let (_, _, w, h) = rect;
    // Azimuth ticks every 30°, direction labels at the 8 compass points.
    let dirs: [(f64, &str); 8] = [
        (0.0, "N"),
        (45.0, "NE"),
        (90.0, "E"),
        (135.0, "SE"),
        (180.0, "S"),
        (225.0, "SW"),
        (270.0, "W"),
        (315.0, "NW"),
    ];
    for az in (0..360).step_by(30) {
        let v0 = scene.altaz_j2000(az as f64, 0.0);
        let v1 = scene.altaz_j2000(az as f64, 2.0);
        let (Some(p0), Some(p1)) = (
            proj.project(v0).map(to_local),
            proj.project(v1).map(to_local),
        ) else {
            continue;
        };
        if p0.x < 6.0 || p0.x > w - 6.0 || p0.y < 6.0 || p0.y > h - 6.0 {
            continue;
        }
        let dx = p1.x - p0.x;
        let dy = p1.y - p0.y;
        let len = (dx.hypot(dy)).max(1e-3);
        let nx = -dy / len * 4.0;
        let ny = dx / len * 4.0;
        c.line(
            Point::new(p0.x - nx, p0.y - ny),
            Point::new(p0.x + nx, p0.y + ny),
            theme.horizon_line,
            1.5,
        );
    }
    for &(az, name) in &dirs {
        let v0 = scene.altaz_j2000(az, 0.0);
        let v1 = scene.altaz_j2000(az, 2.0);
        let (Some(p0), Some(p1)) = (
            proj.project(v0).map(to_local),
            proj.project(v1).map(to_local),
        ) else {
            continue;
        };
        let len = (p1.x - p0.x).hypot(p1.y - p0.y).max(1e-3);
        let nx = -(p1.y - p0.y) / len * 6.0;
        let ny = (p1.x - p0.x) / len * 6.0;
        let bw = name.len() as f32 * 7.0 + 4.0;
        let cx = (p0.x + nx - bw * 0.5).clamp(2.0, w - bw - 2.0);
        let cy = (p0.y + ny - 13.0).clamp(2.0, h - 15.0);
        if p0.x < -600.0 || p0.x > w + 600.0 || p0.y < -600.0 || p0.y > h + 600.0 {
            continue;
        }
        let cand = LabelBox {
            x: cx,
            y: cy,
            w: bw,
            h: 13.0,
        };
        if label_fits(boxes, cand) {
            boxes.push(cand);
            draw_label(
                c,
                Point::new(cx, cy),
                name,
                11.0,
                theme.horizon_line,
                true,
                bw,
                13.0,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use asteria_core::ViewState;

    fn scene_facing(az: f64, alt: f64) -> ChartScene {
        let mut scene = ChartScene::default();
        scene.view = ViewState::horizontal(az, alt, 60.0);
        scene.jd_utc = 2461312.0;
        scene.observer = Observer {
            latitude_deg: -29.91,
            longitude_deg: -71.25,
            elevation_m: 28.0,
        };
        scene
    }

    #[test]
    fn compass_points_to_observer_north_horizon() {
        // Facing due East: true North is 90 degrees to the left.
        let east = scene_facing(90.0, 0.0);
        let (ux, uy) = compass_direction(&east, &east.projection()).unwrap();
        assert!(ux < -0.99 && uy.abs() < 0.05, "east: ({ux}, {uy})");

        // Facing North while tilted 30 degrees up: the north horizon is below center.
        let north_up = scene_facing(0.0, 30.0);
        let (ux, uy) = compass_direction(&north_up, &north_up.projection()).unwrap();
        assert!(uy > 0.9 && ux.abs() < 0.05, "north-up: ({ux}, {uy})");
    }

    #[test]
    fn theme_compass_colors_match_spec() {
        assert_eq!(Theme::new(ThemeKind::Screen).compass.css(), "#fdac6a");
        assert_eq!(Theme::new(ThemeKind::NightVision).compass.css(), "#ff2222");
        assert_eq!(Theme::new(ThemeKind::Print).compass.css(), "#333333");
    }
}
