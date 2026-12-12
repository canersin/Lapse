//! The home page of the new interface (beta): its sections are panels the user
//! arranges (see `components::workspace`).

use eframe::egui;
use egui_dock::{DockState, NodeIndex};
use serde::{Deserialize, Serialize};

use super::home_view::{controls_section, games_section, recent_section, status_section, summary_section, Home};
use crate::gui::components::workspace::{self, PanelKind, PanelPage, Preset};
use crate::gui::i18n::t;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Panel {
    Status,
    Controls,
    Summary,
    Recent,
    Games,
}

impl PanelKind for Panel {
    const ALL: &'static [Panel] = &[Panel::Status, Panel::Controls, Panel::Summary, Panel::Recent, Panel::Games];

    fn title(self) -> &'static str {
        match self {
            Panel::Status => "Status",
            Panel::Controls => "Controls",
            Panel::Summary => "This week",
            Panel::Recent => "Recent Clips",
            Panel::Games => "Game Playlists",
        }
    }
}

/// Status and controls side by side on top, clips below with this week and the
/// games beside them.
fn dashboard() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Status]);
    let tree = dock.main_surface_mut();
    let [top, bottom] = tree.split_below(NodeIndex::root(), 0.35, vec![Panel::Recent]);
    tree.split_right(top, 0.5, vec![Panel::Controls]);
    let [_, side] = tree.split_right(bottom, 0.68, vec![Panel::Summary]);
    tree.split_below(side, 0.5, vec![Panel::Games]);
    dock
}

/// Everything under each other, like the classic home page.
fn classic() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Status]);
    let tree = dock.main_surface_mut();
    let [_, a] = tree.split_below(NodeIndex::root(), 0.22, vec![Panel::Controls]);
    let [_, b] = tree.split_below(a, 0.2, vec![Panel::Summary]);
    let [_, c] = tree.split_below(b, 0.25, vec![Panel::Recent]);
    tree.split_below(c, 0.8, vec![Panel::Games]);
    dock
}

/// Clips first, the rest as tabs below them.
fn clips_first() -> DockState<Panel> {
    let mut dock = DockState::new(vec![Panel::Recent]);
    dock.main_surface_mut().split_below(
        NodeIndex::root(),
        0.68,
        vec![Panel::Status, Panel::Controls, Panel::Summary, Panel::Games],
    );
    dock
}

const PRESETS: [Preset<Panel>; 3] = [("Dashboard", dashboard), ("Classic", classic), ("Clips first", clips_first)];

struct Page<'a, 'b> {
    home: &'a mut Home<'b>,
}

impl PanelPage<Panel> for Page<'_, '_> {
    fn flexible(&self, panel: Panel) -> bool {
        panel == Panel::Recent
    }

    fn ui(&mut self, ui: &mut egui::Ui, panel: Panel) {
        match panel {
            Panel::Status => status_section(ui, self.home),
            Panel::Controls => controls_section(ui, self.home),
            Panel::Summary => {
                if !summary_section(ui, self.home) {
                    ui.label(egui::RichText::new(t("No clips this week yet.")).color(self.home.theme.on_surface_variant));
                }
            }
            Panel::Recent => recent_section(ui, self.home),
            Panel::Games => games_section(ui, self.home),
        }
    }
}

pub fn show(ui: &mut egui::Ui, home: &mut Home<'_>) {
    let theme = home.theme;
    workspace::show(ui, theme, "home", &PRESETS, &mut Page { home });
}
