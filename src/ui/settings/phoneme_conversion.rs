use super::widgets::{row, section, toggle};
use crate::{
    app::App,
    i18n::t,
    ui::icons::{Icon, IconButton},
};
use eframe::egui::{Label, Ui};

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    section(ui, t("Phoneme conversion"));
    ui.label(t("Compatible voices use phoneme conversion automatically when unified phoneme data is available."));

    let mut settings = app.synthesis.library.settings.experiments;
    let before = settings;
    toggle(
        ui,
        t("Force unified phoneme data for legacy voices"),
        &mut settings.phone_conversion,
    );
    if settings != before {
        app.synthesis.set_experiments(settings);
    }

    let path = app.synthesis.library.settings.phone_conversion.clone();
    row(ui, t("Conversion BIN override"), |ui| {
        if ui.button(t("ROCOFLEX_BROWSE")).clicked() {
            let mut dialog = rfd::FileDialog::new().add_filter("BIN", &["bin"]);
            if let Some(parent) = path.as_deref().and_then(std::path::Path::parent) {
                dialog = dialog.set_directory(parent);
            }
            if let Some(replacement) = dialog.pick_file() {
                app.synthesis.set_phone_conversion(Some(replacement));
            }
        }
        if let Some(file) = &path {
            if ui
                .add(IconButton::new(Icon::Close, t("VOICE_LAB_CLEAR_DONOR")))
                .clicked()
            {
                app.synthesis.set_phone_conversion(None);
            }
            ui.add(
                Label::new(
                    file.file_name()
                        .unwrap_or(file.as_os_str())
                        .to_string_lossy(),
                )
                .truncate(),
            )
            .on_hover_text(file.display().to_string());
        } else {
            ui.label(t("Automatic"));
        }
    });
}
