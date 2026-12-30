use super::widgets::{section, toggle_hint};
use crate::{app::App, i18n::t, updater::Phase};
use eframe::egui::Ui;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    if !super::search::include(ui, &[t("Updates"), t("Automatically install updates"),
        t("Check for Updates"), t("Current Version"), t("Latest Version"), t("Status")]) {
        return;
    }
    section(ui, t("Updates"));
    let mut automatic = crate::updater::auto_update_enabled();
    let before = automatic;
    toggle_hint(
        ui,
        t("Automatically install updates"),
        Some(t("When enabled, a new version downloads in the background and is installed silently after you close VokalEdit. When disabled, VokalEdit only checks for a new version.")),
        &mut automatic,
    );
    if automatic != before && let Err(error) = crate::updater::set_auto_update(automatic) {
        app.error = Some(error);
    }
    ui.add_space(4.0);
    row_value(ui, t("Current Version"), &format!("v{}", env!("CARGO_PKG_VERSION")));
    let (phase, busy) = crate::updater::current();
    if let Some(version) = phase.version() {
        row_value(ui, t("Latest Version"), &format!("v{version}"));
    }
    row_value(ui, t("Status"), &status_text(&phase));
    if let Phase::Downloading { downloaded, total, .. } = &phase {
        let fraction = if *total > 0 {
            (*downloaded as f32 / *total as f32).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let width = ui.available_width();
        crate::ui::theme::progress_bar(ui, fraction, width);
        ui.label(format!("{}%", (fraction * 100.0).round() as u32));
    }
    ui.add_space(6.0);
    let ready = matches!(phase, Phase::Ready { .. });
    let label = if busy {
        t("Checking for updates...")
    } else if ready {
        t("Update will be applied on next launch")
    } else {
        t("Check for Updates")
    };
    let width = ui.available_width();
    if ui
        .add_enabled(!busy && !ready, eframe::egui::Button::new(label).min_size(eframe::egui::vec2(width, 30.0)))
        .clicked()
    {
        crate::updater::request_manual_check();
    }
}

fn row_value(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(eframe::egui::RichText::new(label).color(crate::ui::theme::MUTED()));
        ui.add_space(8.0);
        ui.label(eframe::egui::RichText::new(value).color(crate::ui::theme::TEXT()));
    });
}

fn status_text(phase: &Phase) -> String {
    match phase {
        Phase::Idle => t("Not checked yet").to_owned(),
        Phase::Checking => t("Checking for updates...").to_owned(),
        Phase::UpToDate { latest, .. } => format!("{} (v{latest})", t("You are up to date")),
        Phase::Available { version, writable, .. } => {
            if *writable {
                format!("{}: v{version}", t("Update available"))
            } else {
                format!("{}: v{version} ({})", t("Update available"),
                    t("Install folder is not writable. Showing update available only."))
            }
        }
        Phase::Downloading { version, .. } => format!("v{version} {}", t("Downloading update")),
        Phase::Ready { version } => {
            format!("{} (v{version})", t("Update will be applied on next launch"))
        }
        Phase::Error(error) => format!("{}: {}", t("Update check failed"), crate::i18n::message(error)),
    }
}
