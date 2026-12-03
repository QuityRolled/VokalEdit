use crate::app::App;
use eframe::egui::Ui;
use super::widgets::{toggle, section};

pub(super) fn show(app:&mut App,ui:&mut Ui) {
    let mut settings=app.synthesis.library.settings.experiments;
    let before=settings;
    toggle(ui,crate::i18n::t("Enable experimental controls"),&mut settings.enabled);
    if settings.enabled {
        section(ui,crate::i18n::t("Vocal Mode"));
        toggle(ui,crate::i18n::t("Double style display range"),&mut settings.extended_styles);
        toggle(ui,crate::i18n::t("Show negative style range"),&mut settings.negative_styles);
        toggle(ui,crate::i18n::t("Random declared-mode blend"),&mut settings.random_styles);
        toggle(ui,crate::i18n::t("Separate pitch, timbre and pronunciation curves"),&mut settings.component_curves);
        section(ui,crate::i18n::t("Voice"));
        toggle(ui,crate::i18n::t("Voice blending"),&mut settings.voice_blending);
        toggle(ui,crate::i18n::t("Random voice blend"),&mut settings.random_voices);
        toggle(ui,crate::i18n::t("Growl"),&mut settings.growl);
        toggle(ui,crate::i18n::t("R2_FLAT_CONTROLS"),&mut settings.dds_controls);
        toggle(ui,crate::i18n::t("Harmonic, aspiration and ring modulation controls"),&mut settings.component_effects);
    }
    if settings.enabled || settings.r2_vocoder {
        ui.push_id("vocoder-override", |ui| super::vocoder::show(app, ui, &mut settings));
    }
    let mut instruments = app.synthesis.library.settings.instruments.clone();
    let before_instruments = instruments.clone();
    if settings.enabled || instruments.trill_vibrato {
        section(ui, crate::i18n::t("Instrument"));
        toggle(ui, crate::i18n::t("Vibrato on trilled notes"), &mut instruments.trill_vibrato);
    }
    if instruments != before_instruments {
        app.synthesis.set_instrument_settings(instruments);
    }
    if settings.enabled || app.synthesis.library.settings.instruments.waveform_override_enabled {
        ui.push_id("waveform-override", |ui| super::waveform::show(app, ui));
    }
    if settings!=before {app.synthesis.set_experiments(settings);}
    if let Some(error)=app.synthesis.library.settings_error() {ui.colored_label(eframe::egui::Color32::LIGHT_RED,crate::i18n::message(error));}
}
