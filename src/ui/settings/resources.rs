mod advanced;
mod instruments;
mod layout;
mod models;
mod phoneme;
mod voices;

use crate::app::App;
use eframe::egui::*;
use std::path::{Path, PathBuf};

pub(super) fn title_actions(app: &mut App, ui: &mut Ui, available: Rect) {
    if !available.is_positive() {
        return;
    }
    let label = crate::i18n::t("Open Product Manager ↗");
    let text_width = ui
        .painter()
        .layout_no_wrap(
            label.to_owned(),
            TextStyle::Button.resolve(ui.style()),
            ui.visuals().text_color(),
        )
        .size()
        .x;
    let width = (text_width + 2.0 * ui.spacing().button_padding.x).min(available.width());
    let rect = Rect::from_center_size(
        pos2(available.right() - width * 0.5, available.center().y),
        vec2(width, 28.0),
    );
    if ui.put(rect, Button::new(label).truncate()).clicked() {
        app.voice_manager = true;
        app.settings = false;
    }
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    use super::search::{active, group};
    use crate::i18n::t;
    if active(ui) {
        group(ui, &[t("Open Product Manager ↗")], |ui| {
            if ui.button(t("Open Product Manager ↗")).clicked() {
                app.voice_manager = true;
                app.settings = false;
            }
        });
    }
    let add = t("+ Add Folder");
    let rescan = t("Rescan");
    group(ui, &[t("Voices"), add, rescan, "voicebank"], |ui| {
        voices::show(app, ui)
    });
    group(
        ui,
        &[
            t("R2 STD Pitch Model"),
            "f0.dnni",
            "Standard",
            "Synthesizer V Studio Flat",
        ],
        |ui| {
            pitch_model(app, ui);
        },
    );
    group(ui, &[t("Phoneme Data"), add], |ui| phoneme::show(app, ui));
    group(
        ui,
        &[
            t("Instruments"),
            add,
            rescan,
            t("Room Pack"),
            t("Offline Performance (Experimental)"),
        ],
        |ui| instruments::show(app, ui),
    );
    group(ui, &[t("Pronunciation Models"), add, rescan], |ui| {
        models::show(app, ui)
    });
    group(
        ui,
        &[
            t("Advanced Overrides"),
            t("Phoneme Data per Version"),
            t("Conversion BIN"),
            t("Force Unified Phoneme Data for Legacy Voices"),
            t("DUR Key (R3)"),
            t("Auxiliary Key"),
        ],
        |ui| advanced::show(app, ui),
    );
}

fn pitch_model(app: &mut App, ui: &mut Ui) {
    use crate::{i18n::t, synthesis::voice::standard};
    use layout::{OverrideAction, override_control};

    super::widgets::row(ui, t("R2 STD Pitch Model"), |ui| {
        let current = app.synthesis.library.settings.r2_std_pitch_model.as_deref();
        match override_control(ui, current) {
            Some(OverrideAction::Pick) => {
                let Some(path) = rfd::FileDialog::new()
                    .set_title(t("R2 STD Pitch Model"))
                    .add_filter("f0.dnni", &["dnni"])
                    .pick_file()
                else {
                    return;
                };
                match standard::validate_pitch(&path) {
                    Ok(_) => app.synthesis.set_r2_std_pitch_model(Some(path)),
                    Err(error) => app.error = Some(error.to_string()),
                }
            }
            Some(OverrideAction::Clear) => app.synthesis.set_r2_std_pitch_model(None),
            None => {}
        }
    });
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
