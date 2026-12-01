use crate::{
    model::Language,
    synthesis::{
        jsm::JsmModel,
        voice::{Result, VoiceError},
    },
};
use std::{collections::HashMap, fs, path::Path};

pub(super) type Phones = Vec<String>;

#[derive(Default)]
pub(super) struct PhoneTable {
    entries: HashMap<String, Readings>,
    max_key_bytes: usize,
}

#[derive(Default)]
struct Readings {
    alternatives:Vec<Phones>,
    last:usize,
}

impl PhoneTable {
    pub(super) fn load(path: &Path, english: bool) -> Result<Self> {
        let source = read(path)?;
        let mut table = Self::default();
        for line in source
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with(['#', ';']))
        {
            let mut fields = line.trim_start_matches('\u{feff}').split_whitespace();
            let Some(key) = fields.next() else {
                continue;
            };
            let key = if english {
                key.split('(').next().unwrap_or(key)
            } else {
                key
            };
            let phones: Phones = fields
                .map(|phone| {
                    if english {

                        let phone = phone.to_lowercase();
                        if phone == "ah0" {"ax".into()}
                        else {phone.trim_end_matches(['0', '1', '2']).to_owned()}
                    } else {
                        phone.to_owned()
                    }
                })
                .collect();
            let key = key.to_lowercase();
            table.max_key_bytes = table.max_key_bytes.max(key.len());
            let readings = table.entries.entry(key).or_default();

            readings.last=match readings.alternatives.iter().position(|v|*v==phones) {
                Some(index)=>index,
                None=>{let index=readings.alternatives.len();readings.alternatives.push(phones);index},
            };
        }
        if table.entries.is_empty() {
            return Err(VoiceError::new(format!("词典为空：{}", path.display())));
        }
        Ok(table)
    }

    pub(super) fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    pub(super) fn include_literal(&mut self, phone: &str) {
        let key = phone.to_lowercase();
        self.max_key_bytes = self.max_key_bytes.max(key.len());
        self.entries
            .entry(key)
            .or_insert_with(|| Readings {alternatives:vec![vec![phone.to_owned()]],last:0});
    }

    pub(super) fn get(&self, key: &str) -> Result<Phones> {
        let alternatives = &self.entries.get(key).ok_or_else(|| unknown(key))?.alternatives;
        if alternatives.len() != 1 {
            return Err(VoiceError::new(format!(
                "{key:?} 有多个词典读音，请填写显式音素"
            )));
        }
        Ok(alternatives[0].clone())
    }

    fn first(&self, key: &str) -> Result<Phones> {

        self.entries.get(key).and_then(|readings| readings.alternatives.first()).cloned()
            .ok_or_else(|| unknown(key))
    }

    pub(super) fn last(&self,key:&str)->Result<Phones> {
        self.entries.get(key).and_then(|readings|readings.alternatives.get(readings.last)).cloned()
            .ok_or_else(||unknown(key))
    }

    pub(super) fn segment(&self, token: &str) -> Result<Vec<Phones>> {
        let mut rest = token;
        let mut output = Vec::new();
        while !rest.is_empty() {
            let end = rest
                .char_indices()
                .map(|(index, _)| index)
                .chain(std::iter::once(rest.len()))
                .take_while(|&end| end <= self.max_key_bytes)
                .filter(|&end| end > 0 && self.contains(&rest[..end]))
                .max()
                .ok_or_else(|| unknown(rest))?;
            let phones = self.get(&rest[..end])?;
            if !phones.is_empty() {
                output.push(phones);
            }
            rest = &rest[end..];
        }
        Ok(output)
    }
}

pub(super) struct Dictionary {
    language: Language,
    phones: PhoneTable,
    words: WordReadings,
    english_jsm: Option<JsmModel>,
    classes: HashMap<String, String>,
}

impl Dictionary {
    pub(super) fn load(directory: &Path, language: Language, catalog:&crate::model::PhonemeCatalog, legacy:bool) -> Result<Self> {
        let english = language == Language::English;
        let name = if english {
            if legacy && directory.join("english-arpabet-dict.txt").is_file() {"english-arpabet-dict.txt"}else{"cmudict-07b.txt"}.into()
        } else {
            format!("{}-dict.txt", if legacy {language.phone_set()}else{language.id()})
        };
        let phones = PhoneTable::load(&directory.join(name), english)?;
        let words = if language == Language::Cantonese {
            WordReadings::load(&directory.join("cedict-canto.txt"))?
        } else {
            WordReadings::default()
        };
        let english_jsm = if english {
            Self::load_english_jsm(directory)?
        } else {
            None
        };
        let classes = catalog.classes(language);
        Ok(Self {
            language,
            phones,
            words,
            english_jsm,
            classes,
        })
    }

    fn load_english_jsm(directory: &Path) -> Result<Option<JsmModel>> {
        let local = directory.join("english-jsm.data");
        if local.is_file() {
            return JsmModel::load(&local).map(Some);
        }
        #[cfg(not(test))]
        if let Ok(settings) = crate::synthesis::settings::SynthesisSettings::load()
            && let Some(dir) = settings
                .phoneme_data
                .resolve(crate::synthesis::settings::PhonemeVersion::R3Ai2)
        {
            let shared = dir.join("english-jsm.data");
            if shared.is_file() {
                return JsmModel::load(&shared).map(Some);
            }
        }
        Ok(None)
    }

    pub(super) fn resolve_with_coda(&self, lyrics: &str, coda_l:bool) -> Result<Vec<Phones>> {
        let mut result = Vec::new();
        for token in lyrics.split_whitespace() {
            if self.language == Language::Cantonese && !token.is_ascii() {
                for reading in self.words.resolve(token)? {
                    result.extend(self.romanized(&reading,coda_l)?);
                }
            } else {
                result.extend(self.romanized(token,coda_l)?);
            }
        }
        if result.is_empty() {
            return Err(unknown(lyrics));
        }
        Ok(result)
    }

    fn romanized(&self, token: &str, coda_l:bool) -> Result<Vec<Phones>> {
        let mut token = token.to_lowercase().replace('’', "'");

        if self.language == Language::English && token.len()>3 && token.ends_with("in'") {
            token.pop(); token.push('g');
        }
        match self.language {
            Language::English => {
                let mut phones = self.resolve_english_token(&token)?;
                self.normalize_english_phones(&mut phones, coda_l);
                let classes:Vec<_>=phones.iter().map(|p|self.classes.get(p).map(String::as_str)).collect();
                Ok(super::english::split(phones,&classes))
            },
            Language::Cantonese => {
                Ok(vec![self.phones.get(
                    token.trim_end_matches(['1', '2', '3', '4', '5', '6']),
                )?])
            }

            _ => unreachable!("dedicated language adapters"),
        }
    }

    fn resolve_english_token(&self, token: &str) -> Result<Phones> {
        let clean = token.trim_matches(|ch: char| {
            !ch.is_ascii_alphanumeric() && ch != '\'' && ch != '-'
        });
        if clean.is_empty() {
            return Err(unknown(token));
        }
        if let Ok(phones) = self.phones.first(clean) {
            return Ok(phones);
        }
        if clean.contains('-') {
            let mut combined = Vec::new();
            for part in clean.split('-').filter(|p| !p.is_empty()) {
                combined.extend(self.resolve_english_token(part)?);
            }
            if !combined.is_empty() {
                return Ok(combined);
            }
        }
        if let Some(phones) = self.resolve_english_clitic(clean) {
            return Ok(phones);
        }
        let stripped = clean.trim_matches('\'');
        if stripped != clean
            && !stripped.is_empty()
            && let Ok(phones) = self.phones.first(stripped)
        {
            return Ok(phones);
        }
        let lookup_word = if stripped.is_empty() { clean } else { stripped };
        if lookup_word.bytes().all(|b| b.is_ascii_alphabetic())
            && let Some(jsm) = &self.english_jsm
            && let Some(phones) = jsm.predict_sequence(lookup_word)
        {
            return Ok(phones);
        }
        if let Some(phones) = super::english::g2p::predict_with_stems(lookup_word, &|stem| {
            self.phones.first(stem).ok()
        }) {
            return Ok(phones);
        }
        Err(unknown(token))
    }

    fn resolve_english_clitic(&self, token: &str) -> Option<Phones> {
        if let Some(stem) = token.strip_suffix("'s").filter(|s| !s.is_empty()) {
            let mut phones = self.resolve_english_token(stem).ok()?;
            super::english::g2p::append_s_ending(&mut phones);
            return Some(phones);
        }
        if let Some(stem) = token.strip_suffix('\'').filter(|s| s.ends_with('s') && s.len() > 1) {
            return self.resolve_english_token(stem).ok();
        }
        if let Some(stem) = token.strip_suffix("'d").filter(|s| !s.is_empty()) {
            let mut phones = self.resolve_english_token(stem).ok()?;
            super::english::g2p::append_d_ending(&mut phones);
            return Some(phones);
        }
        for (suffix, ending) in [
            ("'ll", &["ax", "l"][..]),
            ("'ve", &["v"][..]),
            ("'re", &["er"][..]),
        ] {
            if let Some(stem) = token.strip_suffix(suffix).filter(|s| !s.is_empty())
                && let Ok(mut phones) = self.resolve_english_token(stem)
            {
                phones.extend(ending.iter().map(|&s| s.to_owned()));
                return Some(phones);
            }
        }
        None
    }

    fn normalize_english_phones(&self, phones: &mut Phones, coda_l: bool) {
        let mut normalized = Vec::with_capacity(phones.len());
        for phone in phones.drain(..) {
            match phone.as_str() {
                "dx" if !self.classes.contains_key("dx") => normalized.push("t".to_owned()),
                "dr" if !self.classes.contains_key("dr") => {
                    normalized.push("d".to_owned());
                    normalized.push("r".to_owned());
                }
                "tr" if !self.classes.contains_key("tr") => {
                    normalized.push("t".to_owned());
                    normalized.push("r".to_owned());
                }
                "ax" if !self.classes.contains_key("ax") => normalized.push("ah".to_owned()),
                _ => normalized.push(phone),
            }
        }
        let onset_l = |next: Option<&String>| {
            next.is_some_and(|next| {
                next == "y"
                    || self
                        .classes
                        .get(next)
                        .is_some_and(|class| matches!(class.as_str(), "vowel" | "diphthong"))
            })
        };
        for i in 0..normalized.len() {
            if coda_l {
                if normalized[i] == "l" && !onset_l(normalized.get(i + 1)) {
                    normalized[i] = "ll".into();
                } else if normalized[i] == "ll" && onset_l(normalized.get(i + 1)) {
                    normalized[i] = "l".into();
                }
            } else if normalized[i] == "ll" {
                normalized[i] = "l".into();
            }
        }
        *phones = normalized;
    }
}

pub(super) fn split_nuclei(phones: Phones, nuclei: &[String]) -> Vec<Phones> {
    let positions: Vec<_> = phones
        .iter()
        .enumerate()
        .filter_map(|(i, phone)| nuclei.contains(phone).then_some(i))
        .collect();
    let mut start = 0;
    let mut result = Vec::new();
    for &index in positions.iter().take(positions.len().saturating_sub(1)) {
        result.push(phones[start..=index].to_vec());
        start = index + 1;
    }
    if start < phones.len() {
        result.push(phones[start..].to_vec());
    }
    result
}

#[derive(Default)]
pub(super) struct WordReadings {
    entries: HashMap<String, Vec<String>>,
    max_key_bytes: usize,
}

impl WordReadings {
    pub(super) fn load(path: &Path) -> Result<Self> {
        let mut result = Self::default();
        for (index, line) in read(path)?.lines().enumerate() {
            let line = line.trim().trim_start_matches('\u{feff}');
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (keys, reading) = line
                .split_once('[')
                .and_then(|(keys, rest)| Some((keys, rest.strip_suffix(']')?)))
                .ok_or_else(|| {
                    VoiceError::new(format!(
                        "{}:{}: 词典读音格式错误",
                        path.display(),
                        index + 1
                    ))
                })?;
            for key in keys.split_whitespace() {
                let values = result.entries.entry(key.to_owned()).or_default();

                let reading = reading
                    .split_whitespace()
                    .map(|s| s.trim_end_matches(['1', '2', '3', '4', '5', '6']))
                    .collect::<Vec<_>>()
                    .join(" ");
                if !values.contains(&reading) {
                    values.push(reading);
                }
                result.max_key_bytes = result.max_key_bytes.max(key.len());
            }
        }
        Ok(result)
    }

    pub(super) fn exact_first(&self, key: &str) -> Option<&str> {
        self.entries
            .get(key)
            .and_then(|values| values.first())
            .map(String::as_str)
    }

    pub(super) fn resolve(&self, text: &str) -> Result<Vec<String>> {
        let mut rest = text;
        let mut result = Vec::new();
        while !rest.is_empty() {
            let end = rest
                .char_indices()
                .map(|(index, _)| index)
                .chain(std::iter::once(rest.len()))
                .take_while(|&end| end <= self.max_key_bytes)
                .filter(|&end| end > 0 && self.entries.contains_key(&rest[..end]))
                .max()
                .ok_or_else(|| unknown(rest))?;
            let readings = &self.entries[&rest[..end]];
            if readings.len() != 1 {
                return Err(VoiceError::new(format!(
                    "{:?} 有多个读音，请使用注音或显式音素",
                    &rest[..end]
                )));
            }
            result.extend(readings[0].split_whitespace().map(str::to_owned));
            rest = &rest[end..];
        }
        Ok(result)
    }
}

pub(super) fn read(path: &Path) -> Result<String> {
    fs::read_to_string(path)
        .map_err(|error| VoiceError::new(format!("无法读取发音词典 {}：{error}", path.display())))
}

pub(super) fn unknown(text: &str) -> VoiceError {
    VoiceError::new(format!(
        "词典未覆盖歌词 {text:?}，请使用对应语言的注音或显式音素"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PhonemeCatalog;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(std::path::PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "rynthv-dict-{tag}-{}-{unique}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn english_catalog(directory: &Path) -> PhonemeCatalog {
        let mut tsv = String::from("Language\tPhoneme (System)\tPhoneme (XSAMPA)\tSys. Category\n");
        for (symbol, category) in [
            ("aa", "vowel"),
            ("ae", "vowel"),
            ("ah", "vowel"),
            ("ao", "vowel"),
            ("aw", "diphthong"),
            ("ax", "vowel"),
            ("ay", "diphthong"),
            ("b", "stop"),
            ("ch", "affricate"),
            ("d", "stop"),
            ("dh", "fricative"),
            ("eh", "vowel"),
            ("er", "vowel"),
            ("ey", "diphthong"),
            ("f", "fricative"),
            ("g", "stop"),
            ("hh", "fricative"),
            ("ih", "vowel"),
            ("iy", "vowel"),
            ("jh", "affricate"),
            ("k", "stop"),
            ("l", "liquid"),
            ("ll", "coda"),
            ("m", "nasal"),
            ("n", "nasal"),
            ("ng", "nasal"),
            ("ow", "diphthong"),
            ("oy", "diphthong"),
            ("p", "stop"),
            ("r", "liquid"),
            ("s", "fricative"),
            ("sh", "fricative"),
            ("t", "stop"),
            ("th", "fricative"),
            ("uh", "vowel"),
            ("uw", "vowel"),
            ("v", "fricative"),
            ("w", "semivowel"),
            ("y", "semivowel"),
            ("z", "fricative"),
            ("zh", "fricative"),
        ] {
            tsv.push_str(&format!("english\t{symbol}\t{symbol}\t{category}\n"));
        }
        fs::write(directory.join("phoneme-table.tsv"), tsv).unwrap();
        PhonemeCatalog::load(directory).unwrap()
    }

    #[test]
    fn resolves_oov_english_markov_and_possessive_without_jsm() {
        let dir = TempDir::new("oov-rules");
        fs::write(
            dir.0.join("cmudict-07b.txt"),
            "A  AH0\nWALK  W AO1 K\nWITH  W IH1 DH\nCHAIN  CH EY1 N\n",
        )
        .unwrap();
        let catalog = english_catalog(&dir.0);
        let dict = Dictionary::load(&dir.0, Language::English, &catalog, false).unwrap();

        let markov = dict.resolve_with_coda("Markov", true).unwrap();
        assert_eq!(markov.len(), 2);
        assert_eq!(markov[0], vec!["m", "aa", "r"]);
        assert_eq!(markov[1], vec!["k", "aa", "v"]);

        let possessive = dict.resolve_with_coda("Markov's", true).unwrap();
        assert_eq!(possessive.last().unwrap().last().map(String::as_str), Some("z"));

        let hyphen = dict.resolve_with_coda("walk-Markov", true).unwrap();
        assert_eq!(hyphen.len(), 3);
    }

    #[test]
    fn resolves_oov_english_via_jsm_model_when_present() {
        let dir = TempDir::new("oov-jsm");
        fs::write(dir.0.join("cmudict-07b.txt"), "A  AH0\n").unwrap();
        let mut jsm = vec![0xff, 0xff, 0xff, 0xff, b'$', 1, 1];
        jsm.extend_from_slice(&2u32.to_le_bytes());
        jsm.extend_from_slice(&3u32.to_le_bytes());
        let emis: &[(&str, &[(&str, f32)])] = &[
            ("m", &[("m", 0.9)]),
            ("a$r", &[("aa$r", 0.9)]),
            ("k", &[("k", 0.9)]),
            ("o$v", &[("aa$v", 0.8), ("ah$v", 0.2)]),
        ];
        let trans: &[(&str, &[(&str, f32)])] = &[
            ("#", &[("m,m", 0.9)]),
            ("m,m", &[("a$r,aa$r", 0.9)]),
            ("a$r,aa$r", &[("k,k", 0.9)]),
            ("k,k", &[("o$v,aa$v", 0.9)]),
            ("o$v,aa$v", &[("#", 0.9)]),
        ];
        let n1: u32 = emis.iter().map(|(_, v)| 1 + v.len() as u32).sum();
        let n2: u32 = trans.iter().map(|(_, v)| 1 + v.len() as u32).sum();
        jsm.extend_from_slice(&n1.to_le_bytes());
        jsm.extend_from_slice(&n2.to_le_bytes());
        for &(key, vals) in emis.iter().chain(trans.iter()) {
            jsm.extend_from_slice(key.as_bytes());
            jsm.push(0);
            jsm.extend_from_slice(&(vals.len() as u16).to_le_bytes());
            for &(target, prob) in vals {
                jsm.extend_from_slice(target.as_bytes());
                jsm.push(0);
                jsm.extend_from_slice(&prob.to_le_bytes());
            }
        }
        fs::write(dir.0.join("english-jsm.data"), jsm).unwrap();

        let catalog = english_catalog(&dir.0);
        let dict = Dictionary::load(&dir.0, Language::English, &catalog, false).unwrap();
        let syllables = dict.resolve_with_coda("Markov", true).unwrap();
        assert_eq!(syllables, vec![vec!["m", "aa", "r"], vec!["k", "aa", "v"]]);
    }

    #[test]
    fn optional_fixture_resolves_english_oov_markov() {
        let Some(dir) = std::env::var_os("RYNTHV_CLF_DATA2").map(std::path::PathBuf::from) else {
            return;
        };
        if !dir.join("english-jsm.data").is_file() {
            return;
        }
        let catalog = PhonemeCatalog::load(&dir).unwrap();
        let dict = Dictionary::load(&dir, Language::English, &catalog, false).unwrap();
        let syllables = dict.resolve_with_coda("Markov", true).unwrap();
        assert_eq!(syllables.len(), 2);
        assert_eq!(syllables[0], vec!["m", "aa", "r"]);
        assert_eq!(syllables[1], vec!["k", "aa", "v"]);
        let possessive = dict.resolve_with_coda("Markov's", true).unwrap();
        assert_eq!(possessive.len(), 2);
        assert_eq!(possessive[1].last().map(String::as_str), Some("z"));
    }
}
