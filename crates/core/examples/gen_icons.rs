//! Generates the 1024px source app icon (white quietbuilds ring on the warm near-black
//! background) from which `npx tauri icon` derives every platform size.
//!
//! cargo run -p tracker-core --example gen_icons -- apps/desktop/src-tauri/icons/source.png

fn main() {
    let out = std::env::args()
        .nth(1)
        .unwrap_or_else(|| "icon-source.png".into());
    let size = 1024u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let c = size as f32 / 2.0;
    let radius_bg = size as f32 * 0.46; // rounded-square half extent
    let corner = size as f32 * 0.22;
    let (r_out, r_in) = (size as f32 * 0.30, size as f32 * 0.19);
    const SS: u32 = 4;
    for y in 0..size {
        for x in 0..size {
            let (mut bg, mut ring) = (0u32, 0u32);
            for sy in 0..SS {
                for sx in 0..SS {
                    let px = x as f32 + (sx as f32 + 0.5) / SS as f32 - c;
                    let py = y as f32 + (sy as f32 + 0.5) / SS as f32 - c;
                    // Rounded square.
                    let qx = (px.abs() - (radius_bg - corner)).max(0.0);
                    let qy = (py.abs() - (radius_bg - corner)).max(0.0);
                    if (qx * qx + qy * qy).sqrt() <= corner {
                        bg += 1;
                        let r = (px * px + py * py).sqrt();
                        if r >= r_in && r <= r_out {
                            ring += 1;
                        }
                    }
                }
            }
            let n = (SS * SS) as f32;
            let (a_bg, a_ring) = (bg as f32 / n, ring as f32 / n);
            let i = ((y * size + x) * 4) as usize;
            // #0f0d0a background, white ring.
            let mix = |b: f32, w: f32| {
                (b * (1.0 - a_ring / a_bg.max(1e-6)) + w * (a_ring / a_bg.max(1e-6))).round() as u8
            };
            rgba[i] = mix(15.0, 255.0);
            rgba[i + 1] = mix(13.0, 255.0);
            rgba[i + 2] = mix(10.0, 255.0);
            rgba[i + 3] = (a_bg * 255.0).round() as u8;
        }
    }
    let file = std::fs::File::create(&out).expect("create output");
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), size, size);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&rgba).unwrap();
    println!("wrote {out}");
}
