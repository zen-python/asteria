//! Color palettes for Screen, Night Vision and Print themes (SPEC §5.4).
use crate::canvas::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeKind {
    Screen,
    NightVision,
    Print,
}

impl ThemeKind {
    pub fn from_name(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "night" | "night vision" | "nightvision" => Self::NightVision,
            "print" | "print preview" => Self::Print,
            _ => Self::Screen,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Screen => "Screen",
            Self::NightVision => "Night Vision",
            Self::Print => "Print",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub kind: ThemeKind,
    pub sky_top: Color,
    pub sky_bottom: Color,
    pub chrome: Color,
    pub grid: Color,
    pub grid_emphasis: Color,
    pub grid_az: Color,
    pub grid_eq: Color,
    pub horizon_line: Color,
    pub dock_bg: Color,
    pub dock_text: Color,
    pub constellation: Color,
    pub constellation_bound: Color,
    pub label: Color,
    pub label_dim: Color,
    pub star: Color,
    pub dso: Color,
    pub reticle: Color,
    pub horizon_ground: Color,
    pub ground_between: Color,
    pub ground_below: Color,
    pub foreground: Color,
    pub compass: Color,
}

impl Theme {
    pub fn new(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::Screen => Self {
                kind,
                sky_top: Color::hex(0x000838),
                sky_bottom: Color::hex(0x000018),
                chrome: Color::hex(0x2B2F36),
                grid: Color::rgba(70, 100, 160, 55),
                grid_emphasis: Color::rgba(110, 150, 210, 105),
                grid_az: Color::hex(0x4A7A5A),
                grid_eq: Color::hex(0x5A5A8A),
                horizon_line: Color::hex(0xE8E8E8),
                dock_bg: Color::hex(0x2B2F36),
                dock_text: Color::hex(0xE8EEF8),
                constellation: Color::rgba(95, 155, 215, 150),
                constellation_bound: Color::rgba(70, 110, 165, 60),
                label: Color::hex(0xC8D8F0),
                label_dim: Color::rgba(160, 185, 220, 170),
                star: Color::WHITE,
                dso: Color::hex(0x70D8C8),
                reticle: Color::rgba(230, 120, 90, 190),
                horizon_ground: Color::hex(0x0A1912),
                ground_between: Color::hex(0x14251C),
                ground_below: Color::hex(0x0A1912),
                foreground: Color::hex(0xE8EEF8),
                compass: Color::hex(0xFDAC6A),
            },
            ThemeKind::NightVision => Self {
                kind,
                sky_top: Color::BLACK,
                sky_bottom: Color::BLACK,
                chrome: Color::hex(0x1A0000),
                grid: Color::rgba(90, 0, 0, 70),
                grid_emphasis: Color::rgba(150, 10, 10, 120),
                grid_az: Color::hex(0x551111),
                grid_eq: Color::hex(0x440808),
                horizon_line: Color::hex(0xFF2222),
                dock_bg: Color::hex(0x1A0000),
                dock_text: Color::hex(0xFF3030),
                constellation: Color::rgba(140, 10, 10, 140),
                constellation_bound: Color::rgba(90, 5, 5, 60),
                label: Color::hex(0xD01010),
                label_dim: Color::rgba(160, 10, 10, 170),
                star: Color::hex(0xFF2020),
                dso: Color::hex(0xCC1818),
                reticle: Color::hex(0xAA0000),
                horizon_ground: Color::hex(0x0E0000),
                ground_between: Color::hex(0x160000),
                ground_below: Color::hex(0x0E0000),
                foreground: Color::hex(0xFF3030),
                compass: Color::hex(0xFF2222),
            },
            ThemeKind::Print => Self {
                kind,
                sky_top: Color::WHITE,
                sky_bottom: Color::WHITE,
                chrome: Color::hex(0xF0F0F0),
                grid: Color::rgba(0, 0, 0, 45),
                grid_emphasis: Color::rgba(0, 0, 0, 100),
                grid_az: Color::hex(0x557766),
                grid_eq: Color::hex(0x666688),
                horizon_line: Color::hex(0x333333),
                dock_bg: Color::hex(0xF0F0F0),
                dock_text: Color::BLACK,
                constellation: Color::rgba(0, 0, 0, 95),
                constellation_bound: Color::rgba(0, 0, 0, 40),
                label: Color::BLACK,
                label_dim: Color::rgba(0, 0, 0, 150),
                star: Color::BLACK,
                dso: Color::BLACK,
                reticle: Color::hex(0x666666),
                horizon_ground: Color::hex(0xEEEEEE),
                ground_between: Color::hex(0xF0F0F0),
                ground_below: Color::hex(0xEEEEEE),
                foreground: Color::BLACK,
                compass: Color::hex(0x333333),
            },
        }
    }

    /// Star color from B-V color index; monochrome in Night Vision and Print.
    pub fn star_color(&self, bv: f64) -> Color {
        if self.kind != ThemeKind::Screen {
            return self.star;
        }
        let t = bv.clamp(-0.4, 2.0);
        let (r, g, b) = if t < 0.0 {
            let k = (t + 0.4) / 0.4;
            (155.0 + 100.0 * k, 180.0 + 75.0 * k, 255.0)
        } else if t < 1.6 {
            let k = t / 1.6;
            (255.0, 255.0 - 110.0 * k, 255.0 - 215.0 * k)
        } else {
            let k = (t - 1.6) / 0.4;
            (255.0, 145.0 - 55.0 * k, 40.0 - 15.0 * k)
        };
        Color::rgb(r as u8, g as u8, b as u8)
    }
}
