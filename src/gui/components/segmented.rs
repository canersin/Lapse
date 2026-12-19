use eframe::egui::{self, Color32, FontId, Rect, Response, Sense, Stroke, Vec2};

use crate::gui::components::motion::{lerp_color, slide_rect, MEDIUM};
use crate::gui::theme::{M3Shapes, MonetTheme};

/// A row of mutually exclusive options with a highlight that slides to the selection.
/// Returns the response of the clicked segment, if any.
pub fn segmented<T: PartialEq + Clone>(
    ui: &mut egui::Ui,
    theme: &MonetTheme,
    id: &str,
    value: &mut T,
    options: &[(T, &str)],
    segment_width: f32,
) -> Option<Response> {
    let height = 34.0;
    let row_h = height - 8.0;
    let n = options.len().max(1);
    // Each segment fits its longest label. When the row is wider than the room it goes
    // on in a second (third...) row instead: a row that sticks out would widen the whole
    // panel and cut off everything else at its edge.
    let font = FontId::proportional(12.5);
    let widest = options
        .iter()
        .map(|(_, l)| ui.fonts(|f| f.layout_no_wrap(l.to_string(), font.clone(), Color32::WHITE).size().x))
        .fold(0.0_f32, f32::max);
    let want = segment_width.max(widest + 18.0);
    let room = (ui.available_width() - 8.0).max(want);
    let cols = ((room / want).floor() as usize).clamp(1, n);
    let rows = n.div_ceil(cols);
    let segment_width = if rows > 1 { room / cols as f32 } else { want };
    let size = Vec2::new(segment_width * cols as f32 + 8.0, row_h * rows as f32 + 8.0);
    let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(outer.expand(2.0));
    let rounding = if rows > 1 { M3Shapes::LARGE } else { M3Shapes::FULL };
    painter.rect_filled(outer, rounding, theme.surface_container_highest);
    painter.rect_stroke(outer, rounding, Stroke::new(1.0_f32, theme.outline_variant));

    let selected = options.iter().position(|(v, _)| v == value);
    let seg_rect = |i: usize| {
        Rect::from_min_size(
            outer.min + Vec2::new(4.0 + (i % cols) as f32 * segment_width, 4.0 + (i / cols) as f32 * row_h),
            Vec2::new(segment_width, row_h),
        )
    };

    if let Some(i) = selected {
        let pill = crate::gui::components::motion::slide_rect_in(ui.ctx(), egui::Id::new(id).with("pill"), seg_rect(i), outer.shrink(2.0));
        painter.rect_filled(pill, M3Shapes::FULL, theme.primary);
    }

    let mut clicked = None;
    for (i, (v, label)) in options.iter().enumerate() {
        let r = seg_rect(i);
        let resp = ui.interact(r, egui::Id::new(id).with(i), Sense::click());
        let sel_t = ui.ctx().animate_bool_with_time(resp.id.with("sel"), selected == Some(i), MEDIUM);
        let hover_t = ui.ctx().animate_bool_with_time(resp.id.with("hov"), resp.hovered(), 0.1);
        if hover_t > 0.0 && selected != Some(i) {
            painter.rect_filled(r, M3Shapes::FULL, theme.on_surface.gamma_multiply(0.06 * hover_t));
        }
        let color = lerp_color(theme.on_surface_variant, theme.on_primary, sel_t);
        // Only a panel narrower than one label cuts it, with "…".
        let mut job = egui::text::LayoutJob::simple_singleline(label.to_string(), font.clone(), color);
        job.wrap = egui::text::TextWrapping { max_width: (r.width() - 10.0).max(8.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        let galley = ui.fonts(|f| f.layout_job(job));
        let resp = if galley.elided { resp.on_hover_text(*label) } else { resp };
        painter.galley(r.center() - galley.size() / 2.0, galley, color);
        if resp.clicked() {
            *value = v.clone();
            clicked = Some(resp);
        }
    }
    clicked
}
