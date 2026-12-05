//! Settings > Audio & MIDI: output device, format, buffer, monitor gain and MIDI input.

use super::widgets::*;
use crate::{
    app::App,
    synthesis::{
        audio::output::{self, Capabilities, DeviceEntry, OutputSettings},
        runtime::Runtime,
    },
};
use eframe::egui::*;
use std::sync::Arc;

const ERROR: Color32 = Color32::from_rgb(218, 142, 126);

/// Device lists, scanned when the page opens and when the audio system or device changes.
struct Devices {
    scanned_for: (String, String),
    hosts: Vec<&'static str>,
    outputs: Result<Vec<DeviceEntry>, String>,
    capabilities: Result<Capabilities, String>,
}
#[derive(Clone, Default)]
struct PageState {
    devices: Option<Arc<Devices>>,
    last_frame: u64,
}

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let id = Id::new("settings-audio-page");
    let mut state: PageState = ui.ctx().data_mut(|d| d.get_temp(id)).unwrap_or_default();
    let frame = ui.ctx().cumulative_frame_nr();
    let settings = &app.preferences.audio;
    let key = (settings.host.clone(), settings.device.clone());
    let reopened = state.last_frame + 1 < frame;
    if reopened || state.devices.as_ref().is_none_or(|d| d.scanned_for != key) {
        state.devices = Some(Arc::new(scan(settings, reopened || state.devices.is_none(), state.devices.as_deref())));
    }
    state.last_frame = frame;
    let devices = state.devices.clone().expect("scanned devices");

    let before = app.preferences.audio.clone();
    let audio = &mut app.preferences.audio;
    row(ui, crate::i18n::t("Master Monitor Gain"), |ui| {
        crate::ui::slider::value(
            ui,
            "master-monitor-gain",
            &mut audio.gain_db,
            f64::from(OutputSettings::MIN_GAIN_DB),
            f64::from(OutputSettings::MAX_GAIN_DB),
            0.0,
            0.5,
            " dB",
        );
    });
    section(ui, crate::i18n::t("Audio Output"));
    host_row(ui, audio, &devices);
    device_row(ui, audio, &devices);
    rate_row(ui, audio, &devices);
    buffer_row(ui, audio, &devices);
    if audio.host != before.host {
        audio.device.clear();
        audio.sample_rate = 0;
        audio.buffer_frames = 0;
    } else if audio.device != before.device {
        audio.sample_rate = 0;
    }
    if let Err(error) = &devices.capabilities {
        ui.colored_label(ERROR, crate::i18n::message(error));
    }
    if let Some(error) = app.synthesis.playback_error() {
        ui.colored_label(ERROR, crate::i18n::message(&error));
    }
    if app.preferences.audio != before {
        app.synthesis.configure_output(&app.preferences.audio);
    }

    section(ui, crate::i18n::t("MIDI Input"));
    midi_input(app, ui);
    ui.ctx().data_mut(|d| d.insert_temp(id, state));
}

#[derive(Clone, Default)]
struct MidiDevices {
    ports: Option<Result<Vec<String>, String>>,
    error: Option<String>,
    last_frame: u64,
}

fn midi_input(app: &mut App, ui: &mut Ui) {
    let id = Id::new("midi-input-devices");
    let mut devices: MidiDevices = ui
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
            .width(ui.available_width()).truncate()
            .selected_text(selected)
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
    if ui.button(crate::i18n::t("Refresh MIDI Devices")).clicked() {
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

fn scan(settings: &OutputSettings, full: bool, previous: Option<&Devices>) -> Devices {
    let hosts = previous.filter(|_| !full).map_or_else(output::hosts, |previous| previous.hosts.clone());
    let outputs = match previous.filter(|p| !full && p.scanned_for.0 == settings.host) {
        Some(previous) => previous.outputs.clone(),
        None => output::output_devices(&settings.host).map_err(|e| e.to_string()),
    };
    Devices {
        scanned_for: (settings.host.clone(), settings.device.clone()),
        hosts,
        outputs,
        capabilities: output::capabilities(settings).map_err(|e| e.to_string()),
    }
}

fn host_row(ui: &mut Ui, audio: &mut OutputSettings, devices: &Devices) {
    row(ui, crate::i18n::t("Audio System"), |ui| {
        let current = if audio.host.is_empty() {
            devices.hosts.first().copied().unwrap_or("")
        } else {
            audio.host.as_str()
        };
        let current = current.to_owned();
        crate::ui::theme::dropdown("settings-audio-system")
            .width(ui.available_width()).truncate()
            .selected_text(&current)
            .show_ui(ui, |ui| {
                for (index, host) in devices.hosts.iter().enumerate() {
                    // The default system is stored as empty so it follows the platform default.
                    let value = if index == 0 { String::new() } else { (*host).to_owned() };
                    ui.selectable_value(&mut audio.host, value, *host);
                }
            });
    });
}

fn device_row(ui: &mut Ui, audio: &mut OutputSettings, devices: &Devices) {
    let outputs = devices.outputs.as_deref().unwrap_or_default();
    let width = option_width(ui, std::iter::once(crate::i18n::t("System Default Output Device"))
        .chain(outputs.iter().map(|device| device.name.as_str())));
    row_sized(ui, crate::i18n::t("Output Device"), None, width.max(200.0), |ui| {
        let outputs = devices.outputs.as_deref().unwrap_or_default();
        let selected = if audio.device.is_empty() {
            crate::i18n::t("System Default Output Device").to_owned()
        } else {
            outputs
                .iter()
                .find(|d| d.id == audio.device)
                .map(|d| d.name.clone())
                .unwrap_or_else(|| crate::i18n::t("Not connected (using system default)").to_owned())
        };
        crate::ui::theme::dropdown("settings-output-device")
            .width(ui.available_width()).truncate()
            .selected_text(selected)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut audio.device, String::new(), crate::i18n::t("System Default Output Device"));
                for device in outputs {
                    ui.selectable_value(&mut audio.device, device.id.clone(), &device.name);
                }
            }).response.into()
    });
}

fn rate_row(ui: &mut Ui, audio: &mut OutputSettings, devices: &Devices) {
    row(ui, crate::i18n::t("Sample Rate"), |ui| {
        let caps = devices.capabilities.as_ref().ok();
        let default = caps.map_or(crate::i18n::t("Device Default").to_owned(), |c| {
            crate::lformat!("Device Default ({} Hz)", c.default_rate)
        });
        let selected = if audio.sample_rate == 0 { default.clone() } else { format!("{} Hz", audio.sample_rate) };
        crate::ui::theme::dropdown("settings-sample-rate")
            .width(ui.available_width()).truncate()
            .selected_text(selected)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut audio.sample_rate, 0, default);
                for rate in caps.map(|c| c.rates.as_slice()).unwrap_or_default() {
                    ui.selectable_value(&mut audio.sample_rate, *rate, format!("{rate} Hz"));
                }
            });
    });
}

fn buffer_row(ui: &mut Ui, audio: &mut OutputSettings, devices: &Devices) {
    row(ui, crate::i18n::t("Buffer Size (Samples)"), |ui| {
        let range = devices.capabilities.as_ref().ok().and_then(|c| c.buffer);
        let automatic = crate::lformat!("Automatic ({})", output::AUTO_BUFFER);
        let selected = if audio.buffer_frames == 0 { automatic.clone() } else { audio.buffer_frames.to_string() };
        crate::ui::theme::dropdown("settings-buffer-size")
            .width(ui.available_width()).truncate()
            .selected_text(selected)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut audio.buffer_frames, 0, automatic);
                for size in output::BUFFER_SIZES {
                    if range.is_none_or(|(min, max)| (min..=max).contains(&size)) {
                        ui.selectable_value(&mut audio.buffer_frames, size, size.to_string());
                    }
                }
            });
    });
}
