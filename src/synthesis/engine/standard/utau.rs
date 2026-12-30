//! Single-sample UTAU renderer: linear resampling, offset/preutterance/cutoff.
use std::sync::atomic::{AtomicBool, Ordering};

use crate::synthesis::{
    plan::{GlobalBlick, OwnerInput},
    voice::{
        Result, VoiceError,
        utau::{DecodedSample, OtoEntry, UtauBank, alias_candidates},
    },
};

use super::{NativeAudio, NativePhone};

struct NotePlan {
    note_id: u64,
    alias: String,
    start: f64,
    end: f64,
    midi: i32,
    play_start: f64,
    source_start: f64,
    source_end: f64,
    step: f64,
    sample: std::sync::Arc<DecodedSample>,
}

fn selected_language<'a>(input: &'a OwnerInput, note: &'a crate::synthesis::plan::NoteInput) -> Option<&'a str> {
    let pick = |value: Option<&'a serde_json::Value>| {
        value
            .and_then(|value| value.get("languageOverride"))
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
    };
    note.attributes
        .get("languageOverride")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
        .or_else(|| pick(Some(&input.voice.database)))
        .or_else(|| pick(Some(&input.voice.track_default_database)))
}

fn plan_note(
    bank: &UtauBank,
    input: &OwnerInput,
    note: &crate::synthesis::plan::NoteInput,
    output_rate: u32,
) -> std::result::Result<NotePlan, String> {
    let start_tick = note.onset.0.checked_add(input.content_offset.0)
        .ok_or_else(|| "UTAU note onset overflows".to_owned())?;
    let end_tick = start_tick.checked_add(note.duration)
        .ok_or_else(|| "UTAU note end overflows".to_owned())?;
    let start = input.tempo.seconds_at(GlobalBlick(start_tick));
    let end = input.tempo.seconds_at(GlobalBlick(end_tick));
    let midi = note.pitch.checked_add(input.pitch_offset)
        .filter(|pitch| (0..=127).contains(pitch))
        .ok_or_else(|| "UTAU note pitch exceeds MIDI range".to_owned())?;
    let turkish = selected_language(input, note)
        .is_some_and(|language| language.eq_ignore_ascii_case("turkish"));
    let candidates = alias_candidates(&note.lyrics, &note.phonemes, turkish);
    let Some(oto): Option<&OtoEntry> = bank.find_alias(&candidates) else {
        return Err(format!(
            "UTAU alias not found for lyric '{}'",
            note.lyrics.trim()
        ));
    };
    let sample = bank
        .sample(&oto.filename)
        .map_err(|error| error.to_string())?;
    let total = sample.samples.len() as f64 / f64::from(sample.rate);
    let source_start = (oto.offset_ms.max(0.0) / 1000.0).min(total);
    let source_end = if oto.cutoff_ms < 0.0 {
        total + oto.cutoff_ms / 1000.0
    } else if oto.cutoff_ms > 0.0 {
        oto.cutoff_ms / 1000.0
    } else {
        total
    }
    .clamp(source_start, total);
    if source_end - source_start <= 1.0 / f64::from(sample.rate) {
        return Err("UTAU oto.ini range selects no audio".into());
    }
    let preutterance = oto.preutterance_ms.max(0.0) / 1000.0;
    let play_start = start - preutterance;
    let pitch_ratio = 2.0_f64.powf((midi as f64 - 60.0) / 12.0);
    let step = (f64::from(sample.rate) / f64::from(output_rate)) * pitch_ratio;
    Ok(NotePlan {
        note_id: note.id,
        alias: oto.alias.clone(),
        start,
        end,
        midi,
        play_start,
        source_start,
        source_end,
        step,
        sample,
    })
}

pub(super) fn render(
    bank: &UtauBank,
    input: &OwnerInput,
    cancel: &AtomicBool,
    _emit: &mut super::stream::NativeObserver<'_>,
) -> Result<NativeAudio> {
    let output_rate = input.sample_rate.max(1);
    let mut plans = Vec::new();
    let mut errors = std::collections::BTreeMap::new();
    for note in &input.notes {
        if note
            .attributes
            .get("muted")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
        {
            continue;
        }
        if cancel.load(Ordering::Acquire) {
            return Err(VoiceError::new("UTAU synthesis cancelled"));
        }
        match plan_note(bank, input, note, output_rate) {
            Ok(plan) => plans.push(plan),
            Err(error) => {
                errors.insert(note.id, error);
            }
        }
    }
    if plans.is_empty() {
        let coverage = input
            .coverage()
            .ok_or_else(|| VoiceError::new("No notes to synthesize"))?;
        let origin = input.tempo.seconds_at(coverage.start).max(0.0);
        let end = input.tempo.seconds_at(coverage.end);
        let count = ((end - origin) * f64::from(output_rate)).ceil().max(1.0) as usize;
        if count > 64 * 1024 * 1024 {
            return Err(VoiceError::new("Audio range is too long"));
        }
        return Ok(NativeAudio {
            samples: vec![0.0; count],
            rate: output_rate,
            origin,
            pitch_origin: origin,
            pitch_hop: 0.005,
            pitch: Vec::new(),
            phones: Vec::new(),
            note_errors: errors,
        });
    }
    let origin = plans
        .iter()
        .map(|plan| plan.play_start.max(0.0).min(plan.start))
        .fold(f64::INFINITY, f64::min)
        .max(0.0);
    let end = plans
        .iter()
        .map(|plan| plan.end)
        .fold(f64::NEG_INFINITY, f64::max);
    let count = ((end - origin) * f64::from(output_rate)).ceil() as usize;
    if count == 0 || count > 64 * 1024 * 1024 {
        return Err(VoiceError::new("UTAU audio range is too long or empty"));
    }
    let mut samples = vec![0.0_f32; count];
    let mut pitch = Vec::new();
    let mut phones = Vec::new();
    for plan in &plans {
        if cancel.load(Ordering::Acquire) {
            return Err(VoiceError::new("UTAU synthesis cancelled"));
        }
        let out_begin = ((plan.play_start - origin) * f64::from(output_rate)).round();
        let out_end = ((plan.end - origin) * f64::from(output_rate)).round();
        let out_count = (out_end - out_begin).max(0.0) as usize;
        let source_first = plan.source_start * f64::from(plan.sample.rate);
        let source_last = plan.source_end * f64::from(plan.sample.rate);
        let voice = &plan.sample.samples;
        for index in 0..out_count {
            let position = source_first + index as f64 * plan.step;
            if position >= source_last {
                break;
            }
            let base = position.floor() as usize;
            let fraction = position - base as f64;
            let first = voice.get(base).copied().unwrap_or(0.0);
            let second = voice.get(base + 1).copied().unwrap_or(first);
            let value = first + (second - first) * fraction as f32;
            let target = out_begin as isize + index as isize;
            if target >= 0 && (target as usize) < samples.len() {
                samples[target as usize] += value;
            }
        }
        let hop = 0.005;
        let frames = ((plan.end - plan.start) / hop).ceil().max(0.0) as usize;
        for frame in 0..frames {
            pitch.push((plan.start + frame as f64 * hop, f64::from(plan.midi)));
        }
        phones.push(NativePhone {
            note_id: Some(plan.note_id),
            token_index: 0,
            symbol: plan.alias.clone(),
            start: plan.start,
            end: plan.end,
            strength: 0.0,
        });
    }
    if samples.iter().any(|sample| !sample.is_finite()) {
        return Err(VoiceError::new("UTAU render produced nonfinite samples"));
    }
    Ok(NativeAudio {
        samples,
        rate: output_rate,
        origin,
        pitch_origin: origin,
        pitch_hop: 0.005,
        pitch,
        phones,
        note_errors: errors,
    })
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthesis::{
        audio::{ChannelLayout, RenderedAudio, save_wav},
        engine::standard::StandardRenderer,
        plan::{GlobalBlick, LocalBlick, NoteInput, OwnerInput, TempoMapping, TempoPoint, VoiceInput},
        voice::utau::alias_candidates,
    };

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-utau-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_sine(path: &std::path::Path, hz: f32, seconds: f32) {
        let rate = 44_100u32;
        let count = (rate as f32 * seconds) as usize;
        let samples = (0..count)
            .map(|index| {
                0.4 * (2.0 * std::f32::consts::PI * hz * index as f32 / rate as f32).sin()
            })
            .collect::<Vec<_>>();
        let audio = RenderedAudio::new(rate, 0.0, ChannelLayout::Mono, samples).unwrap();
        save_wav(path, &audio).unwrap();
    }

    fn bank(name: &str, aliases: &str) -> std::path::PathBuf {
        let dir = temp_dir(name);
        write_sine(&dir.join("a.wav"), 1000.0, 2.0);
        std::fs::write(dir.join("oto.ini"), aliases).unwrap();
        dir
    }

    fn owner(lyrics: &str, language: Option<&str>, seconds: f32) -> OwnerInput {
        let mut attributes = crate::model::Extra::new();
        if let Some(language) = language {
            attributes.insert("languageOverride".into(), serde_json::json!(language));
        }
        let note = NoteInput {
            id: 1,
            onset: LocalBlick(0),
            duration: (f64::from(seconds) * 2.0 * crate::model::QUARTER as f64).round() as i64,
            pitch: 60,
            lyrics: lyrics.into(),
            phonemes: String::new(),
            musical_type: "singing".into(),
            attributes,
            extensions: crate::model::Extra::new(),
        };
        let mut database = serde_json::Map::new();
        if let Some(language) = language {
            database.insert("languageOverride".into(), serde_json::json!(language));
        }
        OwnerInput {
            experiments: Default::default(),
            group_id: "utau-test".into(),
            content_offset: GlobalBlick(0),
            visible_begin: GlobalBlick(0),
            visible_end: None,
            section_bounds: None,
            pitch_offset: 0,
            notes: vec![note],
            automation: Default::default(),
            pitch_controls: Vec::new(),
            system_pitch_delta: None,
            group_options: crate::model::Extra::new(),
            voice: VoiceInput {
                auto_pronunciation_adjustments: false,
                track_default_is_self: true,
                model_source_identity: None,
                database: serde_json::Value::Object(database),
                instance_options: crate::model::Extra::new(),
                track_default_database: serde_json::json!({}),
                track_default_options: crate::model::Extra::new(),
                track_options: crate::model::Extra::new(),
                dictionary: None,
            },
            tempo: TempoMapping {
                origin_seconds: 0.0,
                points: vec![TempoPoint { position: GlobalBlick(0), bpm: 120.0 }],
                extensions: crate::model::Extra::new(),
                event_extensions: Vec::new(),
            },
            sample_rate: 48_000,
            output_options: crate::model::Extra::new(),
            project_options: crate::model::Extra::new(),
        }
    }

    fn peak_hz(samples: &[f32], rate: f64) -> f64 {
        let edge = samples.len() / 4;
        let window = &samples[edge..samples.len().saturating_sub(edge).max(edge + 1)];
        let crossings = window
            .windows(2)
            .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
            .count();
        crossings as f64 * rate / window.len() as f64
    }

    #[test]
    fn renders_single_sample_with_linear_resampler_and_note_pitch() {
        let dir = bank("render", "a.wav=a,0,10,-10,20,5\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let clip = renderer
            .render(&owner("a", None, 0.4), &AtomicBool::new(false))
            .unwrap();
        let samples = clip.audio.samples();
        assert!(samples.len() > 5_000);
        assert!(samples.iter().any(|sample| sample.abs() > 0.05));
        let hz = peak_hz(samples, f64::from(clip.audio.sample_rate()));
        assert!((hz - 1000.0).abs() < 80.0, "pitch frequency was {hz} Hz");

        let mut input = owner("a", None, 0.4);
        input.notes[0].pitch = 72;
        let clip = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let hz = peak_hz(clip.audio.samples(), f64::from(clip.audio.sample_rate()));
        assert!((hz - 2000.0).abs() < 120.0, "octave pitch frequency was {hz} Hz");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_alias_returns_note_error_instead_of_crashing() {
        let dir = bank("missing", "a.wav=a,0,10,-10,20,5\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let clip = renderer
            .render(&owner("no_such_alias", None, 0.2), &AtomicBool::new(false))
            .unwrap();
        assert!(clip.visuals.phonemes.0.iter().any(|phone| phone.error.is_some()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn turkish_alias_adapter_runs_only_when_turkish_is_selected() {
        assert!(!alias_candidates("çok", "", false).contains(&"chok".to_owned()));
        assert!(alias_candidates("çok", "", true).contains(&"chok".to_owned()));
        let dir = bank("turkish", "a.wav=chok,0,10,-10,20,5\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let selected = renderer
            .render(&owner("çok", Some("turkish"), 0.3), &AtomicBool::new(false))
            .unwrap();
        assert!(selected.audio.samples().iter().any(|sample| sample.abs() > 0.05));
        let plain = renderer
            .render(&owner("çok", None, 0.3), &AtomicBool::new(false))
            .unwrap();
        assert!(plain.visuals.phonemes.0.iter().any(|phone| phone.error.is_some()));
        let _ = std::fs::remove_dir_all(dir);
    }
}
