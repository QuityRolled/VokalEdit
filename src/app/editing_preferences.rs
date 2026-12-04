use super::App;
use crate::model::EntityId;

impl App {
    pub(crate) fn create_editor_note(
        &mut self,
        at: i64,
        duration: i64,
        pitch: i32,
    ) -> Option<EntityId> {
        let id = self.editor.add_note(at, duration, pitch)?;
        if !self.editor.current_track().is_instrument() {
            let defaults = &self.preferences.editor;
            let note = self
                .editor
                .group_mut()?
                .notes
                .iter_mut()
                .find(|note| note.id == id)?;
            note.lyrics.clone_from(&defaults.default_lyrics);
            note.musical_type = if defaults.default_rap {
                "rap"
            } else {
                "singing"
            }
            .into();
        }
        Some(id)
    }
}
