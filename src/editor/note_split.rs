use super::Editor;
use crate::model::{EntityId, pitch::split_curves};

impl Editor {
    fn split_position(&self, at: i64) -> Option<(&crate::model::GroupRef, i64)> {
        let reference = self.active_ref()?;
        if at <= reference.blick_absolute_begin || at >= reference.visible_end() {
            return None;
        }
        Some((reference, at.checked_sub(reference.blick_offset)?))
    }

    fn split_note_targets(&self, at: i64, clicked: Option<EntityId>) -> Vec<EntityId> {
        let Some((reference, local)) = self.split_position(at) else {
            return Vec::new();
        };
        let Some(group) = self.project.group(&reference.group_id) else {
            return Vec::new();
        };
        group
            .notes
            .iter()
            .filter(|note| clicked.map_or_else(|| self.selected.contains(&note.id), |id| note.id == id))
            .filter(|note| {
                let Some(end) = note.onset.checked_add(note.duration) else {
                    return false;
                };
                let inside_note = local > note.onset && local < end;
                let inside_view = reference
                    .note_range(note)
                    .is_some_and(|(start, stop)| at > start && at < stop);
                inside_note && inside_view
            })
            .map(|note| note.id)
            .collect()
    }

    pub fn can_split_notes_at(&self, at: i64, clicked: Option<EntityId>) -> bool {
        !self.split_note_targets(at, clicked).is_empty()
    }

    /// Splits the selected notes (or only the clicked note) at global tick
    /// `at`. A split note keeps its identity, pitch, lyric, phonemes and start
    /// on the left part; the right part is a new note that starts at the split
    /// point with the same properties. Pitch curves crossing the split point
    /// are cut into two independent curves; pitch points and automation keep
    /// their positions and values. Nothing is split at or outside a note edge.
    pub fn split_notes_at(&mut self, at: i64, clicked: Option<EntityId>) -> usize {
        let targets = self.split_note_targets(at, clicked);
        if targets.is_empty() {
            return 0;
        }
        let Some(reference) = self.active_ref().cloned() else {
            return 0;
        };
        let Some(local) = at.checked_sub(reference.blick_offset) else {
            return 0;
        };
        self.begin("Split Note");
        let group_id = reference.group_id;
        let mut right_ids = Vec::new();
        if let Some(group) = self.project.group_mut(&group_id) {
            let mut notes = Vec::with_capacity(group.notes.len() + targets.len());
            for note in std::mem::take(&mut group.notes) {
                if !targets.contains(&note.id) {
                    notes.push(note);
                    continue;
                }
                let end = note.onset.saturating_add(note.duration);
                let mut right = note.clone();
                right.renew_identity();
                right.onset = local;
                right.duration = end - local;
                let mut left = note;
                left.duration = local - left.onset;
                right_ids.push(right.id);
                notes.push(left);
                notes.push(right);
            }
            group.notes = notes;
            split_curves(&mut group.pitch_controls, local);
        }
        self.selected.extend(right_ids);
        self.finish();
        targets.len()
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        editor::Editor,
        model::{Extra, Note, PitchControl, PitchCurve, PitchPoint, Project, QUARTER},
    };

    fn curve(id: &str, pos: i64, pitch: f64, points: Vec<(i64, f64)>) -> PitchControl {
        PitchControl::Curve(PitchCurve {
            pos,
            pitch,
            id: id.into(),
            points,
            extra: Extra::new(),
        })
    }

    #[test]
    fn split_note_keeps_properties_and_splits_pitch_curves() {
        let mut project = Project::default();
        project.tracks[0].main_ref.blick_offset = QUARTER;
        let mut note = Note::new(0, 2 * QUARTER, 64);
        note.lyrics = "ev".into();
        note.phonemes = "e v".into();
        note.attributes.insert("muted".into(), true.into());
        note.attributes.insert("languageOverride".into(), "tr".into());
        note.extra.insert("detune".into(), (-15).into());
        let left_id = note.id;
        let other = Note::new(4 * QUARTER, QUARTER, 60);
        let other_id = other.id;
        let group = &mut project.tracks[0].main_group;
        group.notes = vec![note, other];
        group.pitch_controls = vec![
            PitchControl::Point(PitchPoint::new(QUARTER / 2, 64.2)),
            PitchControl::Point(PitchPoint::new(QUARTER * 3 / 2, 64.4)),
            curve("1", QUARTER / 4, 64.0, vec![(0, 0.0), (QUARTER * 3 / 2, 0.5)]),
            curve("2", QUARTER * 2, 65.0, vec![(0, 0.0), (QUARTER / 4, 0.0)]),
        ];
        group
            .parameters
            .get_mut("pitchDelta")
            .unwrap()
            .points = vec![(0, 10.0), (QUARTER * 4, 20.0)];
        let mut editor = Editor::new(project);
        editor.selected = [left_id, other_id].into_iter().collect();

        let at = QUARTER * 2;
        assert!(editor.can_split_notes_at(at, None));
        assert_eq!(editor.split_notes_at(at, None), 1);

        let notes = editor.notes();
        assert_eq!(notes.len(), 3);
        let left = notes.iter().find(|n| n.id == left_id).unwrap();
        assert_eq!((left.onset, left.duration, left.pitch), (0, QUARTER, 64));
        assert_eq!((left.lyrics.as_str(), left.phonemes.as_str()), ("ev", "e v"));
        assert_eq!(left.extra.get("detune"), Some(&(-15).into()));
        let right = notes
            .iter()
            .find(|n| n.id != left_id && n.id != other_id)
            .unwrap();
        assert_ne!(right.uuid, left.uuid);
        assert_eq!((right.onset, right.duration, right.pitch), (QUARTER, QUARTER, 64));
        assert_eq!((right.lyrics.as_str(), right.phonemes.as_str()), ("ev", "e v"));
        assert_eq!(right.attributes, left.attributes);
        assert_eq!(right.extra, left.extra);
        let other = notes.iter().find(|n| n.id == other_id).unwrap();
        assert_eq!((other.onset, other.duration, other.pitch), (4 * QUARTER, QUARTER, 60));
        assert!(editor.selected.contains(&left_id));
        assert!(editor.selected.contains(&right.id));

        let group = editor.group().unwrap();
        let points: Vec<_> = group
            .pitch_controls
            .iter()
            .filter_map(|control| match control {
                PitchControl::Point(point) => Some((point.pos, point.pitch)),
                _ => None,
            })
            .collect();
        assert_eq!(points, vec![(QUARTER / 2, 64.2), (QUARTER * 3 / 2, 64.4)]);
        let curves: Vec<_> = group
            .pitch_controls
            .iter()
            .filter_map(|control| match control {
                PitchControl::Curve(curve) => Some(curve),
                _ => None,
            })
            .collect();
        assert_eq!(curves.len(), 3);
        let mut ranges: Vec<_> = curves.iter().map(|curve| curve.range().unwrap()).collect();
        ranges.sort_unstable();
        assert_eq!(
            ranges,
            vec![
                (QUARTER / 4, QUARTER),
                (QUARTER, QUARTER * 7 / 4),
                (QUARTER * 2, QUARTER * 9 / 4),
            ]
        );
        let left_curve = curves
            .iter()
            .find(|curve| curve.range() == Some((QUARTER / 4, QUARTER)))
            .unwrap();
        let right_curve = curves
            .iter()
            .find(|curve| curve.range() == Some((QUARTER, QUARTER * 7 / 4)))
            .unwrap();
        assert_ne!(left_curve.id, right_curve.id);
        let at_special = QUARTER as f64;
        assert!(
            (left_curve.sample(at_special).unwrap() - right_curve.sample(at_special).unwrap())
                .abs()
                < 1e-9
        );
        assert_eq!(
            group.parameters["pitchDelta"].points,
            vec![(0, 10.0), (QUARTER * 4, 20.0)]
        );
    }

    #[test]
    fn split_note_rejects_note_edges_and_outside_positions() {
        let mut project = Project::default();
        project.tracks[0].main_ref.blick_offset = QUARTER;
        let note = Note::new(0, 2 * QUARTER, 64);
        let note_id = note.id;
        let group = &mut project.tracks[0].main_group;
        group.notes = vec![note];
        group.pitch_controls = vec![curve(
            "1",
            QUARTER / 4,
            64.0,
            vec![(0, 0.0), (QUARTER * 3 / 2, 0.5)],
        )];
        let mut editor = Editor::new(project);
        editor.selected = [note_id].into_iter().collect();
        for at in [
            QUARTER,
            QUARTER * 3,
            QUARTER - 1,
            QUARTER * 3 + 1,
        ] {
            assert!(!editor.can_split_notes_at(at, None));
            assert_eq!(editor.split_notes_at(at, None), 0);
        }
        let notes = editor.notes();
        assert_eq!(notes.len(), 1);
        assert_eq!((notes[0].onset, notes[0].duration), (0, 2 * QUARTER));
        let group = editor.group().unwrap();
        assert_eq!(group.pitch_controls.len(), 1);
        assert_eq!(
            match &group.pitch_controls[0] {
                PitchControl::Curve(curve) => curve.range(),
                _ => None,
            },
            Some((QUARTER / 4, QUARTER * 7 / 4))
        );
    }

    #[test]
    fn split_notes_splits_every_selected_note_that_contains_position() {
        let mut project = Project::default();
        let first = Note::new(0, 3 * QUARTER, 60);
        let second = Note::new(QUARTER, 3 * QUARTER, 62);
        let unselected = Note::new(0, 4 * QUARTER, 65);
        let first_id = first.id;
        let second_id = second.id;
        let unselected_id = unselected.id;
        project.tracks[0].main_group.notes = vec![first, second, unselected];
        let mut editor = Editor::new(project);
        editor.selected = [first_id, second_id].into_iter().collect();
        let at = QUARTER * 3 / 2;
        assert_eq!(editor.split_notes_at(at, None), 2);
        let notes = editor.notes();
        assert_eq!(notes.len(), 5);
        let unselected = notes.iter().find(|n| n.id == unselected_id).unwrap();
        assert_eq!((unselected.onset, unselected.duration), (0, 4 * QUARTER));
        let parts: Vec<_> = notes
            .iter()
            .filter(|n| n.id != unselected_id)
            .map(|n| (n.onset, n.duration, n.pitch))
            .collect();
        assert_eq!(
            parts,
            vec![
                (0, QUARTER * 3 / 2, 60),
                (QUARTER * 3 / 2, QUARTER * 3 / 2, 60),
                (QUARTER, QUARTER / 2, 62),
                (QUARTER * 3 / 2, QUARTER * 5 / 2, 62),
            ]
        );
    }
    #[test]
    fn context_split_only_changes_clicked_note_inside_visible_clip() {
        let mut project = Project::default();
        let track = &mut project.tracks[0];
        track.main_ref.blick_absolute_begin = QUARTER;
        track.main_ref.blick_absolute_end = 3 * QUARTER;
        let first = Note::new(0, 4 * QUARTER, 60);
        let second = Note::new(0, 4 * QUARTER, 67);
        track.main_group.notes = vec![first.clone(), second.clone()];
        let mut editor = Editor::new(project);
        editor.selected = [first.id, second.id].into_iter().collect();
        assert!(!editor.can_split_notes_at(QUARTER, Some(first.id)));
        assert!(!editor.can_split_notes_at(3 * QUARTER, Some(first.id)));
        let split = editor.split_notes_at(2 * QUARTER, Some(first.id));
        assert_eq!(split, 1);
        let notes = &editor.project.tracks[0].main_group.notes;
        assert_eq!(notes.len(), 3);
        assert!(notes.iter().any(|note| note.id == second.id && note.duration == 4 * QUARTER));
    }

}
