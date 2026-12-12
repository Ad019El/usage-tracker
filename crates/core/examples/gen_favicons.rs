//! Generates Tracker's web favicons and README/social brand images from the gauge geometry.
//!
//! `cargo run -p tracker-core --example gen_favicons -- site` (run from the repo root) writes
//! the transparent favicon set, the Apple touch icon, `assets/logo.png` and
//! `assets/social-preview.png`. Colours follow `docs/BRAND.md`:
//!
//! * transparent favicons: `#14120f` on light tabs, `#f4f1ec` on dark tabs;
//! * Apple touch icon: `#14120f` gauge on `#f4f1ec` (one opaque image, as iOS requires);
//! * app/README tile: the dark app icon (`#f4f1ec` on `#0f0d0a`).

use std::path::{Path, PathBuf};

use tracker_core::brand_art;

const INK: [u8; 3] = [0x14, 0x12, 0x0f];
const PAPER: [u8; 3] = [0xf4, 0xf1, 0xec];
const TILE: [u8; 3] = [0x0f, 0x0d, 0x0a];
const PAGE: [u8; 3] = [0x0b, 0x0a, 0x09];
const SAMPLES: u32 = 4;

const FAVICON_SVG: &str = concat!(
    "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\" fill=\"none\" ",
    "stroke-linecap=\"round\" stroke-linejoin=\"round\" stroke-width=\"2\">",
    "<style>path{stroke:#14120f}@media (prefers-color-scheme:dark){path{stroke:#f4f1ec}}</style>",
    "<path d=\"m12 14 4-4\"/><path d=\"M3.34 19a10 10 0 1 1 17.32 0\"/></svg>\n"
);

fn png_bytes(width: u32, height: u32, color: png::ColorType, data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, width, height);
        enc.set_color(color);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(data).unwrap();
    }
    out
}

fn write_png(
    path: &Path,
    width: u32,
    height: u32,
    color: png::ColorType,
    data: &[u8],
) -> std::io::Result<()> {
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    enc.set_color(color);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .map_err(std::io::Error::other)?
        .write_image_data(data)
        .map_err(std::io::Error::other)?;
    Ok(())
}

/// Transparent gauge in one ink colour.
fn glyph_rgba(size: u32, ink: [u8; 3]) -> Vec<u8> {
    let s = size as f32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let a = brand_art::gauge_coverage(x as f32, y as f32, s, SAMPLES);
            if a <= 0.0 {
                continue;
            }
            let i = ((y * size + x) * 4) as usize;
            rgba[i] = ink[0];
            rgba[i + 1] = ink[1];
            rgba[i + 2] = ink[2];
            rgba[i + 3] = (a * 255.0).round() as u8;
        }
    }
    rgba
}

/// Gauge over an opaque background.
fn glyph_on_background(size: u32, bg: [u8; 3], ink: [u8; 3]) -> Vec<u8> {
    let glyph = glyph_rgba(size, ink);
    let mut rgb = Vec::with_capacity((size * size * 3) as usize);
    for p in glyph.chunks_exact(4) {
        let a = p[3] as f32 / 255.0;
        for k in 0..3 {
            rgb.push((bg[k] as f32 * (1.0 - a) + p[k] as f32 * a).round() as u8);
        }
    }
    rgb
}

/// The dark rounded-square app tile, shared with `assets/logo.png`.
fn tile_rgba(size: u32) -> Vec<u8> {
    let s = size as f32;
    let box_size = s * brand_art::TILE_GLYPH;
    let offset = (s - box_size) / 2.0;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let tile = brand_art::tile_coverage(x as f32, y as f32, s, SAMPLES);
            if tile <= 0.0 {
                continue;
            }
            let glyph =
                brand_art::gauge_coverage(x as f32 - offset, y as f32 - offset, box_size, SAMPLES);
            let i = ((y * size + x) * 4) as usize;
            for k in 0..3 {
                rgba[i + k] =
                    (TILE[k] as f32 * (1.0 - glyph) + PAPER[k] as f32 * glyph).round() as u8;
            }
            rgba[i + 3] = (tile * 255.0).round() as u8;
        }
    }
    rgba
}

fn write_ico(path: &Path, sizes: &[u32], ink: [u8; 3]) -> std::io::Result<()> {
    let images: Vec<(u32, Vec<u8>)> = sizes
        .iter()
        .map(|&s| {
            (
                s,
                png_bytes(s, s, png::ColorType::Rgba, &glyph_rgba(s, ink)),
            )
        })
        .collect();
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, data) in &images {
        out.push(if *size >= 256 { 0 } else { *size as u8 });
        out.push(if *size >= 256 { 0 } else { *size as u8 });
        out.push(0);
        out.push(0);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&32u16.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in &images {
        out.extend_from_slice(data);
    }
    std::fs::write(path, out)
}

/// Social preview: dark page, faint dot grid, centred light gauge.
fn social_rgb(width: u32, height: u32) -> Vec<u8> {
    let mut rgb = vec![0u8; (width * height * 3) as usize];
    let spacing = 22.0f32;
    let dot_radius = 1.1f32;
    for y in 0..height {
        for x in 0..width {
            let ox = (x as f32 % spacing) - spacing / 2.0;
            let oy = (y as f32 % spacing) - spacing / 2.0;
            let d = (ox * ox + oy * oy).sqrt();
            let dot = (dot_radius + 0.5 - d).clamp(0.0, 1.0) * 0.055;
            let i = ((y * width + x) * 3) as usize;
            for k in 0..3 {
                rgb[i + k] = (PAGE[k] as f32 * (1.0 - dot) + PAPER[k] as f32 * dot).round() as u8;
            }
        }
    }
    let box_size = 380.0f32;
    let ox = (width as f32 - box_size) / 2.0;
    let oy = (height as f32 - box_size) / 2.0;
    for y in 0..height {
        for x in 0..width {
            if (x as f32) < ox
                || (y as f32) < oy
                || (x as f32) >= ox + box_size
                || (y as f32) >= oy + box_size
            {
                continue;
            }
            let a = brand_art::gauge_coverage(x as f32 - ox, y as f32 - oy, box_size, SAMPLES);
            if a <= 0.0 {
                continue;
            }
            let i = ((y * width + x) * 3) as usize;
            for k in 0..3 {
                let bg = rgb[i + k] as f32;
                rgb[i + k] = (bg * (1.0 - a) + PAPER[k] as f32 * a).round() as u8;
            }
        }
    }
    rgb
}

fn main() -> std::io::Result<()> {
    let site = PathBuf::from(
        std::env::args()
            .nth(1)
            .unwrap_or_else(|| "site".to_string()),
    );
    let assets = site.parent().unwrap_or(Path::new(".")).join("assets");
    std::fs::create_dir_all(&site)?;
    std::fs::create_dir_all(site.join("assets"))?;
    std::fs::create_dir_all(&assets)?;

    let png = png::ColorType::Rgba;
    for (name, size, ink) in [
        ("favicon-32.png", 32, INK),
        ("favicon-48.png", 48, INK),
        ("icon-192.png", 192, INK),
        ("icon-512.png", 512, INK),
        ("favicon-32-dark.png", 32, PAPER),
        ("icon-192-dark.png", 192, PAPER),
    ] {
        write_png(&site.join(name), size, size, png, &glyph_rgba(size, ink))?;
    }

    write_ico(&site.join("favicon.ico"), &[16, 32, 48], INK)?;

    write_png(
        &site.join("apple-touch-icon.png"),
        180,
        180,
        png::ColorType::Rgb,
        &glyph_on_background(180, PAPER, INK),
    )?;

    std::fs::write(site.join("favicon.svg"), FAVICON_SVG)?;
    std::fs::write(site.join("assets").join("ring.svg"), FAVICON_SVG)?;

    write_png(&assets.join("logo.png"), 1024, 1024, png, &tile_rgba(1024))?;
    write_png(
        &assets.join("social-preview.png"),
        1280,
        640,
        png::ColorType::Rgb,
        &social_rgb(1280, 640),
    )?;

    println!("wrote gauge favicons in {}", site.display());
    println!(
        "wrote logo.png and social-preview.png in {}",
        assets.display()
    );
    Ok(())
}
