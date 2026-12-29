//! Shared vector drawing surface implemented for egui, SVG and PDF.
//! Canvas methods take coordinates local to the drawing rect (+x right, +y down);
//! `EguiCanvas` maps them into its painter's coordinate space via `abs()`.
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke as EguiStroke, StrokeKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const BLACK: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 255,
    };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
        a: 255,
    };
    pub const TRANSPARENT: Self = Self {
        r: 0,
        g: 0,
        b: 0,
        a: 0,
    };
    pub fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }
    pub fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }
    pub fn hex(v: u32) -> Self {
        Self {
            r: ((v >> 16) & 255) as u8,
            g: ((v >> 8) & 255) as u8,
            b: (v & 255) as u8,
            a: 255,
        }
    }
    pub fn with_alpha(mut self, a: u8) -> Self {
        self.a = a;
        self
    }
    pub fn egui(self) -> Color32 {
        Color32::from_rgba_unmultiplied(self.r, self.g, self.b, self.a)
    }
    pub fn css(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!(
                "rgba({},{},{},{:.3})",
                self.r,
                self.g,
                self.b,
                self.a as f32 / 255.0
            )
        }
    }
    pub fn krilla(self) -> krilla::color::rgb::Color {
        krilla::color::rgb::Color::new(self.r, self.g, self.b)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}
impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Map a local canvas point into painter coordinates. `origin` is the local-space
/// offset (normally zero); `clip.min` is the rect's position in the painter's space.
pub fn local_to_painter(origin: Pos2, clip_min: Pos2, p: Point) -> Pos2 {
    Pos2::new(origin.x + p.x + clip_min.x, origin.y + p.y + clip_min.y)
}

pub trait Canvas {
    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color);
    fn fill_polygon(&mut self, pts: &[Point], color: Color);
    fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color, width: f32);
    fn line(&mut self, a: Point, b: Point, color: Color, width: f32);
    fn polyline(&mut self, pts: &[Point], color: Color, width: f32, closed: bool);
    fn circle(&mut self, center: Point, radius: f32, color: Color, width: f32, fill: Option<Color>);
    fn ellipse(
        &mut self,
        center: Point,
        rx: f32,
        ry: f32,
        angle_deg: f32,
        color: Color,
        width: f32,
    );
    fn text(&mut self, pos: Point, text: &str, size: f32, color: Color, bold: bool);
    /// Background painted behind exported labels for legibility over sky content.
    fn label_bg(&self) -> Option<Color> {
        None
    }
    fn push_clip_rect(&mut self, _x: f32, _y: f32, _w: f32, _h: f32) {}
    fn pop_clip(&mut self) {}
}

pub struct EguiCanvas<'a> {
    pub painter: &'a Painter,
    pub origin: Pos2,
    pub clip: Rect,
    pub font_id: egui::FontId,
}

impl EguiCanvas<'_> {
    fn abs(&self, p: Point) -> Pos2 {
        local_to_painter(self.origin, self.clip.min, p)
    }
}

impl Canvas for EguiCanvas<'_> {
    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        let r = Rect::from_min_max(
            self.abs(Point::new(x, y)),
            self.abs(Point::new(x + w, y + h)),
        );
        if !r.intersects(self.clip) {
            return;
        }
        self.painter
            .rect_filled(r.intersect(self.clip), 0.0, color.egui());
    }
    fn fill_polygon(&mut self, pts: &[Point], color: Color) {
        if pts.len() < 3 {
            return;
        }
        let v: Vec<Pos2> = pts.iter().map(|&p| self.abs(p)).collect();
        self.painter
            .add(Shape::convex_polygon(v, color.egui(), EguiStroke::NONE));
    }
    fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color, width: f32) {
        let r = Rect::from_min_max(
            self.abs(Point::new(x, y)),
            self.abs(Point::new(x + w, y + h)),
        );
        self.painter.rect_stroke(
            r,
            0.0,
            EguiStroke::new(width, color.egui()),
            StrokeKind::Outside,
        );
    }
    fn line(&mut self, a: Point, b: Point, color: Color, width: f32) {
        self.painter.line_segment(
            [self.abs(a), self.abs(b)],
            EguiStroke::new(width, color.egui()),
        );
    }
    fn polyline(&mut self, pts: &[Point], color: Color, width: f32, closed: bool) {
        if pts.len() < 2 {
            return;
        }
        let mut v: Vec<Pos2> = pts.iter().map(|&p| self.abs(p)).collect();
        if closed {
            v.push(v[0]);
        }
        self.painter
            .add(Shape::line(v, EguiStroke::new(width, color.egui())));
    }
    fn circle(
        &mut self,
        center: Point,
        radius: f32,
        color: Color,
        width: f32,
        fill: Option<Color>,
    ) {
        let c = self.abs(center);
        if let Some(f) = fill {
            self.painter.circle_filled(c, radius, f.egui());
        }
        if width > 0.0 {
            self.painter
                .circle_stroke(c, radius, EguiStroke::new(width, color.egui()));
        }
    }
    fn ellipse(
        &mut self,
        center: Point,
        rx: f32,
        ry: f32,
        angle_deg: f32,
        color: Color,
        width: f32,
    ) {
        let c = self.abs(center);
        let rot = egui::emath::Rot2::from_angle(angle_deg.to_radians());
        let n = 24;
        let mut v = Vec::with_capacity(n + 1);
        for i in 0..n {
            let a = i as f32 * std::f32::consts::TAU / n as f32;
            v.push(c + rot * egui::vec2(rx * a.cos(), ry * a.sin()));
        }
        v.push(v[0]);
        self.painter
            .add(Shape::line(v, EguiStroke::new(width, color.egui())));
    }
    fn text(&mut self, pos: Point, text: &str, size: f32, color: Color, bold: bool) {
        let mut fid = self.font_id.clone();
        fid.size = size;
        if bold {
            fid.family = egui::FontFamily::Proportional;
        }
        self.painter.text(
            self.abs(pos),
            egui::Align2::LEFT_TOP,
            text,
            fid,
            color.egui(),
        );
    }
}

pub struct SvgCanvas {
    pub out: String,
    pub width: f32,
    pub height: f32,
    clip_count: usize,
    clip_depth: usize,
}

impl SvgCanvas {
    pub fn new(width: f32, height: f32) -> Self {
        Self {
            out: format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{:.2}\" height=\"{:.2}\" viewBox=\"0 0 {:.2} {:.2}\">\n",
                         width, height, width, height),
            width,
            height,
            clip_count: 0,
            clip_depth: 0,
        }
    }
    pub fn finish(mut self) -> String {
        while self.clip_depth > 0 {
            self.out.push_str("</g>\n");
            self.clip_depth -= 1;
        }
        self.out.push_str("</svg>\n");
        self.out
    }
    fn esc(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }
}

impl Canvas for SvgCanvas {
    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        self.out.push_str(&format!(
            "<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"{}\"/>\n",
            x,
            y,
            w,
            h,
            color.css()
        ));
    }
    fn fill_polygon(&mut self, pts: &[Point], color: Color) {
        if pts.len() < 3 {
            return;
        }
        let d: String = pts
            .iter()
            .enumerate()
            .map(|(i, p)| format!("{}{:.2} {:.2}", if i == 0 { "M" } else { "L" }, p.x, p.y))
            .collect::<Vec<_>>()
            .join(" ");
        self.out
            .push_str(&format!("<path d=\"{} Z\" fill=\"{}\"/>\n", d, color.css()));
    }
    fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color, width: f32) {
        self.out.push_str(&format!("<rect x=\"{:.2}\" y=\"{:.2}\" width=\"{:.2}\" height=\"{:.2}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{:.2}\"/>\n",
                                   x, y, w, h, color.css(), width));
    }
    fn line(&mut self, a: Point, b: Point, color: Color, width: f32) {
        self.out.push_str(&format!("<line x1=\"{:.2}\" y1=\"{:.2}\" x2=\"{:.2}\" y2=\"{:.2}\" stroke=\"{}\" stroke-width=\"{:.2}\"/>\n",
                                   a.x, a.y, b.x, b.y, color.css(), width));
    }
    fn polyline(&mut self, pts: &[Point], color: Color, width: f32, closed: bool) {
        if pts.len() < 2 {
            return;
        }
        let mut d = format!("M {:.2} {:.2}", pts[0].x, pts[0].y);
        for p in &pts[1..] {
            d.push_str(&format!(" L {:.2} {:.2}", p.x, p.y));
        }
        if closed {
            d.push_str(" Z");
        }
        self.out.push_str(&format!(
            "<path d=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{:.2}\"/>\n",
            d,
            color.css(),
            width
        ));
    }
    fn circle(
        &mut self,
        center: Point,
        radius: f32,
        color: Color,
        width: f32,
        fill: Option<Color>,
    ) {
        let f = fill.map(|c| c.css()).unwrap_or_else(|| "none".to_string());
        self.out.push_str(&format!("<circle cx=\"{:.2}\" cy=\"{:.2}\" r=\"{:.2}\" fill=\"{}\" stroke=\"{}\" stroke-width=\"{:.2}\"/>\n",
                                   center.x, center.y, radius, f, color.css(), width));
    }
    fn ellipse(
        &mut self,
        center: Point,
        rx: f32,
        ry: f32,
        angle_deg: f32,
        color: Color,
        width: f32,
    ) {
        self.out.push_str(&format!("<ellipse cx=\"{:.2}\" cy=\"{:.2}\" rx=\"{:.2}\" ry=\"{:.2}\" transform=\"rotate({:.2} {:.2} {:.2})\" fill=\"none\" stroke=\"{}\" stroke-width=\"{:.2}\"/>\n",
                                   center.x, center.y, rx.max(0.1), ry.max(0.1), angle_deg, center.x, center.y, color.css(), width));
    }
    fn text(&mut self, pos: Point, text: &str, size: f32, color: Color, bold: bool) {
        let weight = if bold { "bold" } else { "normal" };
        self.out.push_str(&format!("<text x=\"{:.2}\" y=\"{:.2}\" font-family=\"sans-serif\" font-size=\"{:.2}\" font-weight=\"{}\" fill=\"{}\">{}</text>\n",
                                   pos.x, pos.y + size * 0.85, size, weight, color.css(), Self::esc(text)));
    }
    fn label_bg(&self) -> Option<Color> {
        Some(Color::WHITE)
    }
    fn push_clip_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.clip_count += 1;
        let id = format!("clip{}", self.clip_count);
        self.out.push_str(&format!(
            "<defs><clipPath id=\"{id}\"><rect x=\"{x:.2}\" y=\"{y:.2}\" width=\"{w:.2}\" height=\"{h:.2}\"/></clipPath></defs>\n<g clip-path=\"url(#{id})\">\n"
        ));
        self.clip_depth += 1;
    }
    fn pop_clip(&mut self) {
        if self.clip_depth > 0 {
            self.out.push_str("</g>\n");
            self.clip_depth -= 1;
        }
    }
}

/// PDF canvas using krilla, borrowing a live surface from the caller's Document/Page.
pub struct PdfCanvas<'a, 'b> {
    surface: &'a mut krilla::surface::Surface<'b>,
    font: Option<krilla::text::Font>,
    #[allow(dead_code)]
    width: f32,
    #[allow(dead_code)]
    height: f32,
}

impl<'a, 'b> PdfCanvas<'a, 'b> {
    pub fn new(surface: &'a mut krilla::surface::Surface<'b>, width: f32, height: f32) -> Self {
        // Always embed a fallback so PDF text survives on minimal systems.
        let data =
            find_system_font().unwrap_or_else(|| epaint_default_fonts::UBUNTU_LIGHT.to_vec());
        let font = krilla::text::Font::new(data.into(), 0);
        Self {
            surface,
            font,
            width,
            height,
        }
    }
    fn opacity(color: Color) -> krilla::num::NormalizedF32 {
        krilla::num::NormalizedF32::new(color.a as f32 / 255.0)
            .unwrap_or(krilla::num::NormalizedF32::ONE)
    }
    fn path_from_points(pts: &[Point], closed: bool) -> Option<krilla::geom::Path> {
        if pts.len() < 2 {
            return None;
        }
        let mut pb = krilla::geom::PathBuilder::new();
        pb.move_to(pts[0].x, pts[0].y);
        for p in &pts[1..] {
            pb.line_to(p.x, p.y);
        }
        if closed {
            pb.close();
        }
        pb.finish()
    }
}

fn find_system_font() -> Option<Vec<u8>> {
    let candidates = [
        "C:/Windows/Fonts/arial.ttf",
        "C:/Windows/Fonts/segoeui.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/Library/Fonts/Arial.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
    ];
    for p in candidates {
        if let Ok(data) = std::fs::read(p) {
            return Some(data);
        }
    }
    None
}

impl Canvas for PdfCanvas<'_, '_> {
    fn label_bg(&self) -> Option<Color> {
        Some(Color::WHITE)
    }

    fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if let Some(path) = Self::path_from_points(
            &[
                Point::new(x, y),
                Point::new(x + w, y),
                Point::new(x + w, y + h),
                Point::new(x, y + h),
            ],
            true,
        ) {
            let s = &mut *self.surface;
            s.set_fill(Some(krilla::paint::Fill {
                paint: color.krilla().into(),
                rule: Default::default(),
                opacity: Self::opacity(color),
            }));
            s.set_stroke(None);
            s.draw_path(&path);
        }
    }
    fn fill_polygon(&mut self, pts: &[Point], color: Color) {
        if let Some(path) = Self::path_from_points(pts, true) {
            let s = &mut *self.surface;
            s.set_fill(Some(krilla::paint::Fill {
                paint: color.krilla().into(),
                rule: Default::default(),
                opacity: Self::opacity(color),
            }));
            s.set_stroke(None);
            s.draw_path(&path);
        }
    }
    fn stroke_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color, width: f32) {
        self.polyline(
            &[
                Point::new(x, y),
                Point::new(x + w, y),
                Point::new(x + w, y + h),
                Point::new(x, y + h),
            ],
            color,
            width,
            true,
        );
    }
    fn line(&mut self, a: Point, b: Point, color: Color, width: f32) {
        self.polyline(&[a, b], color, width, false);
    }
    fn polyline(&mut self, pts: &[Point], color: Color, width: f32, closed: bool) {
        if let Some(path) = Self::path_from_points(pts, closed) {
            let s = &mut *self.surface;
            s.set_fill(None);
            s.set_stroke(Some(krilla::paint::Stroke {
                paint: color.krilla().into(),
                width,
                miter_limit: 4.0,
                line_cap: Default::default(),
                line_join: Default::default(),
                opacity: Self::opacity(color),
                dash: None,
            }));
            s.draw_path(&path);
        }
    }
    fn circle(
        &mut self,
        center: Point,
        radius: f32,
        color: Color,
        width: f32,
        fill: Option<Color>,
    ) {
        if let Some(fill) = fill {
            let n = 16;
            let pts: Vec<Point> = (0..n)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / n as f32;
                    Point::new(center.x + radius * a.cos(), center.y + radius * a.sin())
                })
                .collect();
            self.fill_polygon(&pts, fill);
        }
        if width > 0.0 {
            let n = 24;
            let pts: Vec<Point> = (0..n)
                .map(|i| {
                    let a = i as f32 * std::f32::consts::TAU / n as f32;
                    Point::new(center.x + radius * a.cos(), center.y + radius * a.sin())
                })
                .collect();
            self.polyline(&pts, color, width, true);
        }
    }
    fn ellipse(
        &mut self,
        center: Point,
        rx: f32,
        ry: f32,
        angle_deg: f32,
        color: Color,
        width: f32,
    ) {
        let a = angle_deg.to_radians();
        let (ca, sa) = (a.cos(), a.sin());
        let n = 24;
        let pts: Vec<Point> = (0..n)
            .map(|i| {
                let t = i as f32 * std::f32::consts::TAU / n as f32;
                let (lx, ly) = (rx.max(0.2) * t.cos(), ry.max(0.2) * t.sin());
                Point::new(center.x + lx * ca - ly * sa, center.y + lx * sa + ly * ca)
            })
            .collect();
        self.polyline(&pts, color, width, true);
    }
    fn text(&mut self, pos: Point, text: &str, size: f32, color: Color, _bold: bool) {
        let Some(font) = self.font.clone() else {
            return;
        };
        let s = &mut *self.surface;
        s.set_fill(Some(krilla::paint::Fill {
            paint: color.krilla().into(),
            rule: Default::default(),
            opacity: Self::opacity(color),
        }));
        s.set_stroke(None);
        s.draw_text(
            krilla::geom::Point::from_xy(pos.x, pos.y + size),
            font,
            size,
            text,
            false,
            krilla::text::TextDirection::Auto,
        );
    }
    fn push_clip_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        if let Some(path) = Self::path_from_points(
            &[
                Point::new(x, y),
                Point::new(x + w, y),
                Point::new(x + w, y + h),
                Point::new(x, y + h),
            ],
            true,
        ) {
            self.surface
                .push_clip_path(&path, &krilla::paint::FillRule::NonZero);
        }
    }
    fn pop_clip(&mut self) {
        self.surface.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_font_is_valid_for_pdf() {
        assert!(krilla::text::Font::new(epaint_default_fonts::UBUNTU_LIGHT.into(), 0).is_some());
    }

    #[test]
    fn local_to_painter_offsets_by_clip_min() {
        let clip = Rect::from_min_size(Pos2::new(32.0, 66.0), egui::vec2(800.0, 600.0));
        let p = local_to_painter(Pos2::ZERO, clip.min, Point::new(400.0, 300.0));
        assert_eq!(p, Pos2::new(432.0, 366.0));
    }
}
