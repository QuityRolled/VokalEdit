use super::{item, recent_menu};
use crate::app::{App, FileAction, MidiImportMode};
use eframe::egui::*;

pub(super) fn menu(app: &mut App, ui: &mut Ui, ctx: &Context) {
    if item(ui, crate::i18n::t("New"), "Ctrl+N", true) {
        app.request_file(FileAction::New, ctx);
    }
    if item(ui, crate::i18n::t("Open..."), "Ctrl+O", true) {
        app.request_file(FileAction::Open, ctx);
    }
    recent_menu(app, ui, ctx);
    ui.separator();
    if item(ui, crate::i18n::t("Save"), "Ctrl+S", true) {
        app.save_project(false);
    }
    if item(ui, crate::i18n::t("Save As..."), "Ctrl+Shift+S", app.can_save_project_as()) {
        app.save_project(true);
    }
    ui.separator();
    if item(ui, crate::i18n::t("Import..."), "Ctrl+Shift+I", true) {
        app.request_file(FileAction::ImportMidi, ctx);
    }
    if item(ui, crate::i18n::t("Import as Tracks..."), "", true) {
        app.begin_midi_import(MidiImportMode::Tracks, ctx);
    }
    if item(ui, crate::i18n::t("Import Audio..."), "", true) {
        app.import_audio(None, ctx);
    }
    export_menu(app, ui);
    ui.separator();
    if item(ui, crate::i18n::t("Open Recovery Folder"), "", true) {
        app.open_recovery_folder();
    }
}

fn export_menu(app: &mut App, ui: &mut Ui) {
    ui.menu_button(crate::i18n::t("Export"), |ui| {
        if item(ui, crate::i18n::t("Render Panel (Export as Audio)"), "", true) {
            app.open_render_panel();
        }
        if item(ui, crate::i18n::t("Export as Midi..."), "", true) {
            app.export_midi();
        }
        let can_ust = app.can_export_current_group_ust();
        if item(ui, crate::i18n::t("Export current group as UST..."), "", can_ust) {
            app.export_current_group_ust();
        }
    });
}
