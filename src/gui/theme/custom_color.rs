//! Colors for the custom theme: hex codes and OKLCH (a lightness/colorfulness/hue space
//! where equal steps look equal), so a whole palette can be grown from one picked color.

use eframe::egui::Color32;
use std::f32::consts::PI;

pub fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim();
    let s = s.strip_prefix('#').unwrap_or(s);
    // Hex digits only: also keeps the slicing below on character boundaries.
    if !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let bytes = s.as_bytes();

    if bytes.len() == 3 {
        let r = u8::from_str_radix(&s[0..1], 16).ok()?;
        let g = u8::from_str_radix(&s[1..2], 16).ok()?;
        let b = u8::from_str_radix(&s[2..3], 16).ok()?;
        Some(Color32::from_rgb(r * 17, g * 17, b * 17))
    } else if bytes.len() == 6 {
        let r = u8::from_str_radix(&s[0..2], 16).ok()?;
        let g = u8::from_str_radix(&s[2..4], 16).ok()?;
        let b = u8::from_str_radix(&s[4..6], 16).ok()?;
        Some(Color32::from_rgb(r, g, b))
    } else {
        None
    }
}

pub fn to_hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn linear_rgb_to_oklab(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let l = 0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b;
    let m = 0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b;
    let s = 0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b;

    let l_ = l.cbrt();
    let m_ = m.cbrt();
    let s_ = s.cbrt();

    let lab_l = 0.2104542553 * l_ + 0.7936177850 * m_ - 0.0040720468 * s_;
    let lab_a = 1.9779984951 * l_ - 2.4285922050 * m_ + 0.4505937099 * s_;
    let lab_b = 0.0259040371 * l_ + 0.7827717662 * m_ - 0.8086757660 * s_;

    (lab_l, lab_a, lab_b)
}

fn oklab_to_linear_rgb(l: f32, a: f32, b: f32) -> (f32, f32, f32) {
    let l_ = l + 0.3963377774 * a + 0.2158037573 * b;
    let m_ = l - 0.1055613458 * a - 0.0638541728 * b;
    let s_ = l - 0.0894841775 * a - 1.2914855480 * b;

    let l3 = l_ * l_ * l_;
    let m3 = m_ * m_ * m_;
    let s3 = s_ * s_ * s_;

    let r = 4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3;
    let g = -1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3;
    let b2 = -0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3;

    (r, g, b2)
}

pub fn to_oklch(c: Color32) -> (f32, f32, f32) {
    let r = srgb_to_linear(c.r() as f32 / 255.0);
    let g = srgb_to_linear(c.g() as f32 / 255.0);
    let b = srgb_to_linear(c.b() as f32 / 255.0);

    let (l, a, b_lab) = linear_rgb_to_oklab(r, g, b);
    let chroma = (a * a + b_lab * b_lab).sqrt();
    let hue = if chroma < 1e-4 {
        0.0
    } else {
        let h = b_lab.atan2(a).to_degrees();
        if h < 0.0 { h + 360.0 } else { h }
    };

    (l, chroma, hue)
}

pub fn oklch(l: f32, c: f32, h_deg: f32) -> Color32 {
    let l = l.clamp(0.0, 1.0);
    let h_rad = h_deg * PI / 180.0;

    fn try_chroma(l: f32, c: f32, h_rad: f32) -> Option<(f32, f32, f32)> {
        let a = c * h_rad.cos();
        let b = c * h_rad.sin();
        let (lr, lg, lb) = oklab_to_linear_rgb(l, a, b);
        let eps = 1e-4f32;
        if lr < -eps || lr > 1.0 + eps || lg < -eps || lg > 1.0 + eps || lb < -eps || lb > 1.0 + eps {
            None
        } else {
            Some((lr, lg, lb))
        }
    }

    let linear = match try_chroma(l, c, h_rad) {
        Some(v) => v,
        None => {
            // Bisection to find largest in-gamut chroma
            let mut lo = 0.0f32;
            let mut hi = c;
            for _ in 0..20 {
                let mid = (lo + hi) * 0.5;
                if try_chroma(l, mid, h_rad).is_some() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            try_chroma(l, lo, h_rad).unwrap_or((0.0, 0.0, 0.0))
        }
    };

    let (lr, lg, lb) = linear;
    let sr = (linear_to_srgb(lr.clamp(0.0, 1.0)) * 255.0 + 0.5) as u8;
    let sg = (linear_to_srgb(lg.clamp(0.0, 1.0)) * 255.0 + 0.5) as u8;
    let sb = (linear_to_srgb(lb.clamp(0.0, 1.0)) * 255.0 + 0.5) as u8;

    Color32::from_rgb(sr, sg, sb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hex_roundtrip() {
        let c = parse_hex("#8b5cf6").unwrap();
        assert_eq!(to_hex(c), "#8B5CF6");
    }

    #[test]
    fn test_3digit_hex() {
        let c = parse_hex("abc").unwrap();
        assert_eq!((c.r(), c.g(), c.b()), (0xaa, 0xbb, 0xcc));
    }

    #[test]
    fn test_invalid_inputs() {
        assert!(parse_hex("#12").is_none());
        assert!(parse_hex("zzzzzz").is_none());
        assert!(parse_hex("").is_none());
        assert!(parse_hex("#1234567").is_none());
        assert!(parse_hex("ğğğ").is_none());
        assert!(parse_hex("+f+f+f").is_none());
    }

    #[test]
    fn test_oklch_white() {
        let white = Color32::from_rgb(255, 255, 255);
        let (l, c, _) = to_oklch(white);
        assert!((l - 1.0).abs() < 0.01);
        assert!(c < 0.01);
    }

    #[test]
    fn test_oklch_black() {
        let black = Color32::from_rgb(0, 0, 0);
        let (l, _, _) = to_oklch(black);
        assert!(l < 0.01);
    }

    #[test]
    fn test_oklch_roundtrip() {
        let test_colors = [
            "#8B5CF6",
            "#FF0000",
            "#00FF00",
            "#123456",
        ];
        for hex in &test_colors {
            let c = parse_hex(hex).unwrap();
            let (l, ch, h) = to_oklch(c);
            let c2 = oklch(l, ch, h);
            let dr = (c.r() as i32 - c2.r() as i32).abs();
            let dg = (c.g() as i32 - c2.g() as i32).abs();
            let db = (c.b() as i32 - c2.b() as i32).abs();
            assert!(dr <= 1 && dg <= 1 && db <= 1, "Failed for {}: got {:?} expected {:?}", hex, (c2.r(), c2.g(), c2.b()), (c.r(), c.g(), c.b()));
        }
    }

    #[test]
    fn test_out_of_gamut() {
        let c = oklch(0.7, 0.5, 140.0);
        // The resulting color should have a lower chroma than 0.5
        let (_, c_out, _) = to_oklch(c);
        assert!(c_out < 0.5);
    }
}
