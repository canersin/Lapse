//! The home page of the new interface (beta): cards in rows on a 12-column grid, each
//! as tall as its content. In "Edit" mode a card can be dropped on another card's left
//! or right side to share its row (up to three in a row), or above or below it to get
//! a row of its own; cards can be hidden and added back. The arrangement is saved.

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

    /// Small cards sit beside the clips, or share a row when the clips are hidden.
    fn small(self) -> bool {
        matches!(self, Card::Summary | Card::Games)
    }

    /// Cards that draw their own tiles and need no frame around them.
    fn framed(self) -> bool {
        !matches!(self, Card::Controls)
    }
}

/// A card's place in the order. `beside`: on the same row as the shown card before it.
/// Files from before keep a `span` field, which is ignored, and have no `beside`.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
struct Slot {
    card: Card,
    hidden: bool,
    #[serde(default)]
    beside: Option<bool>,
}

const MAX_IN_ROW: usize = 3;

fn default_slots() -> Vec<Slot> {
    let mut slots: Vec<Slot> = Card::ALL.iter().map(|&card| Slot { card, hidden: false, beside: None }).collect();
    group_like_before(&mut slots);
    slots
}

/// For arrangements without rows (and the default): the small cards sit beside the
/// clips, as they did when widths were automatic.
fn group_like_before(slots: &mut [Slot]) {
    let mut row_has_recent = false;
    let mut in_row = 0;
    for s in slots.iter_mut().filter(|s| !s.hidden) {
        let join = s.card.small() && row_has_recent && in_row < MAX_IN_ROW;
        s.beside = Some(join);
        if join {
            in_row += 1;
        } else {
            row_has_recent = s.card == Card::Recent;
            in_row = 1;
        }
    }
}

/// The shown cards, row by row.
fn rows(slots: &[Slot]) -> Vec<Vec<Card>> {
    let mut rows: Vec<Vec<Card>> = Vec::new();
    for s in slots.iter().filter(|s| !s.hidden) {
        match rows.last_mut() {
            Some(row) if s.beside == Some(true) && row.len() < MAX_IN_ROW => row.push(s.card),
            _ => rows.push(vec![s.card]),
        }
    }
    rows
}

/// Columns (of 12) for the cards of a row: the clips count double. A narrow window
/// stacks everything.
fn spans(row: &[Card], width: f32) -> Vec<u32> {
    if width < 900.0 {
        return vec![COLUMNS; row.len()];
    }
    let weight = |c: &Card| if *c == Card::Recent { 2 } else { 1 };
    let total: u32 = row.iter().map(weight).sum();
    let mut spans: Vec<u32> = row.iter().map(|c| (COLUMNS * weight(c) + total / 2) / total).collect();
    let used: u32 = spans.iter().sum();
    if let Some(last) = spans.last_mut() {
        *last = (*last + COLUMNS).saturating_sub(used).max(1);
    }
    spans
}

/// Where a dragged card goes, relative to the card it is dropped on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Drop {
    Left,
    Right,
    Above,
    Below,
}

/// The drop place for a pointer at `p` over a card at `r`: its outer quarters put the
/// card beside it (when there is room in the row), the rest above or below its row.
fn drop_zone(r: Rect, p: Pos2, side_ok: bool) -> Drop {
    let x = (p.x - r.left()) / r.width().max(1.0);
    match () {
        _ if side_ok && x < 0.25 => Drop::Left,
        _ if side_ok && x > 0.75 => Drop::Right,
        _ if p.y < r.center().y => Drop::Above,
        _ => Drop::Below,
    }
}

/// Moves `card` next to `target`.
fn move_card(slots: &mut Vec<Slot>, card: Card, target: Card, zone: Drop) {
    if card == target {
        return;
    }
    let Some(from) = slots.iter().position(|s| s.card == card) else { return };
    let mut moving = slots.remove(from);
    // The card after it starts the row if this one did.
    if moving.beside != Some(true) {
        if let Some(next) = slots[from..].iter_mut().find(|s| !s.hidden) {
            if next.beside == Some(true) {
                next.beside = Some(false);
            }
        }
    }
    let Some(t) = slots.iter().position(|s| s.card == target) else {
        slots.insert(from.min(slots.len()), moving);
        return;
    };
    let shown: Vec<usize> = (0..slots.len()).filter(|&i| !slots[i].hidden).collect();
    let pos = shown.iter().position(|&i| i == t).unwrap_or(0);
    let row_start = shown[..=pos].iter().rev().find(|&&i| slots[i].beside != Some(true)).copied().unwrap_or(t);
    let row_end = shown[pos + 1..].iter().take_while(|&&i| slots[i].beside == Some(true)).last().copied().unwrap_or(t);
    match zone {
        Drop::Left => {
            moving.beside = slots[t].beside;
            slots[t].beside = Some(true);
            slots.insert(t, moving);
        }
        Drop::Right => {
            moving.beside = Some(true);
            slots.insert(t + 1, moving);
        }
        Drop::Above => {
            moving.beside = Some(false);
            slots.insert(row_start, moving);
        }
        Drop::Below => {
            moving.beside = Some(false);
            slots.insert(row_end + 1, moving);
        }
    }
    if let Some(first) = slots.iter_mut().find(|s| !s.hidden) {
        first.beside = Some(false);
    }
}

/// A saved arrangement, repaired: missing cards appended, repeats dropped, and files
/// from before rows get the old grouping.
fn repair(mut slots: Vec<Slot>) -> Vec<Slot> {
    let before_rows = slots.iter().all(|s| s.beside.is_none());
    let mut seen = Vec::new();
    slots.retain(|s| {
        let fresh = !seen.contains(&s.card);
        seen.push(s.card);
        fresh
    });
    for card in Card::ALL {
        if !slots.iter().any(|s| s.card == card) {
            slots.push(Slot { card, hidden: false, beside: if before_rows { None } else { Some(false) } });
        }
    }
    if before_rows {
        group_like_before(&mut slots);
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
    /// Each card's own height last frame (before stretching to its row).
    natural: Vec<(Card, f32)>,
}

fn status_card(ui: &mut egui::Ui, h: &mut Home<'_>) {
    let theme = h.theme;
    let status = h.status;
    let recording = status.map(|s| s.recording).unwrap_or(false);
    let continuous = status.map(|s| s.mode == "Continuous").unwrap_or(false);
    let waiting = status.map(|s| s.waiting_for_game).unwrap_or(false);
    let hotkey = format_hotkey(h.config.hotkey_replay, h.config.hotkey_replay_mod);
    // The buttons need this much room; when the card is narrower than the text plus the
    // buttons, the buttons go on their own row under the text instead of over it.
    let buttons_w = if recording {
        if continuous { 90.0 } else { 220.0 }
    } else if waiting {
        0.0
    } else {
        200.0
    };
    let side_by_side = ui.available_width() >= 52.0 + 12.0 + 300.0 + buttons_w;
    let text_w = if side_by_side { ui.available_width() - 52.0 - 12.0 - buttons_w - 12.0 } else { ui.available_width() - 52.0 - 12.0 };
    // `stop_first`: right-to-left layouts place Stop first so that Save ends up on its left.
    let buttons = |ui: &mut egui::Ui, h: &mut Home<'_>, stop_first: bool| {
        if recording {
            if stop_first && m3_outlined_button(ui, theme, t("Stop")).clicked() {
                (h.on_command)(ipc::Command::Stop);
            }
            if !continuous && m3_filled_button_sized(ui, theme, t("Save"), Vec2::new(110.0, 38.0)).clicked() {
                (h.on_command)(ipc::Command::SaveReplay);
            }
            if !stop_first && m3_outlined_button(ui, theme, t("Stop")).clicked() {
                (h.on_command)(ipc::Command::Stop);
            }
        } else if !waiting && m3_filled_button_sized(ui, theme, t("Start Replay Buffer"), Vec2::new(190.0, 38.0)).clicked() {
            (h.on_command)(ipc::Command::StartReplay);
        }
    };
    ui.horizontal(|ui| {
        let (logo, _) = ui.allocate_exact_size(Vec2::splat(52.0), Sense::hover());
        // Five quick clicks: the rewind easter egg, as on the classic home page.
        let (flip, rewind) = super::home_view::logo_flip_egg(ui, logo);
        draw_lapse_logo_flipped(ui.painter(), logo, theme.surface_container_highest, theme.on_surface, flip);
        if let Some((t, seed)) = rewind {
            crate::gui::components::rewind_egg::paint_rewind(ui.ctx(), theme, t, seed);
        }
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.set_max_width(text_w.max(80.0));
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
            ui.add(egui::Label::new(RichText::new(line).size(13.0).color(theme.on_surface_variant)).wrap(true));
        });
        if side_by_side {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| buttons(ui, h, true));
        }
    });
    if !side_by_side && buttons_w > 0.0 {
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(64.0);
            buttons(ui, h, false);
        });
    }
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
            ui.label(RichText::new(t("Drag a card onto another card's side to put them in one row, or above or below it. × hides a card.")).size(12.5).color(theme.on_surface_variant));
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
                                if let Some(i) = slots.iter().position(|s| s.card == card) {
                                    // Back at the end, on a row of its own.
                                    let mut s = slots.remove(i);
                                    s.hidden = false;
                                    s.beside = Some(false);
                                    slots.push(s);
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
/// Framed cards are stretched to `min_h` (the tallest card of their row), so a row has
/// no gap under its shorter cards. Returns the drawn rect and the content's own height.
fn draw_card(ui: &mut egui::Ui, h: &mut Home<'_>, card: Card, rect: Rect, lifted: bool, min_h: f32) -> (Rect, f32) {
    let theme = h.theme;
    let max = Rect::from_min_size(rect.min, Vec2::new(rect.width(), f32::INFINITY));
    let mut child = ui.child_ui(max, egui::Layout::top_down(egui::Align::Min));
    child.set_width(rect.width());
    // Whatever doesn't fit is cut off at the card's sides instead of drawn over the next card.
    if !lifted {
        let clip = child.clip_rect();
        child.set_clip_rect(Rect::from_x_y_ranges(clip.x_range().intersection(rect.expand(2.0).x_range()), clip.y_range()));
    }
    if lifted {
        // A shadow under a card that is being carried.
        child.painter().add(egui::epaint::Shadow { extrusion: 22.0, color: Color32::from_black_alpha(110) }.tessellate(
            Rect::from_min_size(rect.min, Vec2::new(rect.width(), rect.height().max(60.0))),
            M3Shapes::LARGE,
        ));
    }
    if card.framed() {
        let framed = egui::Frame::none()
            .fill(if lifted { theme.surface_container_high } else { theme.surface_container })
            .stroke(Stroke::new(1.0_f32, if lifted { theme.primary } else { theme.outline_variant }))
            .rounding(M3Shapes::LARGE)
            .inner_margin(Margin::same(18.0))
            .show(&mut child, |ui| {
                ui.set_width(ui.available_width());
                card_body(ui, h, card);
                let natural = ui.min_rect().height() + 2.0 * 18.0;
                // set_min_height counts from the cursor, so add just what is missing.
                // (add_space puts the usual gap before the space too.)
                let missing = min_h - natural - ui.spacing().item_spacing.y;
                if missing > 0.5 {
                    ui.add_space(missing);
                }
                natural
            });
        (framed.response.rect, framed.inner)
    } else {
        let r = child.scope(|ui| card_body(ui, h, card)).response.rect;
        (r, r.height())
    }
}

pub fn show(ui: &mut egui::Ui, h: &mut Home<'_>) {
    let theme = h.theme;
    let slots_id = egui::Id::new("home_cards_slots");
    let edit_id = egui::Id::new("home_cards_edit");
    let mut slots: Vec<Slot> = ui.data(|d| d.get_temp(slots_id)).unwrap_or_else(load);
    let mut edit: Edit = ui.data(|d| d.get_temp(edit_id)).unwrap_or_default();
    let mut changed = false;

    let scrolled = egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
        let top = ui.cursor().top();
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
        let mut hide: Option<Card> = None;
        let mut carried: Option<(Card, Rect)> = None;

        let all_rows = rows(&slots);
        let placed: Vec<(Card, u32, bool, usize)> = all_rows
            .iter()
            .enumerate()
            .flat_map(|(r, row)| row.iter().copied().zip(spans(row, width)).enumerate().map(move |(i, (c, sp))| (c, sp, i == 0, r)))
            .collect();
        let natural = |card: Card| edit.natural.iter().find(|(c, _)| *c == card).map_or(120.0, |(_, h)| *h);
        let row_h: Vec<f32> = all_rows.iter().map(|row| row.iter().map(|c| natural(*c)).fold(0.0, f32::max)).collect();
        let mut naturals = Vec::new();
        let wide = width >= 900.0;
        let row_len = |card: Card| rows(&slots).into_iter().find(|r| r.contains(&card)).map_or(1, |r| r.len());
        for &(card, span, first, row) in &placed {
            let slot = Slot { card, hidden: false, beside: None };
            // Each row starts under everything above it (in a narrow window, each card).
            if first || !wide {
                let floor = sky.height();
                sky.tops = [floor; COLUMNS as usize];
            }
            let (col, top) = sky.place(span);
            let w = span as f32 * col_w + (span - 1) as f32 * GAP;
            // Side by side, a row is as tall as its tallest card; stacked, each card its own.
            let last_h = if wide { row_h[row] } else { natural(card) };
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
                let (r, nat) = draw_card(ui, h, slot.card, moved, false, last_h);
                naturals.push((slot.card, nat));
                r
            };
            if carrying {
                naturals.push((slot.card, natural(card)));
            }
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
            let (drawn, _) = draw_card(ui, h, card, follow, true, 0.0);
            // Keep the drag alive on the card that moved under the pointer.
            ui.interact(drawn, egui::Id::new(("home_card_move", card)), Sense::drag());
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);

            // Where it would go: a line on that side of the card under the pointer.
            let drop = pointer.and_then(|p| {
                let (over, r) = targets.iter().find(|(c, r)| *c != card && r.translate(origin.to_vec2()).contains(p))?;
                let r = r.translate(origin.to_vec2());
                let same_row = rows(&slots).iter().any(|row| row.contains(over) && row.contains(&card));
                let side_ok = wide && (same_row || row_len(*over) < MAX_IN_ROW);
                Some((*over, r, drop_zone(r, p, side_ok)))
            });
            if let Some((_, r, zone)) = drop {
                let bar = match zone {
                    Drop::Left => Rect::from_min_size(Pos2::new(r.left() - GAP / 2.0 - 2.0, r.top()), Vec2::new(4.0, r.height())),
                    Drop::Right => Rect::from_min_size(Pos2::new(r.right() + GAP / 2.0 - 2.0, r.top()), Vec2::new(4.0, r.height())),
                    Drop::Above => Rect::from_min_size(Pos2::new(r.left(), r.top() - GAP / 2.0 - 2.0), Vec2::new(r.width(), 4.0)),
                    Drop::Below => Rect::from_min_size(Pos2::new(r.left(), r.bottom() + GAP / 2.0 - 2.0), Vec2::new(r.width(), 4.0)),
                };
                ui.painter().rect_filled(bar, M3Shapes::FULL, theme.primary);
            }
            if ui.input(|i| i.pointer.any_released()) {
                if let Some((over, _, zone)) = drop {
                    move_card(&mut slots, card, over, zone);
                    changed = true;
                }
                // Hand the spring back to the card's place, starting from where it was dropped.
                spring_jump(ui.ctx(), egui::Id::new(("home_card_pos", card)), follow.translate(-origin.to_vec2()));
                spring_forget(ui.ctx(), egui::Id::new(("home_card_carry", card)));
                edit.dragging = None;
            }
            ui.ctx().request_repaint();
        } else if edit.dragging.is_some() && ui.input(|i| i.pointer.any_released()) {
            edit.dragging = None;
        }
        if let Some(card) = hide {
            if let Some(s) = slots.iter_mut().find(|s| s.card == card) {
                s.hidden = true;
                changed = true;
            }
        }
        edit.targets = targets;
        edit.natural = naturals;
        ui.add_space(20.0);
        ui.cursor().top() - top
    });
    super::home_view::remember_spare_height(ui, &scrolled);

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
        // A file from before rows still loads: spans ignored, the small cards beside the clips.
        let old = r#"[{"card":"Recent","span":1,"hidden":false},{"card":"Recent","span":6,"hidden":true},{"card":"Games","span":40,"hidden":false}]"#;
        let fixed = repair(serde_json::from_str(old).unwrap());
        assert_eq!(fixed.len(), Card::ALL.len());
        assert_eq!(fixed[0].card, Card::Recent);
        assert!(Card::ALL.iter().all(|c| fixed.iter().filter(|s| s.card == *c).count() == 1));
        assert_eq!(rows(&fixed), vec![vec![Card::Recent, Card::Games], vec![Card::Status], vec![Card::Controls], vec![Card::Summary]]);
    }

    #[test]
    fn default_rows_and_widths() {
        use Card::*;
        let slots = default_slots();
        assert_eq!(rows(&slots), vec![vec![Status], vec![Controls], vec![Recent, Summary, Games]]);
        assert_eq!(spans(&[Recent, Summary, Games], 1600.0), vec![6, 3, 3]);
        assert_eq!(spans(&[Status, Controls], 1600.0), vec![6, 6]);
        assert_eq!(spans(&[Recent, Summary], 1600.0), vec![8, 4]);
        assert_eq!(spans(&[Status], 1600.0), vec![12]);
        assert_eq!(spans(&[Recent, Summary], 800.0), vec![12, 12]);
    }

    #[test]
    fn dropping_beside_above_and_below() {
        use Card::*;
        let mut slots = default_slots();
        // Controls onto Status's right side: one row.
        move_card(&mut slots, Controls, Status, Drop::Right);
        assert_eq!(rows(&slots), vec![vec![Status, Controls], vec![Recent, Summary, Games]]);
        // Games out of the clips' row, below everything.
        move_card(&mut slots, Games, Recent, Drop::Below);
        assert_eq!(rows(&slots), vec![vec![Status, Controls], vec![Recent, Summary], vec![Games]]);
        // Recent onto Status's left: it leads that row, Summary keeps a row of its own.
        move_card(&mut slots, Recent, Status, Drop::Left);
        assert_eq!(rows(&slots), vec![vec![Recent, Status, Controls], vec![Summary], vec![Games]]);
        // Status above everything.
        move_card(&mut slots, Status, Recent, Drop::Above);
        assert_eq!(rows(&slots), vec![vec![Status], vec![Recent, Controls], vec![Summary], vec![Games]]);
        // A hidden card in between changes nothing.
        slots.iter_mut().find(|s| s.card == Summary).unwrap().hidden = true;
        assert_eq!(rows(&slots), vec![vec![Status], vec![Recent, Controls], vec![Games]]);
        move_card(&mut slots, Games, Controls, Drop::Right);
        assert_eq!(rows(&slots), vec![vec![Status], vec![Recent, Controls, Games]]);
    }

    #[test]
    fn drop_zones_follow_the_pointer() {
        let r = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(400.0, 200.0));
        assert_eq!(drop_zone(r, Pos2::new(20.0, 100.0), true), Drop::Left);
        assert_eq!(drop_zone(r, Pos2::new(390.0, 100.0), true), Drop::Right);
        assert_eq!(drop_zone(r, Pos2::new(200.0, 40.0), true), Drop::Above);
        assert_eq!(drop_zone(r, Pos2::new(200.0, 160.0), true), Drop::Below);
        // A full row (or a narrow window) only takes it above or below.
        assert_eq!(drop_zone(r, Pos2::new(20.0, 160.0), false), Drop::Below);
    }
}
