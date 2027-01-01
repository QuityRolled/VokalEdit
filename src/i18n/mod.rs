mod templates;
mod languages;
pub use languages::Language;
pub(crate) use languages::pair;
use languages::catalogue;
use std::{collections::BTreeMap, sync::atomic::{AtomicUsize, Ordering}};
use serde::Deserialize;

#[derive(Deserialize)]
struct Catalogue {
    keys: BTreeMap<String, String>,
    locales: BTreeMap<String, BTreeMap<String, String>>,
}

static LANGUAGE: AtomicUsize = AtomicUsize::new(0);

pub fn set_language(value: Language) {
    LANGUAGE.store(value.0, Ordering::Relaxed);
}

pub fn language() -> Language {
    Language(LANGUAGE.load(Ordering::Relaxed))
}

pub fn t(text:&str)->&str {
    let data=catalogue();let key=data.keys.get(text).map_or(text,String::as_str);
    if let Some(value)=data.locales.get(language().key()).and_then(|m|m.get(key).or_else(||m.get(text))) {return value;}
    if language().key()=="zh-cn" && data.keys.contains_key(text) {return text;}
    key
}
pub fn format(source:&str,rendered:String)->String {
    let exact=t(&rendered);
    if exact!=rendered {return exact.into();}
    let translated=t(source);
    if translated==source {return rendered;}
    templates::translate(source,translated,&rendered).unwrap_or(rendered)
}

pub fn message(text:&str)->String {
    if text.is_empty() {return String::new();}
    let exact=t(text);if exact!=text {return exact.into();}
    for source in catalogue().keys.keys().filter(|s|s.contains('{')) {
        // Count templates must not consume unrelated diagnostics ending in the same word.
        if matches!(source.as_str(), "{} found" | "{} notes" | "{} tracks")
            && !text.split_whitespace().next().is_some_and(|value| value.parse::<usize>().is_ok())
        {
            continue;
        }
        let translated=t(source);
        if translated!=source && let Some(value)=templates::translate(source,translated,text) {return value;}
    }
    text.into()
}
#[macro_export]
macro_rules! lformat {
    ($template:literal $($arguments:tt)*)=>{
        $crate::i18n::format($template,format!($template $($arguments)*))
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    // Language selection is process-global, so tests that change it run one at a time.
    static LANGUAGE_LOCK: Mutex<()> = Mutex::new(());

    fn language_by_key(key: &str) -> Language {
        Language::all()
            .find(|language| language.key() == key)
            .unwrap_or_else(|| panic!("language {key} must be built in"))
    }

    #[test]
    fn turkish_is_a_builtin_language_and_switches_immediately() {
        let _guard = LANGUAGE_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let before = language();
        assert!(Language::all().any(|language| language.key() == "en-us" && language.name() == "English"));
        assert!(Language::all().any(|language| language.key() == "tr-tr" && language.name() == "Türkçe"));

        set_language(language_by_key("tr-tr"));
        assert_eq!(language().key(), "tr-tr");
        assert_eq!(t("Interface Language"), "Arayüz Dili");
        assert_eq!(t("Cancel"), "İptal");

        set_language(language_by_key("en-us"));
        assert_eq!(t("Interface Language"), "Interface Language");
        assert_eq!(t("Cancel"), "Cancel");

        set_language(before);
    }

    fn embedded_catalogue() -> Catalogue {
        serde_json::from_str(include_str!("../../assets/locales/catalogue.json"))
            .expect("catalogue.json must be valid JSON")
    }

    fn placeholders(text: &str) -> Vec<String> {
        let mut slots = Vec::new();
        let mut rest = text;
        while let Some(start) = rest.find('{') {
            let after = &rest[start..];
            let Some(end) = after.find('}') else { break; };
            slots.push(after[..=end].to_owned());
            rest = &after[end + 1..];
        }
        slots.sort();
        slots
    }

    // Proper names, language codes, technical tokens and Turkish loanwords that stay the same.
    const SAME_IN_TURKISH: &[&str] = &[
        "1/{} {}", "ARA2 FX", "Adagio", "Allegro", "Alto", "CPU", "Con Fuoco", "DE",
        "DURATION_MODEL_KEY_R3", "EN", "ES", "FR", "Femini.", "GAME", "GAME bd2dur",
        "GPU · {}", "Growl", "IT", "JA", "KO", "Model", "Mono", "Pan", "Pop", "Q",
        "R2 / SV2", "R2 AI Flat", "RENDER", "Rap", "Render", "Soprano", "Stereo",
        "SynthV audio2score", "Take {id}", "Take {}", "Tempo", "Tenor", "Unison",
        "Vibrato", "Vocoder", "YUE", "ZH", "bd2dur", "f0", "model",
        "script_panel_75529e52fcef", "script_panel_bb0644a9c217", "vocoder", "{} / {}",
        "UTF-8",
    ];

    #[test]
    fn both_dictionaries_have_the_same_keys_and_matching_placeholders() {
        let catalogue = embedded_catalogue();
        let english = catalogue.locales.get("en-us").expect("en-us locale");
        let (name, turkish) = languages::parse_locale(include_str!("../../assets/locales/tr-tr.txt"));
        assert_eq!(name.as_deref(), Some("Türkçe"));
        let mut missing_english = Vec::new();
        let mut missing_turkish = Vec::new();
        for key in turkish.keys() {
            if !english.contains_key(key) {
                missing_english.push(key.as_str());
            }
        }
        for key in english.keys() {
            match turkish.get(key) {
                None => missing_turkish.push(key.as_str()),
                Some(value) => assert_eq!(
                    placeholders(key),
                    placeholders(value),
                    "placeholders differ for {key:?}"
                ),
            }
        }
        assert!(missing_english.is_empty(), "missing in en-us: {missing_english:?}");
        assert!(missing_turkish.is_empty(), "missing in tr-tr: {missing_turkish:?}");
    }

    #[test]
    fn turkish_dictionary_has_no_empty_or_untranslated_values() {
        let (_, turkish) = languages::parse_locale(include_str!("../../assets/locales/tr-tr.txt"));
        let mut empty = Vec::new();
        let mut copied = Vec::new();
        for (key, value) in &turkish {
            if value.trim().is_empty() {
                empty.push(key.as_str());
            } else if key == value && !SAME_IN_TURKISH.contains(&key.as_str()) {
                copied.push(key.as_str());
            }
        }
        assert!(empty.is_empty(), "empty Turkish values: {empty:?}");
        assert!(copied.is_empty(), "English copies left in tr-tr.txt: {copied:?}");
    }

    #[test]
    fn every_catalogue_source_key_resolves_in_both_languages() {
        let catalogue = embedded_catalogue();
        let english = catalogue.locales.get("en-us").expect("en-us locale");
        let (_, turkish) = languages::parse_locale(include_str!("../../assets/locales/tr-tr.txt"));
        let mut unresolved = Vec::new();
        for (source, _) in &catalogue.keys {
            if !source.is_ascii() {
                continue;
            }
            let target = catalogue.keys.get(source).map_or(source.as_str(), String::as_str);
            if !english.contains_key(target) || !turkish.contains_key(target) {
                unresolved.push(source.as_str());
            }
        }
        assert!(unresolved.is_empty(), "unresolved source keys: {unresolved:?}");
    }

    #[test]
    fn utau_diagnostic_text_keys_resolve_in_english_and_turkish() {
        let _guard = LANGUAGE_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let before = language();
        let keys = [
            "UTAU Bank Info",
            "Bank name",
            "Sample (.wav) count",
            "Alias count (oto.ini)",
            "Bank type",
            "Multi sample",
            "Single sample",
            "Supported languages",
            "UTAU Render Diagnosis",
            "Selected alias",
            "Applied flags",
            "Resampler quality",
            "Warnings",
            "UTAU alias not found for this lyric and pitch",
            "UTAU sample file is missing",
            "UTAU sample could not be decoded",
            "UTAU sample is silent",
            "UTAU offset and cutoff leave no audio",
            "The pitch data (F0) for the note group was missing or invalid, so the vocoder could not produce audio.",
            "The note group produced no usable audio and was replaced with silence.",
            "UST",
            "UTF-8",
            "Shift-JIS (Classic UTAU)",
            "Export as UST...",
            "Some characters cannot be encoded as Shift-JIS. Choose UTF-8 or remove them.",
        ];
        set_language(language_by_key("en-us"));
        for key in keys {
            assert_eq!(t(key), key, "missing English text for {key:?}");
        }
        set_language(language_by_key("tr-tr"));
        for key in keys {
            let value = t(key);
            assert!(!value.is_empty(), "empty Turkish text for {key:?}");
            if key == "UTF-8" {
                assert_eq!(value, "UTF-8");
            } else {
                assert_ne!(value, key, "untranslated Turkish text for {key:?}");
            }
        }
        set_language(before);
    }

    #[test]
    fn missing_keys_fall_back_to_the_source_text() {
        let _guard = LANGUAGE_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let before = language();
        set_language(language_by_key("tr-tr"));
        assert_eq!(t("This key does not exist in any dictionary"), "This key does not exist in any dictionary");
        assert_eq!(message("This diagnostic is not translated"), "This diagnostic is not translated");
        set_language(before);
    }
}
