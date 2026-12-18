//! Pages made of panels the user arranges (new interface, beta), like OBS docks:
//! drag a tab to move its panel, close panels and bring them back from the "Panels"
//! menu, or start over from a ready-made layout. Sizes aren't set by hand: they follow
//! the window and the panels' content. Each page's layout is saved in the config folder.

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
    /// Panels that take whatever room is left (a video, a clip grid). The others are
    /// sized to their content, so nobody has to drag every gap into place.
    fn flexible(&self, _panel: P) -> bool {
        false
    }
    /// Panels that fit themselves to the room instead of scrolling (a video).
    fn scrolls(&self, _panel: P) -> bool {
        true
    }
    /// For a panel that scrolls part of itself (and so doesn't use the panel's own
    /// scrolling): the height its whole content would like, read after it was drawn.
    fn wanted_height(&self, _ctx: &egui::Context, _panel: P) -> Option<f32> {
        None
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
    /// Content height of each content-sized panel drawn this frame.
    heights: Vec<(P, f32)>,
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
        [false, self.page.scrolls(*tab)]
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut P) {
        let scrolls = self.page.scrolls(*tab);
        let resp = egui::Frame::none().inner_margin(Margin::same(PANEL_MARGIN)).show(ui, |ui| {
            if scrolls {
                ui.set_width(ui.available_width());
            } else {
                ui.set_min_size(ui.available_size());
            }
            self.page.ui(ui, *tab)
        });
        if !self.page.flexible(*tab) {
            let h = match self.page.wanted_height(ui.ctx(), *tab) {
                Some(h) => h + 2.0 * PANEL_MARGIN,
                None => resp.response.rect.height(),
            };
            self.heights.push((*tab, h));
        }
    }
}

const PANEL_MARGIN: f32 = 12.0;
const TAB_BAR: f32 = 32.0;
const GAP: f32 = 8.0;

/// The height a part of the layout wants: None when it holds a flexible panel (or one
/// not drawn yet), which then gets the room that is left.
fn wanted<P: PanelKind>(tree: &Tree<P>, at: NodeIndex, heights: &[(P, f32)]) -> Option<f32> {
    if at.0 >= tree.len() {
        return None;
    }
    match &tree[at] {
        Node::Leaf { tabs, active, .. } => {
            let tab = tabs.get(active.0)?;
            let h = heights.iter().find(|(p, _)| p == tab)?.1;
            Some(TAB_BAR + h + 2.0)
        }
        Node::Vertical { .. } => Some(wanted(tree, at.left(), heights)? + GAP + wanted(tree, at.right(), heights)?),
        Node::Horizontal { .. } => Some(wanted(tree, at.left(), heights)?.max(wanted(tree, at.right(), heights)?)),
        Node::Empty => None,
    }
}

/// Whether a part of the layout holds a flexible panel (a video), which takes the room
/// the others leave.
fn holds_flexible<P: PanelKind>(tree: &Tree<P>, at: NodeIndex, flexible: &[P]) -> bool {
    if at.0 >= tree.len() {
        return false;
    }
    match &tree[at] {
        Node::Leaf { tabs, .. } => tabs.iter().any(|t| flexible.contains(t)),
        Node::Vertical { .. } | Node::Horizontal { .. } => {
            holds_flexible(tree, at.left(), flexible) || holds_flexible(tree, at.right(), flexible)
        }
        Node::Empty => false,
    }
}

/// Width of a column of content panels beside a flexible one, from the window's room.
fn side_width(total: f32) -> f32 {
    (total * 0.3).clamp(300.0, 440.0).min(total * 0.5)
}

/// Sets every left/right gap from the window: a column of content panels beside a
/// flexible one gets a fixed share, two alike split evenly. Returns true when something moved.
fn fit_widths<P: PanelKind>(tree: &mut Tree<P>, flexible: &[P]) -> bool {
    let mut moved = false;
    for i in 0..tree.len() {
        let at = NodeIndex(i);
        let Node::Horizontal { rect, fraction } = &tree[at] else { continue };
        let (total, old) = (rect.width(), *fraction);
        if !total.is_finite() || total < 40.0 {
            continue;
        }
        let goal = match (holds_flexible(tree, at.left(), flexible), holds_flexible(tree, at.right(), flexible)) {
            (false, true) => side_width(total) / total,
            (true, false) => 1.0 - side_width(total) / total,
            _ => 0.5,
        };
        if (goal - old).abs() > 0.001 {
            if let Node::Horizontal { fraction, .. } = &mut tree[at] {
                *fraction = goal;
            }
            moved = true;
        }
    }
    moved
}

/// Moves every top/bottom gap so content-sized parts get just their content's height
/// and flexible ones the rest, `step` of the way there (1 = at once, less glides over a
/// few frames). Returns true when something moved.
fn fit_heights<P: PanelKind>(tree: &mut Tree<P>, heights: &[(P, f32)], step: f32) -> bool {
    let mut moved = false;
    for i in 0..tree.len() {
        let at = NodeIndex(i);
        let Node::Vertical { rect, fraction } = &tree[at] else { continue };
        let (total, old) = (rect.height(), *fraction);
        if total < 40.0 {
            continue;
        }
        let first = wanted(tree, at.left(), heights);
        let second = wanted(tree, at.right(), heights);
        let goal = match (first, second) {
            (Some(a), None) => (a + GAP / 2.0) / total,
            (None, Some(b)) => 1.0 - (b + GAP / 2.0) / total,
            // Both fit: the top one gets just its content and the bottom one the rest,
            // so the panels stay packed at the top.
            (Some(a), Some(b)) if a + b + GAP <= total => (a + GAP / 2.0) / total,
            // Too little room: the top one still gets what it needs, as long as the bottom
            // one keeps some of its own (it scrolls), so opening a section up there never
            // squeezes the section away from under the pointer.
            (Some(a), Some(b)) => (a + GAP / 2.0).min(total - b.min(total * 0.3)) / total,
            (None, None) => 0.5,
        }
        .clamp(0.08, 0.92);
        if (goal - old).abs() > 0.002 {
            let next = if (goal - old).abs() < 0.004 { goal } else { old + (goal - old) * step };
            if let Node::Vertical { fraction, .. } = &mut tree[at] {
                *fraction = next;
            }
            moved = true;
        }
    }
    moved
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
    s.separator.color_idle = egui::Color32::TRANSPARENT;
    // The gaps can't be dragged (sizes are automatic), so they don't light up either.
    s.separator.extra_interact_width = 0.0;
    s.separator.color_hovered = egui::Color32::TRANSPARENT;
    s.separator.color_dragged = egui::Color32::TRANSPARENT;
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
        let flexible: Vec<P> = P::ALL.iter().copied().filter(|p| page.flexible(*p)).collect();
        let mut viewer = Viewer { page, heights: Vec::new() };
        // Scrollbars float over the panel's edge instead of taking room, so a panel that
        // starts or stops scrolling doesn't shift everything in it sideways.
        ui.style_mut().spacing.scroll = egui::style::ScrollStyle::floating();
        DockArea::new(&mut held.dock)
            .id(id.with("dock"))
            .style(style(ui, theme))
            .show_close_buttons(true)
            .show_add_buttons(false)
            .tab_context_menus(false)
            .show_inside(ui, &mut viewer);
        // egui_dock always lets the gaps be dragged; undo any drag at once and hide the
        // resize cursor, so they read as plain gaps.
        ui.ctx().output_mut(|o| {
            if matches!(
                o.cursor_icon,
                egui::CursorIcon::ResizeHorizontal | egui::CursorIcon::ResizeVertical | egui::CursorIcon::ResizeColumn | egui::CursorIcon::ResizeRow
            ) {
                o.cursor_icon = egui::CursorIcon::Default;
            }
        });
        if fit_widths(held.dock.main_surface_mut(), &flexible) {
            ui.ctx().request_repaint();
        }
        // Panels follow their content at once: a section that opens makes its panel
        // grow downwards on the same frame, so nothing above it moves and the panel never
        // has to scroll or jump. (Holding the sizes while the pointer was over a panel
        // and gliding later made the content jump twice.) Only a held button waits.
        let pressed = ui.input(|i| i.pointer.any_down());
        if !pressed && fit_heights(held.dock.main_surface_mut(), &viewer.heights, 1.0) {
            ui.ctx().request_repaint();
        }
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

    #[test]
    fn content_panels_get_their_height_and_flexible_ones_the_rest() {
        let mut dock = DockState::new(vec![T::A]);
        let tree = dock.main_surface_mut();
        let [_, low] = tree.split_below(NodeIndex::root(), 0.5, vec![T::B]);
        tree.split_below(low, 0.5, vec![T::C]);
        // Rectangles are filled in when drawn; give the two splits one.
        let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 1000.0));
        if let Node::Vertical { rect: r, .. } = &mut tree[NodeIndex::root()] {
            *r = rect;
        }
        if let Node::Vertical { rect: r, .. } = &mut tree[low] {
            *r = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 500.0));
        }
        // A is flexible (no height), B and C want 100 and 300 of content.
        assert!(fit_heights(tree, &[(T::B, 100.0), (T::C, 300.0)], 1.0));
        let want_low = TAB_BAR + 102.0 + GAP + TAB_BAR + 302.0;
        let Node::Vertical { fraction, .. } = tree[NodeIndex::root()] else { panic!() };
        assert!((fraction - (1.0 - (want_low + GAP / 2.0) / 1000.0)).abs() < 0.001, "{}", fraction);
        // Both fit in the lower half's 500: B gets just its height.
        let Node::Vertical { fraction, .. } = tree[low] else { panic!() };
        assert!((fraction - (TAB_BAR + 102.0 + GAP / 2.0) / 500.0).abs() < 0.001, "{}", fraction);
        // Settled: nothing moves on the next frame.
        assert!(!fit_heights(tree, &[(T::B, 100.0), (T::C, 300.0)], 1.0));
    }
}
