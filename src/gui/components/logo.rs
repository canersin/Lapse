use eframe::egui::{self, Color32, Painter, Pos2, Rect, Rounding, Stroke, Vec2};

/// Paints the Lapse logo vectorially into `rect` (square).
///
/// Scaled from the SVG geometry: rounded tile, two vertical bars,
/// filled left triangle, and hollow right triangle.
pub fn draw_lapse_logo(painter: &Painter, rect: Rect, tile: Color32, mark: Color32) {
    draw_lapse_logo_flipped(painter, rect, tile, mark, 1.0);
}

/// Paints the logo scaled horizontally around its centre by `flip` in `[-1, 1]`.
pub fn draw_lapse_logo_flipped(painter: &Painter, rect: Rect, tile: Color32, mark: Color32, flip: f32) {
    let size = rect.width().min(rect.height());
    let x0 = rect.min.x + (rect.width() - size) * 0.5;
    let y0 = rect.min.y + (rect.height() - size) * 0.5;
    let cx = x0 + size * 0.5;
    let cy = y0 + size * 0.5;
    let k = size / 512.0;
    let flip = flip.clamp(-1.0, 1.0);
    let scale = flip.abs();
    if scale < 1e-3 {
        return;
    }

    let fx = |x: f32| cx + (x - cx) * flip;
    let fp = |x: f32, y: f32| Pos2::new(fx(x), y);
    let frect = |x_min: f32, y_min: f32, w: f32, h: f32| {
        let a = fx(x_min);
        let b = fx(x_min + w);
        Rect::from_min_max(Pos2::new(a.min(b), y_min), Pos2::new(a.max(b), y_min + h))
    };

    // Tile: rounded rect with corner radius 112/512 of size.
    let tile_w = size * scale;
    let corner_radius = (size * (112.0 / 512.0)).min(tile_w * 0.5);
    painter.rect_filled(
        Rect::from_center_size(Pos2::new(cx, cy), Vec2::new(tile_w, size)),
        Rounding::same(corner_radius),
        tile,
    );

    // Two vertical bars.
    let bar_w = 30.25 * k;
    let bar_h = 286.0 * k;
    let bar_rx = (15.125 * k).min(bar_w * scale * 0.5);
    painter.rect_filled(
        frect(x0 + 107.5 * k, y0 + 113.0 * k, bar_w, bar_h),
        Rounding::same(bar_rx),
        mark,
    );
    painter.rect_filled(
        frect(x0 + 374.25 * k, y0 + 113.0 * k, bar_w, bar_h),
        Rounding::same(bar_rx),
        mark,
    );

    // Left triangle: filled mark.
    painter.add(egui::Shape::convex_polygon(
        vec![
            fp(x0 + 159.75 * k, y0 + 129.5 * k),
            fp(x0 + 159.75 * k, y0 + 382.5 * k),
            fp(x0 + 256.0 * k, y0 + 256.0 * k),
        ],
        mark,
        Stroke::NONE,
    ));

    // Right triangle: outer filled with mark, inner filled with tile.
    painter.add(egui::Shape::convex_polygon(
        vec![
            fp(x0 + 352.25 * k, y0 + 129.5 * k),
            fp(x0 + 352.25 * k, y0 + 382.5 * k),
            fp(x0 + 256.0 * k, y0 + 256.0 * k),
        ],
        mark,
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![
            fp(x0 + 330.25 * k, y0 + 194.675 * k),
            fp(x0 + 330.25 * k, y0 + 317.325 * k),
            fp(x0 + 283.775 * k, y0 + 256.0 * k),
        ],
        tile,
        Stroke::NONE,
    ));
}
