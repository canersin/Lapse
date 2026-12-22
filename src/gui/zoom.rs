//! Zooming the whole window like a browser: Ctrl and + / - / 0, or Ctrl and the mouse
//! wheel. The zoom is kept for the next start, and a small "110%" shows for a moment
//! after each change, with a button back to 100%.

use crate::config::Config;
use crate::gui::theme::{M3Shapes, MonetTheme};
use eframe::egui::{self, Align2, Color32, FontId, Key, Sense, Vec2};

/// The zoom levels a browser steps through.
const LEVELS: [f32; 13] = [0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];
const SHOW_SECS: f64 = 1.6;

fn shown_id() -> egui::Id {
    egui::Id::new("ui_zoom_shown_at")
}

/// The next level up (`dir` 1) or down (-1) from `zoom`.
fn step(zoom: f32, dir: i32) -> f32 {
    if dir > 0 {
        LEVELS.iter().copied().find(|l| *l > zoom + 0.001).unwrap_or(LEVELS[LEVELS.len() - 1])
    } else {
        LEVELS.iter().rev().copied().find(|l| *l < zoom - 0.001).unwrap_or(LEVELS[0])
    }
}

/// Saves only the zoom, so settings still being changed aren't saved with it.
fn save_zoom(zoom: f32) {
    if let Ok(mut saved) = Config::load() {
        saved.ui_zoom = zoom;
        let _ = saved.save();
    }
}

/// Applies the saved zoom and the shortcuts. Call once per frame.
pub fn handle(ctx: &egui::Context, config: &mut Config) {
    // Lapse handles the keys itself, to show the level and keep it.
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    let current = config.ui_zoom.clamp(LEVELS[0], LEVELS[LEVELS.len() - 1]);
    let (dir, reset) = ctx.input_mut(|i| {
        let ctrl = egui::Modifiers::COMMAND;
        let up = i.consume_key(ctrl, Key::Plus) || i.consume_key(ctrl, Key::Equals) || i.consume_key(ctrl | egui::Modifiers::SHIFT, Key::Equals);
        let down = i.consume_key(ctrl, Key::Minus);
        let reset = i.consume_key(ctrl, Key::Num0);
        // Ctrl + wheel: egui turns it into a zoom amount instead of scrolling.
        let wheel = i.zoom_delta();
        let dir = if up || wheel > 1.01 { 1 } else if down || wheel < 0.99 { -1 } else { 0 };
        (dir, reset)
    });
    let wanted = if reset { 1.0 } else if dir != 0 { step(current, dir) } else { current };
    if (wanted - config.ui_zoom).abs() > 0.001 || reset || dir != 0 {
        if (wanted - config.ui_zoom).abs() > 0.001 {
            config.ui_zoom = wanted;
            save_zoom(wanted);
        }
        let now = ctx.input(|i| i.time);
        ctx.data_mut(|d| d.insert_temp(shown_id(), now));
    }
    if (ctx.zoom_factor() - config.ui_zoom).abs() > 0.001 {
        ctx.set_zoom_factor(config.ui_zoom);
    }
}

/// The "110%" pill at the top of the window for a moment after a change.
pub fn show_level(ctx: &egui::Context, theme: &MonetTheme, config: &mut Config) {
    let Some(at) = ctx.data(|d| d.get_temp::<f64>(shown_id())) else { return };
    let now = ctx.input(|i| i.time);
    let screen = ctx.screen_rect();
    let hovered_before = ctx.data(|d| d.get_temp::<bool>(shown_id().with("hover"))).unwrap_or(false);
    // Stays while the pointer is on it, so its button can be pressed.
    if now - at > SHOW_SECS && !hovered_before {
        ctx.data_mut(|d| d.remove::<f64>(shown_id()));
        return;
    }
    let mut hovered = false;
    egui::Area::new(egui::Id::new("ui_zoom_pill"))
        .order(egui::Order::Tooltip)
        .fixed_pos(egui::pos2(screen.center().x - 70.0, screen.top() + 12.0))
        .show(ctx, |ui| {
            let size = Vec2::new(140.0, 34.0);
            let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
            hovered = resp.hovered() || ui.rect_contains_pointer(rect);
            ui.painter().rect_filled(rect.translate(Vec2::new(0.0, 2.0)), M3Shapes::FULL, Color32::from_black_alpha(60));
            ui.painter().rect_filled(rect, M3Shapes::FULL, theme.surface_container_highest);
            ui.painter().rect_stroke(rect, M3Shapes::FULL, egui::Stroke::new(1.0_f32, theme.outline_variant));
            let percent = format!("{:.0}%", config.ui_zoom * 100.0);
            ui.painter().text(egui::pos2(rect.left() + 18.0, rect.center().y), Align2::LEFT_CENTER, percent, FontId::proportional(14.0), theme.on_surface);
            let reset = egui::Rect::from_min_size(egui::pos2(rect.right() - 64.0, rect.top() + 5.0), Vec2::new(56.0, 24.0));
            let r = ui.interact(reset, ui.id().with("reset"), Sense::click());
            let fill = if r.hovered() { theme.primary } else { theme.primary_container };
            let fg = if r.hovered() { theme.on_primary } else { theme.on_primary_container };
            ui.painter().rect_filled(reset, M3Shapes::FULL, fill);
            ui.painter().text(reset.center(), Align2::CENTER_CENTER, crate::gui::i18n::t("Reset"), FontId::proportional(12.0), fg);
            if r.clicked() && (config.ui_zoom - 1.0).abs() > 0.001 {
                config.ui_zoom = 1.0;
                save_zoom(1.0);
            }
        });
    ctx.data_mut(|d| d.insert_temp(shown_id().with("hover"), hovered));
    ctx.request_repaint_after(std::time::Duration::from_millis(100));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_through_browser_levels() {
        assert_eq!(step(1.0, 1), 1.1);
        assert_eq!(step(1.0, -1), 0.9);
        assert_eq!(step(3.0, 1), 3.0);
        assert_eq!(step(0.5, -1), 0.5);
        assert_eq!(step(1.05, -1), 1.0);
    }
}
