//! Generates Tracker's gauge app icon.
//!
//! `cargo run -p tracker-core --example gen_icons -- apps/desktop/src-tauri/icons` writes the
//! 1024px `source.png` plus the PNG set and the Windows `.ico` (16/24/32/48/64/128/256). Pass a
//! `.png` path instead to write only the 1024px source. Then run `npx tauri icon` for the
//! platform extras (`.icns`, Store logos).
//!
//! The tile is the dark version: `#f4f1ec` gauge on a `#0f0d0a` rounded square.

use std::path::{Path, PathBuf};

use tracker_core::brand_art;

const BG: [u8; 3] = [0x0f, 0x0d, 0x0a];
const FG: [u8; 3] = [0xf4, 0xf1, 0xec];
const SAMPLES: u32 = 4;

fn mix(bg: [u8; 3], fg: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (bg[0] as f32 * (1.0 - t) + fg[0] as f32 * t).round() as u8,
        (bg[1] as f32 * (1.0 - t) + fg[1] as f32 * t).round() as u8,
        (bg[2] as f32 * (1.0 - t) + fg[2] as f32 * t).round() as u8,
    ]
}

/// The dark app tile: rounded near-black square with the light gauge.
fn render_tile(size: u32) -> Vec<u8> {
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
            let c = mix(BG, FG, glyph);
            let i = ((y * size + x) * 4) as usize;
            rgba[i] = c[0];
            rgba[i + 1] = c[1];
            rgba[i + 2] = c[2];
            rgba[i + 3] = (tile * 255.0).round() as u8;
        }
    }
    rgba
}

fn write_png(path: &Path, size: u32) -> std::io::Result<()> {
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), size, size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header()
        .map_err(std::io::Error::other)?
        .write_image_data(&render_tile(size))
        .map_err(std::io::Error::other)?;
    Ok(())
}

fn png_bytes(size: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, size, size);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .unwrap()
            .write_image_data(&render_tile(size))
            .unwrap();
    }
    out
}

/// Windows icon with 16/24/32/48/64/128/256 PNG-compressed frames.
fn write_ico(path: &Path, sizes: &[u32]) -> std::io::Result<()> {
    let images: Vec<(u32, Vec<u8>)> = sizes.iter().map(|&s| (s, png_bytes(s))).collect();
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&1u16.to_le_bytes()); // icon
    out.extend_from_slice(&(images.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * images.len() as u32;
    for (size, data) in &images {
        out.push(if *size >= 256 { 0 } else { *size as u8 });
        out.push(if *size >= 256 { 0 } else { *size as u8 });
        out.push(0); // palette
        out.push(0); // reserved
        out.extend_from_slice(&1u16.to_le_bytes()); // planes
        out.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&offset.to_le_bytes());
        offset += data.len() as u32;
    }
    for (_, data) in &images {
        out.extend_from_slice(data);
    }
    std::fs::write(path, out)
}

fn main() -> std::io::Result<()> {
    let arg = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "icon-source.png".into());
    let path = PathBuf::from(arg);
    if path.extension().is_some_and(|e| e == "png") {
        write_png(&path, 1024)?;
        println!("wrote {}", path.display());
        return Ok(());
    }

    std::fs::create_dir_all(&path)?;
    write_png(&path.join("source.png"), 1024)?;
    write_png(&path.join("icon.png"), 1024)?;
    for size in [16, 24, 32, 48, 64, 128, 256, 512] {
        write_png(&path.join(format!("{size}x{size}.png")), size)?;
    }
    write_png(&path.join("128x128@2x.png"), 256)?;
    write_ico(&path.join("icon.ico"), &[16, 24, 32, 48, 64, 128, 256])?;
    println!("wrote gauge icon set in {}", path.display());
    Ok(())
}
