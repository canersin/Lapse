//! A clip that is still playing when you leave the editor keeps playing small: in a
//! corner of Lapse or in its own window (Settings > Keep playing after the editor).

use super::engine::PlayerState;
use crate::config::MiniPlayer;
use crate::gui::background_exports::BackgroundExports;
use crate::gui::components::icon::{draw_vector_icon, IconKind};
use crate::gui::theme::MonetTheme;
use crate::gui::i18n::t;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2};

/// Leaves the editor: running exports carry on in the background, and a playing clip
/// moves to the mini player (replacing one already there) or stops.
pub fn leave(player: &mut Option<PlayerState>, exports: &mut BackgroundExports, mini: &mut Option<PlayerState>, mode: MiniPlayer) {
    let Some(mut p) = player.take() else { return };
    exports.adopt(&mut p);
    if mode != MiniPlayer::Off && p.is_playing && p.has_video() {
        if let Some(mut old) = mini.take() {
            old.stop();
        }
        p.fullscreen = false;
        *mini = Some(p);
    } else {
        p.stop();
    }
}

/// What the mini player asked for this frame.
pub enum Action {
    None,
    /// Back to the editor with this clip.
    Open,
    Close,
}

/// Draws the mini player if there is one; `Open` hands it back to the editor.
pub fn show(ctx: &egui::Context, theme: &MonetTheme, mini: &mut Option<PlayerState>, mode: MiniPlayer) {
    let Some(state) = mini.as_mut() else { return };
    state.tick(ctx);
    let action = if mode == MiniPlayer::Window { in_window(ctx, theme, state) } else { in_corner(ctx, theme, state) };
    match action {
        Action::None => {}
        Action::Open => ctx.data_mut(|d| d.insert_temp(open_id(), true)),
        Action::Close => {
            if let Some(mut s) = mini.take() {
                s.stop();
            }
        }
    }
}

fn open_id() -> egui::Id {
    egui::Id::new("mini_player_open")
}

/// True once after the mini player's "open in editor" was pressed.
pub fn take_open(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.remove_temp::<bool>(open_id())).unwrap_or(false)
}

fn aspect(state: &PlayerState) -> f32 {
    if state.orig_width > 0 && state.orig_height > 0 {
        (state.orig_width as f32 / state.orig_height as f32).clamp(0.5, 3.0)
    } else {
        16.0 / 9.0
    }
}

fn in_corner(ctx: &egui::Context, theme: &MonetTheme, state: &mut PlayerState) -> Action {
    let width = 340.0;
    let size = Vec2::new(width, width / aspect(state));
    let screen = ctx.screen_rect();
    let mut action = Action::None;
    egui::Area::new(egui::Id::new("mini_player_area"))
        .order(egui::Order::Foreground)
        .default_pos(screen.right_bottom() - size - Vec2::splat(20.0))
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::none()
                .fill(Color32::BLACK)
                .rounding(12.0)
                .stroke(egui::Stroke::new(1.0_f32, theme.outline_variant))
                .shadow(egui::epaint::Shadow { extrusion: 18.0, color: Color32::from_black_alpha(110) })
                .show(ui, |ui| {
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    action = player(ui, theme, state, rect);
                });
        });
    action
}

fn in_window(ctx: &egui::Context, theme: &MonetTheme, state: &mut PlayerState) -> Action {
    let name = state.video_path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let builder = egui::ViewportBuilder::default()
        .with_title(format!("{} – Lapse", name))
        .with_app_id(std::env::var("FLATPAK_ID").unwrap_or_else(|_| "lapse".into()))
        .with_inner_size([480.0, 480.0 / aspect(state)])
        .with_min_inner_size([200.0, 120.0])
        // Stays above other windows where the desktop allows it (not on Wayland).
        .with_window_level(egui::WindowLevel::AlwaysOnTop);
    ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("lapse_mini_player"), builder, |ctx, _class| {
        let mut action = Action::None;
        egui::CentralPanel::default().frame(egui::Frame::none().fill(Color32::BLACK)).show(ctx, |ui| {
            let rect = ui.max_rect();
            ui.allocate_rect(rect, Sense::hover());
            action = player(ui, theme, state, rect);
        });
        if ctx.input(|i| i.viewport().close_requested()) {
            action = Action::Close;
        }
        if state.is_playing {
            ctx.request_repaint();
        }
        action
    })
}

/// The picture with its controls: click to pause or play, buttons appear on hover.
fn player(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState, rect: Rect) -> Action {
    let mut action = Action::None;
    let video = fit(rect, aspect(state));
    state.paint_video(ui, video);
    let resp = ui.interact(rect, ui.id().with("mini_video"), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let painter = ui.painter_at(rect);

    // Progress along the bottom.
    let dur = state.duration.as_secs_f64().max(0.001);
    let frac = (state.current_time.as_secs_f64() / dur).clamp(0.0, 1.0) as f32;
    let bar = Rect::from_min_max(Pos2::new(rect.left(), rect.bottom() - 3.0), rect.right_bottom());
    painter.rect_filled(bar, 0.0, Color32::from_white_alpha(40));
    painter.rect_filled(Rect::from_min_max(bar.min, Pos2::new(bar.left() + bar.width() * frac, bar.bottom())), 0.0, theme.primary);

    if !hovered && state.is_playing {
        if resp.clicked() {
            state.toggle_play();
        }
        return action;
    }
    painter.rect_filled(rect, 0.0, Color32::from_black_alpha(70));
    draw_vector_icon(&painter, rect.center(), 34.0, if state.is_playing { IconKind::Pause } else { IconKind::Play }, Color32::WHITE);

    let button = |ui: &mut egui::Ui, center: Pos2, icon: IconKind, tip: &str, id: &str| -> bool {
        let r = Rect::from_center_size(center, Vec2::splat(30.0));
        let b = ui.interact(r, ui.id().with(id), Sense::click()).on_hover_text(tip);
        let p = ui.painter_at(rect);
        p.circle_filled(r.center(), 15.0, Color32::from_black_alpha(if b.hovered() { 200 } else { 140 }));
        draw_vector_icon(&p, r.center(), 16.0, icon, Color32::WHITE);
        b.clicked()
    };
    let open = button(ui, rect.left_top() + Vec2::new(22.0, 22.0), IconKind::Scissors, t("Open in the editor"), "mini_open");
    let close = button(ui, rect.right_top() + Vec2::new(-22.0, 22.0), IconKind::Close, t("Close"), "mini_close");
    if open {
        action = Action::Open;
    } else if close {
        action = Action::Close;
    } else if resp.clicked() {
        state.toggle_play();
    }
    action
}

/// The largest rect of the given aspect inside `outer`, centered.
fn fit(outer: Rect, aspect: f32) -> Rect {
    let (w, h) = (outer.width(), outer.height());
    let size = if w / h > aspect { Vec2::new(h * aspect, h) } else { Vec2::new(w, w / aspect) };
    Rect::from_center_size(outer.center(), size)
}
