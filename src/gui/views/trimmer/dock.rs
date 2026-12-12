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
    Preview,
    Timeline,
    Cut,
    Export,
}

impl PanelKind for Panel {
    const ALL: &'static [Panel] = &[Panel::Preview, Panel::Timeline, Panel::Cut, Panel::Export];

    fn title(self) -> &'static str {
        match self {
            Panel::Preview => "Preview",
            Panel::Timeline => "Timeline",
            Panel::Cut => "Selection",
            Panel::Export => "Export",
        }
    }
}

/// Video editor style: a big preview with export beside it, the timeline under both.
fn editor() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Preview]);
    let tree = dock.main_surface_mut();
    let [top, bottom] = tree.split_below(NodeIndex::root(), 0.7, vec![Panel::Timeline]);
    tree.split_right(top, 0.72, vec![Panel::Export]);
    tree.split_right(bottom, 0.75, vec![Panel::Cut]);
    dock
}

/// Everything under each other, like the classic editor.
fn classic() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Preview]);
    let tree = dock.main_surface_mut();
    let [_, below] = tree.split_below(NodeIndex::root(), 0.55, vec![Panel::Timeline, Panel::Cut]);
    tree.split_below(below, 0.45, vec![Panel::Export]);
    dock
}

/// Preview on the left, everything else stacked as tabs on the right.
fn compact() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Preview]);
    dock.main_surface_mut().split_right(NodeIndex::root(), 0.62, vec![Panel::Timeline, Panel::Cut, Panel::Export]);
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
    fn fills(&self, panel: Panel) -> bool {
        matches!(panel, Panel::Preview | Panel::Timeline)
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
                // The video as large as fits at its own shape, centered, controls below.
                const CONTROLS: f32 = 54.0;
                let room = Vec2::new(ui.available_width(), (ui.available_height() - CONTROLS).max(60.0));
                let aspect = if state.orig_height > 0 { state.orig_width as f32 / state.orig_height as f32 } else { 16.0 / 9.0 };
                let size = if room.x / room.y > aspect { Vec2::new(room.y * aspect, room.y) } else { Vec2::new(room.x, room.x / aspect) };
                let (area, _) = ui.allocate_exact_size(room, egui::Sense::hover());
                let spot = egui::Rect::from_center_size(area.center(), size);
                let mut child = ui.child_ui(spot, egui::Layout::top_down(egui::Align::Min));
                video(&mut child, theme, state, size);
                ui.add_space(6.0);
                seek(transport(ui, theme, state));
            }
            Panel::Timeline => {
                // The filmstrip grows with the panel, the marker row stays under it.
                let lanes = state.export.overlays.len() as f32 * 20.0;
                let strip = (ui.available_height() - 24.0 - lanes - 40.0).clamp(56.0, 260.0);
                seek(timeline::render_timeline_sized(ui, theme, state, Some(strip)));
                seek(timeline::render_marker_bar(ui, theme, state));
            }
            Panel::Cut => seek(selection(ui, theme, state)),
            Panel::Export => self.open_other = export_panel::render_export_panel(ui, theme, state),
        }
    }
}

/// Draws the panels; returns a seek and a clip to open instead, as the classic editor does.
pub fn show(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) -> (Option<Duration>, Option<PathBuf>) {
    let mut page = Page { theme, state, seek: None, open_other: None };
    workspace::show(ui, theme, "editor", &PRESETS, &mut page);
    (page.seek, page.open_other)
}
