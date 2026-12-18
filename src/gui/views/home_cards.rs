//! The home page of the new interface (beta): cards that place themselves on a
//! 12-column grid, each as wide as the user wants and as tall as its content. In
//! "Edit" mode the cards can be dragged to a new place, made wider or narrower by
//! their right edge, hidden, and added back. The arrangement is saved.

use std::path::PathBuf;

use eframe::egui::{self, Color32, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use serde::{Deserialize, Serialize};

use super::home_view::{controls_section, games_section, problems_section, recent_section, update_banner, Home};
use crate::gui::components::button::{m3_filled_button_sized, m3_outlined_button, m3_small_button};
use crate::gui::components::dropdown::m3_dropdown_sized;
use crate::gui::components::icon::{draw_vector_icon, IconKind};
use crate::gui::components::logo::draw_lapse_logo_flipped;
use crate::gui::components::motion::{live_pill, slide_rect, spring_forget, spring_jump};
use crate::gui::i18n::t;
use crate::gui::theme::{M3Shapes, MonetTheme};
use crate::gui::views::hotkey_view::format_hotkey;
use crate::ipc;

const COLUMNS: u32 = 12;
const GAP: f32 = 14.0;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum Card {
    Status,
    Controls,
    Recent,
    Summary,
    Games,
}

impl Card {
    const ALL: [Card; 5] = [Card::Status, Card::Controls, Card::Recent, Card::Summary, Card::Games];

    fn title(self) -> &'static str {
        match self {
            Card::Status => "Status",
            Card::Controls => "Controls",
            Card::Recent => "Recent Clips",
            Card::Summary => "This week",
            Card::Games => "Game Playlists",
        }
    }

    /// Columns (of 12) it starts with, and the fewest it still looks right in.
    fn spans(self) -> (u32, u32) {
        match self {
            Card::Status => (12, 5),
            Card::Controls => (12, 3),
            Card::Recent => (8, 4),
            Card::Summary => (4, 3),
            Card::Games => (4, 3),
        }
    }

    /// Cards that draw their own tiles and need no frame around them.
    fn framed(self) -> bool {
        !matches!(self, Card::Controls)
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
struct Slot {
    card: Card,
    span: u32,
    hidden: bool,
}

fn default_slots() -> Vec<Slot> {
    Card::ALL.iter().map(|&card| Slot { card, span: card.spans().0, hidden: false }).collect()
}

/// A saved arrangement, repaired: unknown spans clamped, missing cards appended, repeats dropped.
fn repair(mut slots: Vec<Slot>) -> Vec<Slot> {
    let mut seen = Vec::new();
    slots.retain(|s| {
        let fresh = !seen.contains(&s.card);
        seen.push(s.card);
        fresh
    });
    for s in &mut slots {
        s.span = s.span.clamp(s.card.spans().1, COLUMNS);
    }
    for card in Card::ALL {
        if !slots.iter().any(|s| s.card == card) {
            slots.push(Slot { card, span: card.spans().0, hidden: false });
        }
    }
    slots
}

fn layout_path() -> Option<PathBuf> {
    crate::config::Config::get_config_dir().ok().map(|d| d.join("home_cards.json"))
}

fn load() -> Vec<Slot> {
    layout_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|text| serde_json::from_str::<Vec<Slot>>(&text).ok())
        .map(repair)
        .unwrap_or_else(default_slots)
}

fn save(slots: &[Slot]) {
    if let (Some(path), Ok(text)) = (layout_path(), serde_json::to_string_pretty(slots)) {
        let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
        let _ = std::fs::write(path, text);
    }
}

/// Where each visible card goes: the leftmost place, as high as possible, where its
/// columns are free (a skyline). Heights come from the cards as they are drawn.
struct Skyline {
    tops: [f32; COLUMNS as usize],
}

impl Skyline {
    fn place(&self, span: u32) -> (u32, f32) {
        let span = span.min(COLUMNS) as usize;
        (0..=COLUMNS as usize - span)
            .map(|c| (c as u32, self.tops[c..c + span].iter().cloned().fold(0.0, f32::max)))
            .fold((0, f32::MAX), |best, (c, y)| if y < best.1 - 0.5 { (c, y) } else { best })
    }

    fn fill(&mut self, col: u32, span: u32, bottom: f32) {
        for top in &mut self.tops[col as usize..(col + span).min(COLUMNS) as usize] {
            *top = bottom;
        }
    }

    fn height(&self) -> f32 {
        self.tops.iter().cloned().fold(0.0, f32::max)
    }
}

/// Edit-mode state between frames.
#[derive(Clone, Default)]
struct Edit {
    on: bool,
    /// The card being moved, and where in it the pointer grabbed it.
    dragging: Option<(Card, Vec2)>,
    /// Each card's place last frame, relative to the grid's corner: where the
    /// pointer is over, and the heights the next layout starts from.
    targets: Vec<(Card, Rect)>,
    /// When the dragged card last swapped places, so it doesn't swap back and forth.
    last_swap: f64,
}

fn status_card(ui: &mut egui::Ui, h: &mut Home<'_>) {
    let theme = h.theme;
    let status = h.status;
    let recording = status.map(|s| s.recording).unwrap_or(false);
    let continuous = status.map(|s| s.mode == "Continuous").unwrap_or(false);
    let waiting = status.map(|s| s.waiting_for_game).unwrap_or(false);
    let hotkey = format_hotkey(h.config.hotkey_replay, h.config.hotkey_replay_mod);
    ui.horizontal(|ui| {
        let (logo, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
        draw_lapse_logo_flipped(ui.painter(), logo, theme.surface_container_highest, theme.on_surface, 1.0);
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                let (title, pill) = if continuous {
                    (t("Recording everything"), Some((t("REC"), theme.error)))
                } else if recording {
                    (t("Replay buffer is on"), Some((t("LIVE"), theme.success)))
                } else if waiting {
                    (t("Waiting for a game"), None)
                } else {
                    (t("Replay buffer is off"), None)
                };
                ui.label(RichText::new(title).size(20.0).strong().color(theme.on_surface));
                if let Some((text, color)) = pill {
                    live_pill(ui, theme, text, color, true);
                }
                if let Some(game) = status.and_then(|s| s.game.as_ref()) {
                    live_pill(ui, theme, game, theme.primary, false);
                }
            });
            let line = if recording && !continuous {
                t("Keeping the last {n} seconds · save with {key}").replace("{n}", &h.config.replay_seconds.to_string()).replace("{key}", &hotkey)
            } else if continuous {
                t("Everything is being recorded until you stop.").to_string()
            } else {
                t("Start it to keep the last moments of your game.").to_string()
            };
            ui.label(RichText::new(line).size(13.0).color(theme.on_surface_variant));
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if recording {
                if m3_outlined_button(ui, theme, t("Stop")).clicked() {
                    (h.on_command)(ipc::Command::Stop);
                }
                if !continuous && m3_filled_button_sized(ui, theme, t("Save"), Vec2::new(110.0, 38.0)).clicked() {
                    (h.on_command)(ipc::Command::SaveReplay);
                }
            } else if !waiting && m3_filled_button_sized(ui, theme, t("Start Replay Buffer"), Vec2::new(190.0, 38.0)).clicked() {
                (h.on_command)(ipc::Command::StartReplay);
            }
        });
    });
}

fn card_body(ui: &mut egui::Ui, h: &mut Home<'_>, card: Card) {
    match card {
        Card::Status => status_card(ui, h),
        Card::Controls => controls_section(ui, h),
        Card::Recent => recent_section(ui, h),
        Card::Summary => {
            ui.label(RichText::new(t("This week")).size(17.0).strong().color(h.theme.on_surface));
            ui.add_space(6.0);
            if !crate::gui::views::week_summary::render_stats(ui, h.theme, h.clips) {
                ui.label(RichText::new(t("No clips this week yet.")).color(h.theme.on_surface_variant));
            }
        }
        Card::Games => games_section(ui, h),
    }
}

/// A dashed outline, for cards in edit mode.
fn dashed(ui: &egui::Ui, rect: Rect, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let r = rect.expand(3.0);
    let corners = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
    for pair in corners.windows(2) {
        ui.painter().extend(egui::Shape::dashed_line(&[pair[0], pair[1]], stroke, 7.0, 5.0));
    }
}

fn header(ui: &mut egui::Ui, theme: &MonetTheme, edit: &mut Edit, slots: &mut Vec<Slot>) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("Home")).size(26.0).strong().color(theme.on_surface));
        if edit.on {
            ui.add_space(10.0);
            ui.label(RichText::new(t("Drag cards to move them, drag the right edge to resize, × to hide.")).size(12.5).color(theme.on_surface_variant));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if edit.on {
                if m3_filled_button_sized(ui, theme, t("Done"), Vec2::new(90.0, 34.0)).clicked() {
                    edit.on = false;
                }
                if m3_small_button(ui, theme, t("Reset")).clicked() {
                    *slots = default_slots();
                    changed = true;
                }
                let hidden: Vec<Card> = slots.iter().filter(|s| s.hidden).map(|s| s.card).collect();
                if !hidden.is_empty() {
                    m3_dropdown_sized(ui, theme, "home_add_card", format!("+ {}", t("Add card")), 180.0, 32.0, |ui| {
                        for card in hidden {
                            if ui.button(t(card.title())).clicked() {
                                if let Some(s) = slots.iter_mut().find(|s| s.card == card) {
                                    s.hidden = false;
                                    changed = true;
                                }
                            }
                        }
                    });
                }
            } else if m3_outlined_button(ui, theme, t("Edit")).clicked() {
                edit.on = true;
            }
        });
    });
    changed
}

/// Draws one card in `rect` (its height is ignored; the card is as tall as its content)
/// and returns where it ended up.
fn draw_card(ui: &mut egui::Ui, h: &mut Home<'_>, card: Card, rect: Rect, lifted: bool) -> Rect {
    let theme = h.theme;
    let max = Rect::from_min_size(rect.min, Vec2::new(rect.width(), f32::INFINITY));
    let mut child = ui.child_ui(max, egui::Layout::top_down(egui::Align::Min));
    child.set_width(rect.width());
    if lifted {
        // A shadow under a card that is being carried.
        child.painter().add(egui::epaint::Shadow { extrusion: 22.0, color: Color32::from_black_alpha(110) }.tessellate(
            Rect::from_min_size(rect.min, Vec2::new(rect.width(), rect.height().max(60.0))),
            M3Shapes::LARGE,
        ));
    }
    if card.framed() {
        egui::Frame::none()
            .fill(if lifted { theme.surface_container_high } else { theme.surface_container })
            .stroke(Stroke::new(1.0_f32, if lifted { theme.primary } else { theme.outline_variant }))
            .rounding(M3Shapes::LARGE)
            .inner_margin(Margin::same(18.0))
            .show(&mut child, |ui| {
                ui.set_width(ui.available_width());
                card_body(ui, h, card);
            })
            .response
            .rect
    } else {
        child.scope(|ui| card_body(ui, h, card)).response.rect
    }
}

pub fn show(ui: &mut egui::Ui, h: &mut Home<'_>) {
    let theme = h.theme;
    let slots_id = egui::Id::new("home_cards_slots");
    let edit_id = egui::Id::new("home_cards_edit");
    let mut slots: Vec<Slot> = ui.data(|d| d.get_temp(slots_id)).unwrap_or_else(load);
    let mut edit: Edit = ui.data(|d| d.get_temp(edit_id)).unwrap_or_default();
    let mut changed = false;

    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
        changed |= header(ui, theme, &mut edit, &mut slots);
        ui.add_space(12.0);
        update_banner(ui, h);
        problems_section(ui, h);
        ui.add_space(4.0);

        let origin = ui.cursor().min;
        let width = ui.available_width();
        let col_w = (width - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32;
        let pointer = ui.ctx().pointer_latest_pos();
        let mut sky = Skyline { tops: [0.0; COLUMNS as usize] };
        let mut targets = Vec::new();
        let mut resize: Option<(Card, u32)> = None;
        let mut hide: Option<Card> = None;
        let mut carried: Option<(Card, Rect)> = None;

        for slot in slots.iter().filter(|s| !s.hidden) {
            // Narrow windows stack cards that would be too thin.
            let natural_w = col_w * slot.span as f32 + GAP * (slot.span - 1) as f32;
            let span = if natural_w < 260.0 { COLUMNS } else { slot.span };
            let (col, top) = sky.place(span);
            let w = span as f32 * col_w + (span - 1) as f32 * GAP;
            let last_h = edit.targets.iter().find(|(c, _)| *c == slot.card).map_or(120.0, |(_, r)| r.height());
            // Relative to the grid, so scrolling doesn't set the springs off.
            let target = Rect::from_min_size(Pos2::new(col as f32 * (col_w + GAP), top), Vec2::new(w, last_h));
            let moved = slide_rect(ui.ctx(), egui::Id::new(("home_card_pos", slot.card)), target).translate(origin.to_vec2());

            let carrying = edit.dragging.map(|(c, _)| c) == Some(slot.card);
            let rect = if carrying {
                // Its place stays empty (outlined) while it rides under the pointer.
                let hole = target.translate(origin.to_vec2());
                ui.painter().rect_filled(hole, M3Shapes::LARGE, theme.primary.gamma_multiply(0.06));
                dashed(ui, hole, theme.primary);
                carried = Some((slot.card, hole));
                hole
            } else {
                draw_card(ui, h, slot.card, moved, false)
            };
            let height = if carrying { last_h } else { rect.height() };
            sky.fill(col, span, top + height + GAP);
            targets.push((slot.card, Rect::from_min_size(target.min, Vec2::new(w, height))));

            if edit.on && !carrying {
                dashed(ui, rect, theme.primary);
                // Moving: the whole card is the handle (registered after its content, so it wins).
                let mover = ui.interact(rect, egui::Id::new(("home_card_move", slot.card)), Sense::drag());
                if mover.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if mover.drag_started() {
                    if let Some(p) = pointer {
                        edit.dragging = Some((slot.card, p - rect.min));
                    }
                }
                // Resizing: the right edge, snapping to columns.
                let edge = Rect::from_x_y_ranges(rect.right() - 6.0..=rect.right() + 8.0, rect.y_range());
                let grip = ui.interact(edge, egui::Id::new(("home_card_size", slot.card)), Sense::drag());
                if grip.hovered() || grip.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                    ui.painter().rect_filled(Rect::from_center_size(Pos2::new(rect.right() + 1.0, rect.center().y), Vec2::new(4.0, 40.0)), 2.0, theme.primary);
                }
                if grip.dragged() {
                    if let Some(p) = pointer {
                        let left = origin.x + col as f32 * (col_w + GAP);
                        let cols = ((p.x - left + GAP) / (col_w + GAP)).round() as u32;
                        resize = Some((slot.card, cols.clamp(slot.card.spans().1, COLUMNS - col)));
                    }
                }
                // Hiding.
                let x_rect = Rect::from_center_size(Pos2::new(rect.right() - 16.0, rect.top() + 16.0), Vec2::splat(24.0));
                // Senses drags too, so the card's move handle under it doesn't take the press.
                let x_resp = ui.interact(x_rect, egui::Id::new(("home_card_hide", slot.card)), Sense::click_and_drag());
                ui.painter().circle_filled(x_rect.center(), 12.0, if x_resp.hovered() { theme.error_container } else { theme.surface_container_highest });
                draw_vector_icon(ui.painter(), x_rect.center(), 10.0, IconKind::Close, theme.on_surface);
                if x_resp.clicked() {
                    hide = Some(slot.card);
                }
            }
        }
        ui.allocate_rect(Rect::from_min_size(origin, Vec2::new(width, sky.height())), Sense::hover());

        // The carried card: drawn last so it is on top, following the pointer on a
        // spring (it lags and settles a little), and the others make room as it passes.
        if let (Some((card, grab)), Some((_, hole))) = (edit.dragging, carried) {
            let at = pointer.map_or(hole.min, |p| p - grab);
            let follow = slide_rect(ui.ctx(), egui::Id::new(("home_card_carry", card)), Rect::from_min_size(at, hole.size()));
            let drawn = draw_card(ui, h, card, follow, true);
            // Keep the drag alive on the card that moved under the pointer.
            ui.interact(drawn, egui::Id::new(("home_card_move", card)), Sense::drag());
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);

            let now = ui.input(|i| i.time);
            if let Some(p) = pointer {
                let over = targets
                    .iter()
                    .find(|(c, r)| *c != card && r.translate(origin.to_vec2()).contains(p))
                    .map(|(c, _)| *c);
                if let Some(over) = over {
                    if now - edit.last_swap > 0.25 {
                        if let (Some(from), Some(to)) = (slots.iter().position(|s| s.card == card), slots.iter().position(|s| s.card == over)) {
                            let moving = slots.remove(from);
                            slots.insert(to, moving);
                            edit.last_swap = now;
                            changed = true;
                        }
                    }
                }
            }
            if ui.input(|i| i.pointer.any_released()) {
                // Hand the spring back to the card's place, starting from where it was dropped.
                spring_jump(ui.ctx(), egui::Id::new(("home_card_pos", card)), follow.translate(-origin.to_vec2()));
                spring_forget(ui.ctx(), egui::Id::new(("home_card_carry", card)));
                edit.dragging = None;
            }
            ui.ctx().request_repaint();
        } else if edit.dragging.is_some() && ui.input(|i| i.pointer.any_released()) {
            edit.dragging = None;
        }
        if let Some((card, span)) = resize {
            if let Some(s) = slots.iter_mut().find(|s| s.card == card) {
                if s.span != span {
                    s.span = span;
                    changed = true;
                }
            }
        }
        if let Some(card) = hide {
            if let Some(s) = slots.iter_mut().find(|s| s.card == card) {
                s.hidden = true;
                changed = true;
            }
        }
        edit.targets = targets;
        ui.add_space(20.0);
    });

    if changed && edit.dragging.is_none() {
        save(&slots);
    } else if changed {
        // Saved once the card is dropped.
        ui.data_mut(|d| d.insert_temp(egui::Id::new("home_cards_unsaved"), true));
    }
    if edit.dragging.is_none() && ui.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("home_cards_unsaved"))).unwrap_or(false) {
        save(&slots);
    }
    ui.data_mut(|d| {
        d.insert_temp(slots_id, slots);
        d.insert_temp(edit_id, edit);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_fill_the_highest_free_place_left_to_right() {
        let mut sky = Skyline { tops: [0.0; 12] };
        // Status and controls across the top, then recent (8) beside this week (4),
        // and games under this week, next to the still taller recent card.
        for (span, h) in [(12, 100.0), (12, 80.0)] {
            let (c, y) = sky.place(span);
            sky.fill(c, span, y + h);
        }
        let (c, y) = sky.place(8);
        assert_eq!((c, y), (0, 180.0));
        sky.fill(c, 8, y + 400.0);
        let (c, y) = sky.place(4);
        assert_eq!((c, y), (8, 180.0));
        sky.fill(c, 4, y + 150.0);
        assert_eq!(sky.place(4), (8, 330.0));
        assert_eq!(sky.height(), 580.0);
    }

    #[test]
    fn saved_arrangements_are_repaired() {
        let saved = vec![
            Slot { card: Card::Recent, span: 1, hidden: false },
            Slot { card: Card::Recent, span: 6, hidden: true },
            Slot { card: Card::Games, span: 40, hidden: true },
        ];
        let fixed = repair(saved);
        assert_eq!(fixed.len(), Card::ALL.len());
        assert_eq!(fixed[0], Slot { card: Card::Recent, span: 4, hidden: false });
        assert_eq!(fixed[1], Slot { card: Card::Games, span: 12, hidden: true });
        assert!(Card::ALL.iter().all(|c| fixed.iter().filter(|s| s.card == *c).count() == 1));
    }
}
