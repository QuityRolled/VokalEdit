//! SVG glyphs centered independently of the parameter toolbar's button bounds.

use crate::ui::{icons::Icon, state::CurveTool};
use eframe::egui::*;

pub(super) fn tool(ui: &Ui, button: Rect, color: Color32, tool: CurveTool) {
    let icon = match tool {
        CurveTool::Point => Icon::CurvePoint,
        CurveTool::Pencil => Icon::CurvePencil,
        CurveTool::Line => Icon::CurveLine,
    };
    icon.paint(
        ui,
        Rect::from_center_size(button.center(), Vec2::splat(22.0)),
        color,
    );
}

pub(super) fn interpolation(ui: &Ui, button: Rect, color: Color32, mode: &str) {
    let icon = match mode {
        "linear" => Icon::InterpolationLinear,
        "cosine" => Icon::InterpolationCosine,
        _ => Icon::InterpolationCubic,
    };
    icon.paint(
        ui,
        Rect::from_center_size(button.center(), Vec2::splat(20.0)),
        color,
    );
}
