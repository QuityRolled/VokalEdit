use super::Editor;
use crate::model::{EntityId, Group, GroupRef, Note, Parameter, QUARTER, TimeAxis, Track, TrackColor};
use rynthvx::audio_analysis::{ExtractLanguage, ExtractedNote, ExtractedScore};
use std::collections::BTreeSet;

fn update_language(database: &mut serde_json::Value, language: ExtractLanguage) {
    let language = language.to_project_language();
    if let Some(map) = database.as_object_mut() {
        map.insert("language".into(), language.id().into());
        map.insert("phoneset".into(), language.phone_set().into());
    }
}

fn extracted_notes(time: &TimeAxis, notes: &[ExtractedNote]) -> Vec<Note> {
    let mut out = Vec::with_capacity(notes.len());
    for item in notes {
        let onset = time.position_at(item.onset_seconds).max(0);
        let end = time.position_at(item.onset_seconds + item.duration_seconds);
        let mut note = Note::new(onset, (end - onset).max(QUARTER / 16), item.midi_pitch);
        if item.detune_cents != 0 {
            note.attributes
                .insert("detune".into(), item.detune_cents.into());
        }
        note.lyrics.clone_from(&item.lyric);
        out.push(note);
    }
    out
}

/// Replaces the notes, pitch curve and visible bounds of an extracted group.
fn apply_extracted_content(
    time: &TimeAxis,
    group: &mut Group,
    reference: &mut GroupRef,
    score: &ExtractedScore,
) {
    group.notes = extracted_notes(time, &score.notes);
    let automation = group.automation_mut(&Parameter::Pitch);
    automation.points.clear();
    for &(seconds, cents) in &score.pitch_curve_cents {
        let position = time.position_at(seconds).max(0);
        if automation
            .points
            .last()
            .is_none_or(|(last, _)| position > *last)
        {
            automation.points.push((position, cents));
        }
    }
    let begin = group.notes.iter().map(|note| note.onset).min().unwrap_or(0);
    let end = group
        .notes
        .iter()
        .map(|note| note.onset.saturating_add(note.duration))
        .max()
        .unwrap_or(begin.saturating_add(1));
    reference.blick_absolute_begin = begin;
    reference.blick_absolute_end = end;
    // Extracted notes and pitch controls already use absolute project positions.
    reference.blick_offset = 0;
}

/// Builds a vocal [`Track`], its main/extracted [`Group`], and [`GroupRef`] from an [`ExtractedScore`].
pub fn build_extracted_vocal_track(
    time: &TimeAxis,
    score: &ExtractedScore,
    track_index: usize,
    color: TrackColor,
    name: &str,
) -> (Track, Group, GroupRef) {
    let mut track = Track::new(track_index);
    track.name = name.into();
    track.disp_color = color;
    update_language(&mut track.main_ref.database, score.detected_language);
    let mut group = Group::new(&track.name);
    let mut reference = track.main_ref.clone();
    reference.renew_identity();
    reference.group_id = group.uuid.clone();
    apply_extracted_content(time, &mut group, &mut reference, score);
    (track, group, reference)
}

impl Editor {
    pub fn insert_extracted_notes(&mut self, score: &ExtractedScore) {
        if self.is_editing() {
            return;
        }
        self.begin(crate::i18n::t("Extract Notes from Audio"));
        let color = self.project.next_track_color();
        let (mut track, group, reference) = build_extracted_vocal_track(
            &self.project.time,
            score,
            self.project.tracks.len(),
            color,
            crate::i18n::t("Extracted From Audio"),
        );
        self.track = track.id;
        self.reference = Some(reference.id);
        self.selected.clear();
        self.selected_groups = BTreeSet::from([(track.id, reference.id)]);
        self.selected_tracks = BTreeSet::from([track.id]);
        self.track_anchor = track.id;
        self.track_focus = false;
        self.group_focus = false;
        track.groups.push(reference);
        self.project.library.push(group);
        self.project.tracks.push(track);
        self.finish();
    }

    /// Starts a live "Extract Notes from Audio" edit with an empty extracted track.
    /// Returns the track id and group id to pass to [`Self::update_extracted_preview`].
    pub fn begin_extracted_preview(&mut self, language: ExtractLanguage) -> Option<(EntityId, String)> {
        if self.is_editing() {
            return None;
        }
        let color = self.project.next_track_color();
        let empty = ExtractedScore {
            notes: Vec::new(),
            pitch_curve_cents: Vec::new(),
            detected_language: language,
        };
        let (mut track, group, reference) = build_extracted_vocal_track(
            &self.project.time,
            &empty,
            self.project.tracks.len(),
            color,
            crate::i18n::t("Extracted From Audio"),
        );
        self.begin(crate::i18n::t("Extract Notes from Audio"));
        let ids = (track.id, group.uuid.clone());
        self.track = track.id;
        self.reference = Some(reference.id);
        self.selected.clear();
        self.selected_groups = BTreeSet::from([(track.id, reference.id)]);
        self.selected_tracks = BTreeSet::from([track.id]);
        self.track_anchor = track.id;
        self.track_focus = false;
        self.group_focus = false;
        track.groups.push(reference);
        self.project.library.push(group);
        self.project.tracks.push(track);
        Some(ids)
    }

    /// Replaces the preview track with the notes detected so far.
    pub fn update_extracted_preview(
        &mut self,
        track_id: EntityId,
        group_id: &str,
        score: &ExtractedScore,
    ) {
        let Some(track) = self
            .project
            .tracks
            .iter_mut()
            .find(|track| track.id == track_id)
        else {
            return;
        };
        update_language(&mut track.main_ref.database, score.detected_language);
        let Some(reference) = track
            .groups
            .iter_mut()
            .find(|reference| reference.group_id == group_id)
        else {
            return;
        };
        update_language(&mut reference.database, score.detected_language);
        let Some(group) = self
            .project
            .library
            .iter_mut()
            .find(|group| group.uuid == group_id)
        else {
            return;
        };
        apply_extracted_content(&self.project.time, group, reference, score);
    }

    /// Commits the live extraction preview as one undo step.
    pub fn finish_extracted_preview(&mut self) {
        self.finish();
    }

    /// Removes the live extraction preview and restores the previous selection.
    pub fn cancel_extracted_preview(&mut self) {
        if self.is_editing() {
            self.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Project;

    fn extracted(onset: f64, duration: f64, pitch: i32) -> ExtractedNote {
        ExtractedNote {
            onset_seconds: onset,
            duration_seconds: duration,
            midi_pitch: pitch,
            detune_cents: 0,
            lyric: "la".into(),
            is_slur: false,
        }
    }

    #[test]
    fn live_preview_updates_then_cancels_cleanly() {
        let mut editor = Editor::new(Project::default());
        let tracks_before = editor.project.tracks.len();
        let (track, group_id) = editor.begin_extracted_preview(ExtractLanguage::Japanese).unwrap();
        assert!(editor.is_editing());
        assert_eq!(editor.project.tracks.len(), tracks_before + 1);

        let partial = ExtractedScore {
            notes: vec![extracted(0.5, 0.4, 60), extracted(1.0, 0.3, 64)],
            pitch_curve_cents: Vec::new(),
            detected_language: ExtractLanguage::English,
        };
        editor.update_extracted_preview(track, &group_id, &partial);
        let preview = editor
            .project
            .library
            .iter()
            .find(|group| group.uuid == group_id)
            .unwrap();
        assert_eq!(preview.notes.len(), 2);
        assert_eq!(preview.notes[0].pitch, 60);
        assert_eq!(preview.notes[0].lyrics, "la");
        let track_ref = editor.project.tracks.iter().find(|t| t.id == track).unwrap();
        assert_eq!(track_ref.main_ref.database["language"], "english");

        editor.cancel_extracted_preview();
        assert!(!editor.is_editing());
        assert_eq!(editor.project.tracks.len(), tracks_before);
        assert!(editor.project.library.iter().all(|g| g.uuid != group_id));
    }

    #[test]
    fn extracted_tuning_survives_save_and_open_and_undo_restores_flat() {
        let mut editor = Editor::new(Project::default());
        let tracks_before = editor.project.tracks.len();
        let score = ExtractedScore {
            notes: vec![ExtractedNote {
                onset_seconds: 0.5,
                duration_seconds: 0.4,
                midi_pitch: 62,
                detune_cents: 75,
                lyric: "la".into(),
                is_slur: false,
            }],
            pitch_curve_cents: vec![(0.5, 20.0), (0.7, -30.0), (0.9, 10.0)],
            detected_language: ExtractLanguage::English,
        };
        editor.insert_extracted_notes(&score);
        let bytes = crate::storage::encode_rvp_bytes(&editor.project).unwrap();
        let loaded = crate::storage::decode_rvp_bytes(&bytes).unwrap().project;
        let group = loaded
            .library
            .iter()
            .find(|group| !group.notes.is_empty())
            .expect("extracted group must survive save/open");
        assert_eq!(group.notes[0].pitch, 62);
        assert_eq!(
            group.notes[0].attributes.get("detune").and_then(serde_json::Value::as_i64),
            Some(75),
            "tuner detune must survive save/open"
        );
        let curve = group.automation(&Parameter::Pitch).expect("pitch automation");
        assert!(!curve.points.is_empty(), "tuner pitch curve must survive save/open");
        assert!(curve.points.iter().any(|(_, value)| value.abs() > 1.0));

        // Undo removes the extracted tuner notes and pitch curve as one edit.
        assert!(editor.can_undo());
        editor.undo();
        assert_eq!(editor.project.tracks.len(), tracks_before);
        assert!(editor
            .project
            .library
            .iter()
            .all(|group| group.automation(&Parameter::Pitch).is_none_or(|curve| curve.points.is_empty())));
    }

    #[test]
    fn live_preview_commits_notes_and_pitch_curve() {
        let mut editor = Editor::new(Project::default());
        let tracks_before = editor.project.tracks.len();
        let (track, group_id) = editor.begin_extracted_preview(ExtractLanguage::Auto).unwrap();
        let score = ExtractedScore {
            notes: vec![extracted(0.25, 0.5, 67)],
            pitch_curve_cents: vec![(0.25, 5.0), (0.5, -3.0)],
            detected_language: ExtractLanguage::Japanese,
        };
        editor.update_extracted_preview(track, &group_id, &score);
        editor.finish_extracted_preview();
        assert!(!editor.is_editing());
        assert!(editor.can_undo());
        assert_eq!(editor.project.tracks.len(), tracks_before + 1);
        let group = editor
            .project
            .library
            .iter()
            .find(|group| group.uuid == group_id)
            .unwrap();
        assert_eq!(group.notes.len(), 1);
        assert_eq!(group.notes[0].pitch, 67);
        assert!(!group.automation(&Parameter::Pitch).unwrap().points.is_empty());
    }
}
