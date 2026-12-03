use super::{error_label};
use crate::{
    app::App,
    model::{Language, database_language},
    ui::theme::*,
};
use eframe::egui::*;

pub(super) fn show(app: &mut App, ui: &mut Ui) {
    let Some(config) = app
        .voice_inventory()
        .and_then(|voice| voice.configuration.as_ref())
    else {
        crate::ui::panels::controls::disabled_field(ui, crate::i18n::t("No voice loaded"), true, crate::i18n::t("Load a voice to select one of its supported languages"));
        return;
    };
    let Some(native) = Language::parse(&config.default_language) else {
        error_label(
            ui,
            crate::lformat!("Unrecognized default voice language: {}", config.default_language),
        );
        return;
    };
    let languages: Vec<_> = config
        .singing_languages()
        .iter()
        .filter_map(|id| Language::parse(id))
        .collect();
    let native_sv1 = config.family == crate::synthesis::voice::VoiceFamily::Sv1;
    let pronunciation_supported = native_sv1
        || matches!(
            config.family,
            crate::synthesis::voice::VoiceFamily::Sv2 | crate::synthesis::voice::VoiceFamily::R1Std
        );
    let track = &app.editor.current_track().main_ref;
    let target = app.editor.active_ref().unwrap_or(track);
    let original = target
        .database
        .get("languageOverride")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let mut selected = original.to_owned();
    let inherited = if target.id != track.id {
        database_language(&track.database, native)
    } else {
        Ok(native)
    };
    let mut default_database = target.database.clone();
    if let Some(database) = default_database.as_object_mut() {
        database.insert("languageOverride".into(), "".into());
    }
    let default = inherited.and_then(|inherited| database_language(&default_database, inherited));
    let default_label = match &default {
        Ok(language) => crate::lformat!("{} (default)", crate::i18n::t(language.label())),
        Err(_) => crate::i18n::t("Default language unavailable").into(),
    };
    let effective = Language::parse(&selected).or_else(|| default.as_ref().ok().copied());
    let selected_label = if selected.is_empty() {
        default_label.clone()
    } else {
        Language::parse(&selected)
            .map_or_else(|| selected.clone(), |language| crate::i18n::t(language.label()).to_owned())
    };
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = 28.0;
        ui.spacing_mut().button_padding = vec2(8.0, 5.0);
        ui.visuals_mut().widgets.inactive.bg_fill = BORDER();
        crate::ui::theme::set_widget_corner_radius(ui, 4);
        crate::ui::theme::dropdown("voice-language")
            .width(ui.available_width())
            .selected_text(selected_label)
            .show_ui(ui, |ui| {
                ui.spacing_mut().interact_size.y = 27.0;
                let default_supported = default
                    .as_ref()
                    .is_ok_and(|language| languages.contains(language));
                ui.add_enabled_ui(default_supported, |ui| {
                    ui.selectable_value(&mut selected, String::new(), &default_label);
                });
                for language in &languages {
                    ui.selectable_value(&mut selected, language.id().to_owned(), crate::i18n::t(language.label()));
                }
            });
    });
    if selected != original {
        app.commit_lyric();
        if let Err(error) = app.editor.set_voice_language(Language::parse(&selected)) {
            app.error = Some(error);
        }
    }

    let pronunciation = match effective {
        Some(Language::English) => Some(("relaxedPronunciation", crate::i18n::t("Use relaxed consonants"), true)),
        Some(Language::Spanish) => Some(("europeanPronunciation", crate::i18n::t("Use European pronunciation"), false)),
        Some(Language::Vietnamese) => Some((
            crate::model::VIETNAMESE_TONE_INFLECTION_PROPERTY,
            crate::i18n::t("Sing tone inflections"),
            true,
        )),
        _ => None,
    };
    if pronunciation_supported && let Some((key,label,default)) = pronunciation {
        ui.add_space(6.0);
        match app.editor.voice_toggle(key,default,true) {
            Ok((reference, mut enabled)) => {
                if ui.checkbox(&mut enabled, label).changed() {
                    app.commit_lyric();
                    if let Err(error) = app.editor.set_voice_toggle(reference,key,enabled) {
                        app.error = Some(error);
                    }
                }
            }
            Err(error) => error_label(ui, error),
        }
    }
    ui.add_space(12.0);
    ui.label(RichText::new(crate::i18n::t("Consonants")).color(TEXT()));
    ui.spacing_mut().item_spacing.y=0.0;
    for spec in crate::synthesis::parameters::CONSONANT_CONTROLS {
        super::parameters::control(app,ui,spec);
    }
}
