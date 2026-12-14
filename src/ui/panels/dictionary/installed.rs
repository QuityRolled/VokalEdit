use crate::model::{Language, PronunciationDictionary};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::OnceLock,
};

pub(super) struct Installed {
    pub name: String,
    pub language: Language,
    path: PathBuf,
}

pub(super) fn available() -> &'static [Installed] {
    static FILES: OnceLock<Vec<Installed>> = OnceLock::new();
    FILES.get_or_init(|| {
        let mut files = Vec::new();
        for root in crate::platform::resource_directories() {
            for language in Language::ALL {
                let directory = root.join("dicts").join(language.id());
                let Ok(items) = fs::read_dir(directory) else {
                    continue;
                };
                for item in items.flatten() {
                    let path = item.path();
                    if !path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
                        || !path.is_file()
                    {
                        continue;
                    }
                    let Some(name) = path.file_stem().and_then(|s| s.to_str()).map(str::trim)
                    else {
                        continue;
                    };
                    if !name.is_empty() {
                        files.push(Installed {
                            name: name.to_owned(),
                            language,
                            path,
                        });
                    }
                }
            }
        }
        files.sort_by(|a, b| {
            a.name
                .cmp(&b.name)
                .then(a.language.id().cmp(b.language.id()))
        });
        files.dedup_by(|a, b| a.name == b.name && a.language == b.language);
        files
    })
}

#[derive(Deserialize)]
struct FileData {
    data: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    w: String,
    p: String,
    #[serde(default)]
    phoneset: String,
}

impl Installed {
    pub fn load(&self) -> Result<PronunciationDictionary, String> {
        let data = fs::read_to_string(&self.path).map_err(|error| error.to_string())?;
        let file: FileData = serde_json::from_str(data.trim_start_matches('\u{feff}'))
            .map_err(|error| error.to_string())?;
        let mut entries = BTreeMap::new();
        let mut xsampa_entries = BTreeSet::new();
        for entry in file.data {
            let word = entry.w.trim();
            let phones = entry.p.trim();
            if word.is_empty() || phones.is_empty() {
                return Err(crate::i18n::t("Invalid dictionary word or phonemes").into());
            }
            if entry.phoneset.eq_ignore_ascii_case("xsampa") {
                xsampa_entries.insert(word.to_owned());
            } else {
                xsampa_entries.remove(word);
            }
            entries.insert(word.to_owned(), phones.to_owned());
        }
        Ok(PronunciationDictionary {
            language: self.language,
            model: None,
            target_model: None,
            apply_suggested_singing: false,
            readings: Default::default(),
            entries: entries.into(),
            xsampa_entries: xsampa_entries.into(),
            legacy_entries: Default::default(),
        })
    }
}
