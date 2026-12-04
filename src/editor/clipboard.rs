mod capture;
pub(super) mod curves;
mod groups;
mod plan;
pub(in crate::editor) mod regions;

use super::Editor;
use crate::model::*;
use plan::PastePlan;
use rynthvx::clipboard::{self, Content};
type NoteClipboard = Content;

impl Editor {
    pub fn copy(&self, parameters: bool) -> Result<Option<String>, String> {
        let data = self.copy_content(parameters)?;
        data.as_ref().map(clipboard::write).transpose()
    }
    pub fn copy_content(&self, parameters: bool) -> Result<Option<Content>, String> {
        if self.group_focus {
            self.capture_groups()
        } else {
            self.capture_note_selection(parameters)
        }
    }
    pub fn paste_content(&mut self, data: Content, at: i64) -> Result<usize, String> {
        self.paste_content_checked(data,at,false,&|_,_,_|Ok(()))
    }
    pub(crate) fn paste_destination(&self, data:&Content, at:i64)->Option<&GroupRef> {
        if data.notes.is_empty() {self.active_ref()}
        else {Some(PastePlan::target_reference(self,at,false).unwrap_or(&self.current_track().main_ref))}
    }
    pub(crate) fn paste_content_checked(&mut self, data:Content, at:i64, linked_groups: bool,
        admit:&impl Fn(&Editor,&Content,i64)->Result<(),String>)->Result<usize,String> {
        data.validate()?;
        if !data.groups.is_empty()
            && (!data.notes.is_empty()
                || !data.pitch_controls.is_empty()
                || !data.parameters.is_empty())
        {
            let origin = data.origin().ok_or("Invalid clipboard data.")?;
            let selection = self.selection();
            let mut next = Editor::new(self.project.clone());
            next.restore_selection(selection.clone());
            let mut groups = data.clone();
            groups.notes.clear();
            groups.pitch_controls.clear();
            groups.parameters.clear();
            let group_at = at
                .checked_add(
                    groups
                        .origin()
                        .unwrap()
                        .checked_sub(origin)
                        .ok_or("Paste position is out of range.")?,
                )
                .ok_or("Paste position is out of range.")?;
            let mut count = next.paste_groups_linked(&groups, group_at, linked_groups)?;
            next.restore_selection(selection);
            let mut inner = data;
            inner.groups.clear();
            inner.library.clear();
            inner.tracks.clear();
            let inner_at = at
                .checked_add(
                    inner
                        .origin()
                        .ok_or("Invalid clipboard data.")?
                        .checked_sub(origin)
                        .ok_or("Paste position is out of range.")?,
                )
                .ok_or("Paste position is out of range.")?;
            count += next.paste_content_checked(inner, inner_at,linked_groups,admit)?;
            let selected = next.selection();
            self.finish();
            self.begin("Paste");
            self.project = next.project;
            self.restore_selection(selected);
            self.finish();
            return Ok(count);
        }
        if !data.groups.is_empty() {
            return self.paste_groups_linked(&data, at, linked_groups);
        }
        admit(self,&data,at)?;
        if data.notes.is_empty() {
            let reference = self.active_ref().ok_or("Select a note group first.")?.clone();
            let delta = at
                .checked_sub(reference.blick_offset)
                .and_then(|v| v.checked_sub(data.origin()?))
                .ok_or("Paste position is out of range.")?;
            let mut group = self.group().ok_or("Select a note group first.")?.clone();
            let minimum = reference
                .blick_offset
                .checked_neg()
                .ok_or("Paste position is out of range.")?;
            let count = curves::paste(&mut group, &data, delta, minimum)?;
            self.finish();
            self.begin("Paste");
            *self.group_mut().unwrap() = group;
            self.finish();
            return Ok(count);
        }
        let plan = PastePlan::prepare(self, &data, at, false)?;
        self.finish();
        self.begin("Paste Notes");
        let count = plan.apply(self);
        self.finish();
        Ok(count)
    }
    pub fn duplicate_selected(&mut self, parameters: bool) -> Result<usize, String> {
        let Some(data) = self.capture_note_selection(parameters)? else {
            return Ok(0);
        };
        let reference = self.active_ref().ok_or("Select a note group first.")?;
        let at = data
            .notes
            .iter()
            .map(|n| {
                n.onset
                    .checked_add(n.duration)
                    .and_then(|t| t.checked_add(reference.blick_offset))
                    .ok_or("The selected notes' time span is out of range.")
            })
            .collect::<Result<Vec<_>, _>>()?
            .into_iter()
            .max()
            .ok_or("Select notes first.")?;
        let plan = PastePlan::prepare(self, &data, at, true)?;
        self.finish();
        self.begin("Duplicate Notes");
        let count = plan.apply(self);
        self.finish();
        Ok(count)
    }
}
