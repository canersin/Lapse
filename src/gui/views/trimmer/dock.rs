//! The clip editor of the new interface (beta): its parts are panels the user
//! arranges (see `components::workspace`).

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{self, Vec2};
use egui_dock::{DockState, NodeIndex};
use serde::{Deserialize, Serialize};

use super::engine::PlayerState;
use super::{export_panel, selection, timeline, transport, video};
use crate::gui::components::workspace::{self, PanelKind, PanelPage, Preset};
use crate::gui::theme::MonetTheme;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Panel {
    /// The video with its controls and the timeline under it: they work together.
    Preview,
    Cut,
    Export,
    /// The export's sound: a row per track, or upright faders in a narrow column.
    Sound,
}

impl PanelKind for Panel {
    const ALL: &'static [Panel] = &[Panel::Preview, Panel::Cut, Panel::Export, Panel::Sound];

    fn title(self) -> &'static str {
        match self {
            Panel::Preview => "Preview",
            Panel::Cut => "Selection",
            Panel::Export => "Export",
            Panel::Sound => "Audio",
        }
    }
}

/// Video editor style: the player with the selection under it, export beside them.
fn editor() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Preview]);
    let tree = dock.main_surface_mut();
    let [left, right] = tree.split_right(NodeIndex::root(), 0.72, vec![Panel::Export]);
    tree.split_below(left, 0.8, vec![Panel::Cut]);
    tree.split_below(right, 0.6, vec![Panel::Sound]);
    dock
}

/// Everything under each other, like the classic editor.
fn classic() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Preview]);
    let tree = dock.main_surface_mut();
    let [_, below] = tree.split_below(NodeIndex::root(), 0.6, vec![Panel::Cut]);
    let [_, rest] = tree.split_below(below, 0.3, vec![Panel::Export]);
    tree.split_below(rest, 0.5, vec![Panel::Sound]);
    dock
}

/// The player on the left, the rest as tabs on the right.
fn compact() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Preview]);
    dock.main_surface_mut().split_right(NodeIndex::root(), 0.66, vec![Panel::Export, Panel::Sound, Panel::Cut]);
    dock
}

const PRESETS: [Preset<Panel>; 3] = [("Editor", editor), ("Classic", classic), ("Compact", compact)];

struct Page<'a> {
    theme: &'a MonetTheme,
    state: &'a mut PlayerState,
    seek: Option<Duration>,
    open_other: Option<PathBuf>,
}

impl PanelPage<Panel> for Page<'_> {
    fn flexible(&self, panel: Panel) -> bool {
        panel == Panel::Preview
    }

    fn scrolls(&self, panel: Panel) -> bool {
        // Export scrolls its sections itself, under a Save clip row that stays put.
        !matches!(panel, Panel::Preview | Panel::Export)
    }

    fn wanted_height(&self, ctx: &egui::Context, panel: Panel) -> Option<f32> {
        (panel == Panel::Export).then(|| export_panel::wanted_height(ctx)).flatten()
    }

    fn ui(&mut self, ui: &mut egui::Ui, panel: Panel) {
        let (theme, state) = (self.theme, &mut *self.state);
        let mut seek = |s: Option<Duration>| {
            if s.is_some() {
                self.seek = s;
            }
        };
        match panel {
            Panel::Preview => {
                // The video as large as fits at its own shape, then the controls and the
                // timeline, which get what they need first.
                let width = ui.available_width();
                let strip = (width * 0.045).clamp(56.0, 96.0);
                let lanes = state.export.overlays.len() as f32 * 20.0;
                let below = 54.0 + 6.0 + strip + 24.0 + lanes + 34.0;
                let room = Vec2::new(width, (ui.available_height() - below).max(60.0));
                let aspect = if state.orig_height > 0 { state.orig_width as f32 / state.orig_height as f32 } else { 16.0 / 9.0 };
                let size = if room.x / room.y > aspect { Vec2::new(room.y * aspect, room.y) } else { Vec2::new(room.x, room.x / aspect) };
                let (area, _) = ui.allocate_exact_size(room, egui::Sense::hover());
                let spot = egui::Rect::from_center_size(area.center(), size);
                let mut child = ui.child_ui(spot, egui::Layout::top_down(egui::Align::Min));
                video(&mut child, theme, state, size);
                ui.add_space(6.0);
                seek(transport(ui, theme, state));
                seek(timeline::render_timeline_sized(ui, theme, state, Some(strip)));
                seek(timeline::render_marker_bar(ui, theme, state));
            }
            Panel::Cut => seek(selection(ui, theme, state)),
            Panel::Export => self.open_other = export_panel::render_export_panel(ui, theme, state),
            Panel::Sound => export_panel::mixer(ui, theme, state),
        }
    }
}

/// Draws the panels; returns a seek and a clip to open instead, as the classic editor does.
pub fn show(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) -> (Option<Duration>, Option<PathBuf>) {
    let mut page = Page { theme, state, seek: None, open_other: None };
    workspace::show(ui, theme, "editor", &PRESETS, &mut page);
    (page.seek, page.open_other)
}
