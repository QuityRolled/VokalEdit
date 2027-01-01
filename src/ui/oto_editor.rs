//! In-app oto.ini (alias) editor.
//!
//! The editor works on raw rows, keeps an undo/redo history, validates every
//! row before saving, asks for explicit confirmation, and writes a backup
//! (`oto.ini.bak`) in the original encoding.

use crate::app::App;
use crate::synthesis::voice::oto_editor::{
    self, OtoDocument, OtoEncoding, OtoIssue, OtoRow,
};
use eframe::egui::*;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortColumn {
    Alias,
    Filename,
}

#[derive(Clone, PartialEq)]
struct EditRow {
    filename: String,
    alias: String,
    offset: String,
    consonant: String,
    cutoff: String,
    preutterance: String,
    overlap: String,
    extra: Vec<String>,
}

impl EditRow {
    fn empty() -> Self {
        Self {
            filename: String::new(),
            alias: String::new(),
            offset: "0".into(),
            consonant: "0".into(),
            cutoff: "0".into(),
            preutterance: "0".into(),
            overlap: "0".into(),
            extra: Vec::new(),
        }
    }

    fn from_row(row: &OtoRow) -> Self {
        Self {
            filename: row.filename.clone(),
            alias: row.alias.clone(),
            offset: number_text(row.offset_ms),
            consonant: number_text(row.consonant_ms),
            cutoff: number_text(row.cutoff_ms),
            preutterance: number_text(row.preutterance_ms),
            overlap: number_text(row.overlap_ms),
            extra: row.extra.clone(),
        }
    }

    fn to_row(&self) -> OtoRow {
        OtoRow {
            filename: self.filename.clone(),
            alias: self.alias.clone(),
            offset_ms: parse_number(&self.offset),
            consonant_ms: parse_number(&self.consonant),
            cutoff_ms: parse_number(&self.cutoff),
            preutterance_ms: parse_number(&self.preutterance),
            overlap_ms: parse_number(&self.overlap),
            extra: self.extra.clone(),
        }
    }
}

fn number_text(value: f64) -> String {
    let text = format!("{value}");
    if text == "-0" { "0".into() } else { text }
}

fn parse_number(text: &str) -> f64 {
    let text = text.trim();
    if text.is_empty() {
        return 0.0;
    }
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() => value,
        _ => f64::NAN,
    }
}

fn edit_rows(document: &OtoDocument) -> Vec<EditRow> {
    document.rows.iter().map(EditRow::from_row).collect()
}

fn to_oto_rows(rows: &[EditRow]) -> Vec<OtoRow> {
    rows.iter().map(EditRow::to_row).collect()
}

#[derive(Clone)]
struct EditorState {
    root: PathBuf,
    encoding: OtoEncoding,
    rows: Vec<EditRow>,
    undo: Vec<Vec<EditRow>>,
    redo: Vec<Vec<EditRow>>,
    query: String,
    sort: SortColumn,
    ascending: bool,
    confirm: bool,
    issues: Vec<Vec<OtoIssue>>,
    dirty: bool,
    save_error: Option<String>,
    load_error: Option<String>,
}

impl Default for EditorState {
    fn default() -> Self {
        Self::error_state(Path::new(""), String::new())
    }
}

impl EditorState {
    fn new(root: &Path, document: OtoDocument) -> Self {
        Self {
            root: root.to_path_buf(),
            encoding: document.encoding,
            rows: edit_rows(&document),
            undo: Vec::new(),
            redo: Vec::new(),
            query: String::new(),
            sort: SortColumn::Alias,
            ascending: true,
            confirm: false,
            issues: Vec::new(),
            dirty: true,
            save_error: None,
            load_error: None,
        }
    }

    fn error_state(root: &Path, error: String) -> Self {
        Self {
            root: root.to_path_buf(),
            encoding: OtoEncoding::Utf8,
            rows: Vec::new(),
            undo: Vec::new(),
            redo: Vec::new(),
            query: String::new(),
            sort: SortColumn::Alias,
            ascending: true,
            confirm: false,
            issues: Vec::new(),
            dirty: false,
            save_error: None,
            load_error: Some(error),
        }
    }

    fn record_undo(&mut self, before: Vec<EditRow>) {
        if before == self.rows {
            return;
        }
        self.undo.push(before);
        if self.undo.len() > 100 {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.dirty = true;
        self.save_error = None;
    }

    fn undo(&mut self) {
        if let Some(previous) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.rows, previous));
            self.dirty = true;
            self.save_error = None;
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.rows, next));
            self.dirty = true;
            self.save_error = None;
        }
    }

    fn visible_rows(&self) -> Vec<usize> {
        let query = self.query.trim().to_lowercase();
        let mut indices: Vec<usize> = (0..self.rows.len())
            .filter(|&index| {
                if query.is_empty() {
                    return true;
                }
                let row = &self.rows[index];
                row.alias.to_lowercase().contains(&query)
                    || row.filename.to_lowercase().contains(&query)
            })
            .collect();
        indices.sort_by(|&a, &b| {
            let left = &self.rows[a];
            let right = &self.rows[b];
            let ordering = match self.sort {
                SortColumn::Alias => left.alias.to_lowercase().cmp(&right.alias.to_lowercase()),
                SortColumn::Filename => left
                    .filename
                    .to_lowercase()
                    .cmp(&right.filename.to_lowercase()),
            };
            let ordering = if self.ascending { ordering } else { ordering.reverse() };
            ordering.then_with(|| a.cmp(&b))
        });
        indices
    }
}

const STATE_ID: &str = "oto-editor-state";

/// Open the editor for a UTAU bank folder.
pub(crate) fn open(ctx: &Context, root: &Path) {
    let state = match oto_editor::load_document(root) {
        Ok(document) => EditorState::new(root, document),
        Err(error) => EditorState::error_state(root, crate::i18n::t(&error).to_owned()),
    };
    ctx.data_mut(|data| data.insert_temp(Id::new(STATE_ID), state));
    ctx.request_repaint();
}

pub(crate) fn dialog(app: &mut App, ctx: &Context) {
    let Some(mut state) = ctx.data_mut(|data| data.remove_temp::<EditorState>(Id::new(STATE_ID)))
    else {
        return;
    };
    if state.dirty {
        state.issues = oto_editor::validate_rows(&state.root, &to_oto_rows(&state.rows));
        state.dirty = false;
    }
    let mut keep_open = true;
    let mut save_requested = false;

    let modal = Modal::new(Id::new("oto-editor-modal"))
        .frame(super::prompt::form_frame())
        .show(ctx, |ui| {
            ui.set_width(1040.0);
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            ui.horizontal(|ui| {
                ui.heading(crate::i18n::t("oto.ini Editor"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(crate::i18n::t("Close")).clicked() {
                        keep_open = false;
                    }
                });
            });
            ui.add(Label::new(
                RichText::new(format!(
                    "{}: {} · {}",
                    crate::i18n::t("Folder"),
                    state.root.display(),
                    state.encoding.label()
                ))
                .color(super::theme::MUTED()),
            ));

            if let Some(error) = &state.load_error {
                ui.colored_label(super::prompt::DESTRUCTIVE, error);
                return;
            }

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut state.query)
                        .hint_text(crate::i18n::t("Search alias or file name"))
                        .desired_width(240.0),
                );
                if ui
                    .add_enabled(!state.undo.is_empty(), Button::new(crate::i18n::t("Undo")))
                    .clicked()
                {
                    state.undo();
                }
                if ui
                    .add_enabled(!state.redo.is_empty(), Button::new(crate::i18n::t("Redo")))
                    .clicked()
                {
                    state.redo();
                }
                if ui.button(crate::i18n::t("Add row")).clicked() {
                    let before = state.rows.clone();
                    state.rows.push(EditRow::empty());
                    state.record_undo(before);
                }
                ui.label(
                    RichText::new(format!(
                        "{} {}",
                        state.rows.len(),
                        crate::i18n::t("rows")
                    ))
                    .color(super::theme::MUTED()),
                );
            });

            ui.add_space(4.0);
            let headers = [
                (SortColumn::Alias, crate::i18n::t("Alias")),
                (SortColumn::Filename, crate::i18n::t("File name")),
            ];
            ui.horizontal(|ui| {
                ui.add_space(2.0);
                for (column, label) in headers {
                    let arrow = if state.sort == column {
                        if state.ascending { " ▲" } else { " ▼" }
                    } else {
                        ""
                    };
                    if ui
                        .button(RichText::new(format!("{label}{arrow}")).strong())
                        .clicked()
                    {
                        if state.sort == column {
                            state.ascending = !state.ascending;
                        } else {
                            state.sort = column;
                            state.ascending = true;
                        }
                    }
                }
                ui.label(RichText::new(crate::i18n::t("Offset")).color(super::theme::MUTED()));
                ui.label(
                    RichText::new(crate::i18n::t("Consonant (fixed)")).color(super::theme::MUTED()),
                );
                ui.label(RichText::new(crate::i18n::t("Cutoff")).color(super::theme::MUTED()));
                ui.label(
                    RichText::new(crate::i18n::t("Preutterance")).color(super::theme::MUTED()),
                );
                ui.label(RichText::new(crate::i18n::t("Overlap")).color(super::theme::MUTED()));
            });

            let visible = state.visible_rows();
            let before_table = state.rows.clone();
            let mut changed = false;
            let mut delete_index: Option<usize> = None;
            ScrollArea::both()
                .id_salt("oto-editor-table")
                .max_height(360.0)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if visible.is_empty() {
                        ui.label(
                            RichText::new(crate::i18n::t("No matching aliases"))
                                .color(super::theme::MUTED()),
                        );
                    }
                    for index in visible {
                        let row = &mut state.rows[index];
                        ui.push_id(("oto-row", index), |ui| {
                            ui.horizontal(|ui| {
                                changed |= ui
                                    .add(TextEdit::singleline(&mut row.alias).desired_width(110.0))
                                    .changed();
                                changed |= ui
                                    .add(
                                        TextEdit::singleline(&mut row.filename)
                                            .desired_width(130.0),
                                    )
                                    .changed();
                                for field in [
                                    &mut row.offset,
                                    &mut row.consonant,
                                    &mut row.cutoff,
                                    &mut row.preutterance,
                                    &mut row.overlap,
                                ] {
                                    changed |= ui
                                        .add(TextEdit::singleline(field).desired_width(58.0))
                                        .changed();
                                }
                                if ui
                                    .button(RichText::new(crate::i18n::t("Delete")).color(
                                        super::prompt::DESTRUCTIVE,
                                    ))
                                    .clicked()
                                {
                                    delete_index = Some(index);
                                }
                            });
                            if let Some(issues) = state.issues.get(index) {
                                for issue in issues {
                                    let label = match issue {
                                        OtoIssue::MissingSample(name)
                                        | OtoIssue::UnreadableSample(name) => {
                                            format!("{} ({name})", crate::i18n::t(issue.label()))
                                        }
                                        _ => crate::i18n::t(issue.label()).to_owned(),
                                    };
                                    ui.colored_label(super::prompt::DESTRUCTIVE, label);
                                }
                            }
                        });
                    }
                });
            if changed && state.rows != before_table {
                state.record_undo(before_table);
            }
            if let Some(index) = delete_index {
                let before = state.rows.clone();
                if index < state.rows.len() {
                    state.rows.remove(index);
                    state.record_undo(before);
                }
            }

            ui.add_space(6.0);
            let has_errors = oto_editor::has_issues(&state.issues);
            if has_errors {
                ui.colored_label(
                    super::prompt::DESTRUCTIVE,
                    crate::i18n::t("Fix the highlighted rows before saving"),
                );
            }
            ui.checkbox(
                &mut state.confirm,
                crate::i18n::t("I understand that saving overwrites oto.ini and creates oto.ini.bak"),
            );
            if let Some(error) = &state.save_error {
                ui.colored_label(super::prompt::DESTRUCTIVE, error);
            }
            ui.horizontal(|ui| {
                let can_save = state.confirm && !has_errors;
                if ui
                    .add_enabled(
                        can_save,
                        Button::new(crate::i18n::t("Save oto.ini")),
                    )
                    .clicked()
                {
                    save_requested = true;
                }
                if ui.button(crate::i18n::t("Cancel")).clicked() {
                    keep_open = false;
                }
            });
        });

    if modal.should_close() {
        keep_open = false;
    }

    if save_requested {
        let rows = to_oto_rows(&state.rows);
        match oto_editor::save_document(&state.root, &rows, state.encoding) {
            Ok(()) => {
                crate::synthesis::model_cache::invalidate_standard_cache();
                app.reload_voice();
                app.status = crate::i18n::t("oto.ini saved. The renderer now reads the updated file.").to_owned();
                keep_open = false;
            }
            Err(error) => {
                state.save_error = Some(crate::i18n::t(&error).to_owned());
                state.dirty = true;
            }
        }
    }

    if keep_open {
        ctx.data_mut(|data| data.insert_temp(Id::new(STATE_ID), state));
    }
}
