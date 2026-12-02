/// One model vocabulary row: (feature channel, Synth V articulation id, feature value).
pub type Row = (usize, u32, f32);

/// Articulation vocabularies of an Instrument X model.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Vocabularies {
    /// 21-channel vocabulary without timbre-only techniques (bow position, mutes): pitch encoder input.
    pub pitch: Vec<Row>,
    /// 21-channel vocabulary with every technique: latent encoder input.
    pub latent: Vec<Row>,
    /// 16-channel vocabulary of the auxiliary timing and articulation models.
    pub auxiliary: Vec<Row>,
}

impl Vocabularies {
    pub const MAIN_CHANNELS: usize = 21;
    pub const AUXILIARY_CHANNELS: usize = 16;

    /// Synth V articulation names any of the model inputs accepts.
    pub fn supported(&self) -> Vec<String> {
        let rows: Vec<_> = self.pitch.iter().chain(&self.latent).chain(&self.auxiliary).collect();
        NAMES.iter().filter(|(_, ids)| rows.iter().any(|(_, id, _)| ids.contains(id)))
            .map(|(n, _)| (*n).to_owned()).collect()
    }
}

/// Synth V note articulation names, as stored in SVP `articulations`, and their model ids.
/// Dropdown defaults (Open, Senza Sordino, Center) carry no model id.
const NAMES: [(&str, &[u32]); 26] = [
    ("Slur", &[0]), ("Accent", &[2]), ("Staccato", &[4]), ("Tenuto", &[5]), ("Fall", &[6]),
    ("Arco", &[8, 7]), ("Stopped", &[10]), ("Pizz.", &[11]),
    ("Trill Major", &[15]), ("Trill Minor", &[16]), ("Tremolo", &[17]), ("Portamento", &[20]),
    ("Breath", &[21]), ("Harmonics", &[22]), ("Bridge", &[23]), ("Fingerb.", &[24]),
    ("Scoop", &[25]), ("Doit", &[26]), ("Straight", &[27]), ("Cup", &[28]), ("Stem", &[29]),
    ("Con Sordino", &[30]), ("C. Legno", &[31]),
    ("Open", &[]), ("Senza Sordino", &[]), ("Center", &[]),
];

pub fn ids(name: &str) -> Result<&'static [u32], String> {
    NAMES.iter().find(|(n, _)| *n == name).map(|(_, ids)| *ids)
        .ok_or_else(|| format!("Unsupported instrument articulation: {name}"))
}

pub fn name(id: u32) -> Option<&'static str> {
    NAMES.iter().find(|(_, ids)| ids.contains(&id)).map(|(n, _)| *n)
}

pub fn validate(names: &[String]) -> Result<(), String> {
    names.iter().try_for_each(|name| ids(name).map(drop))
}

/// Encodes note articulations into `channels` feature columns through a model vocabulary.
/// Articulations the vocabulary lacks contribute nothing, as in Synth V.
pub fn features(names: &[String], vocabulary: &[Row], channels: usize) -> Result<Vec<f32>, String> {
    let mut result = vec![0.0; channels];
    for name in names {
        for id in ids(name)? {
            for &(channel, _, value) in vocabulary.iter().filter(|row| row.1 == *id) {
                *result.get_mut(channel).ok_or("Instrument articulation channel out of range")? = value;
            }
        }
    }
    Ok(result)
}
