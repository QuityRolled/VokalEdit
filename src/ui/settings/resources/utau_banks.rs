use super::layout::{section, text_button};
use crate::{app::App, i18n::t};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let scanning = app.utau_scan.is_some();
    let installing = app.installing_utau_bank();
    let busy = scanning || installing;
    let has_entries = !app.synthesis.library.settings.utau_banks.is_empty()
        || !app.synthesis.library.settings.utau_scan_folders.is_empty();
    let (mut scan, mut rescan, mut cancel, mut install) = (false, false, false, false);
    let open = section(ui, "utau-banks", t("Sound Banks"), true, |ui| {
        scan = text_button(ui, t("Scan UTAU folder"), !busy);
        install = text_button(ui, t("Install bank from ZIP..."), !busy);
        if busy {
            cancel = text_button(ui, t("Cancel"), true);
        }
        rescan = text_button(ui, t("Rescan"), !busy && has_entries);
    });
    if scan {
        if let Some(path) = super::pick_folder(None) {
            app.start_utau_scan(path, true);
        }
    }
    if install {
        app.pick_utau_zip();
    }
    if rescan {
        app.rescan_utau_banks();
    }
    if cancel {
        app.cancel_utau_scan();
        app.cancel_utau_install();
    }
    if !open {
        return;
    }

    ui.label(
        RichText::new(t(
            "Folders with oto.ini are listed as UTAU banks. The list is kept between launches.",
        ))
        .small()
        .weak(),
    );

    // Default destination for "Install bank from ZIP...".
    let (folder_label, configured) = app.utau_install_destination_label();
    let (mut change_folder, mut reset_folder) = (false, false);
    ui.horizontal(|ui| {
        ui.label(RichText::new(t("UTAU install folder")).small().weak());
        ui.add(
            Label::new(RichText::new(folder_label).small())
                .truncate(),
        );
        if ui
            .add_enabled(!busy, Button::new(t("Change…")).small())
            .clicked()
        {
            change_folder = true;
        }
        if configured
            && ui
                .add_enabled(!busy, Button::new(t("Reset")).small())
                .clicked()
        {
            reset_folder = true;
        }
    });
    if change_folder {
        app.pick_utau_install_folder();
    }
    if reset_folder {
        app.set_utau_install_folder(None);
    }

    if let Some(progress) = app.utau_scan_progress() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(format!(
                "{} — {} · {} · {}",
                t("Scanning folders…"),
                progress.inspected_dirs,
                progress.banks_found,
                progress.skipped
            ));
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    if let Some(progress) = app.utau_install_progress() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(format!(
                "{} {} / {}",
                t("Installing UTAU bank…"),
                progress.done,
                progress.total
            ));
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }

    let banks = app.synthesis.library.settings.utau_banks.clone();
    if banks.is_empty() {
        if !busy {
            ui.label(RichText::new(t("No UTAU banks scanned yet.")).small().weak());
        }
        return;
    }

    let mut reload = None;
    let mut remove = None;
    ui.add_space(4.0);
    ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
        for bank in &banks {
            Frame::new()
                .stroke(Stroke::new(1.0, crate::ui::theme::DIVIDER()))
                .corner_radius(4)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&bank.name).strong());
                        ui.label(
                            RichText::new(bank.bank_type.label())
                                .small()
                                .color(crate::ui::theme::MUTED()),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add_enabled(!busy, Button::new(t("Remove from list")).small()).clicked() {
                                remove = Some(bank.path.clone());
                            }
                            if ui.add_enabled(!busy, Button::new(t("Rescan")).small()).clicked() {
                                reload = Some(bank.path.clone());
                            }
                        });
                    });
                    let languages = if bank.languages.is_empty() {
                        "-".to_owned()
                    } else {
                        bank.languages.join(", ")
                    };
                    ui.label(
                        RichText::new(format!(
                            "{} .wav · {} alias · {}",
                            bank.sample_count, bank.alias_count, languages
                        ))
                        .small(),
                    );
                    ui.add(
                        Label::new(
                            RichText::new(bank.path.display().to_string())
                                .small()
                                .weak(),
                        )
                        .truncate(),
                    )
                    .on_hover_text(bank.path.display().to_string());
                });
            ui.add_space(4.0);
        }
    });

    if let Some(path) = reload {
        app.rescan_utau_bank(&path);
    }
    if let Some(path) = remove {
        app.remove_utau_bank(&path);
    }
}
