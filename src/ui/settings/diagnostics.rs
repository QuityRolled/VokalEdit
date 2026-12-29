use super::widgets::{section, toggle, toggle_hint};
use crate::{app::App, i18n::t, updater::Phase};
use eframe::egui::Ui;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    if super::search::include(ui, &[t("Synthesis Status"), t("Enable Synthesis Logging"),
        t("Open Log Folder"), t("Copy Visible Log"), t("Copy Pipeline Snapshot"),
        t("Save Pipeline Snapshot..."), t("Full Pipeline Snapshot"), "RVP file association"]) {
        crate::ui::pipeline_diagnostics::show(app, ui);
        if let Some(Err(error)) = rynthvx::platform::file_association::status() {
            ui.colored_label(eframe::egui::Color32::LIGHT_RED,
                crate::lformat!("RVP file association: {error}"));
        }
        ui.separator();
    }
    let mut experiments = app.synthesis.library.settings.experiments;
    let before = experiments;
    section(ui, t("GRU_OVERRIDE"));
    toggle(
        ui,
        t("GRU_OVERRIDE_ENABLE"),
        &mut experiments.zero_gru_weights,
    );
    if experiments != before {
        app.synthesis.set_experiments(experiments);
    }

    let mut instruments = app.synthesis.library.settings.instruments.clone();
    let before = instruments.clone();
    section(ui, t("DNNI_V4_SIGNATURES"));
    toggle(
        ui,
        t("DNNI_V4_SIGNATURES_ACCEPT_ANY"),
        &mut instruments.accept_any_v4_signature,
    );
    if instruments != before {
        app.synthesis.set_instrument_settings(instruments);
    }
    if super::search::include(ui, &[t("Updates"), t("Automatically install updates"),
        t("Check for Updates"), t("Current Version"), t("Latest Version"), t("Status")]) {
        updates(app, ui);
    }
    if !super::search::active(ui) && let Some(error) = app.synthesis.library.settings_error() {
        ui.colored_label(
            eframe::egui::Color32::LIGHT_RED,
            crate::i18n::message(error),
        );
    }
}

fn updates(app: &mut App, ui: &mut Ui) {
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
    if ui.add_enabled(!busy && !ready, eframe::egui::Button::new(label)).clicked() {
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
