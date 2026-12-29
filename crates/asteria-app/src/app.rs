#![allow(clippy::field_reassign_with_default)]
use crate::config::{Annotations, ConfigDir, Location, Optics, Prefs};
use crate::ui;
use asteria_core::compass::{
    altaz_of_j2000, auto_altitude_deg, enu_basis, enu_to_j2000, shortest_az_delta, ViewFrame,
    ViewState,
};
use asteria_core::coords::{julian_date, xyz_to_radec, Observer};
use asteria_core::ephemeris::{body_position, Body, BodyPosition};
use asteria_core::observing::{HorizonProfile, NightWindow};
use asteria_core::projection::{Orientation, ProjectionKind};
use asteria_core::CatalogSet;
use asteria_render::canvas::{EguiCanvas, Point};
use asteria_render::chart::{
    query_visible, render_chart, ChartScene, LayerFlags, RenderStats, ReticleSet, VisibleSky,
};
use asteria_render::theme::{Theme, ThemeKind};
use chrono::Utc;
use egui::{Color32, Key, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use glam::DVec3;
use std::sync::Arc;
use std::time::Instant;

macro_rules! icon {
    ($name:literal, $tint:expr) => {
        egui::Image::new(egui::include_image!(concat!(
            "../assets/icons/",
            $name,
            ".svg"
        )))
        .fit_to_exact_size(egui::vec2(20.0, 20.0))
        .tint($tint)
    };
}

#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    FinderChart,
    TonightsBest,
    Locations,
    DateTime,
    Optics,
    Horizon,
    Annotations,
    Ephemeris,
    HelpGuide,
    Shortcuts,
    About,
    Search,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompassDir {
    N,
    E,
    S,
    W,
    Z,
}

impl CompassDir {
    pub fn azimuth(self) -> f64 {
        match self {
            Self::N => 0.0,
            Self::E => 90.0,
            Self::S => 180.0,
            Self::W => 270.0,
            Self::Z => 0.0,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::N => "N",
            Self::E => "E",
            Self::S => "S",
            Self::W => "W",
            Self::Z => "Z",
        }
    }
}

#[derive(Clone, Debug)]
struct ViewSnapshot {
    view: ViewState,
    layers: LayerFlags,
    star_mag_limit: f64,
    dso_mag_limit: f64,
    inspector: Option<InspectorState>,
    compass: Option<CompassDir>,
}

impl ViewSnapshot {
    fn capture(app: &AsteriaApp) -> Self {
        Self {
            view: app.view,
            layers: app.layers,
            star_mag_limit: app.prefs.star_mag_limit,
            dso_mag_limit: app.prefs.dso_mag_limit,
            inspector: app.inspector.clone(),
            compass: app.compass,
        }
    }
    fn restore(self, app: &mut AsteriaApp) {
        app.view = self.view;
        app.layers = self.layers;
        app.prefs.star_mag_limit = self.star_mag_limit;
        app.prefs.dso_mag_limit = self.dso_mag_limit;
        app.inspector = self.inspector;
        app.compass = self.compass;
        app.anim = None;
    }
}

#[derive(Clone, Debug)]
struct ViewAnimation {
    from: ViewState,
    to: ViewState,
    start: Instant,
}

impl ViewAnimation {
    fn new(from: ViewState, to: ViewState) -> Self {
        Self {
            from,
            to,
            start: Instant::now(),
        }
    }
    fn interpolate(&self, t: f64, jd: f64, obs: &Observer) -> ViewState {
        let to_h = |v: ViewState| -> (f64, f64) {
            match v.frame {
                ViewFrame::Horizontal { az_deg, alt_deg } => (az_deg, alt_deg),
                ViewFrame::Equatorial { .. } => altaz_of_j2000(v.center_j2000(jd, obs), jd, obs),
            }
        };
        let (a0, h0) = to_h(self.from);
        let (a1, h1) = to_h(self.to);
        let az = (a0 + shortest_az_delta(a0, a1) * t).rem_euclid(360.0);
        let alt = h0 + (h1 - h0) * t;
        ViewState {
            frame: ViewFrame::Horizontal {
                az_deg: az,
                alt_deg: alt,
            },
            fov_deg: self.from.fov_deg + (self.to.fov_deg - self.from.fov_deg) * t,
            orientation: self.to.orientation,
            projection: self.to.projection,
        }
    }
}

#[derive(Clone, Debug)]
pub struct HoverInfo {
    pub label: String,
    pub sub: String,
    pub ra_deg: f64,
    pub dec_deg: f64,
    pub az_deg: f64,
    pub alt_deg: f64,
}

#[derive(Clone, Debug)]
pub enum InspectorTarget {
    Catalog(String),
    Star { catalog_id: u32, label: String },
    Dso { meta_offset: u32, label: String },
    Body(Body),
}

#[derive(Clone, Debug)]
pub struct InspectorState {
    pub target: InspectorTarget,
    pub notes_tab: bool,
    pub note_title: String,
    pub note_body: String,
}

impl InspectorState {
    pub fn catalog(query: impl Into<String>) -> Self {
        Self {
            target: InspectorTarget::Catalog(query.into()),
            notes_tab: false,
            note_title: String::new(),
            note_body: String::new(),
        }
    }
    pub fn star(catalog_id: u32, label: impl Into<String>) -> Self {
        Self {
            target: InspectorTarget::Star {
                catalog_id,
                label: label.into(),
            },
            notes_tab: false,
            note_title: String::new(),
            note_body: String::new(),
        }
    }
    pub fn dso(meta_offset: u32, label: impl Into<String>) -> Self {
        Self {
            target: InspectorTarget::Dso {
                meta_offset,
                label: label.into(),
            },
            notes_tab: false,
            note_title: String::new(),
            note_body: String::new(),
        }
    }
    pub fn body(body: Body) -> Self {
        Self {
            target: InspectorTarget::Body(body),
            notes_tab: false,
            note_title: String::new(),
            note_body: String::new(),
        }
    }
    pub fn query_string(&self) -> String {
        match &self.target {
            InspectorTarget::Catalog(q) => q.clone(),
            InspectorTarget::Star { label, .. } | InspectorTarget::Dso { label, .. } => {
                label.clone()
            }
            InspectorTarget::Body(b) => b.name().into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Picked {
    pub label: String,
    pub sub: String,
    pub target: InspectorTarget,
    pub v: DVec3,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PreviewKey {
    pub view: asteria_core::compass::ViewState,
    pub observer: asteria_core::coords::Observer,
    pub jd_utc: f64,
    pub width: f64,
    pub height: f64,
    pub star_mag_limit: f64,
    pub dso_mag_limit: f64,
}

#[derive(Default)]
pub struct ChartExportState {
    pub title: String,
    pub center_ra_hms: String,
    pub center_dec_dms: String,
    pub use_target_center: bool,
    pub fov_deg: f64,
    pub projection: String,
    pub orientation: String,
    pub star_mag: f64,
    pub dso_mag: f64,
    pub telrad: bool,
    pub eyepiece: bool,
    pub ticks: bool,
    pub compass_key: bool,
    pub page: String,
    pub landscape: bool,
    pub margin_mm: f32,
    pub dest: String,
    pub status: String,
    pub preview_cache: Option<(
        PreviewKey,
        asteria_render::chart::VisibleSky,
        Vec<asteria_core::ephemeris::BodyPosition>,
    )>,
}

pub struct AsteriaApp {
    pub catalog: Arc<CatalogSet>,
    pub cfg: ConfigDir,
    pub prefs: Prefs,
    pub locations: Vec<Location>,
    pub optics: Optics,
    pub horizon: HorizonProfile,
    pub annotations: Annotations,
    pub layers: LayerFlags,
    pub reticles: ReticleSet,
    pub view: ViewState,
    pub compass: Option<CompassDir>,
    pub last_direction: f64,
    prev_view: Option<ViewSnapshot>,
    anim: Option<ViewAnimation>,
    pub zoom_box_armed: bool,
    pub zoom_drag: Option<(Pos2, Pos2)>,
    pub last_sky_size: (f32, f32),
    pub dialog: Option<Dialog>,
    pub help_page: usize,
    pub help_anchor: String,
    pub shortcut_filter: String,
    pub inspector: Option<InspectorState>,
    pub body_rts_cache: Option<(Body, i64, asteria_core::observing::RiseTransitSet)>,
    pub search_query: String,
    pub search_focus_pending: bool,
    pub date_input: String,
    pub chart: ChartExportState,
    pub playing: bool,
    pub time_speed: f64,
    pub status_msg: String,
    pub hovered: Option<HoverInfo>,
    pub context_pos: Option<Pos2>,
    pub measure_start: Option<DVec3>,
    pub measured_sep_deg: Option<f64>,
    pub planning_cache: Option<(
        Option<NightWindow>,
        Vec<asteria_core::observing::BestObject>,
    )>,
    pub sky_cache: VisibleSky,
    pub cache_key: (u64, i32, i32),
    pub bodies_cache: Vec<BodyPosition>,
    pub bodies_stamp: u64,
    pub last_stats: RenderStats,
    pub show_fullscreen: bool,
}

impl AsteriaApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let cfg = ConfigDir::resolve();
        let prefs = cfg.load_prefs();
        let cat_dir =
            asteria_core::catalog::find_catalog_dir().unwrap_or_else(|| cfg.root.join("catalogs"));
        let catalog = Arc::new(CatalogSet::open(&cat_dir).unwrap_or_else(|e| {
            eprintln!("Asteria catalog load failed: {e}");
            std::process::exit(2);
        }));
        let mut prefs = prefs;
        prefs.jd_utc = julian_date(Utc::now());
        prefs.machine_tz = crate::timezone::machine_timezone();
        if prefs.timezone == crate::timezone::MACHINE
            && prefs.machine_tz.abbrev == "UTC"
            && prefs.machine_tz.offset_secs == 0
        {
            prefs.timezone = crate::timezone::FOLLOW_LOCATION.into();
        }
        cfg.save_prefs(&prefs);
        let mut app = Self {
            catalog,
            cfg: cfg.clone(),
            view: prefs.view,
            prefs,
            locations: cfg.load_locations(),
            optics: cfg.load_optics(),
            horizon: cfg.load_horizon(),
            annotations: cfg.load_annotations(),
            layers: LayerFlags::default(),
            reticles: ReticleSet {
                telrad: false,
                eyepiece: false,
                eyepiece_fov_deg: 1.0,
            },
            compass: None,
            last_direction: 0.0,
            prev_view: None,
            anim: None,
            zoom_box_armed: false,
            zoom_drag: None,
            last_sky_size: (1000.0, 600.0),
            dialog: None,
            help_page: 0,
            help_anchor: String::new(),
            shortcut_filter: String::new(),
            inspector: None,
            body_rts_cache: None,
            search_query: String::new(),
            search_focus_pending: false,
            date_input: String::new(),
            chart: ChartExportState {
                title: "M42 - Orion Nebula".into(),
                center_ra_hms: "05h35m17s".into(),
                center_dec_dms: "-05°23'28\"".into(),
                use_target_center: true,
                fov_deg: 5.0,
                projection: "Gnomonic".into(),
                orientation: "Normal".into(),
                star_mag: 10.5,
                dso_mag: 11.0,
                telrad: true,
                eyepiece: true,
                ticks: true,
                compass_key: true,
                page: "Letter".into(),
                landscape: true,
                margin_mm: 12.0,
                dest: String::new(),
                status: String::new(),
                preview_cache: None,
            },
            playing: false,
            time_speed: 60.0,
            status_msg: String::new(),
            hovered: None,
            context_pos: None,
            measure_start: None,
            measured_sep_deg: None,
            planning_cache: None,
            sky_cache: VisibleSky::default(),
            cache_key: (0, 0, 0),
            bodies_cache: Vec::new(),
            bodies_stamp: 0,
            last_stats: RenderStats::default(),
            show_fullscreen: false,
        };
        app.layers.constellation_boundaries = false;
        app.reticles.eyepiece_fov_deg = app.eyepiece_fov();
        let _ = cc;
        app
    }

    pub fn observer(&self) -> Observer {
        Observer {
            latitude_deg: self.prefs.latitude_deg,
            longitude_deg: self.prefs.longitude_deg,
            elevation_m: self.prefs.elevation_m,
        }
    }
    pub fn time_text(&self) -> String {
        crate::coords_time(self.prefs.jd_utc, &self.prefs, &self.locations)
    }

    pub fn theme_kind(&self) -> ThemeKind {
        ThemeKind::from_name(&self.prefs.theme)
    }
    pub fn eyepiece_fov(&self) -> f64 {
        self.optics
            .telescopes
            .first()
            .zip(self.optics.eyepieces.first())
            .map(|(t, e)| self.optics.eyepiece_true_fov(t, e))
            .unwrap_or(1.0)
    }

    pub fn scene(&self, show_frame: bool) -> ChartScene {
        let mut scene = ChartScene::default();
        scene.view = self.view;
        scene.width_px = self.last_sky_size.0 as f64;
        scene.height_px = self.last_sky_size.1 as f64;
        scene.star_mag_limit = self.prefs.star_mag_limit;
        scene.dso_mag_limit = self.prefs.dso_mag_limit;
        scene.theme = self.theme_kind();
        scene.layers = self.layers;
        scene.reticles = self.reticles;
        scene.jd_utc = self.prefs.jd_utc;
        scene.observer = self.observer();
        scene.location_label = self.prefs.location_name.clone();
        scene.horizon = self.horizon.clone();
        scene.markers = self.annotations.marker.clone();
        scene.show_frame = show_frame;
        scene.title = self
            .inspector
            .as_ref()
            .map(|i| i.query_string())
            .unwrap_or_default();
        scene
    }

    pub fn step_days(&self) -> f64 {
        match self.prefs.step_unit.as_str() {
            "minute" => self.prefs.step_amount / 1440.0,
            "hour" => self.prefs.step_amount / 24.0,
            "sidereal day" => self.prefs.step_amount * 0.9972696,
            _ => self.prefs.step_amount,
        }
    }

    pub fn open_dialog(&mut self, dlg: Dialog) {
        match dlg {
            Dialog::DateTime => {
                self.date_input = asteria_core::coords::datetime_from_jd(self.prefs.jd_utc)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string();
            }
            Dialog::HelpGuide => {
                self.help_page = 0;
                self.help_anchor.clear();
            }
            Dialog::Shortcuts => self.shortcut_filter.clear(),
            _ => {}
        }
        self.search_focus_pending = matches!(dlg, Dialog::Search);
        self.dialog = Some(dlg);
    }

    fn save_prefs(&self) {
        let mut p = self.prefs.clone();
        p.view = self.view;
        self.cfg.save_prefs(&p);
    }

    fn center_key(&self, w: u32, h: u32) -> (u64, i32, i32) {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let bits = |v: f64| v.to_bits();
        bits(self.view.fov_deg).hash(&mut hasher);
        bits(self.prefs.star_mag_limit).hash(&mut hasher);
        bits(self.prefs.dso_mag_limit).hash(&mut hasher);
        bits((self.prefs.jd_utc * 1440.0).round()).hash(&mut hasher);
        bits(self.prefs.latitude_deg).hash(&mut hasher);
        bits(self.prefs.longitude_deg).hash(&mut hasher);
        match self.view.frame {
            ViewFrame::Equatorial { ra_deg, dec_deg } => {
                bits(ra_deg).hash(&mut hasher);
                bits(dec_deg).hash(&mut hasher);
            }
            ViewFrame::Horizontal { az_deg, alt_deg } => {
                bits(az_deg).hash(&mut hasher);
                bits(alt_deg).hash(&mut hasher);
            }
        }
        (hasher.finish(), w as i32, h as i32)
    }

    pub fn ensure_cache(&mut self, w: f32, h: f32) {
        let key = self.center_key(w as u32, h as u32);
        if key != self.cache_key {
            let scene = self.scene(false);
            self.sky_cache = query_visible(&self.catalog, &scene, w as f64, h as f64);
            self.cache_key = key;
        }
        let bkey = (self.prefs.jd_utc * 1440.0).round().to_bits();
        if self.bodies_stamp != bkey {
            let jd = self.prefs.jd_utc;
            self.bodies_cache = Body::ALL.iter().map(|&b| body_position(b, jd)).collect();
            self.bodies_stamp = bkey;
        }
    }

    pub fn compass_view(&mut self, dir: CompassDir) {
        if self.compass.is_none() {
            self.prev_view = Some(ViewSnapshot::capture(self));
        }
        self.compass = Some(dir);
        let (w, h) = self.last_sky_size;
        let (az, alt, fov) = match dir {
            CompassDir::N | CompassDir::E | CompassDir::S | CompassDir::W => {
                let az = dir.azimuth();
                self.last_direction = az;
                (az, auto_altitude_deg(100.0, w as f64, h as f64), 100.0)
            }
            CompassDir::Z => (self.last_direction, 90.0, 180.0),
        };
        let obs = self.observer();
        let from = match self.view.frame {
            ViewFrame::Horizontal { .. } => self.view,
            ViewFrame::Equatorial { .. } => {
                let (a0, h0) = altaz_of_j2000(
                    self.view.center_j2000(self.prefs.jd_utc, &obs),
                    self.prefs.jd_utc,
                    &obs,
                );
                ViewState {
                    frame: ViewFrame::Horizontal {
                        az_deg: a0,
                        alt_deg: h0,
                    },
                    fov_deg: self.view.fov_deg,
                    orientation: Orientation::Normal,
                    projection: ProjectionKind::Stereographic,
                }
            }
        };
        let to = ViewState::horizontal(az, alt, fov);
        self.anim = Some(ViewAnimation::new(from, to));
        self.layers.horizon_mask = true;
        self.layers.horizon_line = true;
        self.layers.grid_az = true;
        self.layers.grid_eq = false;
        self.layers.compass_labels = true;
        self.layers.reticles = false;
        self.prefs.star_mag_limit = self.prefs.star_mag_limit.min(5.5);
        self.prefs.dso_mag_limit = self.prefs.dso_mag_limit.min(8.0);
        self.inspector = None;
        self.save_prefs();
    }

    pub fn back(&mut self) {
        if let Some(snap) = self.prev_view.take() {
            snap.restore(self);
            self.anim = None;
            self.save_prefs();
        }
    }

    fn pan_compass(&mut self, dx: f64, dy: f64) {
        if let ViewFrame::Horizontal { az_deg, alt_deg } = self.view.frame {
            let (w, h) = self.last_sky_size;
            let proj =
                self.view
                    .projection(w as f64, h as f64, self.prefs.jd_utc, &self.observer());
            let dpp = proj.degrees_per_pixel();
            let cos_alt = alt_deg.to_radians().cos().max(0.15);
            let az = (az_deg - dx * dpp / cos_alt).rem_euclid(360.0);
            let alt = (alt_deg + dy * dpp).clamp(-90.0, 90.0);
            self.view.frame = ViewFrame::Horizontal {
                az_deg: az,
                alt_deg: alt,
            };
            self.compass = None;
            self.anim = None;
            self.save_prefs();
        }
    }

    fn pan_by(&mut self, dx: f64, dy: f64, w: f64, h: f64) {
        if matches!(self.view.frame, ViewFrame::Horizontal { .. }) {
            self.pan_compass(dx, dy);
            return;
        }
        let mut proj = self.scene(false).projection();
        proj.pan_by_pixels(dx, dy);
        let (ra, dec) = xyz_to_radec(proj.center);
        self.view.frame = ViewFrame::Equatorial {
            ra_deg: ra,
            dec_deg: dec,
        };
        self.save_prefs();
        let _ = w;
        let _ = h;
    }

    fn zoom_at(&mut self, factor: f64, cursor: Option<Pos2>, rect: Rect) {
        let old_fov = self.view.fov_deg;
        let new_fov = (old_fov * factor).clamp(0.05, 180.0);
        if matches!(self.view.frame, ViewFrame::Horizontal { .. }) {
            self.view.fov_deg = new_fov;
            self.compass = None;
            self.anim = None;
            self.save_prefs();
            return;
        }
        if let Some(pos) = cursor {
            let cx = rect.center().x;
            let cy = rect.center().y;
            let dx = pos.x - cx;
            let dy = cy - pos.y;
            let proj = self.scene(false).projection();
            let anchor = proj.unproject(dx as f64, dy as f64);
            self.view.fov_deg = new_fov;
            let new_proj = self.scene(false).projection();
            let after = new_proj.unproject(dx as f64, dy as f64);
            let target = anchor - new_proj.center * anchor.dot(new_proj.center);
            let delta = target - (after - new_proj.center * after.dot(new_proj.center));
            let new_center = (new_proj.center + delta * (new_fov / old_fov)).normalize();
            let (ra, dec) = xyz_to_radec(new_center);
            self.view.frame = ViewFrame::Equatorial {
                ra_deg: ra,
                dec_deg: dec,
            };
        } else {
            self.view.fov_deg = new_fov;
        }
        self.save_prefs();
    }

    pub fn center_on(&mut self, xyz: DVec3) {
        let (ra, dec) = xyz_to_radec(xyz);
        self.view.frame = ViewFrame::Equatorial {
            ra_deg: ra,
            dec_deg: dec,
        };
        self.compass = None;
        self.anim = None;
        self.save_prefs();
    }

    fn pick_object(&self, pos: Pos2, rect: Rect) -> Option<Picked> {
        let scene = self.scene(false);
        let proj = scene.projection();
        let local = pointer_local(pos, rect);
        let cx = rect.width() * 0.5;
        let cy = rect.height() * 0.5;
        let mut best: Option<(f32, Picked)> = None;
        let consider = |dist: f32, picked: Picked, best: &mut Option<(f32, Picked)>| {
            if dist > 16.0 {
                return;
            }
            if best.as_ref().is_none_or(|b| dist < b.0) {
                *best = Some((dist, picked));
            }
        };
        for (r, m) in &self.sky_cache.dsos {
            let v = DVec3::from_array(r.xyz.map(|x| x as f64)).normalize();
            if let Some((px, py)) = proj.project(v) {
                let d = ((cx + px as f32 - local.x).powi(2) + (cy - py as f32 - local.y).powi(2))
                    .sqrt();
                let label = m
                    .as_ref()
                    .map(|x| {
                        if !x.name.is_empty() {
                            x.name.clone()
                        } else {
                            x.desig.clone()
                        }
                    })
                    .unwrap_or_else(|| "DSO".into());
                consider(
                    d,
                    Picked {
                        label: label.clone(),
                        sub: format!("mag {:.1}", r.v_mag_milli as f64 / 1000.0),
                        target: InspectorTarget::Dso {
                            meta_offset: r.meta_offset,
                            label,
                        },
                        v,
                    },
                    &mut best,
                );
            }
        }
        for (r, m) in &self.sky_cache.stars {
            let v = DVec3::from_array(r.xyz.map(|x| x as f64)).normalize();
            if let Some((px, py)) = proj.project(v) {
                let d = ((cx + px as f32 - local.x).powi(2) + (cy - py as f32 - local.y).powi(2))
                    .sqrt();
                let label = m
                    .as_ref()
                    .map(|x| x.name.clone())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| asteria_core::schema::format_catalog_id(r.catalog_id));
                consider(
                    d,
                    Picked {
                        label: label.clone(),
                        sub: format!("mag {:.2}", r.v_mag_milli as f64 / 1000.0),
                        target: InspectorTarget::Star {
                            catalog_id: r.catalog_id,
                            label,
                        },
                        v,
                    },
                    &mut best,
                );
            }
        }
        for b in &self.bodies_cache {
            if let Some((px, py)) = proj.project(b.xyz_j2000) {
                let d = ((cx + px as f32 - local.x).powi(2) + (cy - py as f32 - local.y).powi(2))
                    .sqrt();
                consider(
                    d,
                    Picked {
                        label: b.body.name().into(),
                        sub: format!("mag {:.1}", b.magnitude),
                        target: InspectorTarget::Body(b.body),
                        v: b.xyz_j2000,
                    },
                    &mut best,
                );
            }
        }
        best.map(|(_, picked)| picked)
    }

    fn hover_info(&self, pos: Pos2, rect: Rect) -> Option<HoverInfo> {
        let scene = self.scene(false);
        let proj = scene.projection();
        let local = pointer_local(pos, rect);
        let v = proj.unproject(
            (local.x - rect.width() * 0.5) as f64,
            (local.y - rect.height() * 0.5) as f64,
        );
        let (ra, dec) = xyz_to_radec(v);
        let (az, alt) = altaz_of_j2000(v, self.prefs.jd_utc, &self.observer());
        let picked = self.pick_object(pos, rect);
        Some(HoverInfo {
            label: picked.as_ref().map(|x| x.label.clone()).unwrap_or_default(),
            sub: picked.as_ref().map(|x| x.sub.clone()).unwrap_or_default(),
            ra_deg: ra,
            dec_deg: dec,
            az_deg: az,
            alt_deg: alt,
        })
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.dialog = None;
            self.inspector = None;
            self.measure_start = None;
            self.zoom_box_armed = false;
            return;
        }
        if ctx.memory(|m| m.focused().is_some()) {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F1)) {
            if self.dialog == Some(Dialog::HelpGuide) {
                self.dialog = None;
            } else {
                self.open_dialog(Dialog::HelpGuide);
            }
            return;
        }
        if ctx.input(|i| {
            i.key_pressed(Key::Questionmark)
                || (i.modifiers.shift && i.key_pressed(Key::Slash))
                || (i.modifiers.ctrl && i.key_pressed(Key::Slash))
        }) {
            if self.dialog == Some(Dialog::Shortcuts) {
                self.dialog = None;
            } else {
                self.open_dialog(Dialog::Shortcuts);
            }
            return;
        }
        if self.dialog == Some(Dialog::HelpGuide) {
            if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
                self.help_page = self.help_page.saturating_sub(1);
            }
            if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
                self.help_page = (self.help_page + 1).min(crate::help::CHAPTER_HTML.len() - 1);
            }
            return;
        }
        if self.dialog == Some(Dialog::Shortcuts) {
            return;
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::F)) {
            self.open_dialog(Dialog::Search);
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::P)) {
            self.dialog = Some(Dialog::FinderChart);
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::Home)) {
            self.prefs.jd_utc -= 1.0;
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::End)) {
            self.prefs.jd_utc += 1.0;
        }
        if ctx.input(|i| i.key_pressed(Key::Backspace)) {
            self.back();
        }
        if ctx.input(|i| i.key_pressed(Key::N)) {
            self.prefs.jd_utc = julian_date(Utc::now());
        }
        if ctx.input(|i| i.key_pressed(Key::OpenBracket)) {
            self.prefs.jd_utc -= self.step_days();
        }
        if ctx.input(|i| i.key_pressed(Key::CloseBracket)) {
            self.prefs.jd_utc += self.step_days();
        }
        if ctx.input(|i| !i.modifiers.alt && i.key_pressed(Key::E)) {
            self.compass_view(CompassDir::E);
        }
        if ctx.input(|i| !i.modifiers.alt && i.key_pressed(Key::S)) {
            self.compass_view(CompassDir::S);
        }
        if ctx.input(|i| !i.modifiers.alt && i.key_pressed(Key::W)) {
            self.compass_view(CompassDir::W);
        }
        if ctx.input(|i| !i.modifiers.alt && i.key_pressed(Key::Z)) {
            self.compass_view(CompassDir::Z);
        }
        if ctx.input(|i| i.key_pressed(Key::Space)) {
            self.playing = !self.playing;
        }
        if ctx.input(|i| i.modifiers.alt && i.modifiers.shift && i.key_pressed(Key::S)) {
            self.prefs.star_mag_limit = (self.prefs.star_mag_limit - 0.5).clamp(2.0, 13.0);
        }
        if ctx.input(|i| i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::S)) {
            self.prefs.star_mag_limit = (self.prefs.star_mag_limit + 0.5).clamp(2.0, 13.0);
        }
        if ctx.input(|i| i.modifiers.alt && i.modifiers.shift && i.key_pressed(Key::D)) {
            self.prefs.dso_mag_limit = (self.prefs.dso_mag_limit - 0.5).clamp(3.0, 15.0);
        }
        if ctx.input(|i| i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::D)) {
            self.prefs.dso_mag_limit = (self.prefs.dso_mag_limit + 0.5).clamp(3.0, 15.0);
        }
        if ctx.input(|i| i.key_pressed(Key::R)) {
            self.view.fov_deg = 60.0;
            self.compass = None;
        }
        if ctx.input(|i| i.key_pressed(Key::F)) {
            self.view.orientation = if self.view.orientation == Orientation::Mirrored {
                Orientation::Normal
            } else {
                Orientation::Mirrored
            };
            self.compass = None;
        }
        if ctx.input(|i| i.key_pressed(Key::I)) {
            self.view.orientation = if self.view.orientation == Orientation::Rotated180 {
                Orientation::Normal
            } else {
                Orientation::Rotated180
            };
            self.compass = None;
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::G)) {
            self.layers.grid_eq = !self.layers.grid_eq;
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::A)) {
            self.layers.grid_az = !self.layers.grid_az;
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::H)) {
            self.layers.horizon_line = !self.layers.horizon_line;
        }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(Key::T)) {
            self.prefs.theme = match self.prefs.theme.as_str() {
                "Screen" => "Night Vision",
                "Night Vision" => "Print",
                _ => "Screen",
            }
            .to_string();
        }
        if ctx.input(|i| i.key_pressed(Key::Equals) || i.key_pressed(Key::Plus)) {
            self.zoom_at(
                0.7,
                None,
                Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)),
            );
        }
        if ctx.input(|i| i.key_pressed(Key::Minus)) {
            self.zoom_at(
                1.4,
                None,
                Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0)),
            );
        }
        let pan = 0.1 * self.view.fov_deg;
        if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) {
            self.pan_by(pan, 0.0, 800.0, 600.0);
        }
        if ctx.input(|i| i.key_pressed(Key::ArrowRight)) {
            self.pan_by(-pan, 0.0, 800.0, 600.0);
        }
        if ctx.input(|i| i.key_pressed(Key::ArrowUp)) {
            self.pan_by(0.0, -pan, 800.0, 600.0);
        }
        if ctx.input(|i| i.key_pressed(Key::ArrowDown)) {
            self.pan_by(0.0, pan, 800.0, 600.0);
        }
    }
}

impl eframe::App for AsteriaApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_shortcuts(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.playing {
            let dt = ctx.input(|i| i.predicted_dt) as f64;
            self.prefs.jd_utc += dt * self.time_speed / 86_400.0;
        }
        if let Some(anim) = self.anim.clone() {
            let t = (anim.start.elapsed().as_secs_f64() / 0.3).clamp(0.0, 1.0);
            self.view = anim.interpolate(t, self.prefs.jd_utc, &self.observer());
            if t >= 1.0 {
                self.view = anim.to;
                self.anim = None;
            }
            self.prefs.view = self.view;
            ctx.request_repaint();
        }

        let theme_kind = self.theme_kind();
        let nv = theme_kind == ThemeKind::NightVision;
        let is_print = theme_kind == ThemeKind::Print;
        let theme = Theme::new(theme_kind);
        let egui_theme = if is_print {
            egui::Theme::Light
        } else {
            egui::Theme::Dark
        };
        let mut style = (*ctx.style_of(egui_theme)).clone();
        let text_col = theme.dock_text.egui();
        let (inactive_bg, hovered_bg, active_bg, sel_bg, extreme_bg) = if nv {
            (
                Color32::from_rgb(38, 0, 0),
                Color32::from_rgb(60, 0, 0),
                Color32::from_rgb(82, 0, 0),
                Color32::from_rgb(75, 0, 0),
                Color32::from_rgb(18, 0, 0),
            )
        } else if is_print {
            (
                Color32::from_rgb(220, 224, 230),
                Color32::from_rgb(202, 208, 218),
                Color32::from_rgb(180, 192, 210),
                Color32::from_rgb(176, 198, 232),
                Color32::WHITE,
            )
        } else {
            (
                Color32::from_rgb(48, 56, 70),
                Color32::from_rgb(64, 74, 92),
                Color32::from_rgb(82, 102, 138),
                Color32::from_rgb(60, 90, 140),
                Color32::from_rgb(28, 32, 38),
            )
        };
        style.visuals.window_fill = theme.chrome.egui();
        style.visuals.panel_fill = theme.dock_bg.egui();
        style.visuals.extreme_bg_color = extreme_bg;
        style.visuals.override_text_color = Some(text_col);
        style.visuals.widgets.noninteractive.bg_fill = theme.dock_bg.egui();
        style.visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, text_col);
        style.visuals.widgets.inactive.bg_fill = inactive_bg;
        style.visuals.widgets.inactive.weak_bg_fill = inactive_bg;
        style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, text_col);
        style.visuals.widgets.hovered.bg_fill = hovered_bg;
        style.visuals.widgets.hovered.weak_bg_fill = hovered_bg;
        style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, text_col);
        style.visuals.widgets.active.bg_fill = active_bg;
        style.visuals.widgets.active.weak_bg_fill = active_bg;
        style.visuals.widgets.active.fg_stroke = Stroke::new(1.5, text_col);
        style.visuals.selection.bg_fill = sel_bg;
        style.visuals.selection.stroke = Stroke::new(1.0, text_col);
        style.visuals.hyperlink_color = text_col;
        ctx.set_theme(egui_theme);
        ctx.set_style_of(egui_theme, style);

        egui::Panel::top("menubar")
            .frame(egui::Frame::NONE.fill(theme.dock_bg.egui()))
            .show(ui, |ui| {
                egui::MenuBar::new().ui(ui, |ui| {
                    ui.menu_button("File", |ui| {
                        if ui.button("New (reset view)").clicked() {
                            self.prefs = Prefs::default();
                            self.view = self.prefs.view;
                            self.dialog = None;
                            ui.close();
                        }
                        if ui.button("Export Finder Chart…  (Ctrl+P)").clicked() {
                            self.dialog = Some(Dialog::FinderChart);
                            ui.close();
                        }
                        if ui.button("Print").clicked() {
                            self.dialog = Some(Dialog::FinderChart);
                            self.chart.dest = "PRINT".into();
                            ui.close();
                        }
                        if ui.button("Quit").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                    ui.menu_button("View", |ui| {
                        for kind in [ThemeKind::Screen, ThemeKind::NightVision, ThemeKind::Print] {
                            if ui.radio(theme_kind == kind, kind.label()).clicked() {
                                self.prefs.theme = kind.label().into();
                                self.save_prefs();
                            }
                        }
                        ui.separator();
                        for proj in ["Auto", "Gnomonic", "Stereographic"] {
                            let cur = match self.view.projection {
                                ProjectionKind::Auto => "Auto",
                                ProjectionKind::Gnomonic => "Gnomonic",
                                ProjectionKind::Stereographic => "Stereographic",
                            };
                            if ui.radio(cur == proj, proj).clicked() {
                                self.view.projection = match proj {
                                    "Gnomonic" => ProjectionKind::Gnomonic,
                                    "Stereographic" => ProjectionKind::Stereographic,
                                    _ => ProjectionKind::Auto,
                                };
                                self.save_prefs();
                            }
                        }
                        ui.separator();
                        if ui.button("Toggle Fullscreen").clicked() {
                            self.show_fullscreen = !self.show_fullscreen;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(
                                self.show_fullscreen,
                            ));
                            ui.close();
                        }
                    });
                    ui.menu_button("Insert", |ui| {
                        if ui.button("Marker at center").clicked() {
                            let center =
                                self.view.center_j2000(self.prefs.jd_utc, &self.observer());
                            let (ra, dec) = xyz_to_radec(center);
                            self.annotations.marker.push(asteria_render::chart::Marker {
                                id: uuid::Uuid::new_v4().to_string(),
                                label: "New marker".into(),
                                ra_j2000_deg: ra,
                                dec_j2000_deg: dec,
                                symbol: "Crosshair".into(),
                                color_hex: "#FFCC00".into(),
                                show_on_print: true,
                            });
                            self.cfg.save_annotations(&self.annotations);
                            self.status_msg = "Marker added at view center".into();
                            ui.close();
                        }
                        if ui.button("Manage Markers & Notes…").clicked() {
                            self.dialog = Some(Dialog::Annotations);
                            ui.close();
                        }
                    });
                    ui.menu_button("Search", |ui| {
                        if ui.button("Quick Find…  (Ctrl+F)").clicked() {
                            self.open_dialog(Dialog::Search);
                            ui.close();
                        }
                        if ui.button("Solar System Ephemeris…").clicked() {
                            self.dialog = Some(Dialog::Ephemeris);
                            ui.close();
                        }
                    });
                    ui.menu_button("Planning", |ui| {
                        if ui.button("Tonight's Best…").clicked() {
                            let start = self.prefs.jd_utc - 0.25;
                            self.planning_cache = Some(asteria_core::observing::tonights_best(
                                &self.catalog,
                                start,
                                &self.observer(),
                                self.prefs.aperture_mm,
                                self.prefs.naked_eye_limit,
                                &self.horizon,
                                25,
                            ));
                            self.dialog = Some(Dialog::TonightsBest);
                            ui.close();
                        }
                        if ui.button("Rise / Transit / Set for selected").clicked() {
                            self.inspector = Some(InspectorState::catalog(
                                self.inspector
                                    .as_ref()
                                    .map(|i| i.query_string())
                                    .unwrap_or_default(),
                            ));
                            ui.close();
                        }
                    });
                    ui.menu_button("Tools", |ui| {
                        for (label, dlg) in [
                            ("Locations…", Dialog::Locations),
                            ("Date & Time…", Dialog::DateTime),
                            ("Optics…", Dialog::Optics),
                            ("Custom Horizon…", Dialog::Horizon),
                            ("Annotations…", Dialog::Annotations),
                        ] {
                            if ui.button(label).clicked() {
                                self.open_dialog(dlg);
                                ui.close();
                            }
                        }
                    });
                    ui.menu_button("Help", |ui| {
                        if ui.button("User Guide & Tutorial  (F1)").clicked() {
                            self.open_dialog(Dialog::HelpGuide);
                            ui.close();
                        }
                        if ui.button("Keyboard Shortcuts  (?)").clicked() {
                            self.open_dialog(Dialog::Shortcuts);
                            ui.close();
                        }

                        ui.separator();
                        if ui.button("About Asteria").clicked() {
                            self.open_dialog(Dialog::About);
                            ui.close();
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(self.time_text());
                    });
                });
            });

        self.toolbar(ui, &theme);
        self.status_bar(ui, &theme);
        self.main_view(&ctx, ui, &theme);
        ui::show_dialogs(self, ui);
        if let Some(insp) = self.inspector.clone() {
            let mut open = true;
            let win_frame = egui::Frame::window(ui.style())
                .fill(theme.dock_bg.egui())
                .inner_margin(12.0)
                .stroke(Stroke::new(1.0, theme.foreground.egui()));
            let height = ui.max_rect().height() * 0.85;
            let default_pos =
                ui.max_rect().center() - egui::vec2(200.0, (height * 0.45).min(260.0));
            egui::Window::new(insp.query_string())
                .id(egui::Id::unique("object_inspector"))
                .open(&mut open)
                .movable(true)
                .resizable(true)
                .vscroll(true)
                .default_pos(default_pos)
                .default_width(400.0)
                .default_height(520.0)
                .max_height(height)
                .frame(win_frame)
                .show(&ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| ui::inspector_panel(self, ui, &insp));
                });
            if !open {
                self.inspector = None;
            }
        }
    }
}

impl AsteriaApp {
    fn toolbar(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        egui::Panel::top("toolbar")
            .frame(egui::Frame::NONE.fill(theme.dock_bg.egui()))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Location:");
                    egui::ComboBox::from_id_salt("loc_preset")
                        .selected_text(&self.prefs.location_name)
                        .width(140.0)
                        .show_ui(ui, |ui| {
                            for l in &self.locations {
                                if ui
                                    .selectable_label(self.prefs.location_name == l.name, &l.name)
                                    .clicked()
                                {
                                    self.prefs.location_name = l.name.clone();
                                    self.prefs.latitude_deg = l.latitude_deg;
                                    self.prefs.longitude_deg = l.longitude_deg;
                                    self.prefs.elevation_m = l.elevation_m;
                                    self.save_prefs();
                                }
                            }
                        });
                    ui.label(format!(
                        "{:.2}° {:.2}° {:.0}m",
                        self.prefs.latitude_deg, self.prefs.longitude_deg, self.prefs.elevation_m
                    ));
                    ui.separator();
                    ui.label(self.time_text());
                    if ui
                        .button("Now")
                        .on_hover_text("Jump to current system UTC time (N)")
                        .clicked()
                    {
                        self.prefs.jd_utc = julian_date(Utc::now());
                    }
                    ui.separator();
                    ui.label("Step:");
                    ui.add(
                        egui::DragValue::new(&mut self.prefs.step_amount)
                            .speed(0.1)
                            .range(0.01..=100.0),
                    );
                    egui::ComboBox::from_id_salt("step_unit")
                        .selected_text(&self.prefs.step_unit)
                        .show_ui(ui, |ui| {
                            for u in ["minute", "hour", "day", "sidereal day"] {
                                ui.selectable_value(&mut self.prefs.step_unit, u.to_string(), u);
                            }
                        });
                    let step_days = self.step_days();
                    let ibtn = |ui: &mut egui::Ui, name: &str, tip: &str| -> bool {
                        let source = match name {
                            "skip-back" => egui::include_image!("../assets/icons/skip-back.svg"),
                            "step-back" => egui::include_image!("../assets/icons/step-back.svg"),
                            "play" => egui::include_image!("../assets/icons/play.svg"),
                            "pause" => egui::include_image!("../assets/icons/pause.svg"),
                            "step-forward" => {
                                egui::include_image!("../assets/icons/step-forward.svg")
                            }
                            "skip-forward" => {
                                egui::include_image!("../assets/icons/skip-forward.svg")
                            }
                            "zoom-in" => egui::include_image!("../assets/icons/zoom-in.svg"),
                            "zoom-out" => egui::include_image!("../assets/icons/zoom-out.svg"),
                            _ => egui::include_image!("../assets/icons/zoom-box.svg"),
                        };
                        let img = egui::Image::new(source)
                            .fit_to_exact_size(egui::vec2(18.0, 18.0))
                            .tint(theme.dock_text.egui());
                        ui.add(egui::Button::image(img))
                            .on_hover_text(tip)
                            .clicked()
                    };
                    if ibtn(ui, "skip-back", "Previous day (Ctrl+Home)") {
                        self.prefs.jd_utc -= 1.0;
                    }
                    if ibtn(ui, "step-back", "Step back in time ([)") {
                        self.prefs.jd_utc -= step_days;
                    }
                    if ibtn(
                        ui,
                        if self.playing { "pause" } else { "play" },
                        "Play or pause time (Space)",
                    ) {
                        self.playing = !self.playing;
                    }
                    if ibtn(ui, "step-forward", "Step forward in time (])") {
                        self.prefs.jd_utc += step_days;
                    }
                    if ibtn(ui, "skip-forward", "Next day (Ctrl+End)") {
                        self.prefs.jd_utc += 1.0;
                    }
                    egui::ComboBox::from_id_salt("speed")
                        .selected_text(format!("{:.0}×", self.time_speed))
                        .width(54.0)
                        .show_ui(ui, |ui| {
                            for s in [1.0, 10.0, 60.0, 600.0, 3600.0] {
                                ui.selectable_value(&mut self.time_speed, s, format!("{s:.0}×"));
                            }
                        });
                    ui.separator();
                    if ui
                        .button("Box")
                        .on_hover_text("Reset field of view to 60° (R)")
                        .clicked()
                    {
                        self.view.fov_deg = 60.0;
                        self.compass = None;
                    }
                    if ibtn(ui, "zoom-in", "Zoom in (+)") {
                        self.zoom_at(0.7, None, ui.max_rect());
                    }
                    if ibtn(ui, "zoom-out", "Zoom out (-)") {
                        self.zoom_at(1.4, None, ui.max_rect());
                    }
                    ui.label(format!("{:.0}°", self.view.fov_deg));
                    if ui
                        .button("Flip")
                        .on_hover_text("Mirror view horizontally (F)")
                        .clicked()
                    {
                        self.view.orientation = if self.view.orientation == Orientation::Mirrored {
                            Orientation::Normal
                        } else {
                            Orientation::Mirrored
                        };
                        self.compass = None;
                    }
                    if ui
                        .button("Inv")
                        .on_hover_text("Rotate view 180° (I)")
                        .clicked()
                    {
                        self.view.orientation = if self.view.orientation == Orientation::Rotated180
                        {
                            Orientation::Normal
                        } else {
                            Orientation::Rotated180
                        };
                        self.compass = None;
                    }
                    ui.separator();
                    if ui
                        .button("S+")
                        .on_hover_text("Show fainter stars (+0.5 mag, Alt+S)")
                        .clicked()
                    {
                        self.prefs.star_mag_limit = (self.prefs.star_mag_limit + 0.5).min(13.0);
                    }
                    if ui
                        .button("S-")
                        .on_hover_text("Show brighter stars only (-0.5 mag, Alt+Shift+S)")
                        .clicked()
                    {
                        self.prefs.star_mag_limit = (self.prefs.star_mag_limit - 0.5).max(2.0);
                    }
                    if ui
                        .button("D+")
                        .on_hover_text("Show fainter deep-sky objects (+0.5 mag, Alt+D)")
                        .clicked()
                    {
                        self.prefs.dso_mag_limit = (self.prefs.dso_mag_limit + 0.5).min(15.0);
                    }
                    if ui
                        .button("D-")
                        .on_hover_text(
                            "Show brighter deep-sky objects only (-0.5 mag, Alt+Shift+D)",
                        )
                        .clicked()
                    {
                        self.prefs.dso_mag_limit = (self.prefs.dso_mag_limit - 0.5).max(3.0);
                    }
                    ui.label(format!(
                        "S:{:.1} D:{:.1}",
                        self.prefs.star_mag_limit, self.prefs.dso_mag_limit
                    ))
                    .on_hover_text("Current Star (S) and Deep-Sky Object (D) magnitude limits");
                    ui.separator();
                    ui.toggle_value(&mut self.layers.grid_eq, "Eq")
                        .on_hover_text("Toggle equatorial (RA/Dec) grid (Ctrl+G)");
                    ui.toggle_value(&mut self.layers.grid_az, "Az")
                        .on_hover_text("Toggle horizontal (Alt/Az) grid (Ctrl+A)");
                    ui.toggle_value(&mut self.layers.horizon_line, "Hor")
                        .on_hover_text("Toggle astronomical horizon line (Ctrl+H)");
                    egui::ComboBox::from_id_salt("theme_toolbar")
                        .selected_text(self.prefs.theme.clone())
                        .show_ui(ui, |ui| {
                            for t in ["Screen", "Night Vision", "Print"] {
                                ui.selectable_value(&mut self.prefs.theme, t.to_string(), t);
                            }
                        });
                });
            });
    }

    fn main_view(&mut self, ctx: &egui::Context, root_ui: &mut egui::Ui, theme: &Theme) {
        let avail = root_ui.available_size();
        let origin = root_ui.available_rect_before_wrap().min;
        let left_w = 40.0;
        let right_w = 40.0;
        let sky_rect = Rect::from_min_size(
            origin + Vec2::new(left_w, 0.0),
            Vec2::new((avail.x - left_w - right_w).max(100.0), avail.y),
        );
        let sz = (sky_rect.width(), sky_rect.height());
        if self.last_sky_size != sz {
            self.last_sky_size = sz;
            if let Some(dir) = self.compass {
                if dir != CompassDir::Z {
                    if let ViewFrame::Horizontal { az_deg, .. } = self.view.frame {
                        self.view.frame = ViewFrame::Horizontal {
                            az_deg,
                            alt_deg: auto_altitude_deg(self.view.fov_deg, sz.0 as f64, sz.1 as f64),
                        };
                        self.anim = None;
                    }
                }
            }
        }
        let left_rect = Rect::from_min_size(origin, Vec2::new(left_w, avail.y));
        let right_rect = Rect::from_min_size(
            origin + Vec2::new(avail.x - right_w, 0.0),
            Vec2::new(right_w, avail.y),
        );
        root_ui.scope_builder(egui::UiBuilder::new().max_rect(left_rect), |ui| {
            self.left_dock(ui, left_rect, theme);
        });
        root_ui.scope_builder(egui::UiBuilder::new().max_rect(right_rect), |ui| {
            self.right_dock(ui, right_rect, theme);
        });
        self.sky_canvas(root_ui, ctx, sky_rect, theme);
    }

    fn dock_button(
        ui: &mut egui::Ui,
        rect: Rect,
        theme: &Theme,
        active: bool,
        image: Option<egui::Image<'_>>,
        label: Option<&str>,
        tooltip: &str,
    ) -> egui::Response {
        let bg = if active {
            if theme.kind == ThemeKind::NightVision {
                Color32::from_rgb(120, 16, 16)
            } else if theme.kind == ThemeKind::Print {
                Color32::from_rgb(190, 200, 215)
            } else {
                Color32::from_rgb(74, 104, 156)
            }
        } else {
            theme.dock_bg.egui()
        };
        let border = if active {
            theme.horizon_line.egui()
        } else {
            if theme.kind == ThemeKind::NightVision {
                Color32::from_rgb(90, 20, 20)
            } else if theme.kind == ThemeKind::Print {
                Color32::from_rgb(180, 180, 180)
            } else {
                Color32::from_rgb(70, 80, 96)
            }
        };
        let mut btn = match image {
            Some(img) => egui::Button::image(img),
            None => egui::Button::new(
                RichText::new(label.unwrap_or(""))
                    .color(theme.dock_text.egui())
                    .size(12.0),
            ),
        };
        btn = btn
            .min_size(egui::vec2(32.0, 32.0))
            .frame(true)
            .fill(bg)
            .stroke(Stroke::new(1.0, border))
            .selected(active);
        ui.put(rect, btn).on_hover_text(tooltip)
    }

    fn dock_scroll(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        theme: &Theme,
        count: usize,
        mut draw: impl FnMut(&mut Self, &mut egui::Ui, Rect, f32),
    ) {
        ui.painter_at(rect)
            .rect_filled(rect, 0.0, theme.dock_bg.egui());
        const STEP: f32 = 36.0;
        let content_h = count as f32 * STEP;
        let start = Rect::from_min_size(
            egui::pos2(rect.left() + 4.0, rect.top()),
            egui::vec2(32.0, 32.0),
        );
        egui::ScrollArea::vertical()
            .id_salt(("dock_scroll", rect.left() as i32))
            .max_height(rect.height())
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(rect.width());
                let (_, inner) = ui.allocate_space(egui::vec2(rect.width(), content_h));
                draw(self, ui, start, inner.min.y);
            });
    }

    fn left_dock(&mut self, ui: &mut egui::Ui, rect: Rect, theme: &Theme) {
        const COUNT: usize = 14;
        self.dock_scroll(ui, rect, theme, COUNT, |app, ui, r, _| {
            let slot = |n: usize| {
                Rect::from_min_size(
                    r.min + egui::vec2(0.0, n as f32 * 36.0),
                    egui::vec2(32.0, 32.0),
                )
            };
            let btn = |ui: &mut egui::Ui,
                       r: Rect,
                       active: bool,
                       img: Option<egui::Image<'_>>,
                       label: Option<&str>,
                       tip: &str|
             -> bool {
                Self::dock_button(ui, r, theme, active, img, label, tip).clicked()
            };
            let dirs = [
                CompassDir::N,
                CompassDir::E,
                CompassDir::S,
                CompassDir::W,
                CompassDir::Z,
            ];
            for (n, &dir) in dirs.iter().enumerate() {
                let tip = match dir {
                    CompassDir::N => "Face North, 100° FOV (N)",
                    CompassDir::E => "Face East, 100° FOV (E)",
                    CompassDir::S => "Face South, 100° FOV (S)",
                    CompassDir::W => "Face West, 100° FOV (W)",
                    CompassDir::Z => "Look at zenith (Z)",
                };
                if btn(
                    ui,
                    slot(n),
                    app.compass == Some(dir),
                    None,
                    Some(dir.label()),
                    tip,
                ) {
                    app.compass_view(dir);
                }
            }
            if btn(
                ui,
                slot(5),
                false,
                Some(icon!("location", theme.dock_text.egui())),
                None,
                "Choose location (L)",
            ) {
                app.dialog = Some(Dialog::Locations);
            }
            if btn(
                ui,
                slot(6),
                false,
                Some(icon!("date-time", theme.dock_text.egui())),
                None,
                "Set date and time (T)",
            ) {
                app.open_dialog(Dialog::DateTime);
            }
            if btn(
                ui,
                slot(7),
                app.zoom_box_armed,
                Some(icon!("zoom-box", theme.dock_text.egui())),
                None,
                "Zoom box: drag a rectangle (B)",
            ) {
                app.zoom_box_armed = !app.zoom_box_armed;
            }
            let pan = 0.1 * app.view.fov_deg;
            if btn(
                ui,
                slot(8),
                false,
                Some(icon!("pan-up", theme.dock_text.egui())),
                None,
                "Pan up by 10% of FOV (Up)",
            ) {
                app.pan_by(0.0, -pan, 800.0, 600.0);
            }
            if btn(
                ui,
                slot(9),
                false,
                Some(icon!("pan-down", theme.dock_text.egui())),
                None,
                "Pan down by 10% of FOV (Down)",
            ) {
                app.pan_by(0.0, pan, 800.0, 600.0);
            }
            if btn(
                ui,
                slot(10),
                false,
                Some(icon!("pan-left", theme.dock_text.egui())),
                None,
                "Pan left by 10% of FOV (Left)",
            ) {
                app.pan_by(pan, 0.0, 800.0, 600.0);
            }
            if btn(
                ui,
                slot(11),
                false,
                Some(icon!("pan-right", theme.dock_text.egui())),
                None,
                "Pan right by 10% of FOV (Right)",
            ) {
                app.pan_by(-pan, 0.0, 800.0, 600.0);
            }
            if btn(
                ui,
                slot(12),
                false,
                Some(icon!("skip-back", theme.dock_text.egui())),
                None,
                "Back: restore previous view (Backspace)",
            ) {
                app.back();
            }
            if btn(
                ui,
                slot(13),
                app.playing,
                Some(if app.playing {
                    icon!("pause", theme.dock_text.egui())
                } else {
                    icon!("play", theme.dock_text.egui())
                }),
                None,
                "Play or pause time (Space)",
            ) {
                app.playing = !app.playing;
            }
        });
    }

    fn right_dock(&mut self, ui: &mut egui::Ui, rect: Rect, theme: &Theme) {
        const COUNT: usize = 16;
        self.dock_scroll(ui, rect, theme, COUNT, |app, ui, r, _| {
            let slot = |n: usize| {
                Rect::from_min_size(
                    r.min + egui::vec2(0.0, n as f32 * 36.0),
                    egui::vec2(32.0, 32.0),
                )
            };
            let btn = |ui: &mut egui::Ui,
                       r: Rect,
                       active: bool,
                       img: egui::Image<'_>,
                       tip: &str|
             -> bool {
                Self::dock_button(ui, r, theme, active, Some(img), None, tip).clicked()
            };
            if btn(
                ui,
                slot(0),
                false,
                icon!("sun", theme.dock_text.egui()),
                "Center on Sun",
            ) {
                app.center_on(body_position(Body::Sun, app.prefs.jd_utc).xyz_j2000);
            }
            if btn(
                ui,
                slot(1),
                false,
                icon!("moon", theme.dock_text.egui()),
                "Center on Moon",
            ) {
                app.center_on(body_position(Body::Moon, app.prefs.jd_utc).xyz_j2000);
            }
            if btn(
                ui,
                slot(2),
                false,
                icon!("planets", theme.dock_text.egui()),
                "Solar System Ephemeris (P)",
            ) {
                app.dialog = Some(Dialog::Ephemeris);
            }
            if btn(
                ui,
                slot(3),
                app.layers.dsos,
                icon!("galaxies", theme.dock_text.egui()),
                "Toggle deep-sky objects (G)",
            ) {
                app.layers.dsos = !app.layers.dsos;
            }
            if btn(
                ui,
                slot(4),
                app.layers.constellation_lines,
                icon!("constellation-lines", theme.dock_text.egui()),
                "Toggle constellation lines (O)",
            ) {
                app.layers.constellation_lines = !app.layers.constellation_lines;
            }
            if btn(
                ui,
                slot(5),
                app.layers.constellation_boundaries,
                icon!("constellation-bounds", theme.dock_text.egui()),
                "Toggle constellation boundaries (Q)",
            ) {
                app.layers.constellation_boundaries = !app.layers.constellation_boundaries;
            }
            if btn(
                ui,
                slot(6),
                app.layers.dso_labels,
                icon!("labels", theme.dock_text.egui()),
                "Toggle DSO labels (#)",
            ) {
                app.layers.dso_labels = !app.layers.dso_labels;
            }
            if btn(
                ui,
                slot(7),
                app.layers.compass_key,
                icon!("compass", theme.dock_text.egui()),
                "Toggle compass overlay",
            ) {
                app.layers.compass_key = !app.layers.compass_key;
            }
            if btn(
                ui,
                slot(8),
                app.layers.ecliptic,
                icon!("ecliptic", theme.dock_text.egui()),
                "Toggle ecliptic (~)",
            ) {
                app.layers.ecliptic = !app.layers.ecliptic;
            }
            if btn(
                ui,
                slot(9),
                app.layers.grid_az,
                icon!("grid-altaz", theme.dock_text.egui()),
                "Toggle horizontal (Alt/Az) grid (Az)",
            ) {
                app.layers.grid_az = !app.layers.grid_az;
            }
            if btn(
                ui,
                slot(10),
                app.layers.grid_eq,
                icon!("grid-radec", theme.dock_text.egui()),
                "Toggle equatorial (RA/Dec) grid (Eq)",
            ) {
                app.layers.grid_eq = !app.layers.grid_eq;
            }
            if btn(
                ui,
                slot(11),
                app.layers.horizon_line,
                icon!("horizon", theme.dock_text.egui()),
                "Toggle astronomical horizon line (Hor)",
            ) {
                app.layers.horizon_line = !app.layers.horizon_line;
            }
            if btn(
                ui,
                slot(12),
                app.layers.galactic,
                icon!("galactic-equator", theme.dock_text.egui()),
                "Toggle galactic equator (Ga)",
            ) {
                app.layers.galactic = !app.layers.galactic;
            }
            if btn(
                ui,
                slot(13),
                app.layers.star_labels && app.layers.dso_labels,
                icon!("labels", theme.dock_text.egui()),
                "Toggle all labels (L)",
            ) {
                app.layers.star_labels = !app.layers.star_labels;
                app.layers.dso_labels = !app.layers.dso_labels;
            }
            if btn(
                ui,
                slot(14),
                app.layers.horizon_mask,
                icon!("horizon", theme.dock_text.egui()),
                "Toggle horizon ground tint (H)",
            ) {
                app.layers.horizon_mask = !app.layers.horizon_mask;
            }
            if btn(
                ui,
                slot(15),
                false,
                icon!("zoom-box", theme.dock_text.egui()),
                "Create finder chart (Ctrl+P)",
            ) {
                app.dialog = Some(Dialog::FinderChart);
            }
        });
    }

    fn sky_canvas(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context, rect: Rect, theme: &Theme) {
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let w = rect.width();
        let h = rect.height();
        self.ensure_cache(w, h);
        let painter = ui.painter_at(rect);
        let mut canvas = EguiCanvas {
            painter: &painter,
            origin: Pos2::ZERO,
            clip: rect,
            font_id: egui::FontId::proportional(10.0),
        };
        let scene = self.scene(false);
        self.last_stats = render_chart(
            &mut canvas,
            (0.0, 0.0, w, h),
            &self.catalog,
            &self.sky_cache,
            &scene,
            &self.bodies_cache,
        );

        if self.zoom_box_armed && resp.dragged_by(egui::PointerButton::Primary) {
            if self.zoom_drag.is_none() {
                if let Some(p) = resp.interact_pointer_pos() {
                    self.zoom_drag = Some((p, p));
                }
            }
            if let Some(pos) = resp.interact_pointer_pos() {
                if let Some((start, _)) = self.zoom_drag {
                    self.zoom_drag = Some((start, pos));
                }
            }
        }
        if let Some((a, b)) = self.zoom_drag {
            if a != b {
                let r = Rect::from_two_pos(a, b);
                painter.rect_stroke(
                    r,
                    0.0,
                    Stroke::new(1.5, theme.horizon_line.egui()),
                    egui::StrokeKind::Outside,
                );
            }
        }
        if resp.drag_stopped_by(egui::PointerButton::Primary) {
            if let Some((a, b)) = self.zoom_drag.take() {
                let r = Rect::from_two_pos(a, b);
                if r.width() > 12.0 && r.height() > 12.0 {
                    let mid = r.center();
                    let proj = self.scene(false).projection();
                    let v = proj.unproject(
                        (mid.x - rect.center().x) as f64,
                        (rect.center().y - mid.y) as f64,
                    );
                    let fov =
                        (self.view.fov_deg * (r.width() / w.max(1.0)) as f64).clamp(0.05, 180.0);
                    if matches!(self.view.frame, ViewFrame::Horizontal { .. }) {
                        let (az, alt) = altaz_of_j2000(v, self.prefs.jd_utc, &self.observer());
                        self.view = ViewState::horizontal(az, alt, fov);
                    } else {
                        let (ra, dec) = xyz_to_radec(v);
                        self.view.frame = ViewFrame::Equatorial {
                            ra_deg: ra,
                            dec_deg: dec,
                        };
                        self.view.fov_deg = fov;
                    }
                    self.compass = None;
                    self.save_prefs();
                }
                self.zoom_box_armed = false;
            }
        }

        if resp.secondary_clicked() {
            self.context_pos = resp.interact_pointer_pos();
        }
        let mut center_here = false;
        let mut measure = false;
        let mut find_chart = false;
        let mut add_marker = false;
        resp.context_menu(|ui| {
            if ui.button("Center Here").clicked() {
                center_here = true;
                ui.close();
            }
            if ui.button("Measure Separation").clicked() {
                measure = true;
                ui.close();
            }
            if ui.button("Create Finder Chart Here").clicked() {
                find_chart = true;
                ui.close();
            }
            if ui.button("Add Marker Here").clicked() {
                add_marker = true;
                ui.close();
            }
        });

        let unproject_at = |rect: Rect,
                            pos: Pos2,
                            jd: f64,
                            obs: &Observer,
                            view: ViewState,
                            w: f64,
                            h: f64|
         -> DVec3 {
            let proj = view.projection(w, h, jd, obs);
            let v = proj.unproject(
                (pos.x - rect.center().x) as f64,
                (rect.center().y - pos.y) as f64,
            );
            if !matches!(view.frame, ViewFrame::Horizontal { .. }) {
                return v;
            }
            let (az, alt) = altaz_of_j2000(v, jd, obs);
            enu_to_j2000(enu_basis(az, alt).0, jd, obs)
        };

        if resp.dragged_by(egui::PointerButton::Primary)
            && !(self.zoom_box_armed || self.zoom_drag.is_some())
        {
            let delta = resp.drag_delta();
            self.pan_by(delta.x as f64, delta.y as f64, w as f64, h as f64);
        }
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 && resp.hovered() {
            let cursor = ui.input(|i| i.pointer.hover_pos());
            self.zoom_at(if scroll > 0.0 { 1.2 } else { 1.0 / 1.2 }, cursor, rect);
        }
        if resp.clicked_by(egui::PointerButton::Primary) {
            if let Some(pos) = resp.interact_pointer_pos() {
                let picked = self.pick_object(pos, rect);
                if let Some(a) = self.measure_start.take() {
                    let b = picked.as_ref().map(|p| p.v).unwrap_or_else(|| {
                        let obs = self.observer();
                        unproject_at(
                            rect,
                            pos,
                            self.prefs.jd_utc,
                            &obs,
                            self.view,
                            w as f64,
                            h as f64,
                        )
                    });
                    let sep = asteria_core::coords::angular_sep_deg(a, b);
                    self.measured_sep_deg = Some(sep);
                    self.status_msg = format!("Separation: {:.3}° ({:.1}′)", sep, sep * 60.0);
                } else if let Some(picked) = picked {
                    if ui.input(|i| {
                        i.pointer
                            .button_double_clicked(egui::PointerButton::Primary)
                    }) {
                        self.center_on(picked.v);
                    } else {
                        self.inspector = Some(InspectorState {
                            target: picked.target,
                            notes_tab: false,
                            note_title: String::new(),
                            note_body: String::new(),
                        });
                    }
                } else if ui.input(|i| {
                    i.pointer
                        .button_double_clicked(egui::PointerButton::Primary)
                }) {
                    let obs = self.observer();
                    let v = unproject_at(
                        rect,
                        pos,
                        self.prefs.jd_utc,
                        &obs,
                        self.view,
                        w as f64,
                        h as f64,
                    );
                    self.center_on(v);
                }
            }
        }
        self.hovered = resp.hover_pos().and_then(|pos| self.hover_info(pos, rect));
        if center_here {
            if let Some(pos) = self.context_pos.take() {
                let jd = self.prefs.jd_utc;
                let obs = self.observer();
                let view = self.view;
                let v = unproject_at(rect, pos, jd, &obs, view, w as f64, h as f64);
                self.center_on(v);
            }
        }
        if measure {
            if let Some(pos) = self.context_pos.take() {
                let jd = self.prefs.jd_utc;
                let obs = self.observer();
                let view = self.view;
                self.measure_start =
                    Some(unproject_at(rect, pos, jd, &obs, view, w as f64, h as f64));
                self.measured_sep_deg = None;
                self.status_msg = "Click a second point to measure separation".into();
            }
        }
        if find_chart {
            let ctx_pos = self.context_pos.take();
            let obs = self.observer();
            let (ra, dec, picked_title) = if let Some(pos) = ctx_pos {
                let v = unproject_at(
                    rect,
                    pos,
                    self.prefs.jd_utc,
                    &obs,
                    self.view,
                    w as f64,
                    h as f64,
                );
                let (ra, dec) = xyz_to_radec(v);
                let picked = self.pick_object(pos, rect).map(|p| p.label);
                (ra, dec, picked)
            } else {
                let (ra, dec) = match self.view.frame {
                    ViewFrame::Equatorial { ra_deg, dec_deg } => (ra_deg, dec_deg),
                    ViewFrame::Horizontal { .. } => {
                        xyz_to_radec(self.view.center_j2000(self.prefs.jd_utc, &obs))
                    }
                };
                (ra, dec, None)
            };
            let fov = self.view.fov_deg.clamp(0.05, 15.0);
            self.chart.fov_deg = fov;
            self.chart.title = picked_title
                .or_else(|| self.inspector.as_ref().map(|i| i.query_string()))
                .unwrap_or_else(|| "Finder Chart".into());
            self.chart.center_ra_hms = asteria_core::coords::format_ra(ra);
            self.chart.center_dec_dms = asteria_core::coords::format_dec(dec);
            self.chart.use_target_center = false;
            self.chart.star_mag = self.prefs.star_mag_limit;
            self.chart.dso_mag = self.prefs.dso_mag_limit;
            self.chart.telrad = self.reticles.telrad;
            self.chart.eyepiece = self.reticles.eyepiece;
            self.chart.ticks = self.layers.ticks;
            self.chart.compass_key = self.layers.compass_key;
            self.chart.orientation = match self.view.orientation {
                Orientation::Normal => "Normal".into(),
                Orientation::Mirrored => "Mirror".into(),
                Orientation::Rotated180 => "Rotate 180°".into(),
            };
            self.chart.projection = match self.view.projection {
                ProjectionKind::Gnomonic => "Gnomonic".into(),
                ProjectionKind::Stereographic => "Stereographic".into(),
                ProjectionKind::Auto => match ProjectionKind::default_for_fov(fov) {
                    ProjectionKind::Gnomonic => "Gnomonic".into(),
                    _ => "Stereographic".into(),
                },
            };
            self.chart.status.clear();
            self.dialog = Some(Dialog::FinderChart);
        }
        if add_marker {
            if let Some(pos) = self.context_pos.take() {
                let jd = self.prefs.jd_utc;
                let obs = self.observer();
                let view = self.view;
                let v = unproject_at(rect, pos, jd, &obs, view, w as f64, h as f64);
                let (ra, dec) = xyz_to_radec(v);
                self.annotations.marker.push(asteria_render::chart::Marker {
                    id: uuid::Uuid::new_v4().to_string(),
                    label: "Marker".into(),
                    ra_j2000_deg: ra,
                    dec_j2000_deg: dec,
                    symbol: "Crosshair".into(),
                    color_hex: "#FFCC00".into(),
                    show_on_print: true,
                });
                self.cfg.save_annotations(&self.annotations);
            }
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui, theme: &Theme) {
        egui::Panel::bottom("status")
            .frame(
                egui::Frame::NONE
                    .fill(theme.dock_bg.egui())
                    .stroke(Stroke::new(1.0, theme.foreground.egui())),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let mut text = String::new();
                    if let ViewFrame::Horizontal { az_deg, alt_deg } = self.view.frame {
                        let facing = match self.compass {
                            Some(d) => format!("Facing {} | ", d.label()),
                            None => String::new(),
                        };
                        let az_rounded = (az_deg.round() as i32).rem_euclid(360);
                        text.push_str(&format!(
                            "{}Az {}° Alt {:.0}° | FOV {:.0}° | ",
                            facing, az_rounded, alt_deg, self.view.fov_deg
                        ));
                    } else {
                        text.push_str(&format!("FOV {:.2}° | ", self.view.fov_deg));
                    }
                    text.push_str(&format!(
                        "S:{:.1} D:{:.1} | {} | {} stars, {} DSOs",
                        self.prefs.star_mag_limit,
                        self.prefs.dso_mag_limit,
                        self.time_text(),
                        self.last_stats.stars,
                        self.last_stats.dsos
                    ));
                    if let Some(h) = &self.hovered {
                        if !h.label.is_empty() {
                            text.push_str(&format!(" | {} [{}]", h.label, h.sub));
                        }
                        text.push_str(&format!(
                            " | RA {} Dec {} | Az {:.1}° Alt {:.1}°",
                            asteria_core::coords::format_ra(h.ra_deg),
                            asteria_core::coords::format_dec(h.dec_deg),
                            h.az_deg,
                            h.alt_deg
                        ));
                    }
                    if let Some(sep) = self.measured_sep_deg {
                        text.push_str(&format!(" | Separation {:.3}°", sep));
                    }
                    if !self.status_msg.is_empty() {
                        text.push_str(&format!(" | {}", self.status_msg));
                    }
                    ui.label(RichText::new(text).color(theme.dock_text.egui()));
                });
            });
    }
}

pub fn pointer_local(pos: Pos2, rect: Rect) -> Point {
    Point::new(pos.x - rect.left(), pos.y - rect.top())
}

pub fn parse_ra_dms_hms(s: &str) -> Option<(f64, f64)> {
    let text = s.trim().to_uppercase();
    let cleaned: String = text
        .chars()
        .filter(|c| {
            c.is_ascii_digit()
                || *c == '.'
                || *c == ':'
                || *c == '-'
                || *c == '+'
                || *c == 'H'
                || *c == 'M'
                || *c == 'S'
        })
        .collect();
    if cleaned.contains('H') || cleaned.contains(':') {
        let nums: Vec<f64> = cleaned
            .split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
            .filter(|s| !s.is_empty())
            .filter_map(|s| s.parse().ok())
            .collect();
        if nums.len() >= 3 {
            return Some(((nums[0] + nums[1] / 60.0 + nums[2] / 3600.0) * 15.0, 0.0));
        }
    }
    cleaned
        .parse::<f64>()
        .ok()
        .map(|v| (v.rem_euclid(360.0), 0.0))
}

pub fn parse_dec_dms(s: &str) -> Option<f64> {
    let text = s.trim().to_uppercase();
    let neg = text.starts_with('-');
    let nums: Vec<f64> = text
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter(|s| !s.is_empty())
        .filter_map(|s| s.parse().ok())
        .collect();
    if nums.len() >= 3 {
        let v = nums[0] + nums[1] / 60.0 + nums[2] / 3600.0;
        Some(if neg { -v } else { v })
    } else {
        text.parse::<f64>().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_app() -> AsteriaApp {
        let cfg = ConfigDir::resolve();
        let cat_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data/catalogs");
        let catalog = Arc::new(CatalogSet::open(&cat_dir).unwrap());
        let prefs = Prefs {
            jd_utc: 2461041.0,
            star_mag_limit: 9.5,
            dso_mag_limit: 11.0,
            ..Prefs::default()
        };
        let view = prefs.view;
        AsteriaApp {
            catalog,
            cfg: cfg.clone(),
            view,
            prefs,
            body_rts_cache: None,
            locations: cfg.load_locations(),
            optics: cfg.load_optics(),
            horizon: HorizonProfile::default(),
            annotations: Annotations::default(),
            layers: LayerFlags::default(),
            reticles: ReticleSet::default(),
            compass: None,
            last_direction: 0.0,
            prev_view: None,
            anim: None,
            zoom_box_armed: false,
            zoom_drag: None,
            last_sky_size: (1000.0, 500.0),
            dialog: None,
            help_page: 0,
            help_anchor: String::new(),
            shortcut_filter: String::new(),
            inspector: None,
            search_query: String::new(),
            search_focus_pending: false,
            date_input: String::new(),
            chart: ChartExportState::default(),
            playing: false,
            time_speed: 60.0,
            status_msg: String::new(),
            hovered: None,
            context_pos: None,
            measure_start: None,
            measured_sep_deg: None,
            planning_cache: None,
            sky_cache: VisibleSky::default(),
            cache_key: (0, 0, 0),
            bodies_cache: Vec::new(),
            bodies_stamp: 0,
            last_stats: RenderStats::default(),
            show_fullscreen: false,
        }
    }

    #[test]
    fn pointer_local_matches_chart_coordinates() {
        let rect = Rect::from_min_size(egui::pos2(40.0, 100.0), egui::vec2(1000.0, 600.0));
        let (px, py) = (123.4, -87.6);
        let painter = egui::pos2(rect.min.x + 500.0 + px, rect.min.y + 300.0 - py);
        let local = pointer_local(painter, rect);
        assert!((local.x - (500.0 + px)).abs() < 1e-3);
        assert!((local.y - (300.0 - py)).abs() < 1e-3);
        assert!((local.x - (rect.width() * 0.5 + px)).abs() < 1e-3);
        assert!((local.y - (rect.height() * 0.5 - py)).abs() < 1e-3);
    }

    #[test]
    fn quick_find_focuses_search_field_on_open() {
        let mut app = test_app();
        let ctx = egui::Context::default();
        app.open_dialog(Dialog::Search);
        assert!(app.search_focus_pending);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui::show_dialogs(&mut app, ui)
        });
        out.textures_delta.clear();
        assert!(!app.search_focus_pending);
        let mut input = egui::RawInput::default();
        input.events.push(egui::Event::Text("M31".into()));
        let mut out = ctx.run_ui(input, |ui| ui::show_dialogs(&mut app, ui));
        out.textures_delta.clear();
        assert_eq!(app.search_query, "M31");
    }

    #[test]
    fn compass_directions_and_auto_altitude() {
        let mut app = test_app();
        let expected_alt = auto_altitude_deg(100.0, 1000.0, 500.0);
        for (dir, az) in [
            (CompassDir::N, 0.0),
            (CompassDir::E, 90.0),
            (CompassDir::S, 180.0),
            (CompassDir::W, 270.0),
        ] {
            app.compass_view(dir);
            app.view = app.anim.as_ref().unwrap().to;
            assert_eq!(
                app.view.frame,
                ViewFrame::Horizontal {
                    az_deg: az,
                    alt_deg: expected_alt
                }
            );
            assert_eq!(app.view.fov_deg, 100.0);
            assert_eq!(app.view.projection, ProjectionKind::Stereographic);
            assert_eq!(app.view.orientation, Orientation::Normal);
            assert!(
                app.layers.horizon_mask
                    && app.layers.horizon_line
                    && app.layers.grid_az
                    && app.layers.compass_labels
            );
            assert!(app.prefs.star_mag_limit <= 5.5 && app.prefs.dso_mag_limit <= 8.0);
            assert_eq!(app.compass, Some(dir));
        }
    }

    #[test]
    fn zenith_view_finite_with_last_direction_down() {
        let mut app = test_app();
        app.compass_view(CompassDir::W);
        app.view = app.anim.as_ref().unwrap().to;
        app.compass_view(CompassDir::Z);
        app.view = app.anim.as_ref().unwrap().to;
        assert_eq!(
            app.view.frame,
            ViewFrame::Horizontal {
                az_deg: 270.0,
                alt_deg: 90.0
            }
        );
        assert_eq!(app.view.fov_deg, 180.0);
        let proj = app
            .view
            .projection(1000.0, 500.0, app.prefs.jd_utc, &app.observer());
        let (x, y) = proj
            .project(enu_to_j2000(
                enu_basis(270.0, 21.0).0,
                app.prefs.jd_utc,
                &app.observer(),
            ))
            .unwrap();
        assert!(
            x.is_finite() && y.is_finite() && y < 0.0,
            "last direction W must be at the bottom"
        );
    }

    #[test]
    fn time_advance_preserves_view_direction_and_back_restores() {
        let mut app = test_app();
        let orig = ViewSnapshot::capture(&app);
        app.inspector = Some(InspectorState::catalog("HIP 32349"));
        let before = ViewSnapshot::capture(&app);
        app.compass_view(CompassDir::N);
        app.view = app.anim.as_ref().unwrap().to;
        let jd0 = app.prefs.jd_utc;
        let frame0 = app.view.frame;
        app.prefs.jd_utc += 1.0 / 24.0;
        assert_eq!(
            app.view.frame, frame0,
            "view must stay facing the same direction as time advances"
        );
        let center0 = app.view.center_j2000(jd0, &app.observer());
        let center1 = app.view.center_j2000(app.prefs.jd_utc, &app.observer());
        assert!(
            asteria_core::coords::angular_sep_deg(center0, center1) > 1.0,
            "sky must move"
        );
        app.back();
        assert_eq!(app.view, before.view);
        assert_eq!(app.layers.grid_az, before.layers.grid_az);
        assert_eq!(app.prefs.star_mag_limit, before.star_mag_limit);
        assert_eq!(app.prefs.dso_mag_limit, before.dso_mag_limit);
        assert_eq!(
            app.inspector.as_ref().map(|i| i.query_string()),
            Some("HIP 32349".into())
        );
        assert_eq!(app.compass, None);
        let _ = orig;
    }
}

#[test]
fn sun_search_and_inspector_use_solar_body_not_sunflower_galaxy() {
    let q = "sun";
    let bodies: Vec<asteria_core::ephemeris::Body> = asteria_core::ephemeris::Body::ALL
        .iter()
        .copied()
        .filter(|b| b.name().to_lowercase().contains(q))
        .collect();
    assert!(bodies.contains(&asteria_core::ephemeris::Body::Sun));
    let insp = InspectorState::body(asteria_core::ephemeris::Body::Sun);
    assert_eq!(insp.query_string(), "Sun");
    assert!(matches!(
        insp.target,
        InspectorTarget::Body(asteria_core::ephemeris::Body::Sun)
    ));
    assert_eq!(asteria_core::ephemeris::Body::Sun.name(), "Sun");
}

#[cfg(test)]
mod encoding_tests {
    #[test]
    fn sources_have_no_mojibake() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap();
        let bad = [
            "\u{e2}\u{80}",
            "\u{e2}\u{82}",
            "\u{e2}\u{98}",
            "\u{e2}\u{86}",
            "\u{c3}\u{97}",
        ];
        fn visit(dir: &std::path::Path, bad: &[&str], hits: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let p = entry.unwrap().path();
                if p.is_dir() {
                    if p.file_name().unwrap() != "target" {
                        visit(&p, bad, hits);
                    }
                } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                    let s = std::fs::read_to_string(&p).unwrap();
                    for pat in bad {
                        if s.contains(pat) {
                            hits.push(format!("{} contains {:?}", p.display(), pat));
                        }
                    }
                }
            }
        }
        let mut hits = Vec::new();
        visit(&root.join("crates"), &bad, &mut hits);
        assert!(hits.is_empty(), "garbled UTF-8 in sources: {hits:?}");
    }
}
