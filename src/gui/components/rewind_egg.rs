use eframe::egui::{self, Align2, Color32, FontId, Id, LayerId, Order, Pos2, Rect, Shape, Stroke, Vec2};
use std::f32::consts::TAU;

use crate::gui::i18n::t as tr;
use crate::gui::theme::MonetTheme;

/// How long the full-window rewind plays, in seconds.
pub const REWIND_SECS: f32 = 4.2;
const SWEEP_SECS: f32 = 0.7;

/// The logo easter egg: a VHS-style rewind that wipes over the whole window from left to
/// right, runs the clock back in fits and starts until it lands on the system time, and
/// wipes off to the right again. `t` is the time since it started; `seed` picks how far
/// back and how jerky this run is. Draws nothing once it is over.
pub fn paint_rewind(ctx: &egui::Context, theme: &MonetTheme, t: f32, seed: u64) {
    if !(0.0..REWIND_SECS).contains(&t) {
        return;
    }
    let screen = ctx.screen_rect();
    let w = screen.width();
    let ease_out = |x: f32| 1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3);
    let ease_in = |x: f32| x.clamp(0.0, 1.0).powi(3);

    // Wipe in from the left, then off to the right.
    let right = screen.left() + w * ease_out(t / SWEEP_SECS);
    let left = screen.left() + w * ease_in((t - (REWIND_SECS - SWEEP_SECS)) / SWEEP_SECS);
    let region = Rect::from_min_max(Pos2::new(left, screen.top()), Pos2::new(right, screen.bottom()));
    let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("lapse_rewind_egg")));
    let p = painter.with_clip_rect(region);

    p.rect_filled(screen, 0.0, theme.background.gamma_multiply(0.94));

    // Scanlines.
    let line = theme.primary.gamma_multiply(0.05);
    let mut y = screen.top();
    while y < screen.bottom() {
        p.hline(screen.x_range(), y, Stroke::new(1.0_f32, line));
        y += 4.0;
    }

    // Streaks running backwards (right to left), like a tape on rewind.
    for i in 0..28u32 {
        let r = |k: u32| ((i.wrapping_mul(2654435761).wrapping_add(k.wrapping_mul(40503)) >> 8) % 1000) as f32 / 1000.0;
        let len = 40.0 + r(1) * 160.0;
        let speed = 600.0 + r(2) * 1400.0;
        let x = screen.right() + len - (r(3) * (w + len) + speed * t) % (w + 2.0 * len);
        let sy = screen.top() + r(4) * screen.height();
        p.hline(x..=x + len, sy, Stroke::new(1.0_f32 + r(5) * 1.5, theme.primary.gamma_multiply(0.08 + r(6) * 0.22)));
    }

    // Tracking noise bands drifting down.
    for i in 0..3 {
        let band_y = screen.top() + ((t * 0.35 + i as f32 / 3.0) % 1.0) * screen.height();
        p.rect_filled(
            Rect::from_min_size(Pos2::new(screen.left(), band_y), Vec2::new(w, 3.0 + i as f32 * 2.0)),
            0.0,
            theme.on_surface.gamma_multiply(0.06),
        );
    }

    // The clock starts some hours ahead and runs back, at a speed that keeps changing,
    // until it reaches the system time just before the wipe off.
    let now = chrono::Local::now();
    use chrono::Timelike;
    let rand = |k: u64| (seed.wrapping_add(k).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as f32 / (1u64 << 24) as f32;
    let ahead_minutes = 120.0 + rand(0) * 600.0;
    let rewound = rewind_progress(ease_out(t / (REWIND_SECS - SWEEP_SECS)), |i| 0.2 + rand(1 + i as u64) * 1.8);
    let seconds_now = now.second() as f32 + now.nanosecond().min(999_999_999) as f32 / 1e9;
    let minutes = (now.hour() as f32 * 60.0 + now.minute() as f32 + seconds_now / 60.0 + ahead_minutes * (1.0 - rewound))
        .rem_euclid(24.0 * 60.0);
    let seconds = minutes.fract() * 60.0;

    let center = screen.center() - Vec2::new(0.0, screen.height() * 0.06);
    let radius = (w.min(screen.height()) * 0.16).max(48.0);
    p.circle_filled(center, radius, theme.surface_container.gamma_multiply(0.9));
    p.circle_stroke(center, radius, Stroke::new(3.0_f32, theme.primary));
    for tick in 0..60 {
        let a = tick as f32 / 60.0 * TAU;
        let dir = Vec2::new(a.sin(), -a.cos());
        let (inner, width): (f32, f32) = if tick % 5 == 0 { (0.84, 3.0) } else { (0.92, 1.0) };
        p.line_segment([center + dir * radius * inner, center + dir * radius * 0.97], Stroke::new(width, theme.on_surface_variant));
    }
    let hand = |angle: f32, length: f32, width: f32, color: Color32| {
        let dir = Vec2::new(angle.sin(), -angle.cos());
        p.line_segment([center - dir * radius * 0.08, center + dir * radius * length], Stroke::new(width, color));
    };
    hand(minutes / 720.0 * TAU, 0.5, 5.0, theme.on_surface);
    hand(minutes % 60.0 / 60.0 * TAU, 0.78, 3.0, theme.primary);
    hand(seconds.floor() / 60.0 * TAU, 0.86, 1.5, theme.on_surface_variant);
    p.circle_filled(center, 5.0, theme.primary);

    // On-screen display: blinking "REW" top left, timecode top right.
    let osd = FontId::monospace(22.0);
    let margin = 28.0;
    if (t * 2.0) as u32 % 2 == 0 {
        let a = Pos2::new(screen.left() + margin, screen.top() + margin);
        for dx in [0.0, 16.0] {
            p.add(Shape::convex_polygon(
                vec![a + Vec2::new(dx, 11.0), a + Vec2::new(dx + 16.0, 0.0), a + Vec2::new(dx + 16.0, 22.0)],
                theme.primary,
                Stroke::NONE,
            ));
        }
        p.text(a + Vec2::new(42.0, 11.0), Align2::LEFT_CENTER, "REW", osd.clone(), theme.primary);
    }
    p.text(
        Pos2::new(screen.right() - margin, screen.top() + margin + 11.0),
        Align2::RIGHT_CENTER,
        format!("{:02}:{:02}:{:02}", (minutes / 60.0) as u32, minutes as u32 % 60, seconds as u32),
        osd,
        theme.on_surface,
    );

    let below = center.y + radius + 36.0;
    p.text(Pos2::new(center.x, below), Align2::CENTER_TOP, tr("Time rewound"), FontId::proportional(34.0), theme.on_surface);
    p.text(
        Pos2::new(center.x, below + 48.0),
        Align2::CENTER_TOP,
        tr("This moment is saved too."),
        FontId::proportional(16.0),
        theme.on_surface_variant,
    );

    // The moving edge glows.
    let edge = if t < SWEEP_SECS { Some(right) } else if t > REWIND_SECS - SWEEP_SECS { Some(left) } else { None };
    if let Some(x) = edge {
        for (width, alpha) in [(28.0, 0.08), (12.0, 0.2), (3.0, 0.9)] {
            painter.rect_filled(
                Rect::from_center_size(Pos2::new(x, screen.center().y), Vec2::new(width, screen.height())),
                0.0,
                theme.primary.gamma_multiply(alpha),
            );
        }
    }

    ctx.request_repaint();
}

/// Maps `p` in [0, 1] onto [0, 1] through segments of different speeds (`weight(i)` for
/// segment i), so the clock stutters but never runs forward and ends exactly at 1.
fn rewind_progress(p: f32, weight: impl Fn(usize) -> f32) -> f32 {
    const SEGMENTS: usize = 8;
    let weights: [f32; SEGMENTS] = std::array::from_fn(weight);
    let total: f32 = weights.iter().sum();
    let pos = p.clamp(0.0, 1.0) * SEGMENTS as f32;
    let i = (pos as usize).min(SEGMENTS - 1);
    (weights[..i].iter().sum::<f32>() + weights[i] * (pos - i as f32)) / total
}

#[cfg(test)]
mod tests {
    use super::rewind_progress;

    #[test]
    fn rewind_never_runs_forward_and_lands_on_now() {
        let weight = |i: usize| [0.3, 1.9, 0.5, 1.2, 0.2, 2.0, 0.8, 1.1][i];
        assert_eq!(rewind_progress(0.0, weight), 0.0);
        assert!((rewind_progress(1.0, weight) - 1.0).abs() < 1e-6);
        let mut last = 0.0;
        for step in 0..=1000 {
            let p = rewind_progress(step as f32 / 1000.0, weight);
            assert!(p >= last);
            last = p;
        }
    }
}
