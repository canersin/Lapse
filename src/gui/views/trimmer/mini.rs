//! A clip that is still playing when you leave the editor keeps playing small: in a
//! corner of Lapse or in its own window (Settings > Keep playing after the editor).
//! The small player can be dragged anywhere in Lapse, and its button moves it into a
//! window of its own and back, for this clip.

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
    /// Into its own window, or back into Lapse.
    Move,
}

/// Draws the mini player if there is one; `Open` hands it back to the editor.
pub fn show(ctx: &egui::Context, theme: &MonetTheme, mini: &mut Option<PlayerState>, mode: MiniPlayer) {
    let Some(state) = mini.as_mut() else {
        // The next clip starts where the setting says.
        ctx.data_mut(|d| d.remove_temp::<bool>(windowed_id()));
        return;
    };
    state.tick(ctx);
    let windowed = ctx.data(|d| d.get_temp::<bool>(windowed_id())).unwrap_or(mode == MiniPlayer::Window);
    let action = if windowed { in_window(ctx, theme, state) } else { in_corner(ctx, theme, state) };
    match action {
        Action::None => {}
        Action::Open => ctx.data_mut(|d| d.insert_temp(open_id(), true)),
        Action::Close => {
            if let Some(mut s) = mini.take() {
                s.stop();
            }
        }
        Action::Move => ctx.data_mut(|d| d.insert_temp(windowed_id(), !windowed)),
    }
}

/// Whether the playing clip is in its own window (set by its button), else the setting.
fn windowed_id() -> egui::Id {
    egui::Id::new("mini_player_windowed")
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
    // Where it was dragged to, kept inside the window when the window shrinks.
    let pos_id = egui::Id::new("mini_player_pos");
    let corner = screen.right_bottom() - size - Vec2::splat(20.0);
    let pos = ctx.data(|d| d.get_temp::<Pos2>(pos_id)).unwrap_or(corner);
    let pos = Pos2::new(
        pos.x.clamp(screen.left(), (screen.right() - size.x).max(screen.left())),
        pos.y.clamp(screen.top(), (screen.bottom() - size.y).max(screen.top())),
    );
    let mut dragged = Vec2::ZERO;
    egui::Area::new(egui::Id::new("mini_player_area"))
        .order(egui::Order::Foreground)
        .current_pos(pos)
        .movable(false)
        .show(ctx, |ui| {
            egui::Frame::none()
                .fill(Color32::BLACK)
                .rounding(12.0)
                .stroke(egui::Stroke::new(1.0_f32, theme.outline_variant))
                .shadow(egui::epaint::Shadow { extrusion: 18.0, color: Color32::from_black_alpha(110) })
                .show(ui, |ui| {
                    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                    (action, dragged) = player(ui, theme, state, rect, IconKind::PopOut);
                });
        });
    if dragged != Vec2::ZERO {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }
    ctx.data_mut(|d| d.insert_temp(pos_id, pos + dragged));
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
            action = player(ui, theme, state, rect, IconKind::PopIn).0;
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

/// The picture with its controls: click to pause or play, drag to move, buttons appear
/// on hover. `move_icon` is the button that moves it into or out of its own window.
/// Also returns how far it was dragged.
fn player(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState, rect: Rect, move_icon: IconKind) -> (Action, Vec2) {
    let mut action = Action::None;
    let video = fit(rect, aspect(state));
    state.paint_video(ui, video);
    let resp = ui.interact(rect, ui.id().with("mini_video"), Sense::click_and_drag());
    let dragged = if resp.dragged() { resp.drag_delta() } else { Vec2::ZERO };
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
        return (action, dragged);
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
    let move_tip = if move_icon == IconKind::PopOut { t("Play in its own window") } else { t("Back into Lapse") };
    let moved = button(ui, rect.right_top() + Vec2::new(-58.0, 22.0), move_icon, move_tip, "mini_move");
    if open {
        action = Action::Open;
    } else if close {
        action = Action::Close;
    } else if moved {
        action = Action::Move;
    } else if resp.clicked() {
        state.toggle_play();
    }
    (action, dragged)
}

/// The largest rect of the given aspect inside `outer`, centered.
fn fit(outer: Rect, aspect: f32) -> Rect {
    let (w, h) = (outer.width(), outer.height());
    let size = if w / h > aspect { Vec2::new(h * aspect, h) } else { Vec2::new(w, w / aspect) };
    Rect::from_center_size(outer.center(), size)
}
