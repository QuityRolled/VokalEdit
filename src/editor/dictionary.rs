use super::Editor;
use crate::model::{Language, PronunciationDictionary};
use std::collections::BTreeMap;

impl Editor {
    pub fn select_dictionary(&mut self, name: &str) {
        if !name.is_empty() && !self.project.dictionaries.contains_key(name) {
            return;
        }
        self.begin("Select Pronunciation Dictionary");
        self.assign_dictionary(name);
        self.finish();
    }

    fn assign_dictionary(&mut self, name: &str) {
        let id = self
            .active_ref()
            .unwrap_or(&self.current_track().main_ref)
            .id;
        let track = self
            .project
            .tracks
            .iter_mut()
            .find(|track| track.id == self.track)
            .expect("selected track");
        if let Some(reference) = std::iter::once(&mut track.main_ref)
            .chain(&mut track.groups)
            .find(|r| r.id == id)
        {
            reference.extra.insert("dictionary".into(), name.into());
        }
    }

    pub fn create_dictionary(&mut self, name: &str, language: Language) -> Result<(), String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Enter a dictionary name".into());
        }
        if self.project.dictionaries.contains_key(name) {
            return Err("A dictionary with this name already exists".into());
        }
        self.begin("New Pronunciation Dictionary");
        self.project.dictionaries.insert(
            name.into(),
            PronunciationDictionary {
                language,
                entries: BTreeMap::new(),
                xsampa_entries: Default::default(),
                legacy_entries: Default::default(),
            },
        );
        self.assign_dictionary(name);
        self.finish();
        Ok(())
    }

    pub fn remove_dictionary(&mut self, name: &str) {
        self.begin("Remove Pronunciation Dictionary");
        self.project.dictionaries.remove(name);
        for track in &mut self.project.tracks {
            for reference in std::iter::once(&mut track.main_ref).chain(&mut track.groups) {
                if reference
                    .extra
                    .get("dictionary")
                    .and_then(serde_json::Value::as_str)
                    == Some(name)
                {
                    reference.extra.insert("dictionary".into(), "".into());
                }
            }
        }
        self.finish();
    }

    pub fn set_dictionary_entry(
        &mut self,
        name: &str,
        word: &str,
        phones: Option<&str>,
        xsampa: bool,
    ) -> Result<(), String> {
        let word = word.trim();
        if word.is_empty() {
            return Err("Enter a word".into());
        }
        let phones = phones.map(|value| value.split_whitespace().collect::<Vec<_>>().join(" "));
        if phones.as_ref().is_some_and(String::is_empty) {
            return Err("Enter space-separated phonemes".into());
        }
        if !self.project.dictionaries.contains_key(name) {
            return Err("Create or select a dictionary first".into());
        }
        self.begin("Edit Pronunciation Dictionary");
        let dictionary = self
            .project
            .dictionaries
            .get_mut(name)
            .expect("checked dictionary");
        if let Some(phones) = phones {
            dictionary.legacy_entries.remove(word);
            dictionary.entries.insert(word.into(), phones);
            if xsampa {dictionary.xsampa_entries.insert(word.into());}
            else {dictionary.xsampa_entries.remove(word);}
        } else {
            dictionary.legacy_entries.remove(word);
            dictionary.entries.remove(word);
            dictionary.xsampa_entries.remove(word);
        }
        self.finish();
        Ok(())
    }
}
