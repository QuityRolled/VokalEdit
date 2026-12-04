mod advanced;
mod instruments;
mod layout;
mod phoneme;
mod voices;

use crate::app::App;
use eframe::egui::*;
use std::path::{Path, PathBuf};

pub(super) fn title(app: &mut App, ui: &mut Ui, label: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).font(super::settings_font(15.0)));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.button(crate::i18n::t("Open Product Manager ↗")).clicked() {
                app.voice_manager = true;
                app.settings = false;
            }
        });
    });
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    voices::show(app, ui);
    phoneme::show(app, ui);
    instruments::show(app, ui);
    advanced::show(app, ui);
}

fn reveal(app: &mut App, path: &Path) {
    if let Err(error) = rynthvx::platform::open_in_file_manager(path) {
        app.error = Some(error);
    }
}

fn pick_folder(start: Option<&Path>) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new();
    match start {
        Some(path) => dialog.set_directory(path),
        None => dialog,
    }
    .pick_folder()
}
