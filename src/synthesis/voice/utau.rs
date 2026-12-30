//! UTAU voicebank support: `oto.ini` parsing and alias lookup.
//!
//! This first version reads one sample per note. It does not read pitch bends,
//! CVVC aliases or multiple samples.

use std::{
    collections::BTreeMap,
    fs::File,
    path::{Component, Path, PathBuf},
    sync::{Arc, Mutex},
};

use serde::Serialize;

use super::{
    Result, VoiceAvailability, VoiceCatalogEntry, VoiceConfiguration, VoiceError, VoiceFamily,
    VoiceRevision,
    standard::{StdResources, StdVoice},
};

#[derive(Clone, Debug, Serialize)]
pub(crate) struct OtoEntry {
    pub filename: String,
    pub alias: String,
    pub offset_ms: f64,
    pub consonant_ms: f64,
    pub cutoff_ms: f64,
    pub preutterance_ms: f64,
    pub overlap_ms: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct DecodedSample {
    pub samples: Vec<f32>,
    pub rate: u32,
}

#[derive(Clone, Debug)]
pub(crate) struct UtauBank {
    pub root: PathBuf,
    pub name: String,
    aliases: BTreeMap<String, OtoEntry>,
    samples: Arc<Mutex<BTreeMap<String, Option<Arc<DecodedSample>>>>>,
}

pub(crate) fn is_bank(path: &Path) -> bool {
    path.is_dir() && path.join("oto.ini").is_file()
}

fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    let (text, _, _) = encoding_rs::SHIFT_JIS.decode(bytes);
    text.into_owned()
}

fn normalize_alias(alias: &str) -> String {
    alias.trim().to_lowercase()
}

fn safe_relative(path: &Path) -> bool {
    path.components().all(|component| {
        matches!(component, Component::Normal(_) | Component::CurDir)
    })
}

/// Parse an `oto.ini` body. Unknown or malformed lines are skipped.
pub(crate) fn parse_oto(bytes: &[u8]) -> BTreeMap<String, OtoEntry> {
    let text = decode_text(bytes);
    let mut entries = BTreeMap::new();
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        let Some((filename, rest)) = line.split_once('=') else {
            continue;
        };
        let filename = filename.trim().replace('\\', "/");
        if filename.is_empty() {
            continue;
        }
        let fields: Vec<&str> = rest.split(',').map(str::trim).collect();
        if fields.is_empty() {
            continue;
        }
        let mut alias = fields[0].to_owned();
        if alias.is_empty() {
            alias = Path::new(&filename)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or_default()
                .to_owned();
        }
        if alias.is_empty() {
            continue;
        }
        let number = |index: usize, default: f64| -> Option<f64> {
            match fields.get(index) {
                None => Some(default),
                Some(value) if value.is_empty() => Some(default),
                Some(value) => value.parse::<f64>().ok().filter(|number| number.is_finite()),
            }
        };
        let (Some(offset_ms), Some(consonant_ms), Some(cutoff_ms), Some(preutterance_ms), Some(overlap_ms)) = (
            number(1, 0.0),
            number(2, 0.0),
            number(3, 0.0),
            number(4, 0.0),
            number(5, 0.0),
        ) else {
            continue;
        };
        let key = normalize_alias(&alias);
        entries.entry(key).or_insert(OtoEntry {
            filename,
            alias,
            offset_ms,
            consonant_ms,
            cutoff_ms,
            preutterance_ms,
            overlap_ms,
        });
    }
    entries
}

impl UtauBank {
    pub(crate) fn load(root: &Path) -> Result<Self> {
        if !is_bank(root) {
            return Err(VoiceError::new(
                "Select a UTAU voicebank folder that contains oto.ini",
            ));
        }
        let root = root.canonicalize()?;
        let bytes = std::fs::read(root.join("oto.ini"))?;
        if bytes.len() > 32 * 1024 * 1024 {
            return Err(VoiceError::new("oto.ini is too large"));
        }
        let aliases = parse_oto(&bytes);
        if aliases.is_empty() {
            return Err(VoiceError::new("oto.ini contains no usable voice entries"));
        }
        Ok(Self {
            name: root
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            root,
            aliases,
            samples: Arc::new(Mutex::new(BTreeMap::new())),
        })
    }


    pub(crate) fn find_alias(&self, candidates: &[String]) -> Option<&OtoEntry> {
        candidates
            .iter()
            .find_map(|candidate| self.aliases.get(&normalize_alias(candidate)))
    }

    fn sample_path(&self, filename: &str) -> Result<PathBuf> {
        let relative = Path::new(filename);
        if relative.is_absolute() || !safe_relative(relative) {
            return Err(VoiceError::new("oto.ini sample path escapes the voicebank"));
        }
        let full = self.root.join(relative);
        if full.is_file() {
            Ok(full)
        } else {
            Err(VoiceError::new(format!(
                "UTAU sample file is missing: {}",
                full.display()
            )))
        }
    }

    pub(crate) fn sample(&self, filename: &str) -> Result<Arc<DecodedSample>> {
        if let Some(cached) = self
            .samples
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(filename)
            .cloned()
        {
            return cached.ok_or_else(|| {
                VoiceError::new(format!("UTAU sample could not be decoded: {filename}"))
            });
        }
        let decoded = self
            .sample_path(filename)
            .and_then(|path| decode_wav(&path))
            .map(Arc::new);
        let stored = decoded.as_ref().ok().cloned();
        self.samples
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(filename.to_owned(), stored);
        decoded
    }
}

fn decode_wav(path: &Path) -> Result<DecodedSample> {
    use symphonia::core::{
        codecs::audio::AudioDecoderOptions,
        formats::{TrackType, probe::Hint},
        io::MediaSourceStream,
    };
    let file = File::open(path)?;
    if file.metadata()?.len() > 256 * 1024 * 1024 {
        return Err(VoiceError::new("UTAU sample file is too large"));
    }
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    hint.with_extension("wav");
    let mut format = symphonia::default::get_probe()
        .probe(&hint, stream, Default::default(), Default::default())
        .map_err(|error| VoiceError::new(format!("Unsupported UTAU sample: {error}")))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| VoiceError::new("UTAU sample contains no audio"))?;
    let id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or_else(|| VoiceError::new("UTAU sample codec information is missing"))?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(|error| VoiceError::new(format!("Unsupported UTAU sample codec: {error}")))?;
    let mut spec = None;
    let mut mono = Vec::<f32>::new();
    while let Some(packet) = format.next_packet().map_err(|error| VoiceError::new(error.to_string()))? {
        if packet.track_id != id {
            continue;
        }
        let audio = decoder
            .decode(&packet)
            .map_err(|error| VoiceError::new(format!("UTAU sample decode failed: {error}")))?;
        if audio.samples_interleaved() == 0 {
            continue;
        }
        let channels = audio.spec().channels().count();
        if !(1..=2).contains(&channels) {
            return Err(VoiceError::new(
                "Only mono and stereo UTAU samples are supported",
            ));
        }
        if spec.as_ref().is_some_and(|spec| spec != audio.spec()) {
            return Err(VoiceError::new(
                "UTAU sample changes sample rate or channel count",
            ));
        }
        spec = Some(audio.spec().clone());
        let frames = audio.samples_interleaved() / channels;
        let start = mono.len();
        let end = start
            .checked_add(frames)
            .filter(|end| *end <= 64 * 1024 * 1024)
            .ok_or_else(|| VoiceError::new("UTAU sample exceeds 64 million frames"))?;
        mono.resize(end, 0.0);
        let mut interleaved = vec![0.0; audio.samples_interleaved()];
        audio.copy_to_slice_interleaved(&mut interleaved);
        for frame in 0..frames {
            let value = if channels == 1 {
                interleaved[frame]
            } else {
                (interleaved[frame * 2] + interleaved[frame * 2 + 1]) * 0.5
            };
            mono[start + frame] = value;
        }
    }
    let spec = spec.ok_or_else(|| VoiceError::new("UTAU sample is empty"))?;
    if mono.is_empty() {
        return Err(VoiceError::new("UTAU sample is empty"));
    }
    Ok(DecodedSample {
        samples: mono,
        rate: spec.rate(),
    })
}

/// Convert a Turkish dotted phone name to a common UTAU alias fragment.
fn turkish_fragment(name: &str) -> &str {
    match name {
        "a." => "a",
        "e." => "e",
        "i." => "i",
        "o." => "o",
        "u." => "u",
        "E." => "e",
        "I." => "i",
        "O." => "o",
        "U." => "u",
        "C." => "ch",
        "S." => "sh",
        "c." => "j",
        "j." => "j",
        "g." => "g",
        "k." => "k",
        "h." => "h",
        "y." => "y",
        "ng." => "n",
        "b." => "b",
        "d." => "d",
        "f." => "f",
        "l." => "l",
        "m." => "m",
        "n." => "n",
        "p." => "p",
        "r." => "r",
        "s." => "s",
        "t." => "t",
        "v." => "v",
        "w." => "w",
        "z." => "z",
        other => other.trim_end_matches('.'),
    }
}

/// Alias candidates for one note. Turkish spelling is converted only when the
/// note or voice language is explicitly Turkish.
pub(crate) fn alias_candidates(lyric: &str, phonemes: &str, turkish: bool) -> Vec<String> {
    let mut candidates = Vec::new();
    let mut push = |value: String| {
        let value = value.trim().to_lowercase();
        if !value.is_empty() && !candidates.contains(&value) {
            candidates.push(value);
        }
    };
    if !phonemes.trim().is_empty() {
        for token in phonemes.split_whitespace() {
            push(token.to_owned());
        }
    }
    push(lyric.to_owned());
    push(lyric.trim().replace(char::is_whitespace, "_"));
    if turkish
        && let Ok(syllables) = crate::synthesis::score::lyrics::turkish::resolve(lyric)
    {
        for syllable in syllables {
            let mapped = syllable
                .iter()
                .map(|name| turkish_fragment(name))
                .collect::<String>();
            push(mapped);
            let names = syllable
                .iter()
                .map(|name| name.trim_end_matches('.'))
                .collect::<String>();
            push(names);
        }
    }
    candidates
}

pub(crate) fn load_voice(path: &Path) -> Result<Option<StdVoice>> {
    if !is_bank(path) {
        return Ok(None);
    }
    let bank = UtauBank::load(path)?;
    let normalized = bank.root.to_string_lossy().into_owned();
    let identity = if cfg!(windows) {
        normalized.to_uppercase()
    } else {
        normalized
    };
    let database_id = format!("utau:{}", super::hex(identity.as_bytes()));
    let name = bank.name.clone();
    let configuration = VoiceConfiguration::standard(
        VoiceFamily::Utau,
        name,
        "1".into(),
        String::new(),
        "japanese".into(),
    );
    Ok(Some(StdVoice {
        profile: bank.root.clone(),
        database_id,
        configuration,
        resources: StdResources::Utau { bank },
    }))
}

pub(crate) fn catalog_entry(path: &Path) -> Result<Option<(VoiceCatalogEntry, Vec<String>)>> {
    let Some(voice) = load_voice(path)? else {
        return Ok(None);
    };
    Ok(Some((voice.catalog_entry(), Vec::new())))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_utf8_oto_ini_fields_and_skips_unknown_lines() {
        let source = "\u{feff}a.wav=a,10,20,-30,40,5\n\
                      b.wav=ka, 1.5, 2.5, -3.5, 4.5, 0.5, extra=ignored\n\
                      # comment\n\
                      broken line\n\
                      bad.wav=x,not,a,number,1,2\n";
        let entries = parse_oto(source.as_bytes());
        assert_eq!(entries.len(), 2);
        let a = &entries["a"];
        assert_eq!(a.filename, "a.wav");
        assert_eq!(a.alias, "a");
        assert_eq!(
            (
                a.offset_ms,
                a.consonant_ms,
                a.cutoff_ms,
                a.preutterance_ms,
                a.overlap_ms
            ),
            (10.0, 20.0, -30.0, 40.0, 5.0)
        );
        let ka = &entries["ka"];
        assert_eq!(ka.filename, "b.wav");
        assert_eq!(
            (
                ka.offset_ms,
                ka.consonant_ms,
                ka.cutoff_ms,
                ka.preutterance_ms,
                ka.overlap_ms
            ),
            (1.5, 2.5, -3.5, 4.5, 0.5)
        );
    }

    #[test]
    fn parses_shift_jis_oto_ini_aliases() {
        let source = "あ.wav=あ,5,10,-20,15,3\n";
        let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(source);
        assert!(!had_errors);
        let entries = parse_oto(&encoded);
        let entry = entries.get("あ").expect("Shift-JIS alias");
        assert_eq!(entry.filename, "あ.wav");
        assert_eq!(entry.alias, "あ");
        assert_eq!(entry.offset_ms, 5.0);
        assert_eq!(entry.cutoff_ms, -20.0);
    }

    #[test]
    fn rejects_sample_paths_that_escape_the_bank() {
        let root = std::env::temp_dir().join(format!(
            "vokaledit-utau-path-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("oto.ini"), "a.wav=a,0,0,0,0,0\n").unwrap();
        let bank = UtauBank::load(&root).unwrap();
        assert!(bank.sample_path("../a.wav").is_err());
        assert!(bank.sample_path("/a.wav").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
