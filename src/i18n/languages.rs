use super::Catalogue;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, sync::OnceLock};

const BUILTINS: &[(&str, &str)] = &[
    ("en-us", "English"),
    ("tr-tr", "Türkçe"),
    ("zh-cn", "简体中文"),
    ("zh-tw", "繁體中文"),
    ("ja-jp", "日本語"),
    ("ko-kr", "한국어"),
    ("de-de", "Deutsch"),
    ("es-la", "Español"),
    ("fr-fr", "Français"),
    ("pt-br", "Português"),
    ("ru-ru", "Русский"),
    ("vi-vn", "Tiếng Việt"),
];

struct Registry {
    names: Vec<(String, String)>,
    catalogue: Catalogue,
}

/// Embedded locale files that ship with the application.
const EMBEDDED_LOCALES: &[(&str, &str)] = &[
    ("tr-tr", include_str!("../../assets/locales/tr-tr.txt")),
];

pub(super) fn parse_locale(text: &str) -> (Option<String>, BTreeMap<String, String>) {
    let mut name = None;
    let mut values = BTreeMap::new();
    for line in text.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if let Some(label) = line.strip_prefix("language:") {
            name = Some(label.trim().to_owned());
        } else if let Some((source, target)) = pair(line)
            && !source.is_empty()
            && !target.trim().is_empty()
        {
            values.insert(source, target);
        }
    }
    (name, values)
}

fn registry() -> &'static Registry {
    static REGISTRY: OnceLock<Registry> = OnceLock::new();
    REGISTRY.get_or_init(|| {
        let mut catalogue: Catalogue =
            serde_json::from_str(include_str!("../../assets/locales/catalogue.json"))
                .expect("validated embedded editor translations");
        for &(key, text) in EMBEDDED_LOCALES {
            let (_, values) = parse_locale(text);
            catalogue.locales.entry(key.to_owned()).or_default().extend(values);
        }
        let mut names: Vec<_> = BUILTINS
            .iter()
            .map(|&(key, name)| (key.to_owned(), name.to_owned()))
            .collect();
        let mut installed = BTreeMap::new();
        for root in crate::platform::resource_directories() {
            let Ok(files) = fs::read_dir(root.join("translations")) else {
                continue;
            };
            for file in files.flatten() {
                let path = file.path();
                if !path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"))
                    || !path.is_file()
                {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                let key = stem.to_ascii_lowercase().replace('_', "-");
                if !key
                    .split('-')
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric()))
                {
                    continue;
                }
                let Ok(text) = fs::read_to_string(path) else {
                    continue;
                };
                let (name, values) = parse_locale(&text);
                if let Some(label) = name.filter(|s| !s.is_empty())
                    && !values.is_empty()
                {
                    installed.entry(key).or_insert((label, values));
                }
            }
        }
        for (key, (label, values)) in installed {
            if !names.iter().any(|(code, _)| code == &key) {
                names.push((key.clone(), label));
            }
            catalogue.locales.entry(key).or_default().extend(values);
        }
        Registry { names, catalogue }
    })
}

pub(super) fn catalogue() -> &'static Catalogue {
    &registry().catalogue
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Language(pub(super) usize);

impl Language {
    pub fn all() -> impl Iterator<Item = Self> {
        (0..registry().names.len()).map(Self)
    }

    pub fn key(self) -> &'static str {
        &registry().names[self.0].0
    }

    pub fn name(self) -> &'static str {
        &registry().names[self.0].1
    }
}

impl Serialize for Language {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.key())
    }
}

impl<'de> Deserialize<'de> for Language {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = String::deserialize(deserializer)?;
        Ok(Self::all()
            .find(|language| language.key() == key)
            .unwrap_or_default())
    }
}

pub(crate) fn pair(line: &str) -> Option<(String, String)> {
    let (key, rest) = quoted(line)?;
    let rest = rest.trim_start().strip_prefix('=')?.trim_start();
    let (value, rest) = quoted(rest)?;
    let rest = rest.trim_start();
    (rest.is_empty() || rest.starts_with("//")).then_some((key, value))
}

fn quoted(text: &str) -> Option<(String, &str)> {
    if !text.starts_with('"') {
        return None;
    }
    let mut escaped = false;
    for (i, byte) in text.bytes().enumerate().skip(1) {
        if escaped {
            escaped = false;
            continue;
        }
        match byte {
            b'\\' => escaped = true,
            b'"' => {
                return serde_json::from_str(&text[..=i])
                    .ok()
                    .map(|value| (value, &text[i + 1..]));
            }
            _ => {}
        }
    }
    None
}
