use super::{Rename, Target, finish};
use crate::{app::App, model::EntityId};
use eframe::egui::*;

pub fn start(app: &mut App, ui: &Ui, id: EntityId, text: &str) {
    if let Some(previous) = app.rename.take() {
        finish(app, previous);
    }
    app.commit_lyric();
    app.rename = Some(Rename {
        target: Target::Group(id),
        text: text.into(),
        focus: true,
        shown_frame: None,
        surface: Some(ui.id()),
    });
    ui.ctx().request_repaint();
}

pub fn field(
    app: &mut App,
    ui: &mut Ui,
    rect: Rect,
    id: EntityId,
    font: FontId,
    color: Color32,
) -> bool {
    super::field::show(app, ui, rect, Target::Group(id), font, color)
}

pub(super) fn end_frame(app: &mut App, ctx: &Context) {
    let Some(rename) = app.rename.as_ref() else {
        return;
    };
    if rename.shown_frame == Some(ctx.cumulative_frame_nr()) {
        return;
    }
    if rename.focus && rename.shown_frame.is_none() {
        ctx.request_repaint();
    } else if let Some(rename) = app.rename.take() {
        finish(app, rename);
    }
}
