//! Geometry for Tracker's gauge logo.
//!
//! The mark is a Lucide-style line icon in a 24-unit box: a `stroke-width: 2` arc with round
//! caps, plus a needle from the arc centre to the upper right. Drawing it here as a signed
//! distance keeps the app icon, the web favicons and the tray icon on the same geometry, without
//! pulling an SVG rasteriser into either binary.

/// The logo's coordinate box.
pub const VIEWBOX: f32 = 24.0;
/// Stroke width in the 24-unit box.
pub const STROKE_WIDTH: f32 = 2.0;

const CENTRE_X: f32 = 12.0;
const CENTRE_Y: f32 = 14.0;
const RADIUS: f32 = 10.0;
const NEEDLE_END: (f32, f32) = (16.0, 10.0);
/// The arc opens at the bottom: angles (in screen coordinates, y down) between these are the gap.
const GAP_START_DEG: f32 = 30.0;
const GAP_END_DEG: f32 = 150.0;

/// Rounded-square app tile: half extent and corner radius as fractions of the icon size.
pub const TILE_EXTENT: f32 = 0.46;
pub const TILE_CORNER: f32 = 0.22;
/// How much of the tile the gauge's 24-unit box fills.
pub const TILE_GLYPH: f32 = 0.70;

fn point_segment_distance(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let (vx, vy) = (bx - ax, by - ay);
    let (wx, wy) = (px - ax, py - ay);
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 0.0 {
        ((wx * vx + wy * vy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = wx - vx * t;
    let dy = wy - vy * t;
    (dx * dx + dy * dy).sqrt()
}

fn normalise_degrees(deg: f32) -> f32 {
    let mut d = deg % 360.0;
    if d < 0.0 {
        d += 360.0;
    }
    d
}

/// Distance from a point to the gauge's stroke centreline, in the 24-unit box.
pub fn gauge_distance(x: f32, y: f32) -> f32 {
    let dx = x - CENTRE_X;
    let dy = y - CENTRE_Y;
    let rho = (dx * dx + dy * dy).sqrt();
    let theta = normalise_degrees(dy.atan2(dx).to_degrees());

    // The arc runs the long way round from the lower left, over the top, to the lower right.
    let arc = if theta > GAP_START_DEG && theta < GAP_END_DEG {
        let left = {
            let dx = x - (CENTRE_X + RADIUS * 150f32.to_radians().cos());
            let dy = y - (CENTRE_Y + RADIUS * 150f32.to_radians().sin());
            (dx * dx + dy * dy).sqrt()
        };
        let right = {
            let dx = x - (CENTRE_X + RADIUS * 30f32.to_radians().cos());
            let dy = y - (CENTRE_Y + RADIUS * 30f32.to_radians().sin());
            (dx * dx + dy * dy).sqrt()
        };
        left.min(right)
    } else {
        (rho - RADIUS).abs()
    };

    let needle = point_segment_distance(x, y, CENTRE_X, CENTRE_Y, NEEDLE_END.0, NEEDLE_END.1);
    arc.min(needle)
}

/// Anti-aliased coverage of the gauge at a pixel, sampled in a square `box_size` pixels wide.
pub fn gauge_coverage(px: f32, py: f32, box_size: f32, samples: u32) -> f32 {
    let samples = samples.max(1);
    let scale = VIEWBOX / box_size;
    let half = STROKE_WIDTH / 2.0;
    let mut hits = 0u32;
    for sy in 0..samples {
        for sx in 0..samples {
            let x = (px + (sx as f32 + 0.5) / samples as f32) * scale;
            let y = (py + (sy as f32 + 0.5) / samples as f32) * scale;
            if gauge_distance(x, y) <= half + 0.02 {
                hits += 1;
            }
        }
    }
    hits as f32 / (samples * samples) as f32
}

fn in_tile(px: f32, py: f32, size: f32) -> bool {
    let half = size * TILE_EXTENT;
    let corner = size * TILE_CORNER;
    let qx = (px.abs() - (half - corner)).max(0.0);
    let qy = (py.abs() - (half - corner)).max(0.0);
    (qx * qx + qy * qy).sqrt() <= corner
}

/// Anti-aliased coverage of the rounded-square tile at a pixel, in pixel coordinates.
pub fn tile_coverage(px: f32, py: f32, size: f32, samples: u32) -> f32 {
    let samples = samples.max(1);
    let centre = size / 2.0;
    let mut hits = 0u32;
    for sy in 0..samples {
        for sx in 0..samples {
            let x = px + (sx as f32 + 0.5) / samples as f32 - centre;
            let y = py + (sy as f32 + 0.5) / samples as f32 - centre;
            if in_tile(x, y, size) {
                hits += 1;
            }
        }
    }
    hits as f32 / (samples * samples) as f32
}

/// A sample point at the gauge's needle tip, for icon tests.
pub const fn needle_tip() -> (f32, f32) {
    NEEDLE_END
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stroke_passes_through_known_points() {
        // Top of the arc and the needle tip.
        assert!(gauge_distance(12.0, 4.0) < 0.01);
        assert!(gauge_distance(16.0, 10.0) < 0.01);
        // The open bottom is empty.
        assert!(gauge_distance(12.0, 22.0) > 2.0);
        // Points well inside the arc, away from the needle, are further away.
        assert!(gauge_distance(7.0, 14.0) > 2.0);
    }

    #[test]
    fn coverage_is_bounded() {
        for (x, y, expected) in [
            (12.0, 4.0, true),
            (16.0, 10.0, true),
            (1.0, 1.0, false),
            (12.0, 22.0, false),
        ] {
            let c = gauge_coverage(x, y, VIEWBOX, 4);
            assert_eq!(c > 0.5, expected, "{x},{y}: {c}");
        }
    }

    #[test]
    fn tile_has_transparent_corners() {
        assert_eq!(tile_coverage(0.5, 0.5, 32.0, 4), 0.0);
        assert_eq!(tile_coverage(16.0, 16.0, 32.0, 4), 1.0);
    }
}
