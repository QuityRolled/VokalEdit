use eframe::egui::*;
use std::sync::Arc;

/// Reserve `min(note_width / 4, 8)` at the left, cap the text box at 128 px,
/// and fit complete glyphs on a single line with ellipsis disabled.
pub(super) fn bounds(note: Rect) -> Rect {
    let inset = (note.width().floor() * 0.25).floor().min(8.0);
    Rect::from_min_size(
        note.min + vec2(inset, 0.0),
        vec2((note.width() - inset).clamp(0.0, 128.0), note.height()),
    )
}

pub(super) fn fit(
    painter: &Painter,
    bounds: Rect,
    text: &str,
    font: FontId,
    color: Color32,
) -> Option<Arc<Galley>> {
    // The reference lays text out in integer bounds. Use the same whole-point
    // budget for wrapping and checking the rounded output: fractional budgets
    // otherwise reject an entire row whenever its last glyph rounds up.
    let width = bounds.width().floor();
    if width <= 2.0 || bounds.height() <= 2.0 || text.is_empty() {
        return None;
    }
    let mut job = text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = text::TextWrapping {
        max_width: width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: None,
    };
    let galley = painter.layout_job(job);
    // epaint can retain an oversized first glyph. Suppress it instead of
    // drawing a fragment of that glyph through the note's clip rectangle.
    (galley.size().x <= width && !galley.is_empty()).then_some(galley)
}

pub(super) fn paint(
    painter: &Painter,
    note: Rect,
    text: &str,
    font: FontId,
    color: Color32,
) -> f32 {
    let bounds = bounds(note);
    let Some(galley) = fit(painter, bounds, text, font, color) else {
        return bounds.left();
    };
    let right = bounds.left() + galley.size().x;
    painter
        .with_clip_rect(note.intersect(painter.clip_rect()))
        .galley(
            pos2(bounds.left(), bounds.center().y - galley.size().y * 0.5),
            galley,
            color,
        );
    right
}

/// Flat 607eb0 clips the eight-point triangle against the rounded
/// two-point inset. Keep the diagonal fixed even on short notes.
pub(super) fn manual_pitch_marker(painter: &Painter, note: Rect) {
    let inner = note.shrink(2.0);
    if !inner.is_positive() {
        return;
    }
    let radius = 2.0_f32.min(inner.width() * 0.5).min(inner.height() * 0.5);
    let mut contour = Vec::with_capacity(20);
    let centers = inner.shrink(radius);
    for (index, center) in [
        centers.right_top(),
        centers.right_bottom(),
        centers.left_bottom(),
        centers.left_top(),
    ]
    .into_iter()
    .enumerate()
    {
        for step in 0..=4 {
            let angle = (index as f32 - 1.0 + step as f32 * 0.25) * std::f32::consts::FRAC_PI_2;
            contour.push(center + Vec2::angled(angle) * radius);
        }
    }
    let distance = |point: Pos2| inner.right() - point.x + point.y - inner.top() - 8.0;
    let mut polygon = Vec::with_capacity(10);
    let mut previous = contour[contour.len() - 1];
    for point in contour {
        let a = distance(previous);
        let b = distance(point);
        if (a < 0.0) != (b < 0.0) {
            polygon.push(previous + (point - previous) * (a / (a - b)));
        }
        if b < 0.0 {
            polygon.push(point);
        }
        previous = point;
    }
    painter.add(Shape::convex_polygon(
        polygon,
        Color32::from_black_alpha(153),
        Stroke::NONE,
    ));
}
