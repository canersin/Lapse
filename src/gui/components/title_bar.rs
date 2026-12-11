//! Client-side GNOME-style title bar and window resize borders.
//!
//! Used only on GNOME Wayland, where the compositor does not draw server-side
//! decorations and winit's fallback frame clashes with Lapse's UI.

use eframe::egui::viewport::ResizeDirection;
use eframe::egui::{
    self, Align2, CursorIcon, FontId, Margin, Pos2, Rect, Sense, Stroke, Vec2, ViewportCommand,
};

use crate::gui::i18n::t;
use crate::gui::theme::MonetTheme;

const BAR_HEIGHT: f32 = 38.0;
const BTN_SIZE: f32 = 24.0;
const BTN_GAP: f32 = 10.0;
const RIGHT_MARGIN: f32 = 10.0;
const EDGE_BAND: f32 = 6.0;
const CORNER_BAND: f32 = 12.0;

/// Returns `true` when Lapse should hide the system window frame and draw its own
/// GNOME-style title bar.
///
/// On GNOME Wayland the compositor does not provide server-side decorations, so
/// winit falls back to a generic client-side frame that looks out of place. On
/// every other desktop or platform this returns `false`. Setting
/// `LAPSE_SYSTEM_FRAME` in the environment opts back into the default frame.
pub fn wanted() -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    if std::env::var_os("LAPSE_SYSTEM_FRAME").is_some() {
        return false;
    }
    let on_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty());
    if !on_wayland {
        return false;
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    desktop.to_ascii_lowercase().contains("gnome")
}

/// Renders the custom top title bar with window drag, double-click maximize,
/// centered title, and GNOME-style window controls.
pub fn show(ctx: &egui::Context, theme: &MonetTheme, title: &str) {
    let (maximized, fullscreen, pointer_pos) = ctx.input(|i| {
        let vp = i.viewport();
        (
            vp.maximized.unwrap_or(false),
            vp.fullscreen.unwrap_or(false),
            i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()),
        )
    });
    let screen_rect = ctx.screen_rect();

    egui::TopBottomPanel::top("lapse_title_bar")
        .exact_height(BAR_HEIGHT)
        .show_separator_line(false)
        .frame(
            egui::Frame::none()
                .fill(theme.surface_container_low)
                .inner_margin(Margin::same(0.0)),
        )
        .show(ctx, |ui| {
            let (_, bar_rect) = ui.allocate_space(ui.available_size());
            let bar_resp = ui.interact(bar_rect, ui.id().with("drag"), Sense::click_and_drag());

            let cy = bar_rect.center().y;
            let close_cx = bar_rect.right() - RIGHT_MARGIN - BTN_SIZE * 0.5;
            let max_cx = close_cx - BTN_SIZE - BTN_GAP;
            let min_cx = max_cx - BTN_SIZE - BTN_GAP;

            let min_rect = Rect::from_center_size(Pos2::new(min_cx, cy), Vec2::splat(BTN_SIZE));
            let max_rect = Rect::from_center_size(Pos2::new(max_cx, cy), Vec2::splat(BTN_SIZE));
            let close_rect = Rect::from_center_size(Pos2::new(close_cx, cy), Vec2::splat(BTN_SIZE));

            let min_resp = ui
                .interact(min_rect, ui.id().with("minimize"), Sense::click())
                .on_hover_text(t("Minimize"));
            let max_resp = ui
                .interact(max_rect, ui.id().with("maximize"), Sense::click())
                .on_hover_text(if maximized { t("Restore") } else { t("Maximize") });
            let close_resp = ui
                .interact(close_rect, ui.id().with("close"), Sense::click())
                .on_hover_text(t("Close"));

            let over_button = min_resp.hovered()
                || max_resp.hovered()
                || close_resp.hovered()
                || pointer_pos.is_some_and(|p| {
                    min_rect.contains(p) || max_rect.contains(p) || close_rect.contains(p)
                });
            let in_resize_edge = !maximized
                && !fullscreen
                && pointer_pos.is_some_and(|p| edge_direction(screen_rect, p).is_some());

            if !over_button && !in_resize_edge {
                if bar_resp.double_clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                } else if bar_resp.drag_started() && ctx.input(|i| i.pointer.primary_down()) {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
            }

            if min_resp.clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
            if max_resp.clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
            }
            if close_resp.clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }

            let painter = ui.painter();
            painter.hline(bar_rect.x_range(), bar_rect.bottom() - 0.5, Stroke::new(1.0_f32, theme.outline_variant));
            painter.text(
                bar_rect.center(),
                Align2::CENTER_CENTER,
                title,
                FontId::proportional(13.5),
                theme.on_surface,
            );

            let glyph_stroke = Stroke::new(1.5_f32, theme.on_surface);
            let idle_bg = theme.on_surface.gamma_multiply(0.08);
            let hover_bg = theme.on_surface.gamma_multiply(0.16);
            let close_hover_bg = theme.error.gamma_multiply(0.85);

            // Minimize button
            let min_c = min_rect.center();
            painter.circle_filled(
                min_c,
                BTN_SIZE * 0.5,
                if min_resp.hovered() { hover_bg } else { idle_bg },
            );
            painter.line_segment(
                [Pos2::new(min_c.x - 4.0, min_c.y + 3.0), Pos2::new(min_c.x + 4.0, min_c.y + 3.0)],
                glyph_stroke,
            );

            // Maximize / Restore button
            let max_c = max_rect.center();
            painter.circle_filled(
                max_c,
                BTN_SIZE * 0.5,
                if max_resp.hovered() { hover_bg } else { idle_bg },
            );
            if maximized {
                draw_restore_glyph(painter, max_c, glyph_stroke);
            } else {
                draw_maximize_glyph(painter, max_c, glyph_stroke);
            }

            // Close button
            let close_c = close_rect.center();
            painter.circle_filled(
                close_c,
                BTN_SIZE * 0.5,
                if close_resp.hovered() { close_hover_bg } else { idle_bg },
            );
            painter.line_segment(
                [Pos2::new(close_c.x - 4.0, close_c.y - 4.0), Pos2::new(close_c.x + 4.0, close_c.y + 4.0)],
                glyph_stroke,
            );
            painter.line_segment(
                [Pos2::new(close_c.x + 4.0, close_c.y - 4.0), Pos2::new(close_c.x - 4.0, close_c.y + 4.0)],
                glyph_stroke,
            );
        });
}

fn draw_maximize_glyph(painter: &egui::Painter, c: Pos2, stroke: Stroke) {
    let (l, r, t, b) = (c.x - 4.0, c.x + 4.0, c.y - 4.0, c.y + 4.0);
    painter.line_segment([Pos2::new(l, t), Pos2::new(r, t)], stroke);
    painter.line_segment([Pos2::new(r, t), Pos2::new(r, b)], stroke);
    painter.line_segment([Pos2::new(r, b), Pos2::new(l, b)], stroke);
    painter.line_segment([Pos2::new(l, b), Pos2::new(l, t)], stroke);
}

fn draw_restore_glyph(painter: &egui::Painter, c: Pos2, stroke: Stroke) {
    // Front 7x7 square, slightly down-left from center.
    let (fl, fr, ft, fb) = (c.x - 4.5, c.x + 2.5, c.y - 2.5, c.y + 4.5);
    painter.line_segment([Pos2::new(fl, ft), Pos2::new(fr, ft)], stroke);
    painter.line_segment([Pos2::new(fr, ft), Pos2::new(fr, fb)], stroke);
    painter.line_segment([Pos2::new(fr, fb), Pos2::new(fl, fb)], stroke);
    painter.line_segment([Pos2::new(fl, fb), Pos2::new(fl, ft)], stroke);

    // Back 7x7 square, offset 2 px up-right (exposed top and right edges).
    let (bl, br, bt, bb) = (fl + 2.0, fr + 2.0, ft - 2.0, fb - 2.0);
    painter.line_segment([Pos2::new(bl, bt), Pos2::new(bl, ft)], stroke);
    painter.line_segment([Pos2::new(bl, bt), Pos2::new(br, bt)], stroke);
    painter.line_segment([Pos2::new(br, bt), Pos2::new(br, bb)], stroke);
    painter.line_segment([Pos2::new(fr, bb), Pos2::new(br, bb)], stroke);
}

/// Handles edge and corner drag-resizing when the window has no system frame.
pub fn resize_edges(ctx: &egui::Context) {
    let (maximized, fullscreen, pointer, primary_pressed) = ctx.input(|i| {
        let vp = i.viewport();
        (
            vp.maximized.unwrap_or(false),
            vp.fullscreen.unwrap_or(false),
            i.pointer.hover_pos(),
            i.pointer.primary_pressed(),
        )
    });
    if maximized || fullscreen {
        return;
    }
    let Some(pos) = pointer else {
        return;
    };
    let Some(dir) = edge_direction(ctx.screen_rect(), pos) else {
        return;
    };

    let icon = match dir {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
    };
    ctx.set_cursor_icon(icon);

    if primary_pressed {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
    }
}

/// Maps a pointer position inside `rect` to a resize direction if it lies within
/// the 6 px edge band (with 12 px corner zones).
fn edge_direction(rect: Rect, pos: Pos2) -> Option<ResizeDirection> {
    if !rect.contains(pos) {
        return None;
    }

    let d_left = pos.x - rect.left();
    let d_right = rect.right() - pos.x;
    let d_top = pos.y - rect.top();
    let d_bottom = rect.bottom() - pos.y;

    let on_edge = d_left < EDGE_BAND
        || d_right < EDGE_BAND
        || d_top < EDGE_BAND
        || d_bottom < EDGE_BAND;
    if !on_edge {
        return None;
    }

    let left = d_left < CORNER_BAND;
    let right = d_right < CORNER_BAND;
    let top = d_top < CORNER_BAND;
    let bottom = d_bottom < CORNER_BAND;

    match (left, right, top, bottom) {
        (true, _, true, _) => Some(ResizeDirection::NorthWest),
        (_, true, true, _) => Some(ResizeDirection::NorthEast),
        (true, _, _, true) => Some(ResizeDirection::SouthWest),
        (_, true, _, true) => Some(ResizeDirection::SouthEast),
        _ if d_top < EDGE_BAND => Some(ResizeDirection::North),
        _ if d_bottom < EDGE_BAND => Some(ResizeDirection::South),
        _ if d_left < EDGE_BAND => Some(ResizeDirection::West),
        _ if d_right < EDGE_BAND => Some(ResizeDirection::East),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_corners_edges_and_middle() {
        let rect = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1000.0, 700.0));

        // Corners (both tips and 12 px corner bands along edges)
        assert_eq!(edge_direction(rect, Pos2::new(2.0, 2.0)), Some(ResizeDirection::NorthWest));
        assert_eq!(edge_direction(rect, Pos2::new(10.0, 2.0)), Some(ResizeDirection::NorthWest));
        assert_eq!(edge_direction(rect, Pos2::new(2.0, 10.0)), Some(ResizeDirection::NorthWest));

        assert_eq!(edge_direction(rect, Pos2::new(998.0, 2.0)), Some(ResizeDirection::NorthEast));
        assert_eq!(edge_direction(rect, Pos2::new(990.0, 2.0)), Some(ResizeDirection::NorthEast));
        assert_eq!(edge_direction(rect, Pos2::new(998.0, 10.0)), Some(ResizeDirection::NorthEast));

        assert_eq!(edge_direction(rect, Pos2::new(2.0, 698.0)), Some(ResizeDirection::SouthWest));
        assert_eq!(edge_direction(rect, Pos2::new(10.0, 698.0)), Some(ResizeDirection::SouthWest));
        assert_eq!(edge_direction(rect, Pos2::new(2.0, 690.0)), Some(ResizeDirection::SouthWest));

        assert_eq!(edge_direction(rect, Pos2::new(998.0, 698.0)), Some(ResizeDirection::SouthEast));
        assert_eq!(edge_direction(rect, Pos2::new(990.0, 698.0)), Some(ResizeDirection::SouthEast));
        assert_eq!(edge_direction(rect, Pos2::new(998.0, 690.0)), Some(ResizeDirection::SouthEast));

        // Straight edges
        assert_eq!(edge_direction(rect, Pos2::new(500.0, 2.0)), Some(ResizeDirection::North));
        assert_eq!(edge_direction(rect, Pos2::new(500.0, 698.0)), Some(ResizeDirection::South));
        assert_eq!(edge_direction(rect, Pos2::new(2.0, 350.0)), Some(ResizeDirection::West));
        assert_eq!(edge_direction(rect, Pos2::new(998.0, 350.0)), Some(ResizeDirection::East));

        // Middle and interior
        assert_eq!(edge_direction(rect, Pos2::new(500.0, 350.0)), None);
        assert_eq!(edge_direction(rect, Pos2::new(10.0, 10.0)), None);
        assert_eq!(edge_direction(rect, Pos2::new(-1.0, 350.0)), None);
    }
}
