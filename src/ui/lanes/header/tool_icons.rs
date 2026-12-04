//! Toolbar glyphs for the parameter lane, placed inside a 32×24 button the way SV2 2.3.1 draws them.

use crate::ui::{icons::Icon, state::CurveTool};
use eframe::egui::{epaint::QuadraticBezierShape, *};

const STROKE: f32 = 1.2;

fn at(button: Rect, x: f32, y: f32) -> Pos2 {
    button.min + vec2(x, y)
}

fn bezier(ui: &Ui, points: [Pos2; 3], color: Color32) {
    ui.painter().add(QuadraticBezierShape::from_points_stroke(
        points,
        false,
        Color32::TRANSPARENT,
        Stroke::new(STROKE, color),
    ));
}

pub(super) fn tool(ui: &Ui, button: Rect, color: Color32, tool: CurveTool) {
    match tool {
        // Arc fitted to a 9px-high box from y 8.5, 5px dot on its apex; centred at x 20.
        CurveTool::Point => {
            ui.painter().circle_filled(at(button, 20.0, 8.5), 2.5, color);
            bezier(ui, [at(button, 12.5, 17.5), at(button, 13.5, 11.0), at(button, 17.2, 10.0)], color);
            bezier(ui, [at(button, 22.8, 10.0), at(button, 26.5, 11.0), at(button, 27.5, 17.5)], color);
        }
        // Pencil fitted to 13×13 at (9.5, 5).
        CurveTool::Pencil => Icon::CurvePencil.paint(
            ui,
            Rect::from_min_size(at(button, 9.5, 5.0), Vec2::splat(13.0)),
            color,
        ),
        // Segment between 5px dots at (9, 13.5) and (18, 4.5).
        CurveTool::Line => {
            let (low, high) = (at(button, 11.5, 16.0), at(button, 20.5, 7.0));
            ui.painter().line_segment([low, high], Stroke::new(STROKE, color));
            ui.painter().circle_filled(low, 2.5, color);
            ui.painter().circle_filled(high, 2.5, color);
        }
    }
}

pub(super) fn interpolation(ui: &Ui, button: Rect, color: Color32, mode: &str) {
    let (origin, size) = match mode {
        "linear" => (vec2(10.0, 7.0), vec2(12.0, 10.0)),
        "cosine" => (vec2(11.0, 6.0), vec2(10.0, 12.0)),
        _ => (vec2(9.0, 7.0), vec2(14.0, 10.0)),
    };
    let r = Rect::from_min_size(button.min + origin, size);
    let points = (0..=24)
        .map(|i| {
            let x = i as f32 / 24.0;
            let y = match mode {
                "linear" => 1.0 - (2.0 * x - 1.0).abs(),
                "cosine" => (1.0 - (x * std::f32::consts::PI).cos()) * 0.5,
                _ => (x * std::f32::consts::PI).sin(),
            };
            pos2(r.left() + r.width() * x, r.bottom() - r.height() * y)
        })
        .collect();
    ui.painter().add(Shape::line(points, Stroke::new(STROKE, color)));
}
