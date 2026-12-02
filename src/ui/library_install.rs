use crate::{app::App, ui::theme::*};
use eframe::egui::*;

const ERROR: Color32 = Color32::from_rgb(230, 139, 122);

/// Drop hint plus the progress or outcome of the last drag-and-drop install.
pub fn banner(app: &App, ui: &mut Ui) {
    let install = &app.library_install;
    if install.busy() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(RichText::new(crate::i18n::t("Installing…")).color(TEXT()));
        });
    } else if install.results.is_empty() {
        ui.label(
            RichText::new(crate::i18n::t(
                "Drop .sfpk voice packages, .dnni models, or their folders here to install them.",
            ))
            .color(MUTED()),
        );
    }
    for result in &install.results {
        match result {
            Ok(name) => ui.label(RichText::new(crate::lformat!("Installed {}", name)).color(GREEN)),
            Err(error) => ui.label(RichText::new(crate::i18n::message(error)).color(ERROR)),
        };
    }
    ui.add_space(16.0);
}
