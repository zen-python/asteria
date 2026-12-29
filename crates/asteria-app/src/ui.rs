use crate::app::{
    parse_dec_dms, parse_ra_dms_hms, AsteriaApp, Dialog, InspectorState, InspectorTarget,
};
use crate::config::{Eyepiece, Location, Note, Telescope};
use asteria_core::coords::{apparent_altaz, format_dec, format_ra, jd_utc_to_tt};
use asteria_core::ephemeris::{body_position, Body};
use asteria_core::observing::{
    magnitude_limit, rise_transit_set, rise_transit_set_with, HorizonProfile,
};
use asteria_core::projection::{Orientation, ProjectionKind};
use asteria_core::schema::{format_catalog_id, DsoType};
use asteria_render::chart::ChartScene;
use asteria_render::theme::ThemeKind;
use egui::{Color32, RichText};
use std::path::PathBuf;

pub fn show_dialogs(app: &mut AsteriaApp, ui: &mut egui::Ui) {
    let Some(dlg) = app.dialog.clone() else {
        return;
    };
    let screen = ui.ctx().input(|input| input.viewport_rect());
    let title = match dlg {
        Dialog::FinderChart => "Export Printable Finder Chart",
        Dialog::TonightsBest => "Tonight's Best",
        Dialog::Locations => "Observing Locations",
        Dialog::DateTime => "Date and Time",
        Dialog::Optics => "Optics",
        Dialog::Horizon => "Custom Horizon Profile",
        Dialog::Annotations => "Markers and Notes",
        Dialog::Ephemeris => "Solar System Ephemeris",
        Dialog::HelpGuide => "User Guide & Tutorial",
        Dialog::Shortcuts => "Keyboard Shortcuts",
        Dialog::About => "About Asteria",
        Dialog::Search => "Quick Find",
    };
    let (width, height) = match dlg {
        Dialog::FinderChart => (820.0, 560.0),
        Dialog::HelpGuide => {
            let max = (screen.size() - egui::vec2(32.0, 32.0)).max(egui::Vec2::ZERO);
            let width = ((screen.width() * 0.82).clamp(640.0, 980.0)).min(max.x);
            let height = ((screen.height() * 0.82).clamp(480.0, 720.0)).min(max.y);
            (width, height)
        }
        Dialog::Shortcuts => {
            let max = (screen.size() - egui::vec2(32.0, 32.0)).max(egui::Vec2::ZERO);
            (560.0_f32.min(max.x), 480.0_f32.min(max.y))
        }
        _ => (520.0, 440.0),
    };
    let themed_modal = matches!(dlg, Dialog::HelpGuide | Dialog::Shortcuts);
    let mut open = true;
    let mut win = egui::Window::new(title.trim_start()).open(&mut open);
    if themed_modal {
        win = win
            .title_bar(false)
            .resizable(false)
            .fixed_size(egui::vec2(width, height))
            .frame(crate::help::modal_frame(ui))
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(screen.center());
    } else {
        win = win
            .resizable(true)
            .default_width(width)
            .default_height(height)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(screen.center());
    }
    let mut close = false;
    win.show(ui, |ui| match dlg {
        Dialog::FinderChart => finder_chart_dialog(app, ui),
        Dialog::TonightsBest => tonights_best_dialog(app, ui),
        Dialog::Locations => locations_dialog(app, ui),
        Dialog::DateTime => date_time_dialog(app, ui),
        Dialog::Optics => optics_dialog(app, ui),
        Dialog::Horizon => horizon_dialog(app, ui),
        Dialog::Annotations => annotations_dialog(app, ui),
        Dialog::Ephemeris => ephemeris_dialog(app, ui),
        Dialog::HelpGuide => crate::help::render_guide_modal(
            ui,
            &mut app.help_page,
            &mut app.help_anchor,
            &mut close,
        ),
        Dialog::Shortcuts => {
            crate::help::render_shortcuts_modal(ui, &mut app.shortcut_filter, &mut close)
        }
        Dialog::About => about_dialog(ui),
        Dialog::Search => search_dialog(app, ui),
    });
    if !open || close {
        app.dialog = None;
    }
}

fn search_dialog(app: &mut AsteriaApp, ui: &mut egui::Ui) {
    let response = ui.add(
        egui::TextEdit::singleline(&mut app.search_query)
            .hint_text("Name, M31, NGC 7000, HIP 32349, TYC 1234-567-1…")
            .desired_width(f32::INFINITY),
    );
    if app.search_focus_pending {
        response.request_focus();
        app.search_focus_pending = false;
    }
    ui.separator();
    let q = app.search_query.trim().to_lowercase();
    let bodies: Vec<Body> = Body::ALL
        .iter()
        .copied()
        .filter(|b| !q.is_empty() && b.name().to_lowercase().contains(&q))
        .collect();
    let hits = app.catalog.search(&app.search_query, 15);
    egui::ScrollArea::vertical()
        .max_height(360.0)
        .show(ui, |ui| {
            for &body in &bodies {
                let p = body_position(body, app.prefs.jd_utc);
                if ui
                    .button(RichText::new(format!("{}  —  Solar System", body.name())).strong())
                    .clicked()
                {
                    app.center_on(p.xyz_j2000);
                    app.inspector = Some(InspectorState::body(body));
                    app.dialog = None;
                }
                ui.label(format!(
                    "   {} {}",
                    format_ra(p.ra_deg),
                    format_dec(p.dec_deg)
                ));
            }
            for h in &hits {
                let (ra_deg, dec_deg) = if let Some(s) = h.star {
                    asteria_core::coords::xyz_to_radec(
                        glam::DVec3::from_array(s.xyz.map(|x| x as f64)).normalize(),
                    )
                } else if let Some(d) = h.dso {
                    asteria_core::coords::xyz_to_radec(
                        glam::DVec3::from_array(d.xyz.map(|x| x as f64)).normalize(),
                    )
                } else {
                    (0.0, 0.0)
                };
                if ui
                    .button(RichText::new(format!("{}  —  {}", h.label, h.kind)).strong())
                    .clicked()
                {
                    if let Some(xyz) = h.star.map(|s| s.xyz).or_else(|| h.dso.map(|d| d.xyz)) {
                        app.center_on(glam::DVec3::from_array(xyz.map(|x| x as f64)).normalize());
                    }
                    app.inspector = Some(if let Some(s) = h.star {
                        InspectorState::star(s.catalog_id, h.label.clone())
                    } else if let Some(d) = h.dso {
                        InspectorState::dso(d.meta_offset, h.label.clone())
                    } else {
                        InspectorState::catalog(h.label.clone())
                    });
                    app.dialog = None;
                }
                ui.label(format!("   {} {}", format_ra(ra_deg), format_dec(dec_deg)));
            }
            if hits.is_empty() && bodies.is_empty() && !app.search_query.trim().is_empty() {
                ui.label("No matches found.");
            }
        });
    if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        if let Some(&body) = bodies.first() {
            app.center_on(body_position(body, app.prefs.jd_utc).xyz_j2000);
            app.inspector = Some(InspectorState::body(body));
            app.dialog = None;
        } else if let Some(h) = app.catalog.search(&app.search_query, 1).into_iter().next() {
            let (ra_deg, dec_deg) = if let Some(s) = h.star {
                asteria_core::coords::xyz_to_radec(
                    glam::DVec3::from_array(s.xyz.map(|x| x as f64)).normalize(),
                )
            } else if let Some(d) = h.dso {
                asteria_core::coords::xyz_to_radec(
                    glam::DVec3::from_array(d.xyz.map(|x| x as f64)).normalize(),
                )
            } else {
                match app.view.frame {
                    asteria_core::ViewFrame::Equatorial { ra_deg, dec_deg } => (ra_deg, dec_deg),
                    asteria_core::ViewFrame::Horizontal { .. } => {
                        asteria_core::coords::xyz_to_radec(
                            app.view.center_j2000(app.prefs.jd_utc, &app.observer()),
                        )
                    }
                }
            };
            app.center_on(asteria_core::coords::radec_to_xyz(ra_deg, dec_deg));
            app.inspector = Some(if let Some(s) = h.star {
                InspectorState::star(s.catalog_id, h.label)
            } else if let Some(d) = h.dso {
                InspectorState::dso(d.meta_offset, h.label)
            } else {
                InspectorState::catalog(h.label)
            });
            app.dialog = None;
        }
    }
}

pub fn inspector_panel(app: &mut AsteriaApp, ui: &mut egui::Ui, insp: &InspectorState) {
    let mut tab = insp.notes_tab;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut tab, false, "Object");
        ui.selectable_value(&mut tab, true, "My Notes");
    });
    if let Some(state) = app.inspector.as_mut() {
        state.notes_tab = tab;
    }
    ui.separator();
    if insp.notes_tab {
        let target = insp.query_string();
        let (mut add_title, mut add_body) = app
            .inspector
            .as_ref()
            .map(|s| (s.note_title.clone(), s.note_body.clone()))
            .unwrap_or_default();
        ui.label("Add a note:");
        ui.text_edit_singleline(&mut add_title);
        ui.text_edit_multiline(&mut add_body);
        let save_clicked = ui.button("Save note").clicked();
        if let Some(state) = app.inspector.as_mut() {
            if save_clicked && !add_title.trim().is_empty() {
                app.annotations.note.push(Note {
                    id: uuid::Uuid::new_v4(),
                    target_id: target.clone(),
                    title: add_title.trim().to_string(),
                    body: add_body,
                    eyepiece: String::new(),
                    seeing_rating: 3,
                    observed_utc: Some(chrono::Utc::now().to_rfc3339()),
                });
                app.cfg.save_annotations(&app.annotations);
                state.note_title.clear();
                state.note_body.clear();
            } else {
                state.note_title = add_title;
                state.note_body = add_body;
            }
        }
        ui.separator();
        for n in app
            .annotations
            .note
            .iter()
            .filter(|n| n.target_id.eq_ignore_ascii_case(&target))
        {
            ui.label(RichText::new(&n.title).strong());
            ui.label(&n.body);
            ui.label(format!(
                "Seeing {}/5 · {}",
                n.seeing_rating,
                n.observed_utc.as_deref().unwrap_or("")
            ));
            ui.separator();
        }
        return;
    }
    let hit = match &insp.target {
        InspectorTarget::Body(body) => {
            body_inspector(app, ui, *body);
            return;
        }
        InspectorTarget::Star { catalog_id, .. } => app
            .catalog
            .star_by_id(*catalog_id)
            .map(|r| app.catalog.star_hit(r, 100)),
        InspectorTarget::Dso { meta_offset, .. } => app
            .catalog
            .dso_by_meta_offset(*meta_offset)
            .map(|r| app.catalog.dso_hit(r, 100)),
        InspectorTarget::Catalog(query) => app.catalog.resolve_target(query),
    };
    let Some(hit) = hit else {
        ui.label("No catalog match.");
        return;
    };
    let v = if let Some(s) = hit.star {
        glam::DVec3::from_array(s.xyz.map(|x| x as f64)).normalize()
    } else if let Some(d) = hit.dso {
        glam::DVec3::from_array(d.xyz.map(|x| x as f64)).normalize()
    } else {
        return;
    };
    let (ra, dec) = asteria_core::coords::xyz_to_radec(v);
    let of_date = asteria_core::coords::precess_j2000_to_date(v, jd_utc_to_tt(app.prefs.jd_utc));
    let (ra_date, dec_date) = asteria_core::coords::xyz_to_radec(of_date);
    let (az, alt) = apparent_altaz(v, app.prefs.jd_utc, &app.observer());
    let rts = rise_transit_set(v, app.prefs.jd_utc - 0.5, &app.observer(), &app.horizon);
    let fmt_jd = |jd: f64| {
        asteria_core::coords::datetime_from_jd(jd)
            .format("%Y-%m-%d %H:%M UTC")
            .to_string()
    };

    let accent = asteria_render::theme::Theme::new(app.theme_kind())
        .dso
        .egui();
    ui.label(RichText::new(hit.kind).color(accent));
    if let Some(m) = &hit.meta {
        if !m.desig.is_empty() {
            ui.label(format!("IDs: {}", m.desig));
        }
        if !m.extra.is_empty() {
            ui.label(m.extra.to_string());
        }
    }
    ui.separator();
    ui.label(format!("J2000:  {}  {}", format_ra(ra), format_dec(dec)));
    ui.label(format!(
        "Date:   {}  {}",
        format_ra(ra_date),
        format_dec(dec_date)
    ));
    ui.label(format!("Alt/Az: {:.1}° / {:.1}°", alt, az));
    if let Some(s) = hit.star {
        ui.label(format!(
            "Mag: {:.2}   B−V: {:.2}",
            s.v_mag_milli as f64 / 1000.0,
            s.bv_color_milli as f64 / 1000.0
        ));
        ui.label(format!("ID: {}", format_catalog_id(s.catalog_id)));
    }
    if let Some(d) = hit.dso {
        let mag = if d.v_mag_milli == asteria_core::schema::UNKNOWN_MAG {
            "unknown".into()
        } else {
            format!("{:.2}", d.v_mag_milli as f64 / 1000.0)
        };
        let sb = asteria_core::catalog::surface_brightness(
            d.v_mag_milli as f64 / 1000.0,
            d.major_arcsec as f64,
            d.minor_arcsec as f64,
        );
        ui.label(format!(
            "Mag: {}   Type: {}",
            mag,
            DsoType::from_u8(d.obj_type).label()
        ));
        ui.label(format!(
            "Size: {:.1}′ × {:.1}′   PA {:.0}°",
            d.major_arcsec as f64 / 60.0,
            d.minor_arcsec as f64 / 60.0,
            d.pos_angle_deg as f64 / 10.0
        ));
        if sb.is_finite() {
            ui.label(format!("Surface brightness: {:.2} mag/arcsec²", sb));
        } else {
            ui.label("Surface brightness: —");
        }
    }
    ui.separator();
    ui.label("Rise / Transit / Set");
    ui.label(format!(
        "Rise:    {}",
        rts.rise.map(fmt_jd).unwrap_or_else(|| "—".into())
    ));
    ui.label(format!(
        "Transit: {}",
        rts.transit.map(fmt_jd).unwrap_or_else(|| "—".into())
    ));
    ui.label(format!(
        "Set:     {}",
        rts.set.map(fmt_jd).unwrap_or_else(|| "—".into())
    ));
    ui.label(format!(
        "Max alt: {:.1}°{}",
        rts.max_alt_deg,
        if rts.circumpolar {
            " (circumpolar)"
        } else if rts.never_rises {
            " (never rises)"
        } else {
            ""
        }
    ));
    ui.separator();
    ui.horizontal(|ui| {
        if ui.button("Center").clicked() {
            app.center_on(v);
        }
        if ui.button("Lock").clicked() {
            app.center_on(v);
            app.playing = false;
        }
        if ui.button("Finder Chart…").clicked() {
            app.chart.title = hit.label.clone();
            app.chart.use_target_center = true;
            app.chart.center_ra_hms = format_ra(ra);
            app.chart.center_dec_dms = format_dec(dec);
            app.dialog = Some(Dialog::FinderChart);
        }
    });
}

fn finder_chart_dialog(app: &mut AsteriaApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label("Title");
        ui.text_edit_singleline(&mut app.chart.title);
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut app.chart.use_target_center, "Frame selected object");
        ui.label("Center RA");
        ui.text_edit_singleline(&mut app.chart.center_ra_hms);
        ui.label("Dec");
        ui.text_edit_singleline(&mut app.chart.center_dec_dms);
        if ui.button("Use view").clicked() {
            app.chart.use_target_center = false;
            let v = app.view.center_j2000(app.prefs.jd_utc, &app.observer());
            let (ra, dec) = asteria_core::coords::xyz_to_radec(v);
            app.chart.center_ra_hms = format_ra(ra);
            app.chart.center_dec_dms = format_dec(dec);
        }
    });
    ui.horizontal(|ui| {
        ui.label("FOV");
        ui.add(
            egui::DragValue::new(&mut app.chart.fov_deg)
                .speed(0.1)
                .range(0.05..=120.0),
        );
        ui.label("°");
        for (label, fov) in [("Finder 15°", 15.0), ("5°", 5.0), ("1.5°", 1.5)] {
            if ui.button(label).clicked() {
                app.chart.fov_deg = fov;
            }
        }
    });
    ui.horizontal(|ui| {
        ui.label("Projection");
        ui.radio_value(
            &mut app.chart.projection,
            "Gnomonic".to_string(),
            "Gnomonic",
        );
        ui.radio_value(
            &mut app.chart.projection,
            "Stereographic".to_string(),
            "Stereo",
        );
        ui.label("Orientation");
        for o in ["Normal", "Mirror", "Rotate 180°"] {
            ui.radio_value(&mut app.chart.orientation, o.to_string(), o);
        }
    });
    ui.horizontal(|ui| {
        ui.label("Mag limit Stars");
        ui.add(
            egui::DragValue::new(&mut app.chart.star_mag)
                .speed(0.1)
                .range(2.0..=13.0),
        );
        ui.label("DSO");
        ui.add(
            egui::DragValue::new(&mut app.chart.dso_mag)
                .speed(0.1)
                .range(3.0..=15.0),
        );
    });
    ui.horizontal(|ui| {
        ui.checkbox(&mut app.chart.telrad, "Telrad");
        ui.checkbox(&mut app.chart.eyepiece, "Eyepiece");
        ui.checkbox(&mut app.chart.ticks, "Ticks");
        ui.checkbox(&mut app.chart.compass_key, "Compass/Key");
    });
    ui.horizontal(|ui| {
        egui::ComboBox::from_label("Page")
            .selected_text(&app.chart.page)
            .show_ui(ui, |ui| {
                for p in ["Letter", "A4", "Custom"] {
                    ui.selectable_value(&mut app.chart.page, p.to_string(), p);
                }
            });
        ui.checkbox(&mut app.chart.landscape, "Landscape");
        ui.label("Margins mm");
        ui.add(
            egui::DragValue::new(&mut app.chart.margin_mm)
                .speed(0.5)
                .range(0.0..=40.0),
        );
    });
    ui.separator();

    let scene = chart_scene_from_export(app);
    let (page_w, page_h) = page_size_pt(&app.chart.page, app.chart.landscape, app.chart.margin_mm);
    let preview_w = 360.0f32;
    let preview_h = preview_w * page_h / page_w;
    let (rect, _) =
        ui.allocate_exact_size(egui::vec2(rect_width(ui), preview_h), egui::Sense::hover());
    let margin = 12.0f32;
    let sky_rect = egui::Rect::from_min_size(
        rect.min + egui::vec2(margin, margin + 18.0),
        egui::vec2(rect.width() - 2.0 * margin, rect.height() - 48.0),
    );
    let key = crate::app::PreviewKey {
        view: scene.view,
        observer: scene.observer,
        jd_utc: scene.jd_utc,
        width: sky_rect.width() as f64,
        height: sky_rect.height() as f64,
        star_mag_limit: scene.star_mag_limit,
        dso_mag_limit: scene.dso_mag_limit,
    };
    if app
        .chart
        .preview_cache
        .as_ref()
        .is_none_or(|(k, _, _)| *k != key)
    {
        let sky = asteria_render::chart::query_visible(&app.catalog, &scene, key.width, key.height);
        let bodies = asteria_render::solar_system_bodies(scene.jd_utc);
        app.chart.preview_cache = Some((key, sky, bodies));
    }
    let Some((_, sky, bodies)) = app.chart.preview_cache.as_ref() else {
        return;
    };
    let mut canvas = asteria_render::canvas::EguiCanvas {
        painter: &ui.painter_at(sky_rect),
        origin: egui::Pos2::ZERO,
        clip: sky_rect,
        font_id: egui::FontId::proportional(8.0),
    };
    asteria_render::chart::render_chart(
        &mut canvas,
        (0.0, 0.0, sky_rect.width(), sky_rect.height()),
        &app.catalog,
        sky,
        &scene,
        bodies,
    );

    ui.horizontal(|ui| {
        ui.label("Save to");
        ui.text_edit_singleline(&mut app.chart.dest);
    });
    ui.horizontal(|ui| {
        if ui.button("Export SVG").clicked() {
            match asteria_render::export_svg(&app.catalog, &scene, page_w, page_h) {
                Ok(svg) => {
                    let path = export_path(app, "svg");
                    match std::fs::write(&path, svg) {
                        Ok(()) => app.chart.status = format!("Wrote {}", path.display()),
                        Err(e) => app.chart.status = format!("SVG error: {e}"),
                    }
                }
                Err(e) => app.chart.status = e,
            }
        }
        if ui.button("Export PDF").clicked() {
            match asteria_render::export_pdf(&app.catalog, &scene, page_w, page_h) {
                Ok(pdf) => {
                    let path = export_path(app, "pdf");
                    match std::fs::write(&path, pdf) {
                        Ok(()) => app.chart.status = format!("Wrote {}", path.display()),
                        Err(e) => app.chart.status = format!("PDF error: {e}"),
                    }
                }
                Err(e) => app.chart.status = e,
            }
        }
        if ui.button("Print").clicked() {
            let svg = asteria_render::export_svg(&app.catalog, &scene, page_w, page_h)
                .unwrap_or_default();
            let path = export_path(app, "svg");
            let _ = std::fs::write(&path, svg);
            let _ = std::process::Command::new("cmd")
                .args(["/C", "start", "", path.to_str().unwrap_or("")])
                .spawn();
            app.chart.status = format!("Opened print preview: {}", path.display());
        }
        if ui.button("Close").clicked() {
            app.dialog = None;
        }
    });
    if !app.chart.status.is_empty() {
        ui.label(&app.chart.status);
    }
}

fn rect_width(_ui: &egui::Ui) -> f32 {
    360.0
}

fn export_path(app: &AsteriaApp, ext: &str) -> PathBuf {
    let name = app.chart.dest.trim();
    if name.is_empty() {
        let safe: String = app
            .chart
            .title
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let stem = safe.trim_matches('_');
        let stem = if stem.is_empty() { "chart" } else { stem };
        return PathBuf::from(format!("asteria_{stem}.{ext}"));
    }
    if name.eq_ignore_ascii_case("print") || name.ends_with('\\') || name.ends_with('/') {
        return PathBuf::from(name).join(format!("asteria_chart.{ext}"));
    }
    let mut p = PathBuf::from(name);
    if p.extension().is_none() {
        p.set_extension(ext);
    }
    p
}

fn page_size_pt(page: &str, landscape: bool, margin_mm: f32) -> (f32, f32) {
    let (w, h) = match page {
        "A4" => (595.28, 841.89),
        "Custom" => (792.0, 612.0),
        _ => (612.0, 792.0),
    };
    let m = margin_mm * 72.0 / 25.4;
    let (w, h) = if landscape { (h, w) } else { (w, h) };
    ((w - 2.0 * m).max(100.0), (h - 2.0 * m).max(100.0))
}

fn chart_scene_from_export(app: &AsteriaApp) -> ChartScene {
    let mut s = app.scene(false);
    s.show_frame = true;
    let fallback = (
        parse_ra_dms_hms(&app.chart.center_ra_hms)
            .map(|x| x.0)
            .unwrap_or(83.85),
        parse_dec_dms(&app.chart.center_dec_dms).unwrap_or(-5.4),
    );
    let (ra, dec) = if app.chart.use_target_center {
        if let Some(hit) = app.catalog.resolve_target(&app.chart.title) {
            if let Some(star) = hit.star {
                asteria_core::coords::xyz_to_radec(
                    glam::DVec3::from_array(star.xyz.map(|x| x as f64)).normalize(),
                )
            } else if let Some(dso) = hit.dso {
                asteria_core::coords::xyz_to_radec(
                    glam::DVec3::from_array(dso.xyz.map(|x| x as f64)).normalize(),
                )
            } else {
                fallback
            }
        } else {
            fallback
        }
    } else {
        fallback
    };
    s.view = asteria_core::ViewState {
        frame: asteria_core::ViewFrame::Equatorial {
            ra_deg: ra,
            dec_deg: dec,
        },
        fov_deg: app.chart.fov_deg,
        orientation: match app.chart.orientation.as_str() {
            "Mirror" => Orientation::Mirrored,
            "Rotate 180°" => Orientation::Rotated180,
            _ => Orientation::Normal,
        },
        projection: match app.chart.projection.as_str() {
            "Gnomonic" => ProjectionKind::Gnomonic,
            _ => ProjectionKind::Stereographic,
        },
    };
    s.star_mag_limit = app.chart.star_mag;
    s.dso_mag_limit = app.chart.dso_mag;
    s.theme = ThemeKind::Print;
    s.reticles = asteria_render::chart::ReticleSet {
        telrad: app.chart.telrad,
        eyepiece: app.chart.eyepiece,
        eyepiece_fov_deg: app.eyepiece_fov(),
    };
    s.layers.ticks = app.chart.ticks;
    s.layers.compass_key = app.chart.compass_key;
    s.layers.constellation_lines = true;
    s.layers.star_labels = true;
    s.layers.dso_labels = true;
    s.title = app.chart.title.clone();
    s
}

fn tonights_best_dialog(app: &mut AsteriaApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label("Aperture mm");
        if ui
            .add(
                egui::DragValue::new(&mut app.prefs.aperture_mm)
                    .speed(5.0)
                    .range(0.0..=1000.0),
            )
            .changed()
        {
            app.cfg.save_prefs(&app.prefs);
        }
        ui.label("Naked-eye limit");
        ui.add(
            egui::DragValue::new(&mut app.prefs.naked_eye_limit)
                .speed(0.1)
                .range(3.0..=8.0),
        );
        ui.label(format!(
            "m_lim {:.1}",
            magnitude_limit(app.prefs.aperture_mm, app.prefs.naked_eye_limit)
        ));
        if ui.button("Recalculate").clicked() {
            app.planning_cache = Some(asteria_core::observing::tonights_best(
                &app.catalog,
                app.prefs.jd_utc - 0.25,
                &app.observer(),
                app.prefs.aperture_mm,
                app.prefs.naked_eye_limit,
                &app.horizon,
                25,
            ));
        }
    });
    let planning = app.planning_cache.clone();
    if let Some((win, list)) = &planning {
        match win {
            None => {
                ui.colored_label(
                    Color32::from_rgb(220, 80, 80),
                    "No dark window (Sun does not reach −12°).",
                );
            }
            Some(w) => {
                let f = |jd: f64| {
                    asteria_core::coords::datetime_from_jd(jd)
                        .format("%H:%M")
                        .to_string()
                };
                ui.label(format!(
                    "Night: {} – {} UTC{}",
                    f(w.start_jd),
                    f(w.end_jd),
                    if w.used_nautical_twilight {
                        " (nautical twilight −12°, no astronomical darkness)"
                    } else {
                        ""
                    }
                ));
                egui::ScrollArea::vertical()
                    .max_height(330.0)
                    .show(ui, |ui| {
                        egui::Grid::new("best_grid").striped(true).show(ui, |ui| {
                            ui.label("Object");
                            ui.label("Score");
                            ui.label("Max alt");
                            ui.label("SB");
                            ui.label("Rise");
                            ui.label("Set");
                            ui.end_row();
                            for b in list {
                                if ui.button(&b.name).clicked() {
                                    let v = glam::DVec3::from_array(b.record.xyz.map(|x| x as f64))
                                        .normalize();
                                    app.center_on(v);
                                    app.inspector = Some(InspectorState::dso(
                                        b.record.meta_offset,
                                        b.name.clone(),
                                    ));
                                    app.dialog = None;
                                }
                                ui.label(format!("{:.1}", b.score));
                                ui.label(format!("{:.0}°", b.max_alt_deg));
                                ui.label(format!("{:.1}", b.surface_brightness));
                                ui.label(
                                    b.rise
                                        .map(|d| d.format("%H:%M").to_string())
                                        .unwrap_or_else(|| "—".into()),
                                );
                                ui.label(
                                    b.set
                                        .map(|d| d.format("%H:%M").to_string())
                                        .unwrap_or_else(|| "—".into()),
                                );
                                ui.end_row();
                            }
                        });
                    });
            }
        }
    }
}

fn locations_dialog(app: &mut AsteriaApp, ui: &mut egui::Ui) {
    ui.label("Locations are stored in locations.toml in the Asteria config directory.");
    let mut changed = false;
    egui::ScrollArea::vertical()
        .max_height(320.0)
        .show(ui, |ui| {
            let mut remove = None;
            for (i, l) in app.locations.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    changed |= ui.text_edit_singleline(&mut l.name).changed();
                    ui.label("Lat");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut l.latitude_deg)
                                .speed(0.1)
                                .range(-90.0..=90.0),
                        )
                        .changed();
                    ui.label("Lon");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut l.longitude_deg)
                                .speed(0.1)
                                .range(-180.0..=180.0),
                        )
                        .changed();
                    ui.label("El");
                    changed |= ui
                        .add(
                            egui::DragValue::new(&mut l.elevation_m)
                                .speed(10.0)
                                .range(0.0..=9000.0),
                        )
                        .changed();
                    if ui.button("Use").clicked() {
                        app.prefs.location_name = l.name.clone();
                        app.prefs.latitude_deg = l.latitude_deg;
                        app.prefs.longitude_deg = l.longitude_deg;
                        app.prefs.elevation_m = l.elevation_m;
                        app.cfg.save_prefs(&app.prefs);
                    }
                    if ui.button("✕").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some(i) = remove {
                app.locations.remove(i);
                changed = true;
            }
        });
    if ui.button("Add location").clicked() {
        app.locations.push(Location {
            name: "New site".into(),
            latitude_deg: 0.0,
            longitude_deg: 0.0,
            elevation_m: 0.0,
            timezone: String::new(),
        });
        changed = true;
    }
    if changed {
        app.cfg.save_locations(&app.locations);
    }
}

fn optics_dialog(app: &mut AsteriaApp, ui: &mut egui::Ui) {
    let mut changed = false;
    let mut remove_telescope = None;
    let mut remove_eyepiece = None;

    ui.label("Telescopes");
    for (index, t) in app.optics.telescopes.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            changed |= ui.text_edit_singleline(&mut t.name).changed();
            ui.label("Aperture mm");
            changed |= ui
                .add(egui::DragValue::new(&mut t.aperture_mm).speed(1.0))
                .changed();
            ui.label("FL mm");
            changed |= ui
                .add(egui::DragValue::new(&mut t.focal_length_mm).speed(5.0))
                .changed();
            if ui.small_button("Remove").clicked() {
                remove_telescope = Some(index);
            }
        });
    }
    if ui.button("Add telescope").clicked() {
        app.optics.telescopes.push(Telescope {
            name: "New scope".into(),
            aperture_mm: 100.0,
            focal_length_mm: 1000.0,
        });
        changed = true;
    }
    ui.separator();
    ui.label("Eyepieces");
    for (index, e) in app.optics.eyepieces.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            changed |= ui.text_edit_singleline(&mut e.name).changed();
            ui.label("FL mm");
            changed |= ui
                .add(egui::DragValue::new(&mut e.focal_length_mm).speed(0.5))
                .changed();
            ui.label("AFOV°");
            changed |= ui
                .add(egui::DragValue::new(&mut e.apparent_fov_deg).speed(1.0))
                .changed();
            if ui.small_button("Remove").clicked() {
                remove_eyepiece = Some(index);
            }
        });
    }
    if ui.button("Add eyepiece").clicked() {
        app.optics.eyepieces.push(Eyepiece {
            name: "New eyepiece".into(),
            focal_length_mm: 20.0,
            apparent_fov_deg: 60.0,
        });
        changed = true;
    }

    if let Some(index) = remove_telescope {
        app.optics.telescopes.remove(index);
        changed = true;
    }
    if let Some(index) = remove_eyepiece {
        app.optics.eyepieces.remove(index);
        changed = true;
    }

    if let (Some(t), Some(e)) = (app.optics.telescopes.first(), app.optics.eyepieces.first()) {
        let tfov = app.optics.eyepiece_true_fov(t, e);
        app.reticles.eyepiece_fov_deg = tfov;
        ui.label(format!("True eyepiece FOV: {:.3}°", tfov));
    }
    if changed {
        app.cfg.save_optics(&app.optics);
    }
}

fn horizon_dialog(app: &mut AsteriaApp, ui: &mut egui::Ui) {
    ui.label("One Azimuth / Altitude pair per line (degrees), e.g. `0 5`, `45 12`. Wraps at 360°.");
    let mut text = app
        .horizon
        .points
        .iter()
        .map(|(a, h)| format!("{a:.1} {h:.1}"))
        .collect::<Vec<_>>()
        .join("\n");
    if ui
        .add(
            egui::TextEdit::multiline(&mut text)
                .code_editor()
                .desired_rows(12)
                .desired_width(f32::INFINITY),
        )
        .changed()
    {
        match HorizonProfile::parse(&text) {
            Ok(h) => {
                app.horizon = h;
                app.cfg.save_horizon(&app.horizon);
            }
            Err(e) => {
                app.status_msg = format!("Horizon: {e}");
            }
        }
    }
    ui.label(format!("{} points", app.horizon.points.len()));
}

fn annotations_dialog(app: &mut AsteriaApp, ui: &mut egui::Ui) {
    let mut changed = false;
    ui.heading("Markers");
    let mut remove_m = None;
    for (i, m) in app.annotations.marker.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            changed |= ui.text_edit_singleline(&mut m.label).changed();
            egui::ComboBox::from_id_salt(format!("sym_{}", m.id))
                .selected_text(&m.symbol)
                .show_ui(ui, |ui| {
                    for s in ["Crosshair", "Circle", "Diamond", "Flag"] {
                        if ui
                            .selectable_value(&mut m.symbol, s.to_string(), s)
                            .clicked()
                        {
                            changed = true;
                        }
                    }
                });
            let mut col = egui::Color32::from_hex(&m.color_hex)
                .unwrap_or_else(|_| egui::Color32::from_rgb(255, 204, 0));
            if ui.color_edit_button_srgba(&mut col).changed() {
                m.color_hex = format!("#{:02x}{:02x}{:02x}", col.r(), col.g(), col.b());
                changed = true;
            }
            changed |= ui.checkbox(&mut m.show_on_print, "Print").changed();
            if ui.button("✕").clicked() {
                remove_m = Some(i);
            }
        });
        ui.label(format!(
            "RA {:.3}° Dec {:.3}°",
            m.ra_j2000_deg, m.dec_j2000_deg
        ));
    }
    if let Some(i) = remove_m {
        app.annotations.marker.remove(i);
        changed = true;
    }
    ui.separator();
    ui.heading("Notes");
    let mut remove_n = None;
    for (i, n) in app.annotations.note.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            changed |= ui.text_edit_singleline(&mut n.target_id).changed();
            changed |= ui.text_edit_singleline(&mut n.title).changed();
            if ui.button("✕").clicked() {
                remove_n = Some(i);
            }
        });
        changed |= ui.text_edit_multiline(&mut n.body).changed();
        ui.horizontal(|ui| {
            ui.label("Eyepiece");
            changed |= ui.text_edit_singleline(&mut n.eyepiece).changed();
            ui.label("Seeing 1–5");
            changed |= ui
                .add(egui::DragValue::new(&mut n.seeing_rating).range(1..=5))
                .changed();
        });
        ui.separator();
    }
    if let Some(i) = remove_n {
        app.annotations.note.remove(i);
        changed = true;
    }
    if changed {
        app.cfg.save_annotations(&app.annotations);
    }
}

fn ephemeris_dialog(app: &mut AsteriaApp, ui: &mut egui::Ui) {
    let jd = app.prefs.jd_utc;
    let obs = app.observer();
    let dt = asteria_core::coords::datetime_from_jd(jd);
    ui.label(format!(
        "{} · Lat {:.2}° Lon {:.2}° El {:.0}m",
        dt.format("%Y-%m-%d %H:%M UTC"),
        obs.latitude_deg,
        obs.longitude_deg,
        obs.elevation_m
    ));
    let phase = asteria_core::ephemeris::lunar_phase(jd);
    ui.label(format!(
        "Moon: {} · {:.0}% illuminated · age {:.1}d",
        phase.name,
        phase.illuminated_fraction * 100.0,
        phase.age_days
    ));
    ui.separator();
    egui::Grid::new("eph_grid").striped(true).show(ui, |ui| {
        ui.label("Body");
        ui.label("RA (J2000)");
        ui.label("Dec");
        ui.label("Az");
        ui.label("Alt");
        ui.label("Mag");
        ui.label("Dist");
        ui.label("Phase");
        ui.end_row();
        for &b in &Body::ALL {
            let p = body_position(b, jd);
            let (az, alt) = apparent_altaz(p.xyz_j2000, jd, &obs);
            if ui.button(b.name()).clicked() {
                app.center_on(p.xyz_j2000);
            }
            ui.label(format_ra(p.ra_deg));
            ui.label(format_dec(p.dec_deg));
            ui.label(format!("{:.1}°", az));
            ui.label(format!("{:.1}°", alt));
            ui.label(format!("{:.1}", p.magnitude));
            let d = if b == Body::Moon {
                format!("{:.0} km", p.distance_au * asteria_core::ephemeris::AU_KM)
            } else {
                format!("{:.3} AU", p.distance_au)
            };
            ui.label(d);
            ui.label(format!("{:.0}%", p.illuminated_fraction * 100.0));
            ui.end_row();
        }
    });
    let ev = asteria_core::ephemeris::solar_events(jd - 0.5, 2.0, &obs);
    let f = |o: Option<f64>| {
        o.map(|d| {
            asteria_core::coords::datetime_from_jd(d)
                .format("%H:%M UTC")
                .to_string()
        })
        .unwrap_or_else(|| "—".into())
    };
    ui.separator();
    ui.label(format!(
        "Sunrise {} · Sunset {} · 12° twilight {}–{} · 18° twilight {}–{}",
        f(ev.sunrise),
        f(ev.sunset),
        f(ev.morning_twilight_12),
        f(ev.evening_twilight_12),
        f(ev.morning_twilight_18),
        f(ev.evening_twilight_18)
    ));
}

fn about_dialog(ui: &mut egui::Ui) {
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    const COMMIT: &str = env!("ASTERIA_GIT_COMMIT");
    const COMPILE_DATE: &str = env!("ASTERIA_COMPILE_DATE");
    const RUSTC: &str = env!("ASTERIA_RUSTC_VERSION");

    ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
        ui.heading(format!("Asteria {VERSION}"));
        ui.label(format!("Commit: {COMMIT} ({COMPILE_DATE})"));
        ui.label(format!("Compiled with: {RUSTC}"));
        ui.label("Desktop planetarium and printable finder-chart engine.");
        ui.separator();
        ui.label("Author: Javier Torres Heredia");
        ui.label("Repository: https://github.com/zen-python/asteria");
        ui.separator();
        ui.label("Data sources: ATHYG, OpenNGC, d3-celestial, Caldwell catalog.");
        ui.label("Ephemerides: VSOP87D, ELP2000-82B, IAU 2006 precession.");
        ui.label("Licenses: CC BY-SA 4.0, BSD-3-Clause, public domain.");
        ui.separator();
        ui.label(
            "Ctrl+F search · Ctrl+P chart · Space play/pause · +/- zoom · Arrows pan · Esc close.",
        );
    });
}

fn date_time_dialog(app: &mut AsteriaApp, ui: &mut egui::Ui) {
    ui.label("UTC date and time (YYYY-MM-DD HH:MM:SS):");
    ui.label(format!("Local: {}", app.time_text()));
    if ui.text_edit_singleline(&mut app.date_input).changed() {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(&app.date_input, "%Y-%m-%d %H:%M:%S")
        {
            let utc = chrono::TimeZone::from_utc_datetime(&chrono::Utc, &dt);
            let jd = asteria_core::coords::julian_date(utc);
            if jd.is_finite() {
                app.prefs.jd_utc = jd;
            }
        }
    }
    ui.horizontal(|ui| {
        ui.label("Display timezone:");
        let opts = crate::timezone::timezone_options(&app.locations);
        let mut selected = app.prefs.timezone.clone();
        egui::ComboBox::from_id_salt("tz_choice")
            .selected_text(&selected)
            .show_ui(ui, |ui| {
                for tz in &opts {
                    ui.selectable_value(&mut selected, tz.clone(), tz);
                }
            });
        if selected != app.prefs.timezone {
            app.prefs.timezone = selected;
            app.cfg.save_prefs(&app.prefs);
        }
    });
    ui.horizontal(|ui| {
        if ui.button("Now").clicked() {
            app.prefs.jd_utc = asteria_core::coords::julian_date(chrono::Utc::now());
            app.prefs.machine_tz = crate::timezone::machine_timezone();
            app.date_input = asteria_core::coords::datetime_from_jd(app.prefs.jd_utc)
                .format("%Y-%m-%d %H:%M:%S")
                .to_string();
        }
        if ui.button("Close").clicked() {
            app.dialog = None;
        }
    });
    ui.label(format!("Current: {}", app.time_text()));
}

fn body_inspector(app: &mut AsteriaApp, ui: &mut egui::Ui, body: Body) {
    let jd = app.prefs.jd_utc;
    let obs = app.observer();
    let p = body_position(body, jd);
    let v = p.xyz_j2000;
    let (az, alt) = apparent_altaz(v, jd, &obs);
    let (ra_j2000, dec_j2000) = asteria_core::coords::xyz_to_radec(v);
    let of_date = asteria_core::coords::precess_j2000_to_date(v, jd_utc_to_tt(jd));
    let (ra_date, dec_date) = asteria_core::coords::xyz_to_radec(of_date);
    let day = jd.floor() as i64;
    let rts = match app.body_rts_cache {
        Some((cached_body, cached_day, ref rts)) if cached_body == body && cached_day == day => {
            rts.clone()
        }
        _ => {
            let alt_offset = if matches!(body, Body::Sun | Body::Moon) {
                -0.833
            } else {
                0.0
            };
            let rts = rise_transit_set_with(
                |t| body_position(body, t).xyz_j2000,
                jd - 0.5,
                &obs,
                &app.horizon,
                alt_offset,
            );
            app.body_rts_cache = Some((body, day, rts.clone()));
            rts
        }
    };
    let fmt = |jd: f64| {
        format!(
            "{} UTC ({})",
            asteria_core::coords::datetime_from_jd(jd).format("%Y-%m-%d %H:%M"),
            crate::timezone::format_local_short(jd, &app.prefs, &app.locations)
        )
    };
    let accent = asteria_render::theme::Theme::new(app.theme_kind())
        .dso
        .egui();
    ui.label(RichText::new("Solar System body").color(accent));
    ui.separator();
    ui.label(format!(
        "J2000:  {}  {}",
        format_ra(ra_j2000),
        format_dec(dec_j2000)
    ));
    ui.label(format!(
        "Date:   {}  {}",
        format_ra(ra_date),
        format_dec(dec_date)
    ));
    ui.label(format!("Alt/Az: {:.1}° / {:.1}°", alt, az));
    let dist = if body == Body::Moon {
        format!("{:.0} km", p.distance_au * asteria_core::ephemeris::AU_KM)
    } else {
        format!("{:.4} AU", p.distance_au)
    };
    ui.label(format!("Mag: {:.2}   Distance: {}", p.magnitude, dist));
    ui.label(format!(
        "Phase: {:.1}°   Illuminated: {:.0}%",
        p.phase_angle_deg,
        p.illuminated_fraction * 100.0
    ));
    ui.label(format!(
        "Apparent diameter: {:.1}′",
        p.angular_diameter_arcsec / 60.0
    ));
    ui.separator();
    ui.label("Rise / Transit / Set");
    ui.label(format!(
        "Rise:    {}",
        rts.rise.map(fmt).unwrap_or_else(|| "—".into())
    ));
    ui.label(format!(
        "Transit: {}",
        rts.transit.map(fmt).unwrap_or_else(|| "—".into())
    ));
    ui.label(format!(
        "Set:     {}",
        rts.set.map(fmt).unwrap_or_else(|| "—".into())
    ));
    ui.label(format!(
        "Max alt: {:.1}°{}",
        rts.max_alt_deg,
        if rts.circumpolar {
            " (circumpolar)"
        } else if rts.never_rises {
            " (never rises)"
        } else {
            ""
        }
    ));
    ui.separator();
    ui.horizontal(|ui| {
        if ui.button("Center").clicked() {
            app.center_on(v);
        }
        if ui.button("Lock").clicked() {
            app.center_on(v);
            app.playing = false;
        }
    });
}
