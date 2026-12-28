//! Separate Install Voicebank flow: package file or extracted folder, plus the prompt to
//! extract bundled v2 neural models into the common shared-models folder.

use crate::{app::App, i18n::t, ui::theme::*};
use eframe::egui::*;

const WARNING: Color32 = Color32::from_rgb(240, 192, 132);

/// Opens the shared chooser ("package file" or "extracted folder").
pub fn choose_package(app: &mut App) {
    if !app.library_install.busy() {
        app.library_install.choose = true;
    }
}

/// The chooser and the bundled-model question, drawn over the active screen.
pub fn dialog(app: &mut App, ctx: &Context) {
    if app.library_install.choose {
        let mut action = None;
        let modal = Modal::new(Id::new("voicebank-install-choose"))
            .frame(Frame::new().fill(DIALOG()).stroke(Stroke::new(1.0, DIALOG_BORDER())).corner_radius(crate::ui::theme::PANEL_RADIUS).inner_margin(22))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new(t("Install Voicebank")).strong().color(TEXT()));
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new(t("Choose a Synthesizer V or Synthesizer V Flat package, or an already extracted voicebank folder. No Dreamtonics installer is needed.")).color(MUTED())).wrap());
                ui.add_space(12.0);
                if ui.button(t("Package File (.svpk, .sfpk, .sfpks, .zip)…")).clicked() {
                    action = Some(0);
                }
                if ui.button(t("Extracted Voicebank Folder…")).clicked() {
                    action = Some(1);
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(t("Cancel")).clicked() {
                        action = Some(2);
                    }
                });
            });
        if modal.should_close() && action.is_none() {
            action = Some(2);
        }
        match action {
            Some(0) => {
                app.library_install.choose = false;
                let picked = crate::platform::dialogs::FileDialog::new()
                    .set_title(t("Install Voicebank"))
                    .add_filter(t("Synthesizer V voicebank"), &["svpk", "sfpk", "sfpks", "zip"])
                    .pick_file();
                if let Some(path) = picked {
                    app.begin_voicebank_install(path, ctx);
                }
            }
            Some(1) => {
                app.library_install.choose = false;
                let picked = crate::platform::dialogs::FileDialog::new()
                    .set_title(t("Install Voicebank Folder"))
                    .pick_folder();
                if let Some(path) = picked {
                    app.begin_voicebank_install(path, ctx);
                }
            }
            Some(_) => app.library_install.choose = false,
            None => {}
        }
    }

    let Some(prompt) = app.library_install.prompt.clone() else {
        return;
    };
    let inspection = &prompt.inspection;
    let mut choice: Option<Option<bool>> = None;
    let modal = Modal::new(Id::new("voicebank-install-models"))
        .frame(Frame::new().fill(DIALOG()).stroke(Stroke::new(1.0, DIALOG_BORDER())).corner_radius(crate::ui::theme::PANEL_RADIUS).inner_margin(22))
        .show(ctx, |ui| {
            ui.set_width(500.0);
            ui.label(RichText::new(crate::lformat!("Install {} — bundled models found", inspection.name)).strong().color(TEXT()));
            if let Some(version) = &inspection.version {
                ui.label(RichText::new(crate::lformat!("Version: {}", version)).color(MUTED()));
            }
            if !inspection.characters.is_empty() {
                ui.label(RichText::new(crate::lformat!("Characters: {}", inspection.characters.join(" · "))).color(MUTED()));
            }
            ui.add_space(8.0);
            ui.add(Label::new(RichText::new(t("This voicebank package contains neural models. You can extract them into the common shared-models folder so other voices can use them.")).color(TEXT())).wrap());
            ui.add_space(6.0);
            for model in &inspection.models {
                let role = t(model.role.as_deref().unwrap_or("model"));
                ui.label(RichText::new(format!("• {} ({})", model.path, role)).small().color(MUTED()));
            }
            ui.add_space(6.0);
            ui.label(RichText::new(crate::lformat!("Destination: {}", inspection.models_folder.display())).small().color(MUTED()));
            if !inspection.existing_models.is_empty() {
                ui.add_space(4.0);
                ui.add(Label::new(RichText::new(crate::lformat!("Existing models will be updated from the package: {}", inspection.existing_models.join(", "))).small().color(WARNING)).wrap());
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button(t("Extract Models and Install")).clicked() {
                    choice = Some(Some(true));
                }
                if ui.button(t("Install Voicebank Only")).clicked() {
                    choice = Some(Some(false));
                }
                if ui.button(t("Cancel")).clicked() {
                    choice = Some(None);
                }
            });
        });
    if modal.should_close() && choice.is_none() {
        choice = Some(None);
    }
    if let Some(choice) = choice {
        match choice {
            Some(extract) => app.confirm_voicebank_models(extract, ctx),
            None => app.library_install.prompt = None,
        }
    }
}

