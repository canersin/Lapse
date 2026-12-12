//! Pages made of panels the user arranges (new interface, beta), like OBS docks:
//! drag a tab to move its panel, drag the gaps to resize, close panels and bring them
//! back from the "Panels" menu, or start over from a ready-made layout. Each page's
//! layout is saved in the config folder.

use std::path::PathBuf;

use eframe::egui::{self, Margin, Rounding, Stroke};
use egui_dock::{DockArea, DockState, Node, NodeIndex, Style, TabIndex, TabViewer, Tree};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::gui::components::chip::m3_chip;
use crate::gui::components::dropdown::m3_dropdown_sized;
use crate::gui::i18n::t;
use crate::gui::theme::{M3Shapes, MonetTheme};

/// The panels of one page.
pub trait PanelKind: Copy + Eq + std::fmt::Debug + Send + Sync + Serialize + DeserializeOwned + 'static {
    const ALL: &'static [Self];
    fn title(self) -> &'static str;
}

/// A ready-made layout: its button text and how to build it.
pub type Preset<P> = (&'static str, fn() -> DockState<P>);

/// What a page draws inside its panels.
pub trait PanelPage<P: PanelKind> {
    fn ui(&mut self, ui: &mut egui::Ui, panel: P);
    /// Panels that size themselves to the space (a video) instead of scrolling.
    fn fills(&self, _panel: P) -> bool {
        false
    }
}

/// The layout as saved: egui_dock's own state holds screen rectangles, some of them
/// infinite, which JSON can't store, so only the shape is kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(bound = "P: Serialize + DeserializeOwned")]
enum Saved<P> {
    Tabs { tabs: Vec<P>, active: usize },
    /// `fraction` is the share of the first (top or left) part.
    Split { side_by_side: bool, fraction: f32, first: Box<Saved<P>>, second: Box<Saved<P>> },
}

impl<P: PanelKind> Saved<P> {
    fn from_dock(dock: &DockState<P>) -> Saved<P> {
        let tree = dock.main_surface();
        if tree.is_empty() {
            return Saved::Tabs { tabs: Vec::new(), active: 0 };
        }
        Saved::from_tree(tree, NodeIndex::root())
    }

    fn from_tree(tree: &Tree<P>, at: NodeIndex) -> Saved<P> {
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

    fn first_tabs(&self) -> Vec<P> {
        match self {
            Saved::Tabs { tabs, .. } => tabs.clone(),
            Saved::Split { first, .. } => first.first_tabs(),
        }
    }

    fn tabs(&self, out: &mut Vec<P>) {
        match self {
            Saved::Tabs { tabs, .. } => out.extend(tabs.iter().copied()),
            Saved::Split { first, second, .. } => {
                first.tabs(out);
                second.tabs(out);
            }
        }
    }

    /// Node `at` already holds `self.first_tabs()`; splits it until it matches.
    fn build(&self, tree: &mut Tree<P>, at: NodeIndex) {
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

    /// None when a panel shows up twice or a part is empty (a hand-edited file).
    fn to_dock(&self) -> Option<DockState<P>> {
        let mut tabs = Vec::new();
        self.tabs(&mut tabs);
        if tabs.is_empty() || tabs.iter().enumerate().any(|(i, p)| tabs[..i].contains(p)) || !self.no_empty_part() {
            return None;
        }
        let mut dock = DockState::new(self.first_tabs());
        self.build(dock.main_surface_mut(), NodeIndex::root());
        Some(dock)
    }

    fn no_empty_part(&self) -> bool {
        match self {
            Saved::Tabs { tabs, .. } => !tabs.is_empty(),
            Saved::Split { first, second, .. } => first.no_empty_part() && second.no_empty_part(),
        }
    }
}

/// The layout in use and the text last written to disk, kept in egui's memory.
#[derive(Clone)]
struct Held<P: PanelKind> {
    dock: DockState<P>,
    saved: String,
}

fn layout_path(name: &str) -> Option<PathBuf> {
    crate::config::Config::get_config_dir().ok().map(|d| d.join(format!("layout_{}.json", name)))
}

fn load<P: PanelKind>(name: &str, presets: &[Preset<P>]) -> Held<P> {
    let text = layout_path(name).and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    match serde_json::from_str::<Saved<P>>(&text).ok().and_then(|s| s.to_dock()) {
        Some(dock) => Held { dock, saved: text },
        None => Held { dock: (presets[0].1)(), saved: String::new() },
    }
}

/// Writes the layout when it changed (after a drag, a resize or a closed panel).
fn save<P: PanelKind>(name: &str, held: &mut Held<P>) {
    let Ok(text) = serde_json::to_string(&Saved::from_dock(&held.dock)) else { return };
    if text != held.saved {
        if let Some(path) = layout_path(name) {
            let _ = std::fs::create_dir_all(path.parent().unwrap_or(&path));
            let _ = std::fs::write(&path, &text);
        }
        held.saved = text;
    }
}

struct Viewer<'a, P: PanelKind, V: PanelPage<P>> {
    page: &'a mut V,
    _p: std::marker::PhantomData<P>,
}

impl<P: PanelKind, V: PanelPage<P>> TabViewer for Viewer<'_, P, V> {
    type Tab = P;

    fn title(&mut self, tab: &mut P) -> egui::WidgetText {
        t(tab.title()).into()
    }

    fn id(&mut self, tab: &mut P) -> egui::Id {
        egui::Id::new(("panel", tab.title()))
    }

    fn closeable(&mut self, _tab: &mut P) -> bool {
        true
    }

    fn allowed_in_windows(&self, _tab: &mut P) -> bool {
        false
    }

    fn scroll_bars(&self, tab: &P) -> [bool; 2] {
        [false, !self.page.fills(*tab)]
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut P) {
        let fills = self.page.fills(*tab);
        egui::Frame::none().inner_margin(Margin::same(12.0)).show(ui, |ui| {
            if fills {
                ui.set_min_size(ui.available_size());
            } else {
                ui.set_width(ui.available_width());
            }
            self.page.ui(ui, *tab)
        });
    }
}

fn style(ui: &egui::Ui, theme: &MonetTheme) -> Style {
    let mut s = Style::from_egui(ui.style());
    s.dock_area_padding = None;
    s.main_surface_border_stroke = Stroke::NONE;
    s.tab_bar.bg_fill = theme.surface_container;
    s.tab_bar.height = 32.0;
    s.tab_bar.rounding = Rounding { nw: M3Shapes::MEDIUM.nw, ne: M3Shapes::MEDIUM.ne, sw: 0.0, se: 0.0 };
    s.tab_bar.hline_color = theme.outline_variant;
    for (i, look) in [&mut s.tab.active, &mut s.tab.focused, &mut s.tab.hovered, &mut s.tab.inactive, &mut s.tab.inactive_with_kb_focus]
        .into_iter()
        .enumerate()
    {
        let on = i < 2;
        look.bg_fill = if on { theme.surface_container_low } else { theme.surface_container };
        look.text_color = if on { theme.on_surface } else { theme.on_surface_variant };
        look.outline_color = if on { theme.outline_variant } else { egui::Color32::TRANSPARENT };
        look.rounding = Rounding { nw: 8.0, ne: 8.0, sw: 0.0, se: 0.0 };
    }
    s.tab.hovered.bg_fill = theme.surface_container_high;
    s.tab.tab_body.bg_fill = theme.surface_container_low;
    s.tab.tab_body.stroke = Stroke::new(1.0_f32, theme.outline_variant);
    s.tab.tab_body.rounding = Rounding { nw: 0.0, ne: 0.0, sw: M3Shapes::MEDIUM.sw, se: M3Shapes::MEDIUM.se };
    s.buttons.close_tab_color = theme.on_surface_variant;
    s.buttons.close_tab_active_color = theme.on_surface;
    s.buttons.close_tab_bg_fill = theme.surface_container_highest;
    s.separator.width = 8.0;
    s.separator.extra_interact_width = 4.0;
    s.separator.color_idle = egui::Color32::TRANSPARENT;
    s.separator.color_hovered = theme.primary.gamma_multiply(0.5);
    s.separator.color_dragged = theme.primary;
    s.overlay.selection_color = theme.primary.gamma_multiply(0.35);
    s
}

/// Ready-made layouts and the panels menu, above the panels.
fn toolbar<P: PanelKind>(ui: &mut egui::Ui, theme: &MonetTheme, name: &str, presets: &[Preset<P>], dock: &mut DockState<P>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(egui::RichText::new(t("Layout")).size(12.5).color(theme.on_surface_variant));
        for (label, build) in presets {
            if m3_chip(ui, theme, t(label), false).clicked() {
                *dock = build();
            }
        }
        ui.add_space(8.0);
        let open = P::ALL.iter().filter(|p| dock.find_tab(p).is_some()).count();
        let text = format!("{} ({}/{})", t("Panels"), open, P::ALL.len());
        m3_dropdown_sized(ui, theme, ("panels_menu", name), text, 200.0, 30.0, |ui| {
            for &panel in P::ALL {
                let mut shown = dock.find_tab(&panel).is_some();
                if ui.checkbox(&mut shown, t(panel.title())).changed() {
                    if shown {
                        if dock.main_surface().is_empty() {
                            *dock = DockState::new(vec![panel]);
                        } else {
                            dock.push_to_first_leaf(panel);
                        }
                    } else if let Some(at) = dock.find_tab(&panel) {
                        dock.remove_tab(at);
                    }
                }
            }
        });
    });
}

/// Draws a page as panels. `name` keeps each page's layout apart; the first preset is
/// the starting layout.
pub fn show<P: PanelKind, V: PanelPage<P>>(ui: &mut egui::Ui, theme: &MonetTheme, name: &str, presets: &[Preset<P>], page: &mut V) {
    let id = egui::Id::new(("workspace", name));
    let mut held = ui.ctx().data_mut(|d| d.get_temp::<Held<P>>(id)).unwrap_or_else(|| load(name, presets));
    toolbar(ui, theme, name, presets, &mut held.dock);
    ui.add_space(6.0);
    if held.dock.main_surface().is_empty() {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(t("All panels are closed. Open them from the Panels menu or pick a layout.")).color(theme.on_surface_variant));
        });
    } else {
        let mut viewer = Viewer { page, _p: std::marker::PhantomData };
        DockArea::new(&mut held.dock)
            .id(id.with("dock"))
            .style(style(ui, theme))
            .show_close_buttons(true)
            .show_add_buttons(false)
            .tab_context_menus(false)
            .show_inside(ui, &mut viewer);
    }
    save(name, &mut held);
    ui.ctx().data_mut(|d| d.insert_temp(id, held));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
    enum T {
        A,
        B,
        C,
    }

    impl PanelKind for T {
        const ALL: &'static [T] = &[T::A, T::B, T::C];
        fn title(self) -> &'static str {
            "t"
        }
    }

    #[test]
    fn layouts_survive_saving_and_bad_files_are_refused() {
        let mut dock = DockState::new(vec![T::A]);
        let tree = dock.main_surface_mut();
        let [_, b] = tree.split_right(NodeIndex::root(), 0.7, vec![T::B, T::C]);
        tree.set_active_tab(b, TabIndex(1));
        let saved = Saved::from_dock(&dock);
        let text = serde_json::to_string(&saved).unwrap();
        let back = serde_json::from_str::<Saved<T>>(&text).unwrap().to_dock().unwrap();
        assert_eq!(Saved::from_dock(&back), saved);

        let twice: Saved<T> = Saved::Tabs { tabs: vec![T::A, T::A], active: 0 };
        assert!(twice.to_dock().is_none());
        let hole: Saved<T> = Saved::Split {
            side_by_side: true,
            fraction: 0.5,
            first: Box::new(Saved::Tabs { tabs: vec![T::A], active: 0 }),
            second: Box::new(Saved::Tabs { tabs: vec![], active: 0 }),
        };
        assert!(hole.to_dock().is_none());
        // One panel closed is a fine layout.
        let one: Saved<T> = Saved::Tabs { tabs: vec![T::B], active: 0 };
        assert!(one.to_dock().is_some());
        assert_eq!(Saved::from_dock(&DockState::<T>::new(vec![])), Saved::Tabs { tabs: vec![], active: 0 });
    }
}
