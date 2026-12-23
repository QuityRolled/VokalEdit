use crate::{app::App, ui::theme::*};
use eframe::egui::*;

const ERROR: Color32 = Color32::from_rgb(230, 139, 122);

/// Progress or outcome of the last install.
pub fn banner(app: &mut App, ui: &mut Ui) {
    let busy = app.library_install.busy();
    if !busy && app.library_install.results.is_empty() {
        return;
    }
    if busy {
        let progress = app.library_install.progress.clone();
        ui.horizontal(|ui| {
            ui.spinner();
            let label = progress
                .as_ref()
                .map(|progress| progress.label.clone())
                .unwrap_or_else(|| crate::i18n::t("Installing…").to_owned());
            ui.label(RichText::new(label).color(TEXT()));
            if let Some(progress) = progress {
                ui.add(
                    ProgressBar::new(progress.fraction.clamp(0.0, 1.0))
                        .desired_width(180.0)
                        .show_percentage(),
                );
            }
        });
    }
    let results = std::mem::take(&mut app.library_install.results);
    let mut open_folder = false;
    let mut clear = false;
    if !results.is_empty() && ui.button(crate::i18n::t("Clear")).clicked() {
        clear = true;
    }
    let failures: Vec<&String> = results.iter().filter_map(|result| result.as_ref().err()).collect();
    let collapsed = failures.len() > 2;
    for result in &results {
        match result {
            Ok(outcome) => {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(crate::lformat!("Installed {}", outcome.name)).color(GREEN));
                    if outcome.voice && ui.button(crate::i18n::t("Open Voicebank Folder")).clicked() {
                        open_folder = true;
                    }
                });
                for message in &outcome.messages {
                    ui.label(RichText::new(crate::i18n::message(message)).small().color(MUTED()));
                }
            }
            Err(error) if !collapsed => {
                ui.add(Label::new(RichText::new(crate::i18n::message(error)).color(ERROR)).wrap());
            }
            Err(_) => {}
        }
    }
    if collapsed {
        CollapsingHeader::new(RichText::new(crate::lformat!("{} packages failed", failures.len())).color(ERROR))
            .default_open(false)
            .show(ui, |ui| {
                for error in failures {
                    ui.add(Label::new(RichText::new(crate::i18n::message(error)).color(ERROR)).wrap());
                }
            });
    }
    if clear {
        app.library_install.results.clear();
    } else {
        app.library_install.results = results;
    }
    if open_folder {
        match crate::synthesis::install::voices_root() {
            Ok(root) => {
                if let Err(error) = rynthvx::platform::open_in_file_manager(&root) {
                    app.error = Some(error);
                }
            }
            Err(error) => app.error = Some(error),
        }
    }
    ui.add_space(16.0);
}
