//! The clip editor of the new interface (beta): preview, timeline and export are
//! panels the user can drag around, put side by side or stack as tabs. The layout
//! is kept between clips and restarts.

use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

use eframe::egui::{self, Margin, Rounding, Stroke, Vec2};
use egui_dock::{DockArea, DockState, Node, NodeIndex, Style, TabIndex, TabViewer, Tree};
use serde::{Deserialize, Serialize};

use super::engine::PlayerState;
use super::{export_panel, selection, timeline, transport, video};
use crate::gui::components::chip::m3_chip;
use crate::gui::i18n::t;
use crate::gui::theme::{M3Shapes, MonetTheme};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Panel {
    Preview,
    Timeline,
    Export,
}

impl Panel {
    fn title(self) -> &'static str {
        match self {
            Panel::Preview => "Preview",
            Panel::Timeline => "Timeline",
            Panel::Export => "Export",
        }
    }
}

/// Ready-made layouts; the user's own changes start from one of these.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Preset {
    /// Everything under each other, like the classic editor.
    Classic,
    /// Preview and timeline on the left, export in a column on the right.
    Editor,
    /// Preview on top, timeline and export as tabs below it.
    Compact,
}

impl Preset {
    const ALL: [Preset; 3] = [Preset::Classic, Preset::Editor, Preset::Compact];

    fn label(self) -> &'static str {
        match self {
            Preset::Classic => "Classic",
            Preset::Editor => "Side by side",
            Preset::Compact => "Compact",
        }
    }

    pub fn layout(self) -> DockState<Panel> {
        let mut dock = DockState::new(vec![Panel::Preview]);
        let tree = dock.main_surface_mut();
        match self {
            Preset::Classic => {
                let [_, below] = tree.split_below(NodeIndex::root(), 0.55, vec![Panel::Timeline]);
                tree.split_below(below, 0.4, vec![Panel::Export]);
            }
            Preset::Editor => {
                let [left, _] = tree.split_right(NodeIndex::root(), 0.66, vec![Panel::Export]);
                tree.split_below(left, 0.68, vec![Panel::Timeline]);
            }
            Preset::Compact => {
                tree.split_below(NodeIndex::root(), 0.6, vec![Panel::Timeline, Panel::Export]);
            }
        }
        dock
    }
}

/// Every panel exactly once: a saved layout that lost or doubled one is not used.
fn complete(dock: &DockState<Panel>) -> bool {
    let tabs: Vec<Panel> = dock.iter_all_tabs().map(|(_, t)| *t).collect();
    tabs.len() == 3 && [Panel::Preview, Panel::Timeline, Panel::Export].iter().all(|p| tabs.contains(p))
}

/// The layout as saved: egui_dock's own state holds screen rectangles, some of them
/// infinite, which JSON can't store, so only the shape is kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Saved {
    Tabs { tabs: Vec<Panel>, active: usize },
    /// `fraction` is the share of the first (top or left) part.
    Split { side_by_side: bool, fraction: f32, first: Box<Saved>, second: Box<Saved> },
}

impl Saved {
    fn from_tree(tree: &Tree<Panel>, at: NodeIndex) -> Saved {
        let split = |side_by_side: bool, fraction: f32| Saved::Split {
            side_by_side,
            fraction,
            first: Box::new(Saved::from_tree(tree, at.left())),
            second: Box::new(Saved::from_tree(tree, at.right())),
        };
        match &tree[at] {
            Node::Leaf { tabs, active, .. } => Saved::Tabs { tabs: tabs.clone(), active: active.0 },
            Node::Vertical { fraction, .. } => split(false, *fraction),
            Node::Horizontal { fraction, .. } => split(true, *fraction),
            Node::Empty => Saved::Tabs { tabs: Vec::new(), active: 0 },
        }
    }

    fn first_tabs(&self) -> Vec<Panel> {
        match self {
            Saved::Tabs { tabs, .. } => tabs.clone(),
            Saved::Split { first, .. } => first.first_tabs(),
        }
    }

    /// Node `at` already holds `self.first_tabs()`; splits it until it matches.
    fn build(&self, tree: &mut Tree<Panel>, at: NodeIndex) {
        match self {
            Saved::Tabs { tabs, active } => {
                if *active < tabs.len() {
                    tree.set_active_tab(at, TabIndex(*active));
                }
            }
            Saved::Split { side_by_side, fraction, first, second } => {
                let fraction = fraction.clamp(0.05, 0.95);
                let [a, b] = if *side_by_side {
                    tree.split_right(at, fraction, second.first_tabs())
                } else {
                    tree.split_below(at, fraction, second.first_tabs())
                };
                first.build(tree, a);
                second.build(tree, b);
            }
        }
    }

    fn to_dock(&self) -> DockState<Panel> {
        let mut dock = DockState::new(self.first_tabs());
        self.build(dock.main_surface_mut(), NodeIndex::root());
        dock
    }
}

fn layout_path() -> Option<PathBuf> {
    crate::config::Config::get_config_dir().ok().map(|d| d.join("editor_layout.json"))
}

/// The layout in use and the text last written to disk.
static LAYOUT: Mutex<Option<(DockState<Panel>, String)>> = Mutex::new(None);

fn load() -> (DockState<Panel>, String) {
    let saved = layout_path().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    match serde_json::from_str::<Saved>(&saved).map(|s| s.to_dock()) {
        Ok(dock) if complete(&dock) => (dock, saved),
        _ => (Preset::Classic.layout(), String::new()),
    }
}

/// Writes the layout when it changed (after a drag or a resize).
fn save(dock: &DockState<Panel>, last: &mut String) {
    let Ok(text) = serde_json::to_string(&Saved::from_tree(dock.main_surface(), NodeIndex::root())) else { return };
    if text != *last {
        if let Some(path) = layout_path() {
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
            let _ = std::fs::write(&path, &text);
        }
        *last = text;
    }
}

struct Viewer<'a> {
    theme: &'a MonetTheme,
    state: &'a mut PlayerState,
    seek: Option<Duration>,
    open_other: Option<PathBuf>,
}

impl TabViewer for Viewer<'_> {
    type Tab = Panel;

    fn title(&mut self, tab: &mut Panel) -> egui::WidgetText {
        t(tab.title()).into()
    }

    fn id(&mut self, tab: &mut Panel) -> egui::Id {
        egui::Id::new(("editor_panel", tab.title()))
    }

    fn closeable(&mut self, _tab: &mut Panel) -> bool {
        false
    }

    fn allowed_in_windows(&self, _tab: &mut Panel) -> bool {
        false
    }

    // The preview sizes itself to the panel; the others scroll.
    fn scroll_bars(&self, tab: &Panel) -> [bool; 2] {
        [false, *tab != Panel::Preview]
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut Panel) {
        let (theme, state) = (self.theme, &mut *self.state);
        egui::Frame::none().inner_margin(Margin::same(10.0)).show(ui, |ui| match tab {
            Panel::Preview => {
                const CONTROLS: f32 = 48.0;
                let width = ui.available_width();
                let height = (ui.available_height() - CONTROLS).max(90.0).min(width * 9.0 / 16.0);
                ui.vertical_centered(|ui| video(ui, theme, state, Vec2::new(height * 16.0 / 9.0, height).min(Vec2::new(width, height))));
                ui.add_space(6.0);
                if let Some(s) = transport(ui, theme, state) {
                    self.seek = Some(s);
                }
            }
            Panel::Timeline => {
                if let Some(s) = timeline::render_timeline(ui, theme, state) {
                    self.seek = Some(s);
                }
                if let Some(s) = timeline::render_marker_bar(ui, theme, state) {
                    self.seek = Some(s);
                }
                ui.add_space(10.0);
                if let Some(s) = selection(ui, theme, state) {
                    self.seek = Some(s);
                }
            }
            Panel::Export => {
                self.open_other = export_panel::render_export_panel(ui, theme, state);
            }
        });
    }
}

fn style(ui: &egui::Ui, theme: &MonetTheme) -> Style {
    let mut s = Style::from_egui(ui.style());
    s.dock_area_padding = None;
    s.main_surface_border_stroke = Stroke::NONE;
    s.tab_bar.bg_fill = theme.surface_container;
    s.tab_bar.height = 30.0;
    s.tab_bar.rounding = Rounding { nw: M3Shapes::MEDIUM.nw, ne: M3Shapes::MEDIUM.ne, sw: 0.0, se: 0.0 };
    s.tab_bar.hline_color = theme.outline_variant;
    for (i, look) in [&mut s.tab.active, &mut s.tab.focused, &mut s.tab.hovered, &mut s.tab.inactive, &mut s.tab.inactive_with_kb_focus]
        .into_iter()
        .enumerate()
    {
        let on = i < 2;
        look.bg_fill = if on { theme.surface_container_high } else { theme.surface_container };
        look.text_color = if on { theme.on_surface } else { theme.on_surface_variant };
        look.outline_color = if on { theme.outline_variant } else { egui::Color32::TRANSPARENT };
        look.rounding = Rounding { nw: 8.0, ne: 8.0, sw: 0.0, se: 0.0 };
    }
    s.tab.tab_body.bg_fill = theme.surface_container_low;
    s.tab.tab_body.stroke = Stroke::new(1.0_f32, theme.outline_variant);
    s.tab.tab_body.rounding = Rounding { nw: 0.0, ne: 0.0, sw: M3Shapes::MEDIUM.sw, se: M3Shapes::MEDIUM.se };
    s.separator.width = 6.0;
    s.separator.color_idle = egui::Color32::TRANSPARENT;
    s.separator.color_hovered = theme.primary.gamma_multiply(0.6);
    s.separator.color_dragged = theme.primary;
    s.overlay.selection_color = theme.primary.gamma_multiply(0.35);
    s
}

/// The layout picker above the panels.
fn layout_row(ui: &mut egui::Ui, theme: &MonetTheme, dock: &mut DockState<Panel>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(egui::RichText::new(t("Layout")).size(12.5).color(theme.on_surface_variant));
        for preset in Preset::ALL {
            if m3_chip(ui, theme, t(preset.label()), false).clicked() {
                *dock = preset.layout();
            }
        }
        ui.label(egui::RichText::new(t("Drag a tab to move its panel.")).size(11.5).color(theme.outline));
    });
}

/// Draws the panels; returns a seek and a clip to open instead, as the classic editor does.
pub fn show(ui: &mut egui::Ui, theme: &MonetTheme, state: &mut PlayerState) -> (Option<Duration>, Option<PathBuf>) {
    let mut guard = LAYOUT.lock().unwrap_or_else(|e| e.into_inner());
    let (dock, last) = guard.get_or_insert_with(load);
    layout_row(ui, theme, dock);
    ui.add_space(6.0);
    let mut viewer = Viewer { theme, state, seek: None, open_other: None };
    DockArea::new(dock)
        .id(egui::Id::new("editor_dock"))
        .style(style(ui, theme))
        .show_close_buttons(false)
        .show_add_buttons(false)
        .tab_context_menus(false)
        .show_inside(ui, &mut viewer);
    if complete(dock) {
        save(dock, last);
    }
    (viewer.seek, viewer.open_other)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_has_each_panel_once_and_survives_saving() {
        for preset in Preset::ALL {
            let dock = preset.layout();
            assert!(complete(&dock), "{:?}", preset);
            let saved = Saved::from_tree(dock.main_surface(), NodeIndex::root());
            let text = serde_json::to_string(&saved).unwrap();
            let back = serde_json::from_str::<Saved>(&text).unwrap().to_dock();
            assert!(complete(&back));
            assert_eq!(Saved::from_tree(back.main_surface(), NodeIndex::root()), saved);
        }
        assert!(!complete(&DockState::new(vec![Panel::Preview, Panel::Preview, Panel::Export])));
    }
}
