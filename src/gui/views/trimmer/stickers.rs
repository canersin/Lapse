use ab_glyph::{Font, FontRef, PxScale};
use image::{Rgba, RgbaImage};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Arrow,
    Circle,
    Cross,
    Heart,
    Star,
    Exclaim,
}

impl Shape {
    #[allow(dead_code)]
    pub const ALL: [Shape; 6] = [
        Shape::Arrow,
        Shape::Circle,
        Shape::Cross,
        Shape::Heart,
        Shape::Star,
        Shape::Exclaim,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Shape::Arrow => "arrow",
            Shape::Circle => "circle",
            Shape::Cross => "cross",
            Shape::Heart => "heart",
            Shape::Star => "star",
            Shape::Exclaim => "exclaim",
        }
    }
}

/// Signed distance to a line segment from point (px, py) to segment (ax, ay)→(bx, by).
fn seg_dist(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> f64 {
    let dx = bx - ax;
    let dy = by - ay;
    let len_sq = dx * dx + dy * dy;
    let t = if len_sq < 1e-12 {
        0.0
    } else {
        (((px - ax) * dx + (py - ay) * dy) / len_sq).clamp(0.0, 1.0)
    };
    let cx = ax + t * dx;
    let cy = ay + t * dy;
    let ex = px - cx;
    let ey = py - cy;
    (ex * ex + ey * ey).sqrt()
}

/// Signed distance to a filled circle. Negative inside.
fn circle_dist(px: f64, py: f64, cx: f64, cy: f64, r: f64) -> f64 {
    let dx = px - cx;
    let dy = py - cy;
    (dx * dx + dy * dy).sqrt() - r
}

/// Even-odd point-in-polygon test.
fn point_in_polygon(px: f64, py: f64, vertices: &[(f64, f64)]) -> bool {
    let mut inside = false;
    let n = vertices.len();
    let mut j = n - 1;
    for i in 0..n {
        let xi = vertices[i].0;
        let yi = vertices[i].1;
        let xj = vertices[j].0;
        let yj = vertices[j].1;
        if ((yi > py) != (yj > py))
            && (px < (xj - xi) * (py - yi) / (yj - yi) + xi)
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Winding number for point-in-polygon.
fn winding_number(px: f64, py: f64, vertices: &[(f64, f64)]) -> i32 {
    let mut wn = 0i32;
    let n = vertices.len();
    for i in 0..n {
        let (x0, y0) = vertices[i];
        let (x1, y1) = vertices[(i + 1) % n];
        if y0 <= py {
            if y1 > py {
                // Cross product to determine side
                let cross = (x1 - x0) * (py - y0) - (px - x0) * (y1 - y0);
                if cross > 0.0 {
                    wn += 1;
                }
            }
        } else {
            if y1 <= py {
                let cross = (x1 - x0) * (py - y0) - (px - x0) * (y1 - y0);
                if cross < 0.0 {
                    wn -= 1;
                }
            }
        }
    }
    wn
}

/// Minimum distance to polygon edges.
fn polygon_dist(px: f64, py: f64, vertices: &[(f64, f64)]) -> f64 {
    let n = vertices.len();
    let mut min_d = f64::MAX;
    for i in 0..n {
        let (ax, ay) = vertices[i];
        let (bx, by) = vertices[(i + 1) % n];
        let d = seg_dist(px, py, ax, ay, bx, by);
        if d < min_d {
            min_d = d;
        }
    }
    min_d
}

/// Signed distance to shape. Negative = inside.
fn shape_sd(shape: Shape, x: f64, y: f64, s: f64) -> f64 {
    let margin = s / 10.0;
    let lo = margin;
    let hi = s - margin;
    let span = hi - lo;
    let cx = s / 2.0;
    let cy = s / 2.0;

    match shape {
        Shape::Circle => {
            let ring_thickness = s / 12.0;
            let outer_r = span / 2.0;
            let inner_r = outer_r - ring_thickness;
            let d_outer = circle_dist(x, y, cx, cy, outer_r);
            let d_inner = circle_dist(x, y, cx, cy, inner_r);
            // Ring = big circle minus small circle
            // For ring: signed distance is max(d_outer, -d_inner)
            // Actually: signed distance for (disk(R) minus disk(r)) = max(d_outer, -(d_inner))
            // Hmm, let's think: inside the ring means inside outer circle AND outside inner circle.
            // sd_ring = max(sd_outer_circle, -sd_inner_circle) ... no.
            // sd of disk = d_outer. sd of complement of disk = -d_inner (negative when outside inner circle).
            // For intersection: sd = max(sd_A, sd_B).
            // sd_A = d_outer (sd of outer disk)
            // sd_B = -d_inner (sd of complement of inner disk: negative when outside inner disk)
            // Wait, sd of complement of disk(r) is -sd_disk(r) = -(sqrt(dist^2) - r) = r - dist
            // Hmm, that's not quite right for SDF purposes.
            // Actually for boolean intersection, sd = max(sdA, sdB).
            // sdA = d_outer (circle dist of outer)
            // We want "outside inner circle", which is the complement. sd of complement = -sd_inner.
            // sd_inner = circle_dist(x,y,cx,cy, inner_r) which is negative inside inner circle.
            // -sd_inner is positive inside inner circle, negative outside. That's wrong for "outside".
            // Let me reconsider. The signed distance for the region "outside a circle of radius r"
            // is: dist_to_center - r (which is negative when inside, positive when outside).
            // That's exactly circle_dist! So for "outside inner circle", sd = circle_dist(x,y,cx,cy,inner_r).
            // No wait. For a filled disk, sd < 0 inside. For the exterior of a disk, sd > 0.
            // We want the ring = disk(outer_r) ∩ complement(disk(inner_r)).
            // sd_disk(outer_r) = circle_dist(x,y,cx,cy,outer_r)
            // complement(disk(inner_r)) has sd = -circle_dist(x,y,cx,cy,inner_r)... no.
            // Actually the signed distance for the complement of a shape is the negative of the original.
            // So complement of disk(inner_r) has sd = -(dist_to_center - inner_r) = inner_r - dist_to_center.
            // Hmm but that gives negative inside and positive outside... same thing.
            // Let me just think about it differently:
            // A point is in the ring iff dist_to_center <= outer_r AND dist_to_center >= inner_r.
            // The signed distance should be negative (inside) when both conditions hold.
            // It's: max(dist_to_center - outer_r, inner_r - dist_to_center)
            // When inside ring: dist_to_center - outer_r < 0 and inner_r - dist_to_center < 0, so max < 0. ✓
            // When outside outer: dist_to_center - outer_r > 0, max > 0. ✓
            // When inside inner: inner_r - dist_to_center > 0, max > 0. ✓
            d_outer.max(-d_inner)
            // d_outer = dist - outer_r, -d_inner = -(dist - inner_r) = inner_r - dist
            // max(dist - outer_r, inner_r - dist) ✓
        }
        Shape::Arrow => {
            let shaft_thickness = s / 7.0;
            let head_half_height = 0.55 * s / 2.0;
            let head_base_x = lo + span * 0.5; // shaft goes from lo to about 60% of span

            // Shaft: horizontal rectangle from lo to head_base_x, centered at cy
            let _d_shaft = {
                let half_h = shaft_thickness / 2.0;
                let dx = if x < lo {
                    lo - x
                } else if x > head_base_x {
                    x - head_base_x
                } else {
                    f64::MIN
                };
                let dy = if y < cy - half_h {
                    cy - half_h - y
                } else if y > cy + half_h {
                    y - (cy + half_h)
                } else {
                    f64::MIN
                };
                if dx <= 0.0 && dy <= 0.0 {
                    // Inside
                    let max_inner = dy.max(dx); // most negative
                    max_inner
                } else {
                    let outside_dist = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
                    outside_dist + dx.min(0.0).max(dy.min(0.0))
                }
            };
            // Simplified shaft sd using segment approach
            let d_shaft = seg_dist(x, y, lo, cy, head_base_x, cy) - shaft_thickness / 2.0;

            // Head: triangle with vertices at (head_base_x, cy - head_half_height),
            // (head_base_x, cy + head_half_height), (hi, cy)
            let head_verts = [
                (head_base_x, cy - head_half_height),
                (head_base_x, cy + head_half_height),
                (hi, cy),
            ];
            let d_head_edge = polygon_dist(x, y, &head_verts);
            let d_head = if point_in_polygon(x, y, &head_verts) {
                -d_head_edge
            } else {
                d_head_edge
            };

            // Union of shaft and head
            d_shaft.min(d_head)
        }
        Shape::Cross => {
            let bar_thickness = s / 7.0;
            let half_t = bar_thickness / 2.0;

            // Two bars: top-left to bottom-right, top-right to bottom-left
            let d1 = seg_dist(x, y, lo, lo, hi, hi) - half_t;
            let d2 = seg_dist(x, y, lo, hi, hi, lo) - half_t;

            d1.min(d2) // union
        }
        Shape::Heart => {
            // Inigo Quilez's exact heart distance, in a unit box (bottom tip at 0, top at ~1).
            let k = span * 0.95;
            let px = ((x - cx) / k).abs();
            let py = (s - margin - y) / k * 1.05 - 0.02;
            let d = if py + px > 1.0 {
                ((px - 0.25).powi(2) + (py - 0.75).powi(2)).sqrt() - std::f64::consts::SQRT_2 / 4.0
            } else {
                let a = (px * px + (py - 1.0).powi(2)).sqrt();
                let m = 0.5 * (px + py).max(0.0);
                let b = ((px - m).powi(2) + (py - m).powi(2)).sqrt();
                a.min(b) * (px - py).signum()
            };
            d * k
        }
        Shape::Star => {
            let outer_r = span / 2.0;
            let inner_r = outer_r * 0.45;
            let num_points = 5;

            let mut verts = Vec::with_capacity(num_points * 2);
            for i in 0..(num_points * 2) {
                let angle = std::f64::consts::FRAC_PI_2 - (i as f64) * std::f64::consts::PI
                    / num_points as f64;
                let r = if i % 2 == 0 { outer_r } else { inner_r };
                verts.push((cx + r * angle.cos(), cy - r * angle.sin()));
            }

            let d_edge = polygon_dist(x, y, &verts);
            if winding_number(x, y, &verts) != 0 {
                -d_edge
            } else {
                d_edge
            }
        }
        Shape::Exclaim => {
            let bar_width = s / 5.0;
            let top = lo;
            let bar_bot = lo + span * 0.65;
            let dot_r = bar_width * 0.65;
            let dot_cy = hi - dot_r;

            // Rounded bar (capsule): segment from (cx, top+bar_width/2) to (cx, bar_bot-bar_width/2)
            // with radius bar_width/2. But the rounding at top should be more pronounced.
            // Let's use a capsule (rounded rectangle approximated by segment + radius)
            let bar_r = bar_width / 2.0;
            let bar_top_center = top + bar_r;
            let bar_bot_center = bar_bot - bar_r;
            let d_bar = if bar_bot_center > bar_top_center {
                seg_dist(x, y, cx, bar_top_center, cx, bar_bot_center) - bar_r
            } else {
                circle_dist(x, y, cx, (top + bar_bot) / 2.0, bar_r)
            };

            let d_dot = circle_dist(x, y, cx, dot_cy, dot_r);

            d_bar.min(d_dot)
        }
    }
}

pub fn draw_shape(shape: Shape, size: u32, color: [u8; 4]) -> RgbaImage {
    let s = size as f64;
    let outline = (s / 40.0).max(2.0);
    let mut img = RgbaImage::new(size, size);
    for y in 0..size {
        for x in 0..size {
            let d = shape_sd(shape, x as f64 + 0.5, y as f64 + 0.5, s);
            let fill = (0.5 - d).clamp(0.0, 1.0);
            let edge = (outline + 0.5 - d).clamp(0.0, 1.0);
            img.put_pixel(x, y, over_outline(color, fill, edge));
        }
    }
    img
}

/// `color` at coverage `fill` over black at coverage `edge`, straight alpha.
fn over_outline(color: [u8; 4], fill: f64, edge: f64) -> Rgba<u8> {
    let fa = fill * color[3] as f64 / 255.0;
    let a = fa + edge * (1.0 - fa);
    if a <= 1e-6 {
        return Rgba([0, 0, 0, 0]);
    }
    // Black adds nothing to the colour, only to the alpha.
    let ch = |c: u8| ((c as f64 * fa / a).round().clamp(0.0, 255.0)) as u8;
    Rgba([ch(color[0]), ch(color[1]), ch(color[2]), (a * 255.0).round() as u8])
}

pub fn draw_glyph(font_bytes: &[u8], c: char, size: u32, color: [u8; 4]) -> Option<RgbaImage> {
    let font = FontRef::try_from_slice(font_bytes).ok()?;
    let id = font.glyph_id(c);
    if id.0 == 0 {
        return None;
    }
    let outline = (size as f32 / 30.0).max(2.0);
    let glyph = id.with_scale_and_position(PxScale::from(size as f32 * 0.8), ab_glyph::point(0.0, 0.0));
    let shape = font.outline_glyph(glyph)?;
    let b = shape.px_bounds();
    let (w, h) = (b.width(), b.height());
    // Fit the glyph (plus its outline) inside the image, centered.
    let room = size as f32 - 2.0 * (outline + 2.0);
    let k = (room / w.max(h)).min(1.0);
    let mut cov = vec![0.0f32; (size * size) as usize];
    let (ox, oy) = ((size as f32 - w * k) / 2.0, (size as f32 - h * k) / 2.0);
    if k < 1.0 {
        // Too big: draw it again smaller.
        let glyph = id.with_scale_and_position(PxScale::from(size as f32 * 0.8 * k), ab_glyph::point(0.0, 0.0));
        let shape = font.outline_glyph(glyph)?;
        draw_into(&shape, &mut cov, size, ox, oy);
    } else {
        draw_into(&shape, &mut cov, size, ox, oy);
    }
    // Outline: the largest coverage within the outline radius.
    let r = outline.ceil() as i32;
    let mut img = RgbaImage::new(size, size);
    for y in 0..size as i32 {
        for x in 0..size as i32 {
            let mut edge = 0.0f32;
            for dy in -r..=r {
                for dx in -r..=r {
                    if (dx * dx + dy * dy) as f32 > outline * outline {
                        continue;
                    }
                    let (sx, sy) = (x + dx, y + dy);
                    if sx >= 0 && sy >= 0 && sx < size as i32 && sy < size as i32 {
                        edge = edge.max(cov[(sy as u32 * size + sx as u32) as usize]);
                    }
                }
            }
            let fill = cov[(y as u32 * size + x as u32) as usize];
            img.put_pixel(x as u32, y as u32, over_outline(color, fill as f64, edge as f64));
        }
    }
    Some(img)
}

fn draw_into(shape: &ab_glyph::OutlinedGlyph, cov: &mut [f32], size: u32, ox: f32, oy: f32) {
    shape.draw(|x, y, c| {
        let (px, py) = (x as f32 + ox, y as f32 + oy);
        if px >= 0.0 && py >= 0.0 && (px as u32) < size && (py as u32) < size {
            let i = (py as u32 * size + px as u32) as usize;
            cov[i] = cov[i].max(c);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_keys_are_distinct() {
        let keys: Vec<&str> = Shape::ALL.iter().map(|s| s.key()).collect();
        let mut sorted = keys.clone();
        sorted.sort();
        let orig_len = sorted.len();
        sorted.dedup();
        assert_eq!(orig_len, sorted.len(), "Shape keys must be distinct");
    }

    #[test]
    fn all_shapes_at_128() {
        for shape in Shape::ALL {
            let img = draw_shape(shape, 128, [255, 0, 0, 255]);
            assert_eq!(img.width(), 128);
            assert_eq!(img.height(), 128);

            // Corner pixel (0,0) must be fully transparent
            let corner = img.get_pixel(0, 0);
            assert_eq!(
                corner[3], 0,
                "{:?} corner pixel should be transparent, got {:?}",
                shape, corner
            );

            // Center region must contain some pixel with alpha 255
            let found_opaque = (32..96).step_by(2).any(|y| {
                (32..96).step_by(2).any(|x| {
                    img.get_pixel(x, y)[3] == 255
                })
            });
            assert!(
                found_opaque,
                "{:?} should have an opaque pixel in center region",
                shape
            );
        }
    }

    #[test]
    fn circle_has_fill_color_pixel() {
        let color = [0, 128, 255, 255u8];
        let img = draw_shape(Shape::Circle, 128, color);

        // The ring should have pixels with the exact fill color and alpha 255
        let found = (0..128).any(|y| {
            (0..128).any(|x| {
                let p = img.get_pixel(x, y);
                p[0] == color[0] && p[1] == color[1] && p[2] == color[2] && p[3] == 255
            })
        });
        assert!(found, "Circle should have a pixel with exact fill color and alpha 255");
    }

    #[test]
    fn draw_glyph_invalid_font_returns_none() {
        let result = draw_glyph(b"not a real font", 'A', 128, [255, 255, 255, 255]);
        assert!(result.is_none(), "draw_glyph with invalid font bytes should return None");
    }

    #[test]
    fn draw_shape_no_panic_at_min_size() {
        for shape in Shape::ALL {
            // Should not panic for any size >= 8
            let _img = draw_shape(shape, 8, [255, 255, 255, 255]);
            let _img = draw_shape(shape, 16, [128, 128, 128, 200]);
            let _img = draw_shape(shape, 256, [0, 0, 0, 255]);
        }
    }
}

#[cfg(test)]
mod sheet {
    /// LAPSE_STICKER_SHEET=file.png cargo test sticker_sheet -- --ignored
    #[test]
    #[ignore]
    fn sticker_sheet() {
        let out = std::env::var("LAPSE_STICKER_SHEET").unwrap();
        let fonts = eframe::egui::FontDefinitions::default();
        let emoji = &fonts.font_data["NotoEmoji-Regular"].font;
        let mut sheet = image::RgbaImage::from_pixel(128 * 6, 256, image::Rgba([60, 90, 60, 255]));
        for (i, s) in super::Shape::ALL.iter().enumerate() {
            image::imageops::overlay(&mut sheet, &super::draw_shape(*s, 128, [255, 59, 48, 255]), i as i64 * 128, 0);
        }
        for (i, c) in ['🔥', '💀', '😂', '👑', '💯', '🎯'].iter().enumerate() {
            let g = super::draw_glyph(emoji, *c, 128, [255, 214, 10, 255]).expect("glyph");
            image::imageops::overlay(&mut sheet, &g, i as i64 * 128, 128);
        }
        sheet.save(out).unwrap();
    }
}
