//! Draws the tray icon as raw RGBA so it can be tested without a display and handed to any tray
//! API (Tauri takes RGBA directly).
//!
//! Modes (see [`TrayDisplay`]): a percentage in pixel digits coloured by level, a ring meter, or
//! just the quietbuilds ring logo. Colours come from `docs/BRAND.md`.

use crate::config::{TrayColor, TrayDisplay, TrayStyle};
use crate::projection::{level, Level};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconTheme {
    /// Dark taskbar / panel: light foreground.
    Dark,
    /// Light taskbar / panel: dark foreground.
    Light,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconImage {
    pub size: u32,
    pub rgba: Vec<u8>,
}

impl IconImage {
    fn new(size: u32) -> Self {
        Self {
            size,
            rgba: vec![0; (size * size * 4) as usize],
        }
    }
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.size + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }
    fn blend(&mut self, x: u32, y: u32, c: [u8; 3], alpha: f32) {
        if x >= self.size || y >= self.size || alpha <= 0.0 {
            return;
        }
        let i = ((y * self.size + x) * 4) as usize;
        let a = alpha.clamp(0.0, 1.0);
        let dst_a = self.rgba[i + 3] as f32 / 255.0;
        let out_a = a + dst_a * (1.0 - a);
        for k in 0..3 {
            let src = c[k] as f32;
            let dst = self.rgba[i + k] as f32;
            let v = if out_a > 0.0 {
                (src * a + dst * dst_a * (1.0 - a)) / out_a
            } else {
                0.0
            };
            self.rgba[i + k] = v.round() as u8;
        }
        self.rgba[i + 3] = (out_a * 255.0).round() as u8;
    }
}

/// Meter colours from BRAND.md (`--ok`, `--warn`, `--crit`).
pub fn level_color(l: Level, theme: IconTheme) -> [u8; 3] {
    match (l, theme) {
        (Level::Ok, IconTheme::Dark) => [0x4a, 0xde, 0x80],
        (Level::Ok, IconTheme::Light) => [0x15, 0x80, 0x3d],
        (Level::Warn, IconTheme::Dark) => [0xf5, 0xb4, 0x00],
        (Level::Warn, IconTheme::Light) => [0xca, 0x8a, 0x04],
        (Level::Critical, IconTheme::Dark) => [0xf8, 0x71, 0x71],
        (Level::Critical, IconTheme::Light) => [0xdc, 0x26, 0x26],
    }
}

fn fg(theme: IconTheme) -> [u8; 3] {
    match theme {
        IconTheme::Dark => [0xff, 0xff, 0xff],
        IconTheme::Light => [0x00, 0x00, 0x00],
    }
}

const GLYPHS: [(char, [u8; 5]); 17] = [
    ('0', [0b111, 0b101, 0b101, 0b101, 0b111]),
    ('1', [0b010, 0b110, 0b010, 0b010, 0b111]),
    ('2', [0b111, 0b001, 0b111, 0b100, 0b111]),
    ('3', [0b111, 0b001, 0b111, 0b001, 0b111]),
    ('4', [0b101, 0b101, 0b111, 0b001, 0b001]),
    ('5', [0b111, 0b100, 0b111, 0b001, 0b111]),
    ('6', [0b111, 0b100, 0b111, 0b101, 0b111]),
    ('7', [0b111, 0b001, 0b001, 0b001, 0b001]),
    ('8', [0b111, 0b101, 0b111, 0b101, 0b111]),
    ('9', [0b111, 0b101, 0b111, 0b001, 0b111]),
    ('!', [0b010, 0b010, 0b010, 0b000, 0b010]),
    ('-', [0b000, 0b000, 0b111, 0b000, 0b000]),
    ('h', [0b100, 0b100, 0b111, 0b101, 0b101]),
    ('m', [0b000, 0b000, 0b111, 0b111, 0b101]),
    ('d', [0b001, 0b001, 0b111, 0b101, 0b111]),
    ('k', [0b100, 0b101, 0b110, 0b101, 0b101]),
    ('$', [0b111, 0b110, 0b111, 0b011, 0b111]),
];

fn glyph(c: char) -> [u8; 5] {
    GLYPHS
        .iter()
        .find(|(g, _)| *g == c)
        .map(|(_, b)| *b)
        .unwrap_or([0; 5])
}

fn draw_text(img: &mut IconImage, text: &str, color: [u8; 3]) {
    draw_text_fit(img, text, color, img.size);
}

/// Draw `text` centred, scaled to fit a `box_px` square.
fn draw_text_fit(img: &mut IconImage, text: &str, color: [u8; 3], box_px: u32) {
    let n = text.chars().count() as u32;
    let units_w = n * 3 + n.saturating_sub(1);
    let scale = (box_px / units_w.max(1)).min(box_px * 4 / 25).max(1);
    let w = units_w * scale;
    let h = 5 * scale;
    let ox = (img.size - w.min(img.size)) / 2;
    let oy = (img.size - h.min(img.size)) / 2;
    for (i, c) in text.chars().enumerate() {
        let gx = ox + i as u32 * 4 * scale;
        for (row, bits) in glyph(c).iter().enumerate() {
            for col in 0..3u32 {
                if bits & (0b100 >> col) != 0 {
                    for dy in 0..scale {
                        for dx in 0..scale {
                            img.blend(
                                gx + col * scale + dx,
                                oy + row as u32 * scale + dy,
                                color,
                                1.0,
                            );
                        }
                    }
                }
            }
        }
    }
}

/// The gauge logo, centred in the icon box, in one colour. Static brand mark only; the ring
/// meters stay rings because they show a usage fraction.
fn draw_gauge(img: &mut IconImage, color: [u8; 3]) {
    let size = img.size as f32;
    let scale = crate::brand_art::VIEWBOX / size;
    let half = crate::brand_art::STROKE_WIDTH / 2.0;
    const SS: u32 = 4;
    for y in 0..img.size {
        for x in 0..img.size {
            let mut hits = 0u32;
            for sy in 0..SS {
                for sx in 0..SS {
                    let px = (x as f32 + (sx as f32 + 0.5) / SS as f32) * scale;
                    let py = (y as f32 + (sy as f32 + 0.5) / SS as f32) * scale;
                    if crate::brand_art::gauge_distance(px, py) <= half + 0.02 {
                        hits += 1;
                    }
                }
            }
            img.blend(x, y, color, hits as f32 / (SS * SS) as f32);
        }
    }
}

/// Ring from 12 o'clock clockwise. `frac` of it in `color`, the rest as a faint track.
fn draw_ring(img: &mut IconImage, frac: f32, color: [u8; 3], track: [u8; 3], track_alpha: f32) {
    let s = img.size as f32;
    let c = s / 2.0;
    let r_out = s / 2.0 - s * 0.04;
    let r_in = r_out - (s * 0.16).max(2.0);
    const SS: u32 = 4;
    for y in 0..img.size {
        for x in 0..img.size {
            let (mut on, mut track_hits) = (0u32, 0u32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let px = x as f32 + (sx as f32 + 0.5) / SS as f32 - c;
                    let py = y as f32 + (sy as f32 + 0.5) / SS as f32 - c;
                    let r = (px * px + py * py).sqrt();
                    if r < r_in || r > r_out {
                        continue;
                    }
                    let mut a = px.atan2(-py);
                    if a < 0.0 {
                        a += std::f32::consts::TAU;
                    }
                    if a / std::f32::consts::TAU <= frac {
                        on += 1;
                    } else {
                        track_hits += 1;
                    }
                }
            }
            let total = (SS * SS) as f32;
            img.blend(x, y, track, track_alpha * track_hits as f32 / total);
            img.blend(x, y, color, on as f32 / total);
        }
    }
}

/// Render the tray icon for the older single setting (kept for callers and tests).
pub fn render(percent: Option<f64>, mode: TrayDisplay, theme: IconTheme, size: u32) -> IconImage {
    let s = crate::config::TrayIconSettings::from_display(mode);
    let text = match percent {
        Some(p) if p.round() >= 100.0 => "!".to_string(),
        Some(p) => (p.round().max(0.0) as u32).to_string(),
        None => String::new(),
    };
    render_icon(percent, &text, s.style, s.color, theme, size)
}

/// Render one tray icon. `used` drives the ring and colour; `text` (up to 3 characters) is
/// drawn for the number styles. No data: the gauge logo.
pub fn render_icon(
    used: Option<f64>,
    text: &str,
    style: TrayStyle,
    color_mode: TrayColor,
    theme: IconTheme,
    size: u32,
) -> IconImage {
    let size = size.max(8);
    let mut img = IconImage::new(size);
    let fg = fg(theme);
    let color = match (color_mode, used) {
        (TrayColor::Level, Some(p)) => level_color(level(p), theme),
        _ => fg,
    };
    let has_text = !text.is_empty();
    match style {
        TrayStyle::Logo => draw_gauge(&mut img, fg),
        TrayStyle::Ring => match used {
            Some(p) => draw_ring(&mut img, (p / 100.0).clamp(0.0, 1.0) as f32, color, fg, 0.3),
            None => draw_gauge(&mut img, fg),
        },
        TrayStyle::RingNumber => {
            match used {
                Some(p) => draw_ring(&mut img, (p / 100.0).clamp(0.0, 1.0) as f32, color, fg, 0.3),
                None => draw_gauge(&mut img, fg),
            }
            if has_text {
                let inner = size * 58 / 100;
                draw_text_fit(&mut img, text, color, inner);
            }
        }
        TrayStyle::Number => {
            if !has_text {
                draw_gauge(&mut img, fg);
            } else {
                if text == "!" {
                    draw_ring(&mut img, 1.0, color, fg, 0.0);
                }
                draw_text(&mut img, text, color);
            }
        }
    }
    img
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colored_pixels(img: &IconImage, c: [u8; 3]) -> usize {
        (0..img.size)
            .flat_map(|y| (0..img.size).map(move |x| (x, y)))
            .filter(|(x, y)| {
                let p = img.pixel(*x, *y);
                p[3] == 255 && p[0] == c[0] && p[1] == c[1] && p[2] == c[2]
            })
            .count()
    }

    #[test]
    fn buffer_size_and_transparent_corners() {
        for mode in [
            TrayDisplay::HighestPercent,
            TrayDisplay::Ring,
            TrayDisplay::LogoOnly,
        ] {
            let img = render(Some(42.0), mode, IconTheme::Dark, 32);
            assert_eq!(img.rgba.len(), 32 * 32 * 4);
            assert_eq!(img.pixel(0, 0)[3], 0);
            assert_eq!(img.pixel(31, 31)[3], 0);
        }
    }

    #[test]
    fn logo_is_the_gauge() {
        let img = render(None, TrayDisplay::LogoOnly, IconTheme::Dark, 64);
        // Top of the arc and the needle tip are drawn.
        assert!(img.pixel(32, 11)[3] > 200);
        assert!(img.pixel(42, 27)[3] > 200);
        // The gauge opens at the bottom, unlike the old ring.
        assert_eq!(img.pixel(32, 59)[3], 0);
    }

    #[test]
    fn number_uses_level_colour() {
        let ok = render(Some(42.0), TrayDisplay::HighestPercent, IconTheme::Dark, 32);
        assert!(colored_pixels(&ok, level_color(Level::Ok, IconTheme::Dark)) > 40);
        let warn = render(
            Some(75.0),
            TrayDisplay::HighestPercent,
            IconTheme::Light,
            32,
        );
        assert!(colored_pixels(&warn, level_color(Level::Warn, IconTheme::Light)) > 40);
        let crit = render(Some(95.0), TrayDisplay::HighestPercent, IconTheme::Dark, 32);
        assert!(colored_pixels(&crit, level_color(Level::Critical, IconTheme::Dark)) > 40);
    }

    #[test]
    fn different_numbers_differ() {
        let a = render(Some(12.0), TrayDisplay::HighestPercent, IconTheme::Dark, 32);
        let b = render(Some(13.0), TrayDisplay::HighestPercent, IconTheme::Dark, 32);
        assert_ne!(a, b);
    }

    #[test]
    fn ring_fraction_grows() {
        let c = level_color(Level::Ok, IconTheme::Dark);
        let low = colored_pixels(
            &render(Some(10.0), TrayDisplay::Ring, IconTheme::Dark, 64),
            c,
        );
        let high = colored_pixels(
            &render(Some(60.0), TrayDisplay::Ring, IconTheme::Dark, 64),
            c,
        );
        assert!(high > low * 4, "{low} {high}");
        // Ring starts at 12 o'clock: top-centre is coloured, left-centre is not at 10%.
        let img = render(Some(10.0), TrayDisplay::Ring, IconTheme::Dark, 64);
        assert_eq!(&img.pixel(33, 4)[..3], &c);
        assert_ne!(&img.pixel(4, 32)[..3], &c);
    }

    #[test]
    fn full_and_missing() {
        let img = render(
            Some(100.0),
            TrayDisplay::HighestPercent,
            IconTheme::Dark,
            32,
        );
        assert!(colored_pixels(&img, level_color(Level::Critical, IconTheme::Dark)) > 50);
        let none = render(None, TrayDisplay::HighestPercent, IconTheme::Light, 32);
        assert!(colored_pixels(&none, [0, 0, 0]) > 20);
    }

    #[test]
    fn new_styles_and_glyphs_draw() {
        for text in ["2h", "45m", "3d", "$4", "1k"] {
            let img = render_icon(
                Some(50.0),
                text,
                TrayStyle::Number,
                TrayColor::Level,
                IconTheme::Dark,
                32,
            );
            assert!(
                colored_pixels(&img, [0x4a, 0xde, 0x80]) > 10,
                "{text} drew nothing"
            );
        }
        let mono = render_icon(
            Some(95.0),
            "95",
            TrayStyle::Number,
            TrayColor::Mono,
            IconTheme::Dark,
            32,
        );
        assert_eq!(
            colored_pixels(&mono, [0xf8, 0x71, 0x71]),
            0,
            "mono ignores level colour"
        );
        assert!(colored_pixels(&mono, [0xff, 0xff, 0xff]) > 10);
        let both = render_icon(
            Some(80.0),
            "80",
            TrayStyle::RingNumber,
            TrayColor::Level,
            IconTheme::Light,
            64,
        );
        let ring_only = render_icon(
            Some(80.0),
            "80",
            TrayStyle::Ring,
            TrayColor::Level,
            IconTheme::Light,
            64,
        );
        assert!(
            colored_pixels(&both, [0xca, 0x8a, 0x04])
                > colored_pixels(&ring_only, [0xca, 0x8a, 0x04]),
            "number drawn inside the ring"
        );
    }
}
