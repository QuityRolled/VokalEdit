use super::widgets::{row, section, toggle_hint};
use crate::{app::App, midi::recording::Quantization, synthesis::runtime::Runtime};
use eframe::egui::*;

#[derive(Clone, Default)]
struct Devices {
    ports: Option<Result<Vec<String>, String>>,
    error: Option<String>,
    last_frame: u64,
}

pub(super) fn midi_input(app: &mut App, ui: &mut Ui) {
    let id = Id::new("midi-input-devices");
    let mut devices: Devices = ui
        .ctx()
        .data_mut(|data| data.get_temp(id))
        .unwrap_or_default();
    let frame = ui.ctx().cumulative_frame_nr();
    if devices.ports.is_none() || frame > devices.last_frame + 1 {
        devices.ports = Some(Runtime::midi_inputs());
    }
    devices.last_frame = frame;
    let before = app.preferences.midi_input.clone();
    row(ui, crate::i18n::t("MIDI Input Device"), |ui| {
        let ports = devices.ports.as_ref().and_then(|ports| ports.as_ref().ok());
        let selected = if before.is_empty() {
            crate::i18n::t("Off").to_owned()
        } else if ports.is_some_and(|ports| ports.contains(&before)) {
            before.clone()
        } else {
            format!("{before} (not connected)")
        };
        crate::ui::theme::dropdown("settings-midi-input")
            .width(ui.available_width())
            .selected_text(selected)
            .truncate()
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut app.preferences.midi_input,
                    String::new(),
                    crate::i18n::t("Off"),
                );
                if let Some(ports) = ports {
                    for port in ports {
                        ui.selectable_value(&mut app.preferences.midi_input, port.clone(), port);
                    }
                }
            });
    });
    if ui.button(crate::i18n::t("Refresh MIDI devices")).clicked() {
        devices.ports = Some(Runtime::midi_inputs());
    }
    if app.preferences.midi_input != before {
        app.stop_midi_recording(false);
        devices.error = app
            .synthesis
            .set_midi_input(&app.preferences.midi_input)
            .err();
    }
    if let Some(Err(error)) = &devices.ports {
        ui.colored_label(crate::ui::theme::MUTED(), error);
    }
    if let Some(error) = &devices.error {
        ui.colored_label(crate::ui::theme::MUTED(), error);
    }
    ui.ctx().data_mut(|data| data.insert_temp(id, devices));
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    section(ui, "MIDI");
    midi_input(app, ui);
    section(ui, crate::i18n::t("When Recording Finishes"));
    row(ui, crate::i18n::t("Quantize Recorded Notes"), |ui| {
        let selected = app.preferences.recording_quantization.label();
        crate::ui::theme::dropdown("recording-quantization")
            .width(ui.available_width())
            .selected_text(crate::i18n::t(selected))
            .show_ui(ui, |ui| {
                for mode in Quantization::ALL {
                    ui.selectable_value(
                        &mut app.preferences.recording_quantization,
                        mode,
                        crate::i18n::t(mode.label()),
                    );
                }
            });
    });
    toggle_hint(
        ui,
        crate::i18n::t("Overwrite Existing Notes"),
        Some(crate::i18n::t(
            "Replace existing notes within the recorded interval. Notes outside it are kept.",
        )),
        &mut app.preferences.recording_overwrite,
    );
    ui.add_space(12.0);
    ui.label(crate::i18n::t("Select a note track, place the playhead, then press Record or R. Press Record, Space, or Stop to finish."));
}
