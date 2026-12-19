use eframe::egui::{self, Align2, Color32, FontId, Id, Margin, Pos2, Rect, Response, Stroke, Vec2};
use std::time::{Duration, Instant};

use crate::gui::components::icon::{draw_vector_icon, IconKind};
use crate::gui::theme::{M3Shapes, MonetTheme};

/// Standard durations, kept short so the UI feels snappy rather than floaty.
pub const FAST: f32 = 0.12;
pub const MEDIUM: f32 = 0.22;

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()), l(a.a(), b.a()))
}

/// Ease-out cubic, used on top of egui's linear animation values.
pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Smoothly animated hover factor (0..1) for a response.
pub fn hover_t(ui: &egui::Ui, resp: &Response) -> f32 {
    ease_out(ui.ctx().animate_bool_with_time(resp.id.with("hover"), resp.hovered(), FAST))
}

#[derive(Clone, Copy)]
struct SpringRectState {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
    v_left: f32,
    v_right: f32,
    v_top: f32,
    v_bottom: f32,
}

static WOBBLY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Turns the springy selection motion on or off for the whole app (a setting).
pub fn set_wobbly(on: bool) {
    WOBBLY.store(on, std::sync::atomic::Ordering::Relaxed);
}

pub fn wobbly() -> bool {
    WOBBLY.load(std::sync::atomic::Ordering::Relaxed)
}

/// How much the springy motion bounces, 0.0 (barely) to 1.0 (a lot); 0.5 is the default.
static WOBBLE_AMOUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x3f00_0000); // 0.5

pub fn set_wobble_amount(amount: f32) {
    WOBBLE_AMOUNT.store(amount.clamp(0.0, 1.0).to_bits(), std::sync::atomic::Ordering::Relaxed);
}

fn wobble_amount() -> f32 {
    f32::from_bits(WOBBLE_AMOUNT.load(std::sync::atomic::Ordering::Relaxed))
}

/// Spring damping and the stiffness of the leading / trailing edge for an amount.
/// 0.5 gives the original feel (0.6, 420, 230).
fn spring_params(amount: f32) -> (f32, f32, f32) {
    let a = amount.clamp(0.0, 1.0);
    (1.0 - 0.8 * a, 300.0 + 240.0 * a, 300.0 - 140.0 * a)
}

/// Moves a selection highlight to `target`: springy when that setting is on,
/// otherwise a plain ease.
pub fn slide_rect(ctx: &egui::Context, id: Id, target: Rect) -> Rect {
    if wobbly() {
        return spring_rect(ctx, id, target);
    }
    let x = ctx.animate_value_with_time(id.with("x"), target.left(), MEDIUM);
    let y = ctx.animate_value_with_time(id.with("y"), target.top(), MEDIUM);
    Rect::from_min_size(Pos2::new(x, y), target.size())
}

/// `slide_rect` for a highlight inside `container`. A new selection slides as usual.
/// When the container moves as a whole (scrolling, a resized window) the highlight
/// moves with it, wobbling only a few pixels behind, and never leaves the container:
/// at its edge it squashes instead.
pub fn slide_rect_in(ctx: &egui::Context, id: Id, target: Rect, container: Rect) -> Rect {
    let origin = container.min.to_vec2();
    let inside = slide_rect(ctx, id, target.translate(-origin)).translate(origin);
    if !wobbly() {
        return inside;
    }
    // The lag a spring following the screen position would have, kept small.
    let lag = spring_rect(ctx, id.with("screen"), target).center() - target.center();
    let most = 4.0 + 12.0 * wobble_amount();
    let lag = Vec2::new(lag.x.clamp(-most, most), lag.y.clamp(-most, most));
    let moved = inside.translate(lag).intersect(container);
    if moved.is_positive() { moved } else { inside }
}

/// Puts a spring that `slide_rect` / `spring_rect` animates at `rect`, at rest, so it
/// moves on from there (a dropped card settles from where it was let go).
pub fn spring_jump(ctx: &egui::Context, id: Id, rect: Rect) {
    let state = SpringRectState {
        left: rect.left(),
        right: rect.right(),
        top: rect.top(),
        bottom: rect.bottom(),
        v_left: 0.0,
        v_right: 0.0,
        v_top: 0.0,
        v_bottom: 0.0,
    };
    ctx.data_mut(|d| d.insert_temp(id, state));
}

/// Forgets a spring, so its next use starts at its target.
pub fn spring_forget(ctx: &egui::Context, id: Id) {
    ctx.data_mut(|d| d.remove::<SpringRectState>(id));
}

/// Animates a [`Rect`] towards `target` with a damped spring per edge.
/// The leading horizontal edge is stiffer than the trailing edge so sliding pills
/// stretch slightly in motion and settle with a subtle wobble.
pub fn spring_rect(ctx: &egui::Context, id: Id, target: Rect) -> Rect {
    let Some(mut s) = ctx.data(|d| d.get_temp::<SpringRectState>(id)) else {
        let init = SpringRectState {
            left: target.left(),
            right: target.right(),
            top: target.top(),
            bottom: target.bottom(),
            v_left: 0.0,
            v_right: 0.0,
            v_top: 0.0,
            v_bottom: 0.0,
        };
        ctx.data_mut(|d| d.insert_temp(id, init));
        return target;
    };

    let dt = ctx.input(|i| i.stable_dt).min(1.0 / 30.0).max(0.0);
    // Damping under 1 overshoots (at the default about 10% of the distance, then a
    // short wobble); the leading edge is stiffer, so a moving pill stretches a little.
    let (ratio, lead, trail) = spring_params(wobble_amount());
    let dx = target.center().x - 0.5 * (s.left + s.right);
    let (k_left, k_right) = if dx > 0.5 {
        (trail, lead)
    } else if dx < -0.5 {
        (lead, trail)
    } else {
        (300.0_f32, 300.0_f32)
    };
    let dy = target.center().y - 0.5 * (s.top + s.bottom);
    let (k_top, k_bottom) = if dy > 0.5 {
        (trail, lead)
    } else if dy < -0.5 {
        (lead, trail)
    } else {
        (300.0_f32, 300.0_f32)
    };

    let step = |x: &mut f32, v: &mut f32, goal: f32, k: f32| {
        let c = 2.0 * ratio * k.sqrt();
        let accel = k * (goal - *x) - c * *v;
        *v += accel * dt;
        *x += *v * dt;
    };

    step(&mut s.left, &mut s.v_left, target.left(), k_left);
    step(&mut s.right, &mut s.v_right, target.right(), k_right);
    step(&mut s.top, &mut s.v_top, target.top(), k_top);
    step(&mut s.bottom, &mut s.v_bottom, target.bottom(), k_bottom);

    let settled = (s.left - target.left()).abs() < 0.3
        && (s.right - target.right()).abs() < 0.3
        && (s.top - target.top()).abs() < 0.3
        && (s.bottom - target.bottom()).abs() < 0.3
        && s.v_left.abs() < 1.0
        && s.v_right.abs() < 1.0
        && s.v_top.abs() < 1.0
        && s.v_bottom.abs() < 1.0;

    if settled {
        s.left = target.left();
        s.right = target.right();
        s.top = target.top();
        s.bottom = target.bottom();
        s.v_left = 0.0;
        s.v_right = 0.0;
        s.v_top = 0.0;
        s.v_bottom = 0.0;
    } else {
        ctx.request_repaint();
    }

    ctx.data_mut(|d| d.insert_temp(id, s));

    Rect::from_min_max(
        Pos2::new(s.left.min(s.right), s.top.min(s.bottom)),
        Pos2::new(s.left.max(s.right), s.top.max(s.bottom)),
    )
}

/// 0..1 sine pulse with the given period. Keeps the UI repainting, but only smoothly
/// while the window is focused, so an idle Lapse window in the background costs ~no CPU.
pub fn pulse(ui: &egui::Ui, period_secs: f32) -> f32 {
    let (t, focused) = ui.input(|i| (i.time as f32, i.focused));
    let frame = if focused { 33 } else { 1000 };
    ui.ctx().request_repaint_after(Duration::from_millis(frame));
    0.5 + 0.5 * (t * std::f32::consts::TAU / period_secs).sin()
}

/// A Material-style switch whose knob slides and whose track fades between states.
pub fn m3_switch(ui: &mut egui::Ui, theme: &MonetTheme, on: &mut bool) -> Response {
    let size = Vec2::new(46.0, 26.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ease_out(ui.ctx().animate_bool_with_time(resp.id, *on, MEDIUM));
    let h = hover_t(ui, &resp);

    let track = lerp_color(theme.surface_container_highest, theme.primary, t);
    let border = lerp_color(theme.outline, theme.primary, t);
    let painter = ui.painter();
    painter.rect_filled(rect, M3Shapes::FULL, track);
    painter.rect_stroke(rect, M3Shapes::FULL, Stroke::new(1.5_f32, border));

    let r_off = 7.0 + h * 1.0;
    let r_on = 10.0;
    let radius = r_off + (r_on - r_off) * t;
    let x = egui::lerp((rect.left() + 13.0)..=(rect.right() - 13.0), t);
    let knob = lerp_color(theme.outline, theme.on_primary, t);
    if h > 0.0 {
        painter.circle_filled(Pos2::new(x, rect.center().y), 16.0, theme.on_surface.gamma_multiply(0.08 * h));
    }
    painter.circle_filled(Pos2::new(x, rect.center().y), radius, knob);
    resp
}

/// A switch and its label on one row, both vertically centered. Clicking the label toggles too.
pub fn m3_switch_labeled(ui: &mut egui::Ui, theme: &MonetTheme, on: &mut bool, text: &str) -> Response {
    ui.horizontal(|ui| {
        ui.set_min_height(26.0);
        let mut resp = m3_switch(ui, theme, on);
        let label = ui.add(
            egui::Label::new(egui::RichText::new(text).size(12.5).color(theme.on_surface)).sense(egui::Sense::click()),
        );
        if label.clicked() {
            *on = !*on;
            resp.mark_changed();
        }
        resp
    })
    .inner
}

/// A label centered inside a row of the given height, so it lines up with taller widgets next to it.
pub fn centered_label(ui: &mut egui::Ui, text: egui::RichText, height: f32) -> Response {
    ui.allocate_ui_with_layout(Vec2::new(0.0, height), egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.set_min_height(height);
        ui.add(egui::Label::new(text).wrap(false))
    })
    .inner
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub message: String,
    pub kind: ToastKind,
    pub created: Instant,
    pub lifetime: Duration,
}

#[derive(Default)]
pub struct Toasts {
    items: Vec<Toast>,
}

impl Toasts {
    pub fn push(&mut self, kind: ToastKind, message: impl Into<String>) {
        let message = message.into();
        // Collapse duplicates instead of stacking the same message.
        self.items.retain(|t| t.message != message);
        let lifetime = if kind == ToastKind::Error { Duration::from_secs(7) } else { Duration::from_secs(4) };
        self.items.push(Toast { message, kind, created: Instant::now(), lifetime });
        if self.items.len() > 4 {
            self.items.remove(0);
        }
    }

    /// Draws toasts stacked in the bottom-right corner; each one slides in and fades out.
    pub fn show(&mut self, ctx: &egui::Context, theme: &MonetTheme) {
        let exit = Duration::from_millis(250);
        self.items.retain(|t| t.created.elapsed() < t.lifetime + exit);
        if self.items.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(16));

        let screen = ctx.screen_rect();
        let width = 340.0_f32.min(screen.width() - 32.0);
        let mut y = screen.bottom() - 20.0;
        let mut dismiss = None;

        for (idx, toast) in self.items.iter().enumerate().rev() {
            let age = toast.created.elapsed().as_secs_f32();
            let enter = ease_out((age / MEDIUM).min(1.0));
            let leaving = (age - toast.lifetime.as_secs_f32()).max(0.0) / exit.as_secs_f32();
            let alpha = (enter * (1.0 - leaving)).clamp(0.0, 1.0);
            let slide = (1.0 - enter) * 40.0 + leaving * 20.0;

            let (accent, icon) = match toast.kind {
                ToastKind::Info => (theme.primary, IconKind::Info),
                ToastKind::Success => (theme.success, IconKind::Check),
                ToastKind::Error => (theme.error, IconKind::Close),
            };

            let height = 52.0;
            let rect = Rect::from_min_size(
                Pos2::new(screen.right() - width - 20.0 + slide, y - height),
                Vec2::new(width, height),
            );
            y -= height + 10.0;

            let area = egui::Area::new(Id::new("lapse_toast").with(idx))
                .order(egui::Order::Foreground)
                .fixed_pos(rect.min)
                .interactable(true);
            area.show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(rect.size(), egui::Sense::click());
                let p = ui.painter();
                p.rect_filled(
                    r.translate(Vec2::new(0.0, 4.0)),
                    M3Shapes::MEDIUM,
                    Color32::from_black_alpha((60.0 * alpha) as u8),
                );
                p.rect_filled(r, M3Shapes::MEDIUM, theme.surface_container_highest.gamma_multiply(alpha));
                p.rect_stroke(r, M3Shapes::MEDIUM, Stroke::new(1.0_f32, accent.gamma_multiply(0.6 * alpha)));
                let bar = Rect::from_min_size(r.min + Vec2::new(0.0, 10.0), Vec2::new(3.0, r.height() - 20.0));
                p.rect_filled(bar, 2.0, accent.gamma_multiply(alpha));

                let icon_c = Pos2::new(r.left() + 26.0, r.center().y);
                p.circle_filled(icon_c, 13.0, accent.gamma_multiply(0.18 * alpha));
                draw_vector_icon(p, icon_c, 14.0, icon, accent.gamma_multiply(alpha));

                let galley = p.layout(
                    toast.message.clone(),
                    FontId::proportional(12.5),
                    theme.on_surface.gamma_multiply(alpha),
                    r.width() - 64.0,
                );
                let text_pos = Pos2::new(r.left() + 48.0, r.center().y - galley.size().y / 2.0);
                p.galley(text_pos, galley, theme.on_surface);

                // Remaining lifetime as a thin progress line.
                let life = 1.0 - (age / toast.lifetime.as_secs_f32()).min(1.0);
                let line = Rect::from_min_size(
                    Pos2::new(r.left() + 12.0, r.bottom() - 3.0),
                    Vec2::new((r.width() - 24.0) * life, 1.5),
                );
                p.rect_filled(line, 1.0, accent.gamma_multiply(0.5 * alpha));

                if resp.clicked() {
                    dismiss = Some(idx);
                }
            });
        }

        if let Some(i) = dismiss {
            self.items.remove(i);
        }
    }
}

/// A small pill label with a dot, e.g. "● REC". The dot pulses when `live`.
pub fn live_pill(ui: &mut egui::Ui, theme: &MonetTheme, text: &str, color: Color32, live: bool) -> Response {
    let font = FontId::proportional(11.0);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), color);
    let size = Vec2::new(galley.size().x + 30.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, M3Shapes::FULL, color.gamma_multiply(0.14));
    p.rect_stroke(rect, M3Shapes::FULL, Stroke::new(1.0_f32, color.gamma_multiply(0.45)));
    let dot = Pos2::new(rect.left() + 12.0, rect.center().y);
    if live {
        let k = pulse(ui, 1.4);
        p.circle_filled(dot, 4.0 + 4.0 * k, color.gamma_multiply(0.25 * (1.0 - k)));
    }
    p.circle_filled(dot, 4.0, color);
    p.text(Pos2::new(rect.left() + 22.0, rect.center().y), Align2::LEFT_CENTER, text, font, color);
    let _ = theme;
    resp
}

#[cfg(test)]
mod spring_tests {
    use super::*;

    #[test]
    fn bounce_amount_keeps_the_old_feel_in_the_middle() {
        assert_eq!(super::spring_params(0.5), (0.6, 420.0, 230.0));
        // Least: critically damped, no overshoot; most: much less damping.
        assert_eq!(super::spring_params(0.0).0, 1.0);
        assert!(super::spring_params(1.0).0 < 0.3);
        assert_eq!(super::spring_params(7.0), super::spring_params(1.0));
    }

    #[test]
    fn a_scrolled_highlight_wobbles_a_little_inside_its_box() {
        let ctx = egui::Context::default();
        let id = Id::new("scrolled");
        let option = Rect::from_min_size(Pos2::new(42.0, 2.0), Vec2::new(80.0, 28.0));
        let size = Vec2::new(300.0, 32.0);
        let at = |scroll: f32| Pos2::new(300.0, 500.0 - scroll);
        let first = option.translate(at(0.0).to_vec2());
        assert_eq!(slide_rect_in(&ctx, id, first, Rect::from_min_size(at(0.0), size)), first);
        // A big scroll: the pill trails a little but stays in its box.
        let mut moved = false;
        for frame in 0..240 {
            let scroll = (frame as f32 * 20.0).min(400.0);
            let container = Rect::from_min_size(at(scroll), size);
            let want = option.translate(at(scroll).to_vec2());
            let last = slide_rect_in(&ctx, id, want, container);
            assert!(container.contains_rect(last), "frame {frame}: {last:?} left {container:?}");
            moved |= last != want;
            if frame == 239 {
                assert_eq!(last, want);
            }
        }
        assert!(moved, "no wobble at all");
    }

    #[test]
    fn pill_overshoots_a_little_then_settles_on_the_tab() {
        let ctx = egui::Context::default();
        let id = Id::new("pill");
        let first = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(100.0, 30.0));
        let second = Rect::from_min_size(Pos2::new(600.0, 0.0), Vec2::new(100.0, 30.0));
        assert_eq!(spring_rect(&ctx, id, first), first);
        let mut furthest: f32 = 0.0;
        let mut r = first;
        for _ in 0..240 {
            r = spring_rect(&ctx, id, second);
            assert!(r.min.x <= r.max.x && r.min.y <= r.max.y);
            furthest = furthest.max(r.right());
        }
        assert!(furthest > second.right() + 10.0 && furthest < second.right() + 90.0, "overshoot {}", furthest - second.right());
        assert_eq!(r, second);
    }
}
