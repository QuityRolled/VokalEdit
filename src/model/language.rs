use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    English,
    Mandarin,
    Japanese,
    Spanish,
    Cantonese,
    Korean,
    French,
    German,
    Portuguese,
    Italian,
}

impl Language {
    pub const ALL: [Self; 10] = [
        Self::English,
        Self::Mandarin,
        Self::Japanese,
        Self::Spanish,
        Self::Cantonese,
        Self::Korean,
        Self::French,
        Self::German,
        Self::Portuguese,
        Self::Italian,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::English => "english",
            Self::Mandarin => "mandarin",
            Self::Japanese => "japanese",
            Self::Spanish => "spanish",
            Self::Cantonese => "cantonese",
            Self::Korean => "korean",
            Self::French => "french",
            Self::German => "german",
            Self::Portuguese => "portuguese",
            Self::Italian => "italian",
        }
    }

    pub fn phone_set(self) -> &'static str {
        match self {
            Self::English => "english-arpabet",
            Self::Mandarin => "mandarin-xsampa",
            Self::Japanese => "japanese-romaji",
            Self::Spanish => "spanish-xsampa",
            Self::Cantonese => "cantonese-xsampa",
            Self::Korean => "korean-xsampa",
            Self::French => "french-xsampa",
            Self::German => "german-xsampa",
            Self::Portuguese => "portuguese-xsampa",
            Self::Italian => "italian-xsampa",
        }
    }

    pub fn phoneme_alphabet(self) -> &'static str {
        match self {
            Self::English => "arpabet",
            Self::Japanese => "romaji",
            _ => "system",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Mandarin => "Mandarin Chinese",
            Self::Japanese => "Japanese",
            Self::Spanish => "Spanish",
            Self::Cantonese => "Cantonese Chinese",
            Self::Korean => "Korean",
            Self::French => "French",
            Self::German => "German",
            Self::Portuguese => "Portuguese",
            Self::Italian => "Italian",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|language| value == language.id() || value == language.phone_set())
    }
}

pub fn database_language(database: &Value, inherited: Language) -> Result<Language, String> {
    if !database.is_object() {
        return Err("The voice's database field must be an object".into());
    }
    let mut selected = inherited;
    for field in ["language", "languageOverride"] {
        if let Some(value) = database.get(field) {
            let value = value
                .as_str()
                .ok_or_else(|| format!("database.{field} must be a string"))?;
            if !value.is_empty() {
                selected =
                    Language::parse(value).ok_or_else(|| format!("Unsupported voice language: {value}"))?;
            }
        }
    }
    Ok(selected)
}
