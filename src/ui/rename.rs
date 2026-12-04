use crate::{app::App, model::EntityId};
use eframe::egui::*;
mod field;
mod group;
mod track;
pub use group::{field as group_field, start as start_group};
pub use track::field as track_field;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    Track(EntityId),
    Group(EntityId),
}
pub struct Rename {
    target: Target,
    text: String,
    focus: bool,
    shown_frame: Option<u64>,
    surface: Option<Id>,
}
impl Rename {
    pub fn track(id: EntityId, text: &str) -> Self {
        Self {
            target: Target::Track(id),
            text: text.into(),
            focus: true,
            shown_frame: None,
            surface: None,
        }
    }
}
pub fn show(app: &mut App, ctx: &Context) {
    match app.rename.as_ref().map(|rename| rename.target) {
        Some(Target::Track(_)) => track::end_frame(app, ctx),
        Some(Target::Group(_)) => group::end_frame(app, ctx),
        None => {}
    }
}

fn finish(app: &mut App, rename: Rename) {
    let text = rename.text.trim();
    if text.is_empty() {
        return;
    }
    match rename.target {
        Target::Track(id) => {
            if app
                .editor
                .project
                .tracks
                .iter()
                .any(|track| track.id == id && track.name != text)
            {
                app.editor.rename_track(id, text.into());
            }
        }
        Target::Group(id) => {
            if app
                .editor
                .reference_by_id(id)
                .and_then(|(_, reference)| app.editor.project.group(&reference.group_id))
                .is_some_and(|group| group.name != text)
            {
                app.editor.rename_group(id, text.into());
            }
        }
    }
}
