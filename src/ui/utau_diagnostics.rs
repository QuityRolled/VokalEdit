//! Read-only UTAU bank information and per-note render diagnosis.
use crate::{
    app::App,
    model::{Language, database_language},
    synthesis::voice::{standard::StdResources, utau::{UtauBank, UtauDiagnosisWarning, UtauNoteContext, UtauNoteDiagnosis}},
};
use eframe::egui::*;

pub(crate) fn available(app: &App) -> bool {
    bank(app).is_some()
}

fn bank(app: &App) -> Option<&UtauBank> {
    let selection = app.voice_selection()?;
    let inventory = app.synthesis.inventory(&selection)?;
    let standard = inventory.standard.as_ref()?;
    match &standard.resources {
        StdResources::Utau { bank } => Some(bank),
        _ => None,
    }
}

fn row(ui: &mut Ui, label: &str, value: &str) {
    ui.horizontal_wrapped(|ui| {
        ui.add(Label::new(RichText::new(label).color(crate::ui::theme::MUTED())).selectable(false));
        ui.add(Label::new(RichText::new(value)).selectable(true));
    });
}

fn found(present: bool) -> String {
    crate::i18n::t(if present { "Found" } else { "Not found" }).to_owned()
}

fn language_label(language: &str) -> String {
    match Language::parse(language) {
        Some(Language::Turkish) => crate::i18n::t("Turkish").to_owned(),
        Some(language) => crate::i18n::t(language.label()).to_owned(),
        None => language.to_owned(),
    }
}

pub(crate) fn bank_info(app: &App, ui: &mut Ui) {
    let Some(bank) = bank(app) else {
        return;
    };
    let info = bank.info();
    row(ui, crate::i18n::t("Bank name"), &info.name);
    row(
        ui,
        crate::i18n::t("Folder"),
        &info.path.display().to_string(),
    );
    row(
        ui,
        crate::i18n::t("Sample (.wav) count"),
        &info.sample_count.to_string(),
    );
    row(
        ui,
        crate::i18n::t("Alias count (oto.ini)"),
        &info.alias_count.to_string(),
    );
    row(
        ui,
        "presamp.ini",
        &found(info.presamp_ini),
    );
    row(
        ui,
        "wordlist.txt",
        &found(info.wordlist_txt),
    );
    row(
        ui,
        "prefix.map",
        &found(info.prefix_map),
    );
    row(
        ui,
        crate::i18n::t("Bank type"),
        crate::i18n::t(if info.multi_sample {
            "Multi sample"
        } else {
            "Single sample"
        }),
    );
    let languages = info
        .languages
        .iter()
        .map(|language| language_label(language))
        .collect::<Vec<_>>()
        .join(", ");
    row(
        ui,
        crate::i18n::t("Alias format"),
        info.bank_type.label(),
    );
    row(ui, crate::i18n::t("Supported languages"), &languages);
    ui.add_space(6.0);
    if ui.button(crate::i18n::t("Edit oto.ini")).clicked() {
        crate::ui::oto_editor::open(ui.ctx(), &bank.root);
    }
}

fn warning_explanation(warning: UtauDiagnosisWarning) -> &'static str {
    match warning {
        UtauDiagnosisWarning::AliasNotFound => {
            "No oto.ini alias matches this lyric and pitch. Check the lyric, the selected language, and presamp.ini, wordlist.txt or prefix.map."
        }
        UtauDiagnosisWarning::SampleMissing => {
            "The .wav file listed in oto.ini is not present in the bank folder."
        }
        UtauDiagnosisWarning::SampleInvalid => {
            "The sample file exists but could not be decoded as a valid WAV file."
        }
        UtauDiagnosisWarning::SampleSilent => {
            "The sample contains only silence, so the note renders without audio."
        }
        UtauDiagnosisWarning::RangeEmpty => {
            "The oto.ini offset and cutoff select no audio for this sample."
        }
    }
}

fn render_warning_kind(warning: &str) -> Option<&'static str> {
    if warning.contains("Vocoder LF source inputs") {
        Some("The pitch data (F0) for the note group was missing or invalid, so the vocoder could not produce audio.")
    } else if warning.contains("was rendered as silence") || warning.contains("was skipped and rendered as silence") {
        Some("The note group produced no usable audio and was replaced with silence.")
    } else if warning.contains("F0 pitch data was repaired") {
        Some("The F0 pitch data was repaired before the vocoder to prevent a silent note.")
    } else if warning.contains("pitch data for this group had no usable F0") {
        Some("The pitch data for this group had no usable F0; check the note pitch and pitch curves.")
    } else {
        None
    }
}

fn selected_diagnosis(app: &App, bank: &UtauBank) -> Option<UtauNoteDiagnosis> {
    let track = app.editor.current_track();
    let reference = app.editor.active_ref().unwrap_or(&track.main_ref);
    let note = app
        .editor
        .notes()
        .iter()
        .find(|note| app.editor.selected.contains(&note.id))?;
    let default_language = app
        .voice_inventory()
        .and_then(|voice| voice.configuration.as_ref())
        .and_then(|configuration| Language::parse(&configuration.default_language))
        .unwrap_or(Language::Japanese);
    let inherited = database_language(&track.main_ref.database, default_language)
        .ok()
        .and_then(|language| database_language(&reference.database, language).ok())
        .unwrap_or(default_language);
    let language = note
        .attributes
        .get("languageOverride")
        .and_then(serde_json::Value::as_str)
        .and_then(Language::parse)
        .unwrap_or(inherited);
    let midi = note.pitch.saturating_add(reference.pitch_offset);
    let flags = note
        .attributes
        .get("utauFlags")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    let quality = app.synthesis.library.settings.utau_resampler_quality;
    let mut ordered: Vec<_> = app
        .editor
        .notes()
        .iter()
        .filter(|note| {
            note.attributes
                .get("muted")
                .and_then(serde_json::Value::as_bool)
                != Some(true)
        })
        .collect();
    ordered.sort_by_key(|note| (note.onset, note.id));
    let index = ordered
        .iter()
        .position(|candidate| candidate.id == note.id)
        .unwrap_or(0);
    let previous = index.checked_sub(1).map(|index| ordered[index]);
    let next = ordered.get(index + 1).copied();
    let context = UtauNoteContext {
        lyric: &note.lyrics,
        phonemes: &note.phonemes,
        previous_lyric: previous.map(|note| note.lyrics.as_str()),
        previous_phonemes: previous.map(|note| note.phonemes.as_str()),
        next_lyric: next.map(|note| note.lyrics.as_str()),
        next_phonemes: next.map(|note| note.phonemes.as_str()),
    };
    Some(bank.diagnose_note_in_context(
        &note.lyrics,
        &note.phonemes,
        language == Language::Turkish,
        midi,
        flags,
        quality,
        &context,
    ))
}

pub(crate) fn render_diagnosis(app: &App, ui: &mut Ui) {
    let Some(bank) = bank(app) else {
        return;
    };
    let Some(report) = selected_diagnosis(app, bank) else {
        ui.weak(crate::i18n::t("Select notes in the piano roll"));
        return;
    };
    let lyric = if report.lyric.trim().is_empty() {
        "—"
    } else {
        report.lyric.trim()
    };
    row(ui, crate::i18n::t("Lyric"), lyric);
    row(
        ui,
        crate::i18n::t("Selected alias"),
        report.alias.as_deref().unwrap_or("—"),
    );
    if let Some(mapping) = &report.mapping {
        let mapping = mapping.replace("CV fallback", crate::i18n::t("CV fallback"));
        row(ui, crate::i18n::t("Alias mapping"), &mapping);
    }
    row(
        ui,
        crate::i18n::t("Sample file"),
        report.sample.as_deref().unwrap_or("—"),
    );
    let flags = if report.applied_flags.is_empty() {
        crate::i18n::t("None").to_owned()
    } else {
        report.applied_flags.join(", ")
    };
    row(ui, crate::i18n::t("Applied flags"), &flags);
    row(
        ui,
        crate::i18n::t("Resampler quality"),
        crate::i18n::t(report.quality.label()),
    );
    if report.warnings.is_empty() {
        row(ui, crate::i18n::t("Warnings"), crate::i18n::t("None"));
    } else {
        ui.label(RichText::new(crate::i18n::t("Warnings")).strong());
        for warning in &report.warnings {
            ui.label(
                RichText::new(crate::i18n::t(warning.label()))
                    .color(Color32::from_rgb(218, 196, 126)),
            );
            ui.add(
                Label::new(
                    RichText::new(crate::i18n::t(warning_explanation(*warning)))
                        .color(crate::ui::theme::MUTED()),
                )
                .selectable(false)
                .wrap(),
            );
        }
        if let Some(detail) = &report.detail {
            ui.add(
                Label::new(RichText::new(detail).color(crate::ui::theme::MUTED()))
                    .selectable(true)
                    .wrap(),
            );
        }
    }
    let warnings: Vec<String> = app
        .synthesis
        .warnings
        .iter()
        .cloned()
        .chain(
            app.synthesis
                .failures
                .iter()
                .map(|(_, error)| error.clone())
                .filter(|error| render_warning_kind(error).is_some()),
        )
        .collect();
    if !warnings.is_empty() {
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::t("Render Warnings")).strong());
        for warning in warnings {
            if let Some(explanation) = render_warning_kind(&warning) {
                ui.label(
                    RichText::new(crate::i18n::t(explanation))
                        .color(Color32::from_rgb(218, 196, 126)),
                );
            }
            ui.add(
                Label::new(RichText::new(warning).color(crate::ui::theme::MUTED()))
                    .selectable(true)
                    .wrap(),
            );
        }
    }
}
