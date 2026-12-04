use super::{Target, finish};
use crate::{app::App, model::EntityId};
use eframe::egui::*;

pub fn field(app: &mut App, ui: &mut Ui, rect: Rect, id: EntityId) -> bool {
    super::field::show(
        app,
        ui,
        rect,
        Target::Track(id),
        FontId::proportional(12.0),
        crate::ui::theme::TEXT(),
    )
}

pub(super) fn end_frame(app: &mut App, ctx: &Context) {
    let Some(rename) = app.rename.as_mut() else {
        return;
    };
    let Target::Track(id) = rename.target else {
        return;
    };
    let Some(index) = app.editor.project.tracks.iter().position(|t| t.id == id) else {
        app.rename = None;
        return;
    };
    let frame = ctx.cumulative_frame_nr();
    if rename.shown_frame == Some(frame) {
        return;
    }
    if rename.focus && rename.shown_frame.is_none() {
        app.view.arrangement_collapsed = false;
        ctx.data_mut(|d| d.insert_temp(Id::new("track-scroll"), index as f32 * 56.0));
        rename.shown_frame = Some(frame);
        ctx.request_repaint();
    } else if let Some(rename) = app.rename.take() {
        finish(app, rename);
    }
}
