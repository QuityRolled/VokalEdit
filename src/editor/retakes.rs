use super::Editor;
use crate::model::{EntityId, RetakeComponent, TakeSet};
use std::collections::{BTreeMap, BTreeSet};

pub struct RetakeChoice {
    pub id: u32,
    pub liked: bool,
}

pub struct RetakeSelection {
    pub note_count: usize,
    pub active_take_id: Option<u32>,
    pub takes: Vec<RetakeChoice>,
    pub can_prune: bool,
    pub can_prune_liked: bool,
    pub previous_take_id: Option<u32>,
    pub next_take_id: Option<u32>,
    pub can_step_previous: bool,
    pub can_step_next: bool,
}

struct SelectedTakes {
    group: String,
    sets: Vec<(EntityId, TakeSet)>,
}

impl RetakeSelection {
    pub fn from_set(set: &TakeSet) -> Self {
        Self::from_sets(&[set])
    }

    pub fn adjacent_id(&self, direction: i32) -> Option<u32> {
        match direction.cmp(&0) {
            std::cmp::Ordering::Less => self.previous_take_id,
            std::cmp::Ordering::Equal => self.active_take_id,
            std::cmp::Ordering::Greater => self.next_take_id,
        }
    }

    /// Returns whether stepping in `direction` can change at least one selected note's take.
    pub fn can_step(&self, direction: i32) -> bool {
        match direction.cmp(&0) {
            std::cmp::Ordering::Less => self.can_step_previous,
            std::cmp::Ordering::Equal => self.active_take_id.is_some(),
            std::cmp::Ordering::Greater => self.can_step_next,
        }
    }

    /// Returns whether all selected notes mark the active take as liked.
    pub fn active_liked(&self) -> Option<bool> {
        let id = self.active_take_id?;
        self.takes
            .iter()
            .find(|choice| choice.id == id)
            .map(|choice| choice.liked)
    }

    fn from_sets(sets: &[&TakeSet]) -> Self {
        let first = sets[0];
        let common_ids = sets.iter().skip(1).fold(
            first
                .takes
                .iter()
                .map(|take| take.id)
                .collect::<BTreeSet<_>>(),
            |ids, set| {
                ids.intersection(&set.takes.iter().map(|take| take.id).collect())
                    .copied()
                    .collect()
            },
        );
        let min_active = sets.iter().map(|set| set.active_take_id).min().unwrap();
        let max_active = sets.iter().map(|set| set.active_take_id).max().unwrap();
        let previous_take_id = common_ids.range(..max_active).next_back().copied();
        let next_take_id = common_ids
            .range((
                std::ops::Bound::Excluded(min_active),
                std::ops::Bound::Unbounded,
            ))
            .next()
            .copied();
        let can_step_previous =
            previous_take_id.is_some() || sets.iter().any(|set| set.adjacent_id(-1).is_some());
        let can_step_next =
            next_take_id.is_some() || sets.iter().any(|set| set.adjacent_id(1).is_some());
        let takes = common_ids
            .into_iter()
            .map(|id| RetakeChoice {
                id,
                liked: sets.iter().all(|set| {
                    set.takes
                        .iter()
                        .find(|take| take.id == id)
                        .is_some_and(|take| take.liked)
                }),
            })
            .collect();
        Self {
            note_count: sets.len(),
            active_take_id: sets
                .iter()
                .all(|set| set.active_take_id == first.active_take_id)
                .then_some(first.active_take_id),
            takes,
            can_prune: sets.iter().any(|set| {
                set.takes
                    .iter()
                    .any(|take| take.id != 0 && take.id != set.active_take_id)
            }),
            can_prune_liked: sets.iter().any(|set| {
                set.takes
                    .iter()
                    .any(|take| take.id != 0 && take.id != set.active_take_id && !take.liked)
            }),
            previous_take_id,
            next_take_id,
            can_step_previous,
            can_step_next,
        }
    }
}

impl Editor {
    pub fn retake_selection(&self) -> Result<Option<RetakeSelection>, String> {
        let Some(SelectedTakes { sets, .. }) = self.selected_take_sets()? else {
            return Ok(None);
        };
        Ok(Some(RetakeSelection::from_sets(
            &sets.iter().map(|(_, set)| set).collect::<Vec<_>>(),
        )))
    }

    pub fn create_retake(&mut self, component: RetakeComponent) -> Result<usize, String> {
        let sets = self.selected_take_sets()?;
        self.create_retake_from_sets(sets, component)
    }

    pub fn create_note_retake(
        &mut self,
        group_id: &str,
        note_id: EntityId,
        component: RetakeComponent,
    ) -> Result<usize, String> {
        let sets = self.note_take_set(group_id, note_id)?;
        self.create_retake_from_sets(sets, component)
    }

    fn create_retake_from_sets(
        &mut self,
        sets: Option<SelectedTakes>,
        component: RetakeComponent,
    ) -> Result<usize, String> {
        let Some(SelectedTakes { group, mut sets }) = sets else {
            return Ok(0);
        };
        let id = sets
            .iter()
            .flat_map(|(_, set)| set.takes.iter().map(|take| take.id))
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or("Retake IDs are exhausted")?;
        for (_, set) in &mut sets {
            set.append(id, component)?;
        }
        let label = match component {
            RetakeComponent::All => "Generate a New Take",
            RetakeComponent::PitchAndTimbre => "Retake Pitch and Timbre",
            RetakeComponent::Duration => "Retake Duration",
            RetakeComponent::Pitch => "Retake Pitch",
            RetakeComponent::Timbre => "Retake Timbre",
        };
        Ok(self.write_take_sets(label, &group, sets))
    }

    pub fn select_retake(&mut self, id: u32) -> Result<usize, String> {
        self.edit_retakes("Change Retake", |set| set.select(id))
    }

    pub fn select_note_retake(
        &mut self,
        group_id: &str,
        note_id: EntityId,
        id: u32,
    ) -> Result<usize, String> {
        let sets = self.note_take_set(group_id, note_id)?;
        self.edit_take_sets("Change Retake", sets, |set| set.select(id))
    }

    pub fn step_retake(&mut self, direction: i32) -> Result<usize, String> {
        let Some(selection) = self.retake_selection()? else {
            return Ok(0);
        };
        if let Some(id) = selection.adjacent_id(direction) {
            return self.select_retake(id);
        }
        if !selection.can_step(direction) {
            return Ok(0);
        }
        self.edit_retakes("Change Retake", |set| {
            if let Some(next_id) = set.adjacent_id(direction) {
                set.select(next_id)?;
            }
            Ok(())
        })
    }

    /// Toggles the `liked` flag for take `id` across all selected notes.
    pub fn toggle_take_liked(&mut self, id: u32) -> Result<usize, String> {
        let Some(selection) = self.retake_selection()? else {
            return Ok(0);
        };
        let next_liked = !selection
            .takes
            .iter()
            .find(|choice| choice.id == id)
            .is_some_and(|choice| choice.liked);
        self.edit_retakes("Like Take", |set| {
            if set.takes.iter().any(|take| take.id == id) {
                set.set_liked(id, next_liked)?;
            }
            Ok(())
        })
    }

    /// Toggles the `liked` flag for take `id` on a specific note.
    pub fn toggle_note_take_liked(
        &mut self,
        group_id: &str,
        note_id: EntityId,
        id: u32,
    ) -> Result<usize, String> {
        let sets = self.note_take_set(group_id, note_id)?;
        let next_liked = sets
            .as_ref()
            .and_then(|s| s.sets.first())
            .and_then(|(_, set)| set.takes.iter().find(|take| take.id == id))
            .is_some_and(|take| !take.liked);
        self.edit_take_sets("Like Take", sets, |set| set.set_liked(id, next_liked))
    }

    pub fn prune_retakes(&mut self) -> Result<usize, String> {
        self.edit_retakes("Trim to Active Takes", |set| {
            set.retain_current();
            Ok(())
        })
    }

    pub fn prune_liked_retakes(&mut self) -> Result<usize, String> {
        self.edit_retakes("Crop to Active/Liked Takes", |set| {
            set.retain_active_or_liked();
            Ok(())
        })
    }

    pub fn prune_note_retakes(
        &mut self,
        group_id: &str,
        note_id: EntityId,
    ) -> Result<usize, String> {
        let sets = self.note_take_set(group_id, note_id)?;
        self.edit_take_sets("Trim to Active Takes", sets, |set| {
            set.retain_current();
            Ok(())
        })
    }

    pub fn prune_note_liked_retakes(
        &mut self,
        group_id: &str,
        note_id: EntityId,
    ) -> Result<usize, String> {
        let sets = self.note_take_set(group_id, note_id)?;
        self.edit_take_sets("Crop to Active/Liked Takes", sets, |set| {
            set.retain_active_or_liked();
            Ok(())
        })
    }

    fn edit_retakes(
        &mut self,
        label: &str,
        edit: impl FnMut(&mut TakeSet) -> Result<(), String>,
    ) -> Result<usize, String> {
        let sets = self.selected_take_sets()?;
        self.edit_take_sets(label, sets, edit)
    }

    fn edit_take_sets(
        &mut self,
        label: &str,
        sets: Option<SelectedTakes>,
        mut edit: impl FnMut(&mut TakeSet) -> Result<(), String>,
    ) -> Result<usize, String> {
        let Some(SelectedTakes { group, mut sets }) = sets else {
            return Ok(0);
        };
        for (_, set) in &mut sets {
            edit(set)?;
        }
        Ok(self.write_take_sets(label, &group, sets))
    }

    fn note_take_set(
        &self,
        group_id: &str,
        note_id: EntityId,
    ) -> Result<Option<SelectedTakes>, String> {
        let Some(note) = self
            .project
            .group(group_id)
            .and_then(|group| group.notes.iter().find(|note| note.id == note_id))
        else {
            return Ok(None);
        };
        Ok(Some(SelectedTakes {
            group: group_id.into(),
            sets: vec![(note_id, TakeSet::from_extra(&note.extra)?)],
        }))
    }

    fn selected_take_sets(&self) -> Result<Option<SelectedTakes>, String> {
        let Some(reference) = self.active_ref() else {
            return Ok(None);
        };
        let mut notes = self
            .notes()
            .iter()
            .filter(|note| self.selected.contains(&note.id) && reference.note_range(note).is_some())
            .collect::<Vec<_>>();
        notes.sort_by_key(|note| (note.onset, note.id));
        if notes.is_empty() {
            return Ok(None);
        }
        let sets = notes
            .iter()
            .map(|note| Ok((note.id, TakeSet::from_extra(&note.extra)?)))
            .collect::<Result<_, String>>()?;
        Ok(Some(SelectedTakes {
            group: reference.group_id.clone(),
            sets,
        }))
    }

    fn write_take_sets(
        &mut self,
        label: &str,
        group_id: &str,
        sets: Vec<(EntityId, TakeSet)>,
    ) -> usize {
        let values: BTreeMap<_, _> = sets
            .into_iter()
            .map(|(id, set)| (id, set.to_value()))
            .collect();
        self.begin(label);
        let mut changed = 0;
        if let Some(group) = self.project.group_mut(group_id) {
            for note in &mut group.notes {
                if let Some(value) = values.get(&note.id)
                    && note.extra.get("takes") != Some(value)
                {
                    note.extra.insert("takes".into(), value.clone());
                    changed += 1;
                }
            }
        }
        self.finish();
        changed
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::Editor;
    use crate::model::{Note, Project, QUARTER, RetakeComponent, TakeSet};
    use std::collections::BTreeSet;

    #[test]
    fn step_retake_and_prune_liked_behave_cleanly() {
        let mut project = Project::default();
        let n1 = Note::new(0, QUARTER, 60);
        let id = n1.id;
        project.tracks[0].main_group.notes = vec![n1];

        let mut editor = Editor::new(project);
        editor.selected = BTreeSet::from([id]);
        assert_eq!(editor.create_retake(RetakeComponent::All).unwrap(), 1);
        assert_eq!(editor.create_retake(RetakeComponent::All).unwrap(), 1);

        let sel = editor.retake_selection().unwrap().unwrap();
        assert_eq!(sel.active_take_id, Some(2));
        assert_eq!(sel.adjacent_id(-1), Some(1));
        assert_eq!(sel.adjacent_id(1), None);

        assert_eq!(editor.step_retake(-1).unwrap(), 1);
        assert_eq!(editor.retake_selection().unwrap().unwrap().active_take_id, Some(1));
        assert_eq!(editor.step_retake(1).unwrap(), 1);
        assert_eq!(editor.retake_selection().unwrap().unwrap().active_take_id, Some(2));

        // Mark take 0 as liked, keep active take 2, prune unliked take 1.
        let mut set = TakeSet::from_extra(&editor.notes()[0].extra).unwrap();
        set.takes[0].liked = true;
        editor.project.tracks[0].main_group.notes[0]
            .extra
            .insert("takes".into(), set.to_value());
        assert!(editor.retake_selection().unwrap().unwrap().can_prune_liked);

        assert_eq!(editor.prune_liked_retakes().unwrap(), 1);
        let pruned = TakeSet::from_extra(&editor.notes()[0].extra).unwrap();
        let remaining: Vec<u32> = pruned.takes.iter().map(|t| t.id).collect();
        assert_eq!(remaining, vec![0, 2]);
    }

    #[test]
    fn toggle_take_liked_and_heterogeneous_step_retake_work() {
        let mut project = Project::default();
        let n1 = Note::new(0, QUARTER, 60);
        let n2 = Note::new(QUARTER, QUARTER, 62);
        let id1 = n1.id;
        let id2 = n2.id;
        project.tracks[0].main_group.notes = vec![n1, n2];

        let mut editor = Editor::new(project);
        // Generate an extra retake on n1 only so both notes have different active take IDs.
        editor.selected = BTreeSet::from([id1]);
        assert_eq!(editor.create_retake(RetakeComponent::All).unwrap(), 1);
        editor.selected = BTreeSet::from([id1, id2]);
        assert_eq!(editor.create_retake(RetakeComponent::All).unwrap(), 2);

        let sel = editor.retake_selection().unwrap().unwrap();
        assert!(sel.can_step(-1));
        assert!(!sel.can_step(1));
        assert_eq!(sel.active_liked(), Some(false));

        let active_id = sel.active_take_id.unwrap();
        assert_eq!(editor.toggle_take_liked(active_id).unwrap(), 2);
        assert_eq!(
            editor.retake_selection().unwrap().unwrap().active_liked(),
            Some(true)
        );

        assert_eq!(editor.step_retake(-1).unwrap(), 2);
        assert_eq!(
            editor.retake_selection().unwrap().unwrap().active_liked(),
            Some(false)
        );

        let group_id = editor.active_ref().unwrap().group_id.clone();
        assert_eq!(editor.toggle_note_take_liked(&group_id, id2, 0).unwrap(), 1);
        let set2 = TakeSet::from_extra(&editor.notes()[1].extra).unwrap();
        assert!(set2.takes.iter().find(|t| t.id == 0).unwrap().liked);
    }
}
