use super::Editor;
use crate::model::EntityId;

impl Editor {
    pub fn switch_track_type(&mut self, track_id: EntityId) -> Result<(), String> {
        self.finish();
        let index = self
            .project
            .tracks
            .iter()
            .position(|track| track.id == track_id)
            .ok_or("Track no longer exists")?;
        let mut track = self.project.tracks[index].clone();
        let label = if track.is_instrument() {
            "Switch to Voice Track"
        } else {
            "Switch to Instrument Track"
        };
        track.switch_note_track_type()?;
        self.begin(label);
        self.project.tracks[index] = track;
        self.finish();
        Ok(())
    }
}
