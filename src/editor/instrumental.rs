use super::Editor;
use crate::model::*;

impl Editor {
    /// Trim the visible window without moving or replacing the underlying audio.
    pub fn trim_audio_clip(&mut self, id: EntityId, left: bool, seconds: f64) {
        if !seconds.is_finite() {
            return;
        }
        let Some(track) = self.project.tracks.iter_mut().find(|track| track.id == id) else {
            return;
        };
        let Some(clip) = track.instrumental.as_mut().and_then(|track| track.clip.as_mut()) else {
            return;
        };
        let (begin, end) = clip.window();
        let minimum = (1.0 / 48_000.0_f64).min(clip.duration_seconds);
        if left {
            let begin = seconds.clamp(clip.onset_seconds, (end - minimum).max(clip.onset_seconds));
            clip.trim_begin_seconds = (begin > clip.onset_seconds).then_some(begin);
            track.main_ref.blick_absolute_begin = self.project.time.position_at(begin);
        } else {
            let end = seconds.clamp((begin + minimum).min(clip.end_seconds()), clip.end_seconds());
            clip.trim_end_seconds = (end < clip.end_seconds()).then_some(end);
            track.main_ref.blick_absolute_end = if clip.trim_end_seconds.is_some() {
                self.project.time.position_at(end)
            } else {
                -1
            };
        }
    }

    fn push_instrumental_track(&mut self) -> EntityId {
        let mut track = Track::new(self.project.tracks.len());
        track.disp_color = self.project.next_track_color();
        track.name = format!("{} {}",crate::i18n::t("Instrumental"),self.project.tracks.iter().filter(|t|t.is_instrumental()).count()+1);
        track.instrumental = Some(InstrumentalTrack::default());
        track
            .main_ref
            .extra
            .insert("isInstrumental".into(), true.into());
        let id = track.id;
        self.project.tracks.push(track);
        id
    }

    pub fn add_instrumental_track(&mut self) -> EntityId {
        self.begin("Create Instrumental Track");
        let id = self.push_instrumental_track();
        self.finish();
        id
    }

    fn assign_audio_clip(&mut self, id: EntityId, clip: Option<AudioClip>) {
        if clip.as_ref().is_some_and(|c| !c.valid()) {
            return;
        }
        if let Some(track) = self.project.tracks.iter_mut().find(|t| t.id == id)
            && let Some(instrumental) = &mut track.instrumental
        {
            if instrumental.clip.is_none() || clip.is_none() {
                let position=clip.as_ref().map_or(0.0,|c|c.onset_seconds);
                track.main_ref.blick_offset=self.project.time.position_at(position);
                track.main_ref.blick_absolute_begin=track.main_ref.blick_offset;
                track.main_ref.blick_absolute_end= -1;
            }
            instrumental.clip = clip;
        }
    }

    pub fn set_audio_clip(&mut self, id: EntityId, clip: Option<AudioClip>) {
        if clip.as_ref().is_some_and(|c| !c.valid()) {
            return;
        }
        self.begin(if clip.is_some() {
            "Import Instrumental"
        } else {
            "Remove Instrumental Audio"
        });
        self.assign_audio_clip(id, clip);
        self.finish();
    }

    /// Creates one instrumental track per clip in one history entry. Used by
    /// multi-file audio drops so one Undo removes the whole drop.
    pub fn add_audio_tracks(&mut self, clips: Vec<(AudioClip, Option<String>)>) -> Vec<EntityId> {
        if clips.is_empty() {
            return Vec::new();
        }
        self.begin("Import Instrumental");
        let mut ids = Vec::with_capacity(clips.len());
        for (clip, name) in clips {
            let id = self.push_instrumental_track();
            if let Some(name) = name
                && let Some(track) = self.project.tracks.iter_mut().find(|t| t.id == id)
            {
                track.name = name;
            }
            self.assign_audio_clip(id, Some(clip));
            ids.push(id);
        }
        self.finish();
        ids
    }

    pub fn move_audio_clip(&mut self, id: EntityId, seconds: f64) {
        if !seconds.is_finite() {
            return;
        }
        let position = self.project.time.position_at(seconds);
        if let Some(track) = self
            .project
            .tracks
            .iter_mut()
            .find(|t| t.id == id)
            && let Some(clip) = track.instrumental.as_mut().and_then(|t|t.clip.as_mut())
        {
            let seconds_delta=seconds-clip.onset_seconds;
            if let Some(begin)=&mut clip.trim_begin_seconds { *begin+=seconds_delta; }
            if let Some(end)=&mut clip.trim_end_seconds { *end+=seconds_delta; }
            let delta = position.saturating_sub(track.main_ref.blick_offset);
            track.main_ref.blick_absolute_begin = track.main_ref.blick_absolute_begin.saturating_add(delta);
            if track.main_ref.blick_absolute_end != -1 {
                track.main_ref.blick_absolute_end = track.main_ref.blick_absolute_end.saturating_add(delta);
            }
            track.main_ref.blick_offset = position;
            clip.onset_seconds = seconds;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn clip(path: &str, onset: f64) -> AudioClip {
        AudioClip {
            path: PathBuf::from(path),
            onset_seconds: onset,
            duration_seconds: 1.5,
            trim_begin_seconds: None,
            trim_end_seconds: None,
            bpm: 0.0,
            alternative_bpms: Vec::new(),
            beat_locations: Vec::new(),
        }
    }

    #[test]
    fn dropped_audio_batch_adds_tracks_in_order_and_undoes_as_one_step() {
        let mut editor = Editor::new(Project::default());
        let before = editor.project.tracks.len();
        let ids = editor.add_audio_tracks(vec![(clip("a.wav", 1.0), None), (clip("b.mp3", 2.0), None)]);
        assert_eq!(ids.len(), 2);
        assert_eq!(editor.project.tracks.len(), before + 2);
        assert!(editor.dirty());
        assert!(editor.can_undo());
        assert_eq!(editor.undo_label(), "Import Instrumental");
        let added = &editor.project.tracks[before..];
        assert_eq!(added[0].id, ids[0]);
        assert_eq!(added[1].id, ids[1]);
        assert_eq!(added[0].audio_clip().unwrap().path, PathBuf::from("a.wav"));
        assert_eq!(added[0].audio_clip().unwrap().onset_seconds, 1.0);
        assert_eq!(added[1].audio_clip().unwrap().path, PathBuf::from("b.mp3"));
        assert_eq!(added[1].audio_clip().unwrap().onset_seconds, 2.0);
        editor.undo();
        assert_eq!(editor.project.tracks.len(), before);
        assert!(!editor.dirty());
    }
}
