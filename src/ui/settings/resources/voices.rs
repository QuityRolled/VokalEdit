use super::layout::{FolderRow, RowAction, folder_row, section, text_button};
use crate::{app::App, i18n::t};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let can_rescan = !app.synthesis.library.is_scanning() && app.synthesis.library.settings.has_databases();
    let (mut add, mut rescan) = (false, false);
    let open = section(ui, "voices", t("Voices"), true, |ui| {
        add = text_button(ui, t("+ Add Folder"), true);
        rescan = text_button(ui, t("Rescan"), can_rescan);
    });
    if add {
        crate::ui::voice_library::add_source(app);
    }
    if rescan {
        app.synthesis.rescan_voices();
    }
    if !open {
        return;
    }
    if let Ok(root) = crate::synthesis::install::voices_root()
        && let Some(RowAction::Show) = folder_row(ui, FolderRow { is_default: true, ..FolderRow::new(&root) })
    {
        super::reveal(app, &root);
    }
    let mut paths = app.synthesis.library.settings.voice_folders();
    let mut changed = false;
    let mut remove = None;
    for (index, path_entry) in paths.iter_mut().enumerate() {
        match folder_row(ui, FolderRow::new(path_entry.as_path())) {
            Some(RowAction::Show) => super::reveal(app, path_entry.as_path()),
            Some(RowAction::Change) => {
                if let Some(path) = super::pick_folder(Some(path_entry.as_path())) {
                    *path_entry = path;
                    changed = true;
                }
            }
            Some(RowAction::Remove) => remove = Some(index),
            None => {}
        }
    }
    if let Some(index) = remove {
        paths.remove(index);
        changed = true;
    }
    if changed {
        app.synthesis.set_voice_sources(paths);
    }

    ui.add_space(8.0);
    ui.label(RichText::new(t("Shared Models Folder")).strong());
    ui.label(RichText::new(t(
        "Flat and non-Flat voices use acoustic, duration, f0 and vocoder models from this folder when the bank does not contain them. Files are not copied into the bank.",
    )).small().weak());
    let configured = app.synthesis.library.settings.models_folder.clone();
    let effective = app.synthesis.library.settings.resolved_models_folder();
    let mut change = false;
    let mut clear = false;
    if let Some(path) = configured.as_deref().filter(|path| path.is_dir()).or(effective.as_deref()) {
        match folder_row(ui, FolderRow::new(path)) {
            Some(RowAction::Show) => super::reveal(app, path),
            Some(RowAction::Change) => change = true,
            Some(RowAction::Remove) => clear = true,
            None => {}
        }
        if configured.is_none() {
            ui.label(RichText::new(t("Found automatically")).small().weak());
        }
    } else {
        ui.label(RichText::new(t("No shared models folder selected.")).small().weak());
    }
    if text_button(ui, t("Install Voicebank…"), true) {
        crate::ui::voicebank_install::choose_package(app);
        ui.ctx().request_repaint();
    }
    if text_button(ui, t("Choose Models Folder…"), true) {
        change = true;
    }
    if configured.is_some() && text_button(ui, t("Clear Models Folder"), true) {
        clear = true;
    }
    if change {
        if let Some(path) = super::pick_folder(effective.as_deref()) {
            app.synthesis.set_models_folder(Some(path));
        }
    } else if clear {
        app.synthesis.set_models_folder(None);
    }
}
