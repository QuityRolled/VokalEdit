use super::widgets::*;
use crate::{app::App, ui::state::Column};
use eframe::egui::*;

pub(super) fn general(app: &mut App, ui: &mut Ui) {
    toggle(ui, crate::i18n::t("Enable local agent bridge"), &mut app.preferences.agent_bridge);
    row(ui, crate::i18n::t("Interface Language"), |ui| {
        crate::ui::theme::dropdown("interface-language").width(ui.available_width())
            .selected_text(app.preferences.language.name()).show_ui(ui,|ui| {
                for language in crate::i18n::Language::ALL {
                    if ui.selectable_value(&mut app.preferences.language,language,language.name()).changed() {
                        crate::i18n::set_language(language);
                    }
                }
            });
    });
    row(ui, crate::i18n::t("Default initial track"), |ui| {
        crate::ui::theme::dropdown("default-initial-track")
            .width(ui.available_width())
            .selected_text(crate::i18n::t(if app.preferences.default_instrument_track { "Instrument Track" } else { "Voice track" }))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.preferences.default_instrument_track, false, crate::i18n::t("Voice track"));
                ui.selectable_value(&mut app.preferences.default_instrument_track, true, crate::i18n::t("Instrument Track"));
            });
    });
    row(ui, crate::i18n::t("Interface Scaling"), |ui| {
        let id = ui.make_persistent_id("zoom-draft");
        let mut percent = ui
            .ctx()
            .data_mut(|data| data.get_temp::<f32>(id))
            .unwrap_or(app.preferences.zoom * 100.0);
        let response = crate::ui::slider::value(ui,"zoom",&mut percent,25.,200.,super::Preferences::default().zoom*100.,5.,"%");
        if response.drag_stopped() || response.changed() && !response.dragged() {
            app.preferences.zoom = percent / 100.0;
        }
        if response.dragged() {
            ui.ctx().data_mut(|data| data.insert_temp(id, percent));
        } else {
            ui.ctx().data_mut(|data| data.remove::<f32>(id));
        }
    });
    fixed(
        ui,
        crate::i18n::t("Graphics Rendering"),
        "Direct3D 12",
        crate::i18n::t("GPU rendering is active; switching rendering backends is not implemented"),
    );
    section(ui, crate::i18n::t("Help and Guidance"));
    toggle(ui, crate::i18n::t("Show Status Bar"), &mut app.preferences.show_status_bar);
    toggle(ui, crate::i18n::t("Show Control Hints"), &mut app.preferences.control_hints);
    section(ui, crate::i18n::t("Workspace"));
    row(ui, crate::i18n::t("Tool Panel Width"), |ui| {
        crate::ui::slider::value(ui,"panel-width",&mut app.view.panel_width,140.,420.,crate::ui::state::ViewState::default().panel_width,1.," px");
    });
    row(ui, crate::i18n::t("Layout"), |ui| {
        if ui.button(crate::i18n::t("Reset Workspace Layout")).clicked() {
            app.view = Default::default();
        }
    });
    section(ui, "Rocoflex");
    row(ui, crate::i18n::t("ROCOFLEX_EXECUTABLE"), |ui| {
        let status = crate::ui::rocoflex::status(app).to_owned();
        if ui.button(crate::i18n::t("ROCOFLEX_BROWSE")).clicked() {
            crate::ui::rocoflex::choose_executable(app, ui.ctx());
        }
        if ui.add_enabled(crate::ui::rocoflex::can_unload(app), Button::new(crate::i18n::t("ROCOFLEX_UNLOAD"))).clicked() {
            crate::ui::rocoflex::unload(app, ui.ctx());
        }
        ui.add(Label::new(status).truncate());
    });
    if let Some(error) = crate::ui::rocoflex::diagnostic(app) {
        ui.label(RichText::new(crate::i18n::message(error)).color(crate::ui::theme::MUTED()));
    }
}

pub(super) fn editing(app: &mut App, ui: &mut Ui) {
    section(ui, crate::i18n::t("Piano Roll"));
    row(ui, crate::i18n::t("Semitone Row Height"), |ui| {
        crate::ui::slider::value(ui,"row-height",&mut app.view.row_height,12.,36.,crate::ui::state::ViewState::default().row_height,1.," px");
    });
    toggle(ui, crate::i18n::t("Snap Notes to Grid"), &mut app.view.snap);
    row(ui, crate::i18n::t("Grid Resolution"), |ui| {
        crate::ui::theme::dropdown("settings-grid")
            .width(ui.available_width())
            .selected_text(crate::lformat!("1/{} note", app.view.grid))
            .show_ui(ui, |ui| {
                for value in [4, 8, 16, 32, 64, 128] {
                    ui.selectable_value(&mut app.view.grid, value, crate::lformat!("1/{value} note"));
                }
            });
    });
    toggle(ui, crate::i18n::t("Triplet Grid"), &mut app.view.triplet);
    section(ui, crate::i18n::t("Display"));
    toggle(ui, crate::i18n::t("Show Pitch Curve"), &mut app.show_pitch);
    toggle(ui, crate::i18n::t("Show Waveform"), &mut app.show_waveform);
    toggle(ui, crate::i18n::t("Arrangement Above Piano Roll"), &mut app.view.arrangement_first);
    toggle(ui, crate::i18n::t("Show Tempo and Time Signature Tracks"), &mut app.show_time_tracks);
    toggle_hint(
        ui,
        crate::i18n::t("Show Silence Indicators"),
        Some(crate::i18n::t(
            "Highlight the small gaps between notes to make them easier to spot.",
        )),
        &mut app.preferences.show_silence_indicators,
    );
    toggle(ui, crate::i18n::t("Automatically Detect Tempo After Importing Audio"), &mut app.preferences.auto_detect_tempo);
    section(ui, crate::i18n::t("Decorations"));
    toggle(ui, crate::i18n::t("Show Character Image"), &mut app.preferences.display_background_image);
    row(ui, crate::i18n::t("Image Transparency"), |ui| {
        let mut percent=app.preferences.background_transparency*100.;
        if crate::ui::slider::value(ui,"artwork-opacity",&mut percent,0.,100.,super::Preferences::default().background_transparency*100.,10.,"%").changed() {
            app.preferences.background_transparency=percent/100.;
        }
    });
}

pub(super) fn recording(ui: &mut Ui) {
    fixed(ui, crate::i18n::t("Recording Input Device"), crate::i18n::t("Disabled"), crate::i18n::t("Recording is not implemented"));
    fixed(ui, crate::i18n::t("Recording Channels"), crate::i18n::t("Disabled"), crate::i18n::t("Recording is not implemented"));
    section(ui, crate::i18n::t("Record"));
}

pub(super) fn rendering(app: &mut App, ui: &mut Ui) {
    section(ui, crate::i18n::t("Audio Export"));
    row(ui, crate::i18n::t("Audio converter (FFmpeg)"), |ui| {
        if let Some(path) = &app.synthesis.library.settings.audio_converter {
            ui.add(Label::new(path.display().to_string()).wrap());
        } else {
            ui.weak(crate::i18n::t("Find automatically"));
        }
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::t("Choose file…")).clicked()
                && let Some(path) = rfd::FileDialog::new().set_title("FFmpeg").pick_file() {
                app.synthesis.set_audio_converter(Some(path));
            }
            if app.synthesis.library.settings.audio_converter.is_some()
                && ui.button(crate::i18n::t("Find automatically")).clicked() {
                app.synthesis.set_audio_converter(None);
            }
        });
    });
    row(ui, crate::i18n::t("Export Settings"), |ui| {
        if ui.button(crate::i18n::t("Open Render Panel")).clicked() {
            if !app.view.columns.contains(&Column::Render) {
                app.view.toggle(Column::Render);
            }
            app.settings = false;
        }
    });
}
