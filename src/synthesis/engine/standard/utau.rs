//! Single-sample UTAU renderer: selectable linear or Lanczos resampling,
//! offset/preutterance/cutoff.
use std::{
    collections::{HashMap, VecDeque, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    sync::{Arc, Mutex, atomic::{AtomicBool, AtomicUsize, Ordering}},
};

use crate::model::PitchControl;
use crate::synthesis::{
    plan::{GlobalBlick, OwnerInput},
    engine::RenderStage,
    settings::UtauResamplerQuality,
    voice::{
        Result, VoiceError,
        utau::{DecodedSample, UtauBank, UtauNoteContext, alias_candidates},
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
    consonant_seconds: f64,
    step: f64,
    overlap_seconds: f64,
    /// User pitch curves converted to `(seconds, semitone delta from midi)` points.
    /// UST pitch bends and hand-drawn curves live here.
    pitch_curves: Vec<Vec<(f64, f64)>>,
    /// AI tuner / pitch-deviation fallback, `(seconds, semitone delta)`.
    /// Used only where no user curve applies (user curve > tuner > flat).
    tuner_curve: Option<Vec<(f64, f64)>>,
    /// Microtonal tuning from the note, in semitones.
    detune: f64,
    pitch_shift: f64,
    /// Approximate gender / formant shift from the `g` flag, in semitones.
    gender_shift: f64,
    /// `L` flag length multiplier (0.25..=2.0).
    length_scale: f64,
    attack_boost: f32,
    hard_start: bool,
    breath_seconds: f64,
    silence_seconds: f64,
    /// Steady breath/noise amount from the `b` flag.
    breath_noise: f32,
    /// `Y` flag tail curve (-1..=1).
    tail_curve: f32,
    /// `t` flag tail transition in seconds.
    tail_fade_seconds: f64,
    sample: std::sync::Arc<DecodedSample>,
    /// Raw `utauFlags` attribute used by this note; part of the audio cache key.
    flags_raw: String,
    /// UTAU note volume (percent, 100 = unity) applied to the rendered PCM.
    volume_gain: f32,
    /// UTAU note pan (-100 left .. 100 right), applied while mixing.
    pan: f64,
    /// Clamped UTAU velocity (0..200, 100 = neutral); part of the cache key.
    velocity: f64,
    /// Slight overall level change from velocity.
    velocity_gain: f32,
    /// Attack envelope change from velocity (-1 = soft, 0 = neutral, 1 = strong).
    velocity_factor: f32,
    /// Overlap fade-in length multiplier from velocity.
    velocity_fade_scale: f64,
    /// UTAU modulation as a multiplier (0..2, 1 = current pitch curves).
    modulation_scale: f64,
    /// UTAU note envelope points and levels.
    envelope: crate::model::UtauEnvelope,
    /// Output frames after the shared origin is known.
    out_count: usize,
}

const SINC_RADIUS: f64 = 8.0;
const SINC_TABLE_SIZE: usize = 8192;

fn sinc_table() -> &'static [f32] {
    static TABLE: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        (0..=SINC_TABLE_SIZE)
            .map(|index| {
                let u = SINC_RADIUS * index as f64 / SINC_TABLE_SIZE as f64;
                let value = if u == 0.0 {
                    1.0
                } else {
                    let pi_u = std::f64::consts::PI * u;
                    let pi_w = pi_u / SINC_RADIUS;
                    (pi_u.sin() / pi_u) * (pi_w.sin() / pi_w)
                };
                value as f32
            })
            .collect()
    })
}

fn lanczos(u: f64) -> f64 {
    if u >= SINC_RADIUS {
        return 0.0;
    }
    let table = sinc_table();
    let position = u * SINC_TABLE_SIZE as f64 / SINC_RADIUS;
    let index = position.floor() as usize;
    let fraction = position - index as f64;
    let first = f64::from(table[index.min(table.len() - 1)]);
    let second = f64::from(table[(index + 1).min(table.len() - 1)]);
    first + (second - first) * fraction
}

/// Windowed-sinc (Lanczos) resampling for one source position. When reading
/// faster than 1 source sample per output sample, the kernel cutoff lowers to
/// prevent aliasing. Weights are normalized so sample level stays stable.
fn sample_sinc(voice: &[f32], position: f64, step: f64) -> f32 {
    if position < 0.0 || position >= voice.len() as f64 {
        return 0.0;
    }
    let cutoff = (1.0 / step.max(1.0)).clamp(0.25, 1.0);
    let radius = (SINC_RADIUS / cutoff).ceil() as isize;
    let center = position.floor() as isize;
    let mut sum = 0.0_f64;
    let mut weight_sum = 0.0_f64;
    for offset in (-radius + 1)..=radius {
        let index = center + offset;
        if index < 0 || index as usize >= voice.len() {
            continue;
        }
        let distance = position - index as f64;
        let weight = lanczos(distance.abs() * cutoff) * cutoff;
        if weight == 0.0 {
            continue;
        }
        sum += f64::from(voice[index as usize]) * weight;
        weight_sum += weight;
    }
    if weight_sum.abs() > 1e-9 {
        (sum / weight_sum) as f32
    } else {
        0.0
    }
}

/// Low-cost linear interpolation used by the "Fast" resampler preset.
fn sample_linear(voice: &[f32], position: f64) -> f32 {
    if position < 0.0 || position >= voice.len() as f64 {
        return 0.0;
    }
    let index = position.floor() as usize;
    let fraction = (position - index as f64) as f32;
    let first = voice[index];
    let second = voice.get(index + 1).copied().unwrap_or(first);
    first + (second - first) * fraction
}

fn resample(voice: &[f32], position: f64, step: f64, quality: UtauResamplerQuality) -> f32 {
    match quality {
        UtauResamplerQuality::Fast => sample_linear(voice, position),
        UtauResamplerQuality::HighQuality => sample_sinc(voice, position, step),
    }
}

fn smooth_pitch_curve(points: &[(f64, f64)], strength: f64) -> Vec<(f64, f64)> {
    let Some(first) = points.first() else { return Vec::new() };
    let Some(last) = points.last() else { return Vec::new() };
    let span = last.0 - first.0;
    if points.len() < 2 || span <= 0.0 {
        return points.to_vec();
    }
    let interval = 0.005;
    let samples_count = ((span / interval).ceil() as usize + 1).max(2);
    let mut values = Vec::with_capacity(samples_count);
    for index in 0..samples_count {
        let time = (first.0 + index as f64 * interval).min(last.0);
        let mut value = last.1;
        for pair in points.windows(2) {
            let (left, right) = (pair[0], pair[1]);
            if time >= left.0 && time <= right.0 {
                let width = right.0 - left.0;
                value = if width <= 0.0 {
                    right.1
                } else {
                    left.1 + (right.1 - left.1) * ((time - left.0) / width)
                };
                break;
            }
            if time < left.0 {
                value = left.1;
                break;
            }
        }
        values.push(value);
    }
    let tau_ms = (5.0 + strength * 0.35).min(80.0);
    let radius = ((tau_ms / 5.0).round() as usize).max(1);
    let mut smoothed = values.clone();
    for _ in 0..2 {
        let previous = smoothed;
        let mut next = previous.clone();
        for (index, item) in next.iter_mut().enumerate() {
            let begin = index.saturating_sub(radius);
            let end = (index + radius + 1).min(previous.len());
            let mean = previous[begin..end].iter().sum::<f64>() / (end - begin) as f64;
            *item = mean;
        }
        smoothed = next;
    }
    smoothed
        .into_iter()
        .enumerate()
        .map(|(index, value)| ((first.0 + index as f64 * interval).min(last.0), value))
        .collect()
}

fn sample_curve(curve: &[(f64, f64)], seconds: f64) -> Option<f64> {
    let first = curve.first()?;
    let last = curve.last()?;
    if seconds < first.0 || seconds > last.0 {
        return None;
    }
    let index = curve.partition_point(|point| point.0 < seconds);
    let value = if index == 0 {
        first.1
    } else if index >= curve.len() {
        last.1
    } else {
        let left = curve[index - 1];
        let right = curve[index];
        let width = right.0 - left.0;
        if width <= 0.0 {
            right.1
        } else {
            let fraction = ((seconds - left.0) / width).clamp(0.0, 1.0);
            left.1 + (right.1 - left.1) * fraction
        }
    };
    Some(value)
}

impl NotePlan {
    /// Returns the user curve value when a drawn or UST pitch curve covers this
    /// time. Nothing is returned outside the curve so the tuner or flat base can
    /// show through without the tuner covering the user curve.
    fn user_pitch_delta(&self, seconds: f64) -> Option<f64> {
        let mut value = None;
        for curve in &self.pitch_curves {
            if let Some(sample) = sample_curve(curve, seconds) {
                value = Some(sample);
            }
        }
        value
    }

    fn tuner_pitch_delta(&self, seconds: f64) -> Option<f64> {
        self.tuner_curve
            .as_deref()
            .and_then(|curve| sample_curve(curve, seconds))
    }

    /// Priority: user curve > tuner > flat note pitch (+ F flag shift + g formant approximation + detune).
    /// UTAU modulation multiplies the pitch curve/tuner modulation only.
    fn pitch_delta(&self, seconds: f64) -> f64 {
        if let Some(user) = self.user_pitch_delta(seconds) {
            return user * self.modulation_scale + self.pitch_shift + self.gender_shift;
        }
        let base = self.pitch_shift + self.gender_shift + self.detune;
        base + self.tuner_pitch_delta(seconds).unwrap_or(0.0) * self.modulation_scale
    }
}

fn note_pitch_curves(
    input: &OwnerInput,
    note: &crate::synthesis::plan::NoteInput,
) -> Vec<Vec<(f64, f64)>> {
    let mut curves = Vec::new();
    for control in &input.pitch_controls {
        let PitchControl::Curve(curve) = control else {
            continue;
        };
        let mut points = Vec::new();
        for (local, pitch) in curve.absolute_points() {
            let global = local.checked_add(input.content_offset.0);
            let Some(global) = global else { continue };
            let seconds = input.tempo.seconds_at(GlobalBlick(global));
            if !seconds.is_finite() || !pitch.is_finite() {
                continue;
            }
            let delta = pitch - f64::from(note.pitch);
            if !delta.is_finite() {
                continue;
            }
            points.push((seconds, delta));
        }
        points.sort_by(|left, right| left.0.total_cmp(&right.0));
        points.dedup_by(|later, earlier| {
            if (later.0 - earlier.0).abs() > 1e-9 {
                return false;
            }
            earlier.1 = later.1;
            true
        });
        if points.len() >= 2 {
            curves.push(points);
        }
    }
    curves
}

/// Samples the AI tuner / pitch deviation automation into a short curve for a
/// note. The automation is stored in group-local ticks as cents from the note
/// pitch, like the existing SV1/SV2/Flat tuning path.
fn tuner_pitch_curve(
    input: &OwnerInput,
    note: &crate::synthesis::plan::NoteInput,
    start: f64,
    end: f64,
) -> Option<Vec<(f64, f64)>> {
    let curve = input.automation.get("pitchDelta")?;
    let first = curve.points.first()?.0;
    let last = curve.points.last()?.0;
    let note_end = note.onset.0.checked_add(note.duration)?;
    // Do not let a tuner curve leak onto notes outside its stored range.
    if note_end <= first || note.onset.0 >= last {
        return None;
    }
    let span = end - start;
    if !span.is_finite() || span <= 0.0 {
        return None;
    }
    let step = 0.005;
    let count = ((span / step).ceil() as usize + 1).max(2);
    let mut points: Vec<(f64, f64)> = Vec::with_capacity(count);
    for index in 0..count {
        let seconds = (start + index as f64 * step).min(end);
        let global = input.tempo.position_at(seconds).0;
        let local = (i128::from(global) - i128::from(input.content_offset.0))
            .clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
        let cents = f64::from(curve.sample(local, 0.0));
        if !cents.is_finite() {
            continue;
        }
        let value = cents / 100.0;
        if let Some(previous) = points.last_mut()
            && (previous.0 - seconds).abs() <= 1e-9
        {
            previous.1 = value;
            continue;
        }
        points.push((seconds, value));
    }
    (points.len() >= 2).then_some(points)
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
    context: &UtauNoteContext,
) -> std::result::Result<NotePlan, String> {
    let start_tick = note.onset.0.checked_add(input.content_offset.0)
        .ok_or_else(|| "UTAU note onset overflows".to_owned())?;
    let end_tick = start_tick.checked_add(note.duration)
        .ok_or_else(|| "UTAU note end overflows".to_owned())?;
    let timing_offset = note
        .extensions
        .get("tNoteOffset")
        .or_else(|| note.attributes.get("tNoteOffset"))
        .and_then(serde_json::Value::as_f64)
        .filter(|value| value.is_finite())
        .unwrap_or(0.0);
    let start = input.tempo.seconds_at(GlobalBlick(start_tick)) + timing_offset;
    let mut end = input.tempo.seconds_at(GlobalBlick(end_tick)) + timing_offset;
    if end <= start {
        return Err("UTAU note timing offset makes note empty".into());
    }
    let detune = note
        .extensions
        .get("detune")
        .and_then(serde_json::Value::as_f64)
        .filter(|value| value.is_finite() && *value != 0.0)
        .or_else(|| {
            note.attributes
                .get("detune")
                .and_then(serde_json::Value::as_f64)
                .filter(|value| value.is_finite())
        })
        .unwrap_or(0.0)
        / 100.0;
    let midi = note.pitch.checked_add(input.pitch_offset)
        .filter(|pitch| (0..=127).contains(pitch))
        .ok_or_else(|| "UTAU note pitch exceeds MIDI range".to_owned())?;
    let turkish = selected_language(input, note)
        .is_some_and(|language| language.eq_ignore_ascii_case("turkish"))
        || note.lyrics.chars().any(|ch| {
            matches!(
                ch,
                'ç' | 'ğ' | 'ı' | 'İ' | 'ö' | 'ş' | 'ü' | 'Ç' | 'Ğ' | 'Ö' | 'Ş' | 'Ü'
            )
        });
    let mut candidates = alias_candidates(&note.lyrics, &note.phonemes, turkish);
    if input.experiments.openutau_utau_renderer {
        let extra = crate::render::openutau::phonemizer::alias_candidates(
            &note.lyrics,
            &note.phonemes,
            context.previous_lyric,
            context.next_lyric,
        );
        let mut merged = extra;
        for candidate in candidates {
            if !merged.contains(&candidate) {
                merged.push(candidate);
            }
        }
        candidates = merged;
    }
    let lyric = note.lyrics.trim();
    let Some(oto) = bank.resolve_note(&candidates, midi, context) else {
        return Err(format!(
            "UTAU alias not found for lyric '{lyric}' in bank '{}' / '{lyric}' liriği için '{}' bankasında UTAU alias bulunamadı",
            bank.name, bank.name
        ));
    };
    let sample = bank
        .sample(&oto.filename)
        .map_err(|error| error.to_string())?;
    if sample.silent {
        return Err(format!("UTAU sample is silent: {}", oto.filename));
    }
    let total = sample.samples.len() as f64 / f64::from(sample.rate);
    let (source_start, source_end) =
        crate::synthesis::voice::utau::oto_range_seconds(oto.offset_ms, oto.cutoff_ms, total);
    if source_end - source_start <= 1.0 / f64::from(sample.rate) {
        return Err("UTAU oto.ini range selects no audio".into());
    }
    let consonant_seconds = oto.consonant_ms.max(0.0) / 1000.0;
    let preutterance = oto.preutterance_ms.max(0.0) / 1000.0;
    let play_start = start - preutterance;
    let overlap_seconds = oto.overlap_ms.max(0.0) / 1000.0;
    let mut pitch_curves = note_pitch_curves(input, note);
    let tuner_curve = tuner_pitch_curve(input, note, start, end);
    let mut pitch_shift = 0.0;
    let mut gender_shift = 0.0;
    let mut length_scale = 1.0;
    let mut attack_boost = 0.0_f32;
    let mut hard_start = false;
    let mut breath_seconds = 0.0;
    let mut silence_seconds = 0.0;
    let mut breath_noise = 0.0_f32;
    let mut tail_curve = 0.0_f32;
    let mut tail_fade_seconds = 0.0;
    let note_flags = note
        .attributes
        .get(crate::model::UTAU_FLAGS_KEY)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let project_flags = input
        .project_options
        .get(crate::model::UTAU_FLAGS_KEY)
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let flags_raw = note_flags.or(project_flags).unwrap_or_default();
    let flags = crate::model::parse_utau_flags(&flags_raw);
    if let Some(flag) = crate::model::utau_flag_entry(&flags, 'g') {
        let value = flag.value.unwrap_or(20.0).clamp(-100.0, 100.0);
        gender_shift = (value / 100.0 * 2.0).clamp(-2.0, 2.0);
    }
    if let Some(flag) = crate::model::utau_flag_entry(&flags, 'B') {
        let value = flag.value.unwrap_or(40.0);
        let strength = if value == 0.0 { 40.0 } else { value.abs().clamp(1.0, 100.0) };
        attack_boost = (strength / 100.0 * 0.8) as f32;
        hard_start = true;
        for curve in &mut pitch_curves {
            *curve = smooth_pitch_curve(curve, strength);
        }
    }
    if let Some(flag) = crate::model::utau_flag_entry(&flags, 'Y') {
        tail_curve = (flag.value.unwrap_or(0.0).clamp(-100.0, 100.0) / 100.0) as f32;
    }
    if let Some(flag) = crate::model::utau_flag_entry(&flags, 'F') {
        pitch_shift = flag.value.unwrap_or(0.0).clamp(-24.0, 24.0);
    }
    if let Some(flag) = crate::model::utau_flag_entry(&flags, 'L') {
        let value = flag.value.unwrap_or(0.0);
        length_scale = (1.0 + value / 100.0).clamp(0.25, 2.0);
    }
    if let Some(flag) = crate::model::utau_flag_entry(&flags, 'H') {
        let value = flag.value.unwrap_or(50.0);
        let ms = if value == 0.0 { 50.0 } else { value.abs().clamp(1.0, 1000.0) };
        breath_seconds = ms / 1000.0;
    }
    if let Some(flag) = crate::model::utau_flag_entry(&flags, 'h') {
        let value = flag.value.unwrap_or(50.0);
        let ms = if value == 0.0 { 50.0 } else { value.abs().clamp(1.0, 1000.0) };
        silence_seconds = ms / 1000.0;
    }
    if let Some(flag) = crate::model::utau_flag_entry(&flags, 'b') {
        let value = flag.value.unwrap_or(20.0).clamp(0.0, 100.0);
        breath_noise = (value / 100.0 * 0.08) as f32;
    }
    if let Some(flag) = crate::model::utau_flag_entry(&flags, 't') {
        let value = flag.value.unwrap_or(20.0).abs().clamp(0.0, 250.0);
        tail_fade_seconds = value / 1000.0;
    }
    end = start + (end - start) * length_scale;
    let pitch_ratio = 2.0_f64.powf((f64::from(midi) + detune + pitch_shift + gender_shift - 60.0) / 12.0);
    let step = (f64::from(sample.rate) / f64::from(output_rate)) * pitch_ratio;
    let volume_gain = (crate::model::utau_volume(&note.attributes) / 100.0) as f32;
    let pan = crate::model::utau_pan(&note.attributes);
    let velocity = crate::model::utau_velocity(&note.attributes);
    let velocity_factor = ((velocity - 100.0) / 100.0) as f32;
    let velocity_gain = 1.0 + 0.15 * velocity_factor;
    let velocity_fade_scale = (1.0 - 0.5 * f64::from(velocity_factor)).clamp(0.5, 1.5);
    let modulation_scale = crate::model::utau_modulation(&note.attributes) / 100.0;
    let envelope = crate::model::utau_envelope(&note.attributes);
    attack_boost = (attack_boost + 0.25 * velocity_factor).clamp(-0.5, 1.05);
    Ok(NotePlan {
        note_id: note.id,
        alias: oto.alias.clone(),
        start,
        end,
        midi,
        play_start,
        source_start,
        source_end,
        consonant_seconds,
        step,
        overlap_seconds,
        pitch_curves,
        tuner_curve,
        detune,
        pitch_shift,
        gender_shift,
        length_scale,
        attack_boost,
        hard_start,
        breath_seconds,
        silence_seconds,
        breath_noise,
        tail_curve,
        tail_fade_seconds,
        sample,
        flags_raw,
        volume_gain,
        pan,
        velocity,
        velocity_gain,
        velocity_factor,
        velocity_fade_scale,
        modulation_scale,
        envelope,
        out_count: 0,
    })
}

const NOTE_CACHE_MAX_BYTES: usize = 32 * 1024 * 1024;

struct NoteCache {
    entries: HashMap<u64, Arc<[f32]>>,
    order: VecDeque<u64>,
    bytes: usize,
    fingerprint: u64,
    quality: Option<UtauResamplerQuality>,
    openutau: Option<bool>,
    hits: usize,
    misses: usize,
}

impl NoteCache {
    fn new() -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            fingerprint: 0,
            quality: None,
            openutau: None,
            hits: 0,
            misses: 0,
        }
    }

    fn invalidate_if_needed(&mut self, fingerprint: u64, quality: UtauResamplerQuality, openutau: bool) {
        if self.fingerprint != fingerprint || self.quality != Some(quality) || self.openutau != Some(openutau) {
            self.entries.clear();
            self.order.clear();
            self.bytes = 0;
            self.fingerprint = fingerprint;
            self.quality = Some(quality);
            self.openutau = Some(openutau);
        }
    }

    fn get(&mut self, key: u64) -> Option<Arc<[f32]>> {
        let value = self.entries.get(&key).cloned();
        if value.is_some() {
            self.hits = self.hits.saturating_add(1);
        } else {
            self.misses = self.misses.saturating_add(1);
        }
        value
    }

    fn insert(&mut self, key: u64, samples: Arc<[f32]>) {
        if self.entries.contains_key(&key) {
            return;
        }
        let bytes = samples.len().saturating_mul(std::mem::size_of::<f32>());
        if bytes > NOTE_CACHE_MAX_BYTES {
            return;
        }
        while self.bytes.saturating_add(bytes) > NOTE_CACHE_MAX_BYTES {
            let Some(old) = self.order.pop_front() else { break };
            if let Some(removed) = self.entries.remove(&old) {
                self.bytes = self.bytes.saturating_sub(removed.len() * std::mem::size_of::<f32>());
            }
        }
        self.bytes = self.bytes.saturating_add(bytes);
        self.order.push_back(key);
        self.entries.insert(key, samples);
    }
}

fn bank_fingerprint(bank: &UtauBank) -> u64 {
    let mut hasher = DefaultHasher::new();
    for name in ["oto.ini", "presamp.ini", "wordlist.txt", "prefix.map"] {
        let path = bank.root.join(name);
        match std::fs::read(&path) {
            Ok(bytes) => {
                1u8.hash(&mut hasher);
                bytes.hash(&mut hasher);
            }
            Err(_) => 0u8.hash(&mut hasher),
        }
    }
    hasher.finish()
}

fn hash_curve(curve: &[(f64, f64)], hasher: &mut DefaultHasher) {
    curve.len().hash(hasher);
    for (time, value) in curve {
        time.to_bits().hash(hasher);
        value.to_bits().hash(hasher);
    }
}

fn note_cache_key(
    plan: &NotePlan,
    output_rate: u32,
    quality: UtauResamplerQuality,
    openutau: bool,
    fingerprint: u64,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    fingerprint.hash(&mut hasher);
    (matches!(quality, UtauResamplerQuality::Fast) as u8).hash(&mut hasher);
    openutau.hash(&mut hasher);
    output_rate.hash(&mut hasher);
    plan.alias.hash(&mut hasher);
    plan.flags_raw.hash(&mut hasher);
    plan.volume_gain.to_bits().hash(&mut hasher);
    plan.velocity.to_bits().hash(&mut hasher);
    plan.velocity_gain.to_bits().hash(&mut hasher);
    plan.velocity_factor.to_bits().hash(&mut hasher);
    plan.velocity_fade_scale.to_bits().hash(&mut hasher);
    plan.modulation_scale.to_bits().hash(&mut hasher);
    for value in [
        plan.envelope.p1,
        plan.envelope.p2,
        plan.envelope.p3,
        plan.envelope.p4,
        plan.envelope.p5,
        plan.envelope.v1,
        plan.envelope.v2,
        plan.envelope.v3,
        plan.envelope.v4,
        plan.envelope.v5,
    ] {
        value.to_bits().hash(&mut hasher);
    }
    plan.sample.rate.hash(&mut hasher);
    plan.sample.samples.len().hash(&mut hasher);
    plan.midi.hash(&mut hasher);
    plan.detune.to_bits().hash(&mut hasher);
    plan.pitch_shift.to_bits().hash(&mut hasher);
    plan.gender_shift.to_bits().hash(&mut hasher);
    plan.length_scale.to_bits().hash(&mut hasher);
    plan.attack_boost.to_bits().hash(&mut hasher);
    plan.hard_start.hash(&mut hasher);
    plan.breath_seconds.to_bits().hash(&mut hasher);
    plan.silence_seconds.to_bits().hash(&mut hasher);
    plan.breath_noise.to_bits().hash(&mut hasher);
    plan.tail_curve.to_bits().hash(&mut hasher);
    plan.tail_fade_seconds.to_bits().hash(&mut hasher);
    plan.overlap_seconds.to_bits().hash(&mut hasher);
    plan.source_start.to_bits().hash(&mut hasher);
    plan.source_end.to_bits().hash(&mut hasher);
    plan.consonant_seconds.to_bits().hash(&mut hasher);
    plan.out_count.hash(&mut hasher);
    // Flat notes can reuse their rendered sample at any onset. Curves and the
    // tuner sample absolute time, so include the timing in the key for them.
    if !plan.pitch_curves.is_empty() || plan.tuner_curve.is_some() {
        plan.start.to_bits().hash(&mut hasher);
        plan.end.to_bits().hash(&mut hasher);
        plan.play_start.to_bits().hash(&mut hasher);
        plan.pitch_curves.len().hash(&mut hasher);
        for curve in &plan.pitch_curves {
            hash_curve(curve, &mut hasher);
        }
        if let Some(curve) = &plan.tuner_curve {
            1u8.hash(&mut hasher);
            hash_curve(curve, &mut hasher);
        } else {
            0u8.hash(&mut hasher);
        }
    }
    hasher.finish()
}

fn cancelled_error() -> VoiceError {
    VoiceError::new("UTAU synthesis cancelled")
}

fn render_note_pcm(
    plan: &NotePlan,
    output_rate: u32,
    quality: UtauResamplerQuality,
    openutau: bool,
    cancel: &AtomicBool,
    seed: u64,
) -> Result<Arc<[f32]>> {
    let out_count = plan.out_count;
    let mut local = vec![0.0_f32; out_count];
    let source_rate_f64 = f64::from(plan.sample.rate);
    let source_first = plan.source_start * source_rate_f64;
    let source_last = plan.source_end * source_rate_f64;
    let source_span = (source_last - source_first).max(0.0);
    let consonant_samples = plan.consonant_seconds * source_rate_f64;
    let min_loop = (source_span * 0.5).min(0.010 * source_rate_f64);
    let loop_start = (source_first + consonant_samples)
        .min((source_last - min_loop).max(source_first))
        .clamp(source_first, source_last.max(source_first));
    let loop_span = (source_last - loop_start).max(0.0);
    let loop_fade = if loop_span > 2.0 {
        (loop_span * 0.25).min(0.012 * source_rate_f64).max(0.0)
    } else {
        0.0
    };
    let loop_advance = (loop_span - loop_fade).max(1.0);
    let voice = &plan.sample.samples;
    let output_rate_f64 = f64::from(output_rate);
    let fade_frames = if plan.hard_start {
        0
    } else {
        ((plan.overlap_seconds * output_rate_f64).round().max(0.0) * plan.velocity_fade_scale)
            .round() as usize
    };
    let silence_frames = (plan.silence_seconds * output_rate_f64).round().max(0.0) as usize;
    let playback_frames = out_count.saturating_sub(silence_frames);
    let openutau_voice = if openutau {
        let mut target_midi = Vec::with_capacity(playback_frames);
        for index in 0..playback_frames {
            let seconds = plan.play_start + index as f64 / output_rate_f64;
            // The OpenUtau path applies the `g` flag as a formant shift instead
            // of a pitch shift, so remove it from the target pitch curve.
            target_midi.push(f64::from(plan.midi) + plan.pitch_delta(seconds) - plan.gender_shift);
        }
        let breath_amount = (f64::from(plan.breath_noise) / 0.08).clamp(0.0, 1.0);
        let breathiness = if plan.breath_seconds > 0.0 {
            (0.75 + 0.25 * breath_amount) as f32
        } else {
            (0.5 + 0.5 * breath_amount) as f32
        };
        let params = crate::render::openutau::resampler::WorldlineParams {
            gender: (0.5 + plan.gender_shift / 2.0).clamp(0.0, 1.0) as f32,
            tension: (0.5 + 0.5 * f64::from(plan.attack_boost.clamp(-0.5, 1.0))).clamp(0.0, 1.0) as f32,
            breathiness: breathiness.clamp(0.0, 1.0),
            voicing: 1.0,
        };
        let request = crate::render::openutau::resampler::WorldlineRequest {
            source: &plan.sample.samples,
            source_rate: plan.sample.rate,
            source_start: plan.source_start,
            source_end: plan.source_end,
            loop_start: loop_start / source_rate_f64,
            output_rate,
            out_count: playback_frames,
            target_midi: &target_midi,
            params,
            seed,
        };
        Some(
            crate::render::openutau::resampler::render(&request)
                .map_err(|error| VoiceError::new(format!("OpenUtau render failed: {error}")))?,
        )
    } else {
        None
    };
    let envelope_duration = playback_frames as f64 / output_rate_f64;
    let release_frames = if silence_frames > 0 {
        playback_frames.min((output_rate_f64 * 0.005).round().max(1.0) as usize)
    } else {
        0
    };
    let tail_fade_frames = ((plan.tail_fade_seconds * output_rate_f64).round().max(0.0) as usize)
        .min(playback_frames);
    let tail_curve_start = playback_frames * 3 / 4;
    let mut position = source_first;
    let mut noise_state = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    let mut breath_filter = 0.0_f32;
    for index in 0..playback_frames {
        if index & 1023 == 0 {
            if cancel.load(Ordering::Acquire) || crate::synthesis::execution::checkpoint().is_err() {
                return Err(cancelled_error());
            }
        }
        if openutau_voice.is_none() && loop_span > 1.0 && position >= source_last {
            position = loop_start + loop_fade + (position - source_last) % loop_advance;
        }
        let step = if plan.pitch_curves.is_empty() && plan.tuner_curve.is_none() {
            plan.step
        } else {
            let seconds = plan.play_start + index as f64 / output_rate_f64;
            let midi = f64::from(plan.midi) + plan.pitch_delta(seconds);
            (f64::from(plan.sample.rate) / output_rate_f64)
                * 2.0_f64.powf((midi - 60.0) / 12.0)
        };
        let mut gain = if fade_frames > 0 && index < fade_frames {
            index as f32 / fade_frames as f32
        } else {
            1.0
        };
        let elapsed = index as f64 / output_rate_f64;
        if plan.attack_boost != 0.0 && elapsed < 0.06 {
            let decay = (1.0 - elapsed / 0.06).max(0.0) as f32;
            gain *= (1.0 + plan.attack_boost * decay).max(0.0);
        }
        if plan.tail_curve.abs() > 1e-6 && index >= tail_curve_start && playback_frames > tail_curve_start {
            let fraction = (index - tail_curve_start) as f32
                / (playback_frames - tail_curve_start).max(1) as f32;
            if plan.tail_curve > 0.0 {
                gain *= (1.0 - 0.6 * plan.tail_curve * fraction).clamp(0.05, 1.0);
            } else {
                gain *= (1.0 + 0.6 * (-plan.tail_curve) * fraction).clamp(1.0, 1.6);
            }
        }
        if tail_fade_frames > 0 && index + tail_fade_frames >= playback_frames {
            let remaining = (playback_frames - index) as f32 / tail_fade_frames as f32;
            gain *= remaining.clamp(0.0, 1.0);
        }
        if release_frames > 0 && index + release_frames >= playback_frames {
            let remaining = (playback_frames - index) as f32 / release_frames as f32;
            gain *= remaining.clamp(0.0, 1.0);
        }
        let mut value = match &openutau_voice {
            Some(raw) => raw[index],
            None => {
                if loop_span > 1.0
                    && loop_fade > 0.0
                    && position >= source_last - loop_fade
                    && position < source_last
                {
                    let offset = position - (source_last - loop_fade);
                    let weight = (offset / loop_fade) as f32;
                    let tail = resample(voice, position, step, quality);
                    let head = resample(voice, loop_start + offset, step, quality);
                    tail * (1.0 - weight) + head * weight
                } else {
                    resample(voice, position, step, quality)
                }
            }
        } * gain;
        if (plan.breath_seconds > 0.0 && elapsed < plan.breath_seconds) || plan.breath_noise > 0.0 {
            noise_state = noise_state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let white = (noise_state >> 40) as f32 / 8_388_608.0 - 1.0;
            breath_filter += 0.25 * (white - breath_filter);
            if plan.breath_seconds > 0.0 && elapsed < plan.breath_seconds {
                let attack = (elapsed / 0.004).min(1.0);
                let decay = 1.0 - elapsed / plan.breath_seconds;
                value += breath_filter * 0.18 * (attack * decay).max(0.0) as f32;
            }
            if plan.breath_noise > 0.0 {
                value += breath_filter * plan.breath_noise;
            }
        }
        let envelope_gain = plan.envelope.gain_at(elapsed, envelope_duration);
        local[index] += value * plan.volume_gain * plan.velocity_gain * envelope_gain;
        position += step;
    }
    if local.iter().any(|sample| !sample.is_finite()) {
        return Err(VoiceError::new("UTAU render produced nonfinite samples"));
    }
    Ok(Arc::from(local))
}

struct RenderedNote {
    samples: Arc<[f32]>,
}

/// One loaded UTAU bank plus the per-renderer note audio cache.
pub(super) struct Backend {
    bank: UtauBank,
    cache: Mutex<NoteCache>,
}

impl Backend {
    pub(super) fn new(bank: UtauBank) -> Self {
        Self {
            bank,
            cache: Mutex::new(NoteCache::new()),
        }
    }

    #[cfg(test)]
    pub(super) fn cache_stats(&self) -> (usize, usize) {
        let cache = self.cache.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        (cache.hits, cache.misses)
    }

    #[allow(dead_code)]
pub(super) fn render(
        &mut self,
        input: &OwnerInput,
        cancel: &AtomicBool,
        emit: &mut super::stream::NativeObserver<'_>,
    ) -> Result<NativeAudio> {
        render_with_bank(&self.bank, &self.cache, input, cancel, emit)
    }
}

#[allow(dead_code)]
pub(super) fn render(
    bank: &UtauBank,
    input: &OwnerInput,
    cancel: &AtomicBool,
    emit: &mut super::stream::NativeObserver<'_>,
) -> Result<NativeAudio> {
    let cache = Mutex::new(NoteCache::new());
    render_with_bank(bank, &cache, input, cancel, emit)
}

fn render_with_bank(
    bank: &UtauBank,
    cache: &Mutex<NoteCache>,
    input: &OwnerInput,
    cancel: &AtomicBool,
    emit: &mut super::stream::NativeObserver<'_>,
) -> Result<NativeAudio> {
    let output_rate = input.sample_rate.max(1);
    let quality = input.experiments.utau_resampler_quality;
    let openutau = input.experiments.openutau_utau_renderer;
    let mut plans = Vec::new();
    let mut errors = std::collections::BTreeMap::new();
    let mut ordered: Vec<&crate::synthesis::plan::NoteInput> = input.notes.iter().collect();
    ordered.sort_by_key(|note| (note.onset.0, note.id));
    let audible: Vec<&crate::synthesis::plan::NoteInput> = ordered
        .into_iter()
        .filter(|note| {
            note.attributes
                .get("muted")
                .and_then(serde_json::Value::as_bool)
                != Some(true)
        })
        .collect();
    for (index, note) in audible.iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Err(cancelled_error());
        }
        let previous = index.checked_sub(1).map(|index| audible[index]);
        let next = audible.get(index + 1).copied();
        let context = UtauNoteContext {
            lyric: &note.lyrics,
            phonemes: &note.phonemes,
            previous_lyric: previous.map(|note| note.lyrics.as_str()),
            previous_phonemes: previous.map(|note| note.phonemes.as_str()),
            next_lyric: next.map(|note| note.lyrics.as_str()),
            next_phonemes: next.map(|note| note.phonemes.as_str()),
        };
        match plan_note(bank, input, note, output_rate, &context) {
            Ok(plan) => plans.push(plan),
            Err(error) => {
                errors.insert(note.id, error);
            }
        }
    }
    if plans.is_empty() {
        let detail = errors
            .values()
            .next()
            .cloned()
            .unwrap_or_else(|| "no audible notes".to_owned());
        let failed = if errors.len() == 1 {
            "1 note failed / 1 nota başarısız".to_owned()
        } else {
            format!(
                "{} notes failed / {} nota başarısız",
                errors.len(),
                errors.len()
            )
        };
        let message = format!(
            "UTAU render produced no audio / UTAU render ses üretmedi: {detail} ({failed})"
        );
        return Err(VoiceError::new(message));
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
    if count == 0 {
        return Err(VoiceError::new("UTAU render produced 0 samples"));
    }
    if count > 64 * 1024 * 1024 {
        return Err(VoiceError::new("UTAU audio range is too long"));
    }
    for plan in &mut plans {
        let out_begin = ((plan.play_start - origin) * f64::from(output_rate)).round();
        let out_end = ((plan.end - origin) * f64::from(output_rate)).round();
        plan.out_count = (out_end - out_begin).max(0.0) as usize;
    }
    let mut usable = Vec::with_capacity(plans.len());
    for plan in plans.drain(..) {
        if plan.out_count == 0 {
            errors.insert(plan.note_id, "UTAU note produced 0 samples".to_owned());
        } else {
            usable.push(plan);
        }
    }
    let mut plans = usable;
    if plans.is_empty() {
        let detail = errors
            .values()
            .next()
            .cloned()
            .unwrap_or_else(|| "no audible notes".to_owned());
        return Err(VoiceError::new(format!(
            "UTAU render produced no audio / UTAU render ses üretmedi: {detail}"
        )));
    }
    let fingerprint = bank_fingerprint(bank);
    cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .invalidate_if_needed(fingerprint, quality, openutau);
    let total = plans.len();
    let done = AtomicUsize::new(0);
    emit(super::stream::NativeEvent::Stage(RenderStage::Timbre))?;
    emit(super::stream::NativeEvent::Progress { done: 0, total })?;
    let mut last_reported = 0usize;
    let rendered = super::super::parallel::map(
        &mut plans,
        |_stage| {
            if cancel.load(Ordering::Acquire) {
                return Err(cancelled_error());
            }
            crate::synthesis::execution::checkpoint().map_err(|_| cancelled_error())?;
            let current = done.load(Ordering::Acquire);
            if current != last_reported {
                last_reported = current;
                emit(super::stream::NativeEvent::Progress { done: current, total })?;
            }
            Ok(())
        },
        |plan, progress| {
            if cancel.load(Ordering::Acquire) {
                return Err(cancelled_error());
            }
            progress(RenderStage::Timbre)?;
            let key = note_cache_key(plan, output_rate, quality, openutau, fingerprint);
            let cached = cache
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get(key);
            let samples = match cached {
                Some(samples) => samples,
                None => {
                    let samples = render_note_pcm(plan, output_rate, quality, openutau, cancel, key)?;
                    cache
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .insert(key, Arc::clone(&samples));
                    samples
                }
            };
            done.fetch_add(1, Ordering::Release);
            Ok(RenderedNote { samples })
        },
    )?;
    if cancel.load(Ordering::Acquire) {
        return Err(cancelled_error());
    }
    emit(super::stream::NativeEvent::Progress { done: total, total })?;
    let mut samples = vec![0.0_f32; count];
    let has_pan = plans.iter().any(|plan| plan.pan.abs() > 1e-6);
    let mut stereo = has_pan.then(|| vec![0.0_f32; count * 2]);
    let mut pitch = Vec::new();
    let mut phones = Vec::new();
    let output_rate_f64 = f64::from(output_rate);
    for (plan, rendered_note) in plans.iter().zip(rendered.into_iter()) {
        if cancel.load(Ordering::Acquire) {
            return Err(cancelled_error());
        }
        let out_begin = ((plan.play_start - origin) * output_rate_f64).round();
        let left_gain = if plan.pan > 0.0 { (1.0 - plan.pan / 100.0) as f32 } else { 1.0 };
        let right_gain = if plan.pan < 0.0 { (1.0 + plan.pan / 100.0) as f32 } else { 1.0 };
        for (index, value) in rendered_note.samples.iter().enumerate() {
            let target = out_begin as isize + index as isize;
            if target >= 0 && (target as usize) < samples.len() {
                let target = target as usize;
                samples[target] += *value;
                if let Some(stereo) = stereo.as_mut() {
                    stereo[target * 2] += *value * left_gain;
                    stereo[target * 2 + 1] += *value * right_gain;
                }
            }
        }
        let hop = 0.005;
        let frames = ((plan.end - plan.start) / hop).ceil().max(0.0) as usize;
        for frame in 0..frames {
            let seconds = plan.start + frame as f64 * hop;
            pitch.push((seconds, f64::from(plan.midi) + plan.pitch_delta(seconds)));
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
    if samples.iter().any(|sample| !sample.is_finite())
        || stereo
            .as_ref()
            .is_some_and(|stereo| stereo.iter().any(|sample| !sample.is_finite()))
    {
        return Err(VoiceError::new("UTAU render produced nonfinite samples"));
    }
    let peak = samples.iter().map(|sample| sample.abs()).fold(0.0_f32, f32::max);
    if peak <= 1e-6 {
        return Err(VoiceError::new(
            "UTAU render produced silent output (0 audible samples)",
        ));
    }
    Ok(NativeAudio {
        samples,
        stereo,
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

    fn write_silence(path: &std::path::Path, seconds: f32) {
        let rate = 44_100u32;
        let count = (rate as f32 * seconds) as usize;
        let audio = RenderedAudio::new(rate, 0.0, ChannelLayout::Mono, vec![0.0; count]).unwrap();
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
    fn windowed_sinc_resampler_reduces_high_note_artifacts() {
        // A clean high-frequency source resampled an octave up must keep its
        // frequency and not fold high-frequency noise into the audible band.
        let rate = 44_100u32;
        let count = (rate as f32 * 1.0) as usize;
        let samples = (0..count)
            .map(|index| {
                let t = index as f32 / rate as f32;
                0.35 * (2.0 * std::f32::consts::PI * 1000.0 * t).sin()
                    + 0.05 * (2.0 * std::f32::consts::PI * 11_000.0 * t).sin()
            })
            .collect::<Vec<_>>();
        let out_rate = 48_000u32;
        let step = (f64::from(rate) / f64::from(out_rate)) * 2.0;
        let mut rendered = Vec::new();
        let mut position = 0.0_f64;
        while position < 20_000.0 && rendered.len() < out_rate as usize / 4 {
            rendered.push(sample_sinc(&samples, position, step));
            position += step;
        }
        let hz = peak_hz(&rendered, f64::from(out_rate));
        assert!((hz - 2000.0).abs() < 80.0, "resampled frequency was {hz} Hz");
        assert!(rendered.iter().any(|value| value.abs() > 0.1));
        assert!(rendered.iter().all(|value| value.is_finite()));
    }

    #[test]
    fn renders_single_sample_with_linear_resampler_and_note_pitch() {
        let dir = bank("render", "a.wav=a,0,10,10,20,5\n");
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

    fn pitch_automation(points: Vec<(i64, f64)>) -> crate::model::Automation {
        crate::model::Automation {
            mode: "linear".into(),
            points,
            extra: Default::default(),
        }
    }

    #[test]
    fn tuner_pitch_and_detune_apply_to_utau_render() {
        let dir = bank("tuner-pitch", "a.wav=a,0,0,10,0,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let base = owner("a", None, 0.8);
        let base_samples = renderer
            .render(&base, &AtomicBool::new(false))
            .unwrap();
        let rate = f64::from(base_samples.audio.sample_rate());
        let base_hz = peak_hz(base_samples.audio.samples(), rate);

        let duration = base.notes[0].duration;
        let mut tuned = owner("a", None, 0.8);
        tuned.automation.insert(
            "pitchDelta".into(),
            pitch_automation(vec![(0, 200.0), (duration, 200.0)]),
        );
        let tuned = renderer.render(&tuned, &AtomicBool::new(false)).unwrap();
        let tuned_hz = peak_hz(tuned.audio.samples(), rate);
        let expected = base_hz * 2.0_f64.powf(200.0 / 1200.0);
        assert!(
            (tuned_hz - expected).abs() < 90.0 && tuned_hz > base_hz + 70.0,
            "tuner curve did not bend UTAU pitch: base {base_hz} Hz, tuned {tuned_hz} Hz, expected {expected} Hz"
        );

        // Extracted notes store the rounded tuning offset as a `detune` attribute.
        let mut detuned = owner("a", None, 0.8);
        detuned.notes[0]
            .attributes
            .insert("detune".into(), serde_json::json!(200));
        let detuned = renderer.render(&detuned, &AtomicBool::new(false)).unwrap();
        let detuned_hz = peak_hz(detuned.audio.samples(), rate);
        assert!(
            detuned_hz > base_hz + 70.0,
            "note detune did not apply to UTAU pitch: base {base_hz} Hz, detuned {detuned_hz} Hz"
        );

        // Clearing the tuner curve returns the same flat note.
        let mut cleared = owner("a", None, 0.8);
        cleared
            .automation
            .insert("pitchDelta".into(), pitch_automation(vec![(0, 200.0), (duration, 200.0)]));
        cleared.automation.remove("pitchDelta");
        let cleared = renderer.render(&cleared, &AtomicBool::new(false)).unwrap();
        assert_eq!(cleared.audio.samples(), base_samples.audio.samples());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn user_pitch_curve_overrides_tuner_and_clearing_returns_flat() {
        let dir = bank("tuner-priority", "a.wav=a,0,0,10,0,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let base = owner("a", None, 0.8);
        let base_samples = renderer
            .render(&base, &AtomicBool::new(false))
            .unwrap()
            .audio
            .samples()
            .to_vec();
        let duration = base.notes[0].duration;
        let tuner = pitch_automation(vec![(0, 200.0), (duration, 0.0)]);
        let user_curve = PitchControl::Curve(crate::model::PitchCurve {
            pos: 0,
            pitch: 0.0,
            id: "user".into(),
            points: vec![(0, 60.0), (duration, 60.0)],
            extra: Default::default(),
        });

        let mut stacked = owner("a", None, 0.8);
        stacked.automation.insert("pitchDelta".into(), tuner);
        stacked.pitch_controls = vec![user_curve];
        let rendered = renderer.render(&stacked, &AtomicBool::new(false)).unwrap();
        let difference = rendered
            .audio
            .samples()
            .iter()
            .zip(&base_samples)
            .map(|(left, right)| (left - right).abs())
            .fold(0.0f32, f32::max);
        assert!(
            difference < 1e-6,
            "tuner data leaked over the user pitch curve: max difference {difference}"
        );

        // Remove tuner data and keep the user curve: output is unchanged.
        let mut user_only = owner("a", None, 0.8);
        user_only.pitch_controls = stacked.pitch_controls.clone();
        let rendered = renderer.render(&user_only, &AtomicBool::new(false)).unwrap();
        let difference = rendered
            .audio
            .samples()
            .iter()
            .zip(&base_samples)
            .map(|(left, right)| (left - right).abs())
            .fold(0.0f32, f32::max);
        assert!(difference < 1e-6, "user curve after tuner removal differed: {difference}");

        // Remove the user curve as well (clear/reset): back to the flat note.
        let flat = owner("a", None, 0.8);
        let rendered = renderer.render(&flat, &AtomicBool::new(false)).unwrap();
        assert_eq!(rendered.audio.samples(), base_samples.as_slice());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn resampler_quality_changes_render_output_and_cache_key() {
        let dir = temp_dir("quality");
        write_sine(&dir.join("a.wav"), 8000.0, 2.0);
        std::fs::write(dir.join("oto.ini"), "a.wav=a,0,0,10,0,0\n").unwrap();
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let mut fast = owner("a", None, 0.4);
        fast.experiments.utau_resampler_quality = UtauResamplerQuality::Fast;
        let mut high = owner("a", None, 0.4);
        high.experiments.utau_resampler_quality = UtauResamplerQuality::HighQuality;
        let fast_key = crate::synthesis::disk_cache::vocal::cache_key(Some("utau-test"), &fast);
        let high_key = crate::synthesis::disk_cache::vocal::cache_key(Some("utau-test"), &high);
        assert!(fast_key.is_some() && high_key.is_some());
        assert_ne!(fast_key, high_key, "quality must be part of the disk cache key");

        let fast_clip = renderer.render(&fast, &AtomicBool::new(false)).unwrap();
        let high_clip = renderer.render(&high, &AtomicBool::new(false)).unwrap();
        let fast_samples = fast_clip.audio.samples();
        let high_samples = high_clip.audio.samples();
        assert_eq!(fast_samples.len(), high_samples.len());
        assert!(fast_samples.iter().any(|sample| sample.abs() > 0.05));
        assert!(high_samples.iter().any(|sample| sample.abs() > 0.05));
        assert!(fast_samples.iter().all(|sample| sample.is_finite()));
        assert!(high_samples.iter().all(|sample| sample.is_finite()));
        let difference = fast_samples
            .iter()
            .zip(high_samples)
            .map(|(left, right)| (left - right).abs())
            .fold(0.0f32, f32::max);
        assert!(difference > 1e-4, "quality selection did not change the resampler: {difference}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn default_quality_is_high_and_uses_lanczos() {
        let input = owner("a", None, 0.4);
        assert_eq!(
            input.experiments.utau_resampler_quality,
            UtauResamplerQuality::HighQuality
        );
    }

    #[test]
    fn missing_alias_returns_error_instead_of_silent_success() {
        let dir = bank("missing", "a.wav=a,0,10,10,20,5\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let error = renderer
            .render(&owner("no_such_alias", None, 0.2), &AtomicBool::new(false))
            .unwrap_err()
            .to_string();
        assert!(error.contains("no audio"), "unexpected error: {error}");
        assert!(error.contains("alias not found"), "unexpected error: {error}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn utau_flags_change_render_output_and_unknown_flags_are_ignored() {
        let dir = bank("flags", "a.wav=a,0,10,10,20,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let base = renderer
            .render(&owner("a", None, 0.4), &AtomicBool::new(false))
            .unwrap();
        let base_samples = base.audio.samples().to_vec();
        let rate = f64::from(base.audio.sample_rate());
        let mut render_flag = |value: &str| {
            let mut input = owner("a", None, 0.4);
            input.notes[0]
                .attributes
                .insert("utauFlags".into(), serde_json::json!(value));
            renderer.render(&input, &AtomicBool::new(false)).unwrap()
        };
        let unknown = render_flag("X99");
        assert_eq!(unknown.audio.samples(), base_samples.as_slice());

        let hard = render_flag("B60");
        let early_peak = |samples: &[f32]| {
            samples[..(rate * 0.04) as usize]
                .iter()
                .map(|value| value.abs())
                .fold(0.0f32, f32::max)
        };
        assert!(early_peak(hard.audio.samples()) > early_peak(&base_samples) * 1.15);

        let shifted = render_flag("F12");
        let base_hz = peak_hz(&base_samples, rate);
        let shifted_hz = peak_hz(shifted.audio.samples(), rate);
        assert!(
            (shifted_hz / base_hz - 2.0).abs() < 0.1,
            "F flag did not shift pitch by an octave: {base_hz} -> {shifted_hz} Hz"
        );

        let trailing = render_flag("h60");
        let tail = &trailing.audio.samples()[trailing.audio.samples().len() - (rate * 0.04) as usize..];
        assert!(tail.iter().all(|value| value.abs() < 0.02), "h flag did not add tail silence");

        let breath = render_flag("H40");
        let head = (rate * 0.04) as usize;
        let difference: f32 = base_samples[..head]
            .iter()
            .zip(&breath.audio.samples()[..head])
            .map(|(left, right)| (left - right).abs())
            .fold(0.0, f32::max);
        assert!(difference > 0.005, "H flag did not add breath: difference {difference}");

        let glided = render_flag("g80");
        let difference: f32 = base_samples[..head]
            .iter()
            .zip(&glided.audio.samples()[..head])
            .map(|(left, right)| (left - right).abs())
            .fold(0.0, f32::max);
        assert!(difference > 0.001, "g flag did not change formant/pitch: difference {difference}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn utau_flags_f_and_l_change_pitch_and_length_with_clamping() {
        let dir = bank("f-l-flags", "a.wav=a,0,10,10,20,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let render_flag = |renderer: &mut StandardRenderer, value: &str| {
            let mut input = owner("a", None, 0.4);
            if !value.is_empty() {
                input.notes[0]
                    .attributes
                    .insert("utauFlags".into(), serde_json::json!(value));
            }
            renderer.render(&input, &AtomicBool::new(false)).unwrap()
        };
        let base = render_flag(&mut renderer, "");
        let base_hz = peak_hz(base.audio.samples(), f64::from(base.audio.sample_rate()));
        let base_len = base.audio.samples().len();

        let octave = render_flag(&mut renderer, "F12");
        let octave_hz = peak_hz(octave.audio.samples(), f64::from(octave.audio.sample_rate()));
        assert!(
            (octave_hz / base_hz - 2.0).abs() < 0.1,
            "F12 should shift one octave: {base_hz} -> {octave_hz}"
        );
        let quarter = render_flag(&mut renderer, "F4");
        let quarter_hz = peak_hz(quarter.audio.samples(), f64::from(quarter.audio.sample_rate()));
        assert!(
            (quarter_hz / base_hz - 2.0_f64.powf(4.0 / 12.0)).abs() < 0.06,
            "F4 should shift four semitones: {base_hz} -> {quarter_hz}"
        );
        let huge = render_flag(&mut renderer, "F999");
        let max = render_flag(&mut renderer, "F24");
        assert_eq!(huge.audio.samples(), max.audio.samples(), "F must clamp at +24 semitones");
        let tiny = render_flag(&mut renderer, "F-999");
        let min = render_flag(&mut renderer, "F-24");
        assert_eq!(tiny.audio.samples(), min.audio.samples(), "F must clamp at -24 semitones");
        assert!(huge.audio.samples().iter().all(|sample| sample.is_finite()));

        let longer = render_flag(&mut renderer, "L50");
        assert!(
            longer.audio.samples().len() > base_len * 7 / 5,
            "L50 should make the note longer: {} -> {}",
            base_len,
            longer.audio.samples().len()
        );
        let shorter = render_flag(&mut renderer, "L-50");
        assert!(
            shorter.audio.samples().len() < base_len * 3 / 5,
            "L-50 should make the note shorter: {} -> {}",
            base_len,
            shorter.audio.samples().len()
        );
        let huge_len = render_flag(&mut renderer, "L999");
        let max_len = render_flag(&mut renderer, "L100");
        assert_eq!(huge_len.audio.samples().len(), max_len.audio.samples().len(), "L must clamp at 2x");
        let tiny_len = render_flag(&mut renderer, "L-999");
        let min_len = render_flag(&mut renderer, "L-75");
        assert_eq!(tiny_len.audio.samples().len(), min_len.audio.samples().len(), "L must clamp at 0.25x");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn utau_project_flags_apply_when_note_flags_are_empty_and_note_overrides() {
        let dir = bank("project-flags", "a.wav=a,0,10,10,20,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let base = renderer
            .render(&owner("a", None, 0.4), &AtomicBool::new(false))
            .unwrap();
        let base_hz = peak_hz(base.audio.samples(), f64::from(base.audio.sample_rate()));

        let mut project = owner("a", None, 0.4);
        project
            .project_options
            .insert("utauFlags".into(), serde_json::json!("F12"));
        let project_clip = renderer.render(&project, &AtomicBool::new(false)).unwrap();
        let project_hz = peak_hz(
            project_clip.audio.samples(),
            f64::from(project_clip.audio.sample_rate()),
        );
        assert!((project_hz / base_hz - 2.0).abs() < 0.1, "project flags should apply");

        let mut overridden = project.clone();
        overridden.notes[0]
            .attributes
            .insert("utauFlags".into(), serde_json::json!("F0"));
        let override_clip = renderer.render(&overridden, &AtomicBool::new(false)).unwrap();
        let override_hz = peak_hz(
            override_clip.audio.samples(),
            f64::from(override_clip.audio.sample_rate()),
        );
        assert!(
            (override_hz - base_hz).abs() < 40.0,
            "note flags should override project flags: {base_hz} -> {override_hz}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn utau_cache_key_includes_flags_per_note() {
        let dir = bank(
            "flags-cache",
            "a.wav=a,0,10,20,20,0\nb.wav=b,0,10,20,20,0\n",
        );
        std::fs::copy(dir.join("a.wav"), dir.join("b.wav")).unwrap();
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let q = crate::model::QUARTER as i64;
        let input = notes_owner(&[("a", 0, 60, 0.25), ("b", q / 2, 64, 0.25)]);
        let _ = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let _ = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let (hits, misses) = renderer.utau_cache_stats().unwrap();
        assert_eq!((hits, misses), (2, 2));

        let mut changed = input.clone();
        changed.notes[1]
            .attributes
            .insert("utauFlags".into(), serde_json::json!("F4L-10X99"));
        let _ = renderer.render(&changed, &AtomicBool::new(false)).unwrap();
        let (hits, misses) = renderer.utau_cache_stats().unwrap();
        assert_eq!((hits, misses), (3, 3), "flag change must re-render only note 2");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn renders_presamp_mapping_and_prefix_map_sample_by_pitch() {
        let dir = temp_dir("presamp-prefix");
        write_sine(&dir.join("weak.wav"), 500.0, 2.0);
        write_sine(&dir.join("strong.wav"), 1500.0, 2.0);
        std::fs::write(
            dir.join("oto.ini"),
            "weak.wav=弱あ,0,0,0,10,0\nstrong.wav=強あ,0,0,0,10,0\n",
        )
        .unwrap();
        std::fs::write(dir.join("prefix.map"), "a C4 弱\na C5 強\n").unwrap();
        std::fs::write(dir.join("presamp.ini"), "[alias]\na=あ\n").unwrap();
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let low = renderer
            .render(&owner("a", None, 0.4), &AtomicBool::new(false))
            .unwrap();
        let hz = peak_hz(low.audio.samples(), f64::from(low.audio.sample_rate()));
        assert!((hz - 500.0).abs() < 60.0, "low note frequency was {hz} Hz");
        let mut input = owner("a", None, 0.4);
        input.notes[0].pitch = 72;
        let high = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let hz = peak_hz(high.audio.samples(), f64::from(high.audio.sample_rate()));
        assert!((hz - 3000.0).abs() < 300.0, "high note frequency was {hz} Hz");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn renders_pitch_bend_curve_into_sample_pitch() {
        let dir = bank("pitch-bend", "a.wav=a,0,10,10,20,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let mut input = owner("a", None, 0.8);
        let duration = input.notes[0].duration;
        input.pitch_controls = vec![PitchControl::Curve(crate::model::PitchCurve {
            pos: 0,
            pitch: 0.0,
            id: "1".into(),
            points: vec![(0, 60.0), (duration, 72.0)],
            extra: Default::default(),
        })];
        let clip = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let samples = clip.audio.samples();
        let rate = f64::from(clip.audio.sample_rate());
        fn window_hz(samples: &[f32], rate: f64) -> f64 {
            let crossings = samples
                .windows(2)
                .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
                .count();
            crossings as f64 * rate / samples.len() as f64
        }
        let start = (rate * 0.05) as usize;
        let len = (rate * 0.15) as usize;
        let early = window_hz(&samples[start..start + len], rate);
        let late_start = samples.len().saturating_sub(start + len);
        let late = window_hz(&samples[late_start..samples.len() - start], rate);
        assert!(early < 1350.0, "early frequency was {early} Hz");
        assert!(late > 1700.0, "late frequency was {late} Hz");
        assert!(late > early + 400.0, "pitch did not glide: {early} -> {late} Hz");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn uses_oto_overlap_fade_in_and_preutterance_start() {
        let dir = temp_dir("overlap");
        write_sine(&dir.join("a.wav"), 1000.0, 2.0);
        std::fs::write(dir.join("oto.ini"), "a.wav=a,0,10,10,100,0\n").unwrap();
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let mut input = owner("a", None, 0.4);
        input.notes[0].onset = LocalBlick(crate::model::QUARTER);
        let no_overlap = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        std::fs::write(dir.join("oto.ini"), "a.wav=a,0,10,10,100,100\n").unwrap();
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let overlap = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let rate = f64::from(no_overlap.audio.sample_rate());
        let heat = (rate * 0.02) as usize;
        let peak = |clip: &crate::synthesis::audio::RenderedAudio| {
            clip.samples()[..heat]
                .iter()
                .map(|value| value.abs())
                .fold(0.0f32, f32::max)
        };
        let plain_peak = peak(&no_overlap.audio);
        let overlap_peak = peak(&overlap.audio);
        assert!(plain_peak > 0.05, "plain start peak was {plain_peak}");
        assert!(
            overlap_peak < plain_peak * 0.6,
            "overlap fade-in was not applied: {overlap_peak} vs {plain_peak}"
        );
        // Preutterance moves the playback start before the note onset (0.5 s),
        // so the audio begins at 0.4 s and already has sound before the onset.
        let note_onset_frame = (rate * 0.1) as usize;
        assert!(
            no_overlap.audio.samples()[..note_onset_frame]
                .iter()
                .any(|value| value.abs() > 0.05)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn turkish_lyrics_map_to_bank_aliases_with_or_without_turkish_selected() {
        assert!(alias_candidates("çok", "", false).contains(&"chok".to_owned()));
        assert!(alias_candidates("çok", "", true).contains(&"chok".to_owned()));
        let dir = bank("turkish", "a.wav=chok,0,10,10,20,5\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let selected = renderer
            .render(&owner("çok", Some("turkish"), 0.3), &AtomicBool::new(false))
            .unwrap();
        assert!(
            selected
                .audio
                .samples()
                .iter()
                .any(|sample| sample.abs() > 0.05)
        );
        let plain = renderer
            .render(&owner("çok", None, 0.3), &AtomicBool::new(false))
            .unwrap();
        assert!(
            plain
                .audio
                .samples()
                .iter()
                .any(|sample| sample.abs() > 0.05)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn render_plan_uses_vcv_context_and_cvvc_vc_range() {
        let vcv_dir = bank(
            "vcv-plan",
            "a.wav=- か,0,0,10,0,0\n\
a.wav=a か,0,0,10,0,0\n\
a.wav=i か,0,0,10,0,0\n\
a.wav=n か,0,0,10,0,0\n\
a.wav=か,0,0,10,0,0\n",
        );
        let vcv_bank = UtauBank::load(&vcv_dir).unwrap();
        let input = owner("か", None, 0.4);
        let context = UtauNoteContext {
            lyric: "か",
            phonemes: "",
            previous_lyric: Some("か"),
            ..Default::default()
        };
        let plan = plan_note(&vcv_bank, &input, &input.notes[0], 48_000, &context).unwrap();
        assert_eq!(plan.alias, "a か");
        let first = UtauNoteContext { lyric: "か", phonemes: "", ..Default::default() };
        let plan = plan_note(&vcv_bank, &input, &input.notes[0], 48_000, &first).unwrap();
        assert_eq!(plan.alias, "- か");
        let _ = std::fs::remove_dir_all(vcv_dir);

        let cvvc_dir = bank(
            "cvvc-plan",
            "a.wav=k a,10,0,100,0,0\n\
a.wav=s a,10,0,100,0,0\n\
a.wav=a s,100,0,250,0,0\n\
a.wav=か,10,0,100,0,0\n",
        );
        let cvvc_bank = UtauBank::load(&cvvc_dir).unwrap();
        let input = owner("か", None, 0.4);
        let context = UtauNoteContext {
            lyric: "か",
            phonemes: "",
            previous_lyric: Some("ka"),
            next_lyric: Some("さ"),
            ..Default::default()
        };
        let plan = plan_note(&cvvc_bank, &input, &input.notes[0], 48_000, &context).unwrap();
        assert_eq!(plan.alias, "k a");
        assert!((plan.source_start - 0.1).abs() < 1e-9);
        // Sample is 2 seconds; positive cutoff 250 ms trims the end to 1.75 s.
        assert!((plan.source_end - 1.75).abs() < 1e-9);
        let _ = std::fs::remove_dir_all(cvvc_dir);
    }

    fn notes_owner(notes: &[(&str, i64, i32, f32)]) -> OwnerInput {
        let mut input = owner(notes.first().map_or("a", |note| note.0), None, 0.25);
        let template = input.notes[0].clone();
        input.notes.clear();
        for (index, &(lyric, onset, pitch, seconds)) in notes.iter().enumerate() {
            let mut note = template.clone();
            note.id = index as u64 + 1;
            note.onset = LocalBlick(onset);
            note.duration = (f64::from(seconds) * 2.0 * crate::model::QUARTER as f64).round() as i64;
            note.pitch = pitch;
            note.lyrics = lyric.into();
            note.attributes = crate::model::Extra::new();
            input.notes.push(note);
        }
        input
    }

    #[test]
    fn parallel_render_preserves_note_order_and_matches_fresh_output() {
        let dir = bank(
            "parallel-order",
            "a.wav=a,0,10,20,20,5\nb.wav=b,0,10,20,20,5\nc.wav=c,0,10,20,20,5\n",
        );
        for name in ["b.wav", "c.wav"] {
            std::fs::copy(dir.join("a.wav"), dir.join(name)).unwrap();
        }
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let q = crate::model::QUARTER as i64;
        let input = notes_owner(&[("a", 0, 60, 0.25), ("b", q / 2, 67, 0.25), ("c", q, 72, 0.25)]);
        let first = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let second = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        assert_eq!(first.audio.samples(), second.audio.samples());
        let phones = &first.visuals.phonemes.0;
        assert_eq!(phones.len(), 3);
        let symbols: Vec<_> = phones.iter().map(|phone| phone.token.as_str()).collect();
        assert_eq!(symbols, ["a", "b", "c"]);
        assert!(phones[0].start_seconds < phones[1].start_seconds);
        assert!(phones[1].start_seconds < phones[2].start_seconds);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn note_cache_hits_reuses_unchanged_notes_and_invalidates() {
        let dir = bank("note-cache", "a.wav=a,0,10,20,20,5\nb.wav=b,0,10,20,20,5\n");
        std::fs::copy(dir.join("a.wav"), dir.join("b.wav")).unwrap();
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let q = crate::model::QUARTER as i64;
        let input = notes_owner(&[("a", 0, 60, 0.25), ("b", q / 2, 64, 0.25)]);
        let _ = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let _ = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let (hits, misses) = renderer.utau_cache_stats().unwrap();
        assert_eq!((hits, misses), (2, 2));

        // Change only the second note: the first note comes from the cache.
        let mut changed = input.clone();
        changed.notes[1]
            .attributes
            .insert("utauFlags".into(), serde_json::json!("B30"));
        let _ = renderer.render(&changed, &AtomicBool::new(false)).unwrap();
        let (hits_after, misses_after) = renderer.utau_cache_stats().unwrap();
        assert_eq!(hits_after, hits + 1, "unchanged note should hit the cache");
        assert_eq!(misses_after, misses + 1, "changed note should be rendered again");

        // A flag change invalidates that note's cached audio.
        changed.notes[1]
            .attributes
            .insert("utauFlags".into(), serde_json::json!("B45"));
        let _ = renderer.render(&changed, &AtomicBool::new(false)).unwrap();
        let (hits_flags, misses_flags) = renderer.utau_cache_stats().unwrap();
        assert_eq!(hits_flags, hits_after + 1);
        assert_eq!(misses_flags, misses_after + 1);

        // Quality change clears the cache.
        changed.experiments.utau_resampler_quality = UtauResamplerQuality::Fast;
        let _ = renderer.render(&changed, &AtomicBool::new(false)).unwrap();
        let (hits_fast, misses_fast) = renderer.utau_cache_stats().unwrap();
        assert_eq!(hits_fast, hits_flags);
        assert_eq!(misses_fast, misses_flags + 2);

        // Switching quality back clears the cache again.
        changed.experiments.utau_resampler_quality = UtauResamplerQuality::HighQuality;
        let _ = renderer.render(&changed, &AtomicBool::new(false)).unwrap();
        let (hits_high, misses_high) = renderer.utau_cache_stats().unwrap();
        assert_eq!(hits_high, hits_fast);
        assert_eq!(misses_high, misses_fast + 2);

        // oto.ini content change clears the cache too.
        std::fs::write(
            dir.join("oto.ini"),
            "a.wav=a,10,10,30,20,5\nb.wav=b,0,10,20,20,5\n",
        )
        .unwrap();
        let _ = renderer.render(&changed, &AtomicBool::new(false)).unwrap();
        let (hits_oto, misses_oto) = renderer.utau_cache_stats().unwrap();
        assert_eq!(hits_oto, hits_high);
        assert_eq!(misses_oto, misses_high + 2);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn utau_cancel_stops_render_and_emits_no_audio() {
        let dir = bank("cancel-long", "a.wav=a,0,0,10,0,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let input = notes_owner(&[("a", 0, 60, 3.0)]);
        let cancel = AtomicBool::new(false);
        let mut saw_progress = false;
        let mut saw_audio = false;
        let mut emit = |event: super::super::StreamEvent| {
            use super::super::StreamEvent as E;
            match event {
                E::Progress { .. } => {
                    saw_progress = true;
                    cancel.store(true, Ordering::Release);
                }
                E::Audio { .. } => saw_audio = true,
                _ => {}
            }
            Ok(())
        };
        let result = renderer.render_stream(&input, &cancel, &mut emit);
        assert!(result.is_err(), "cancelled UTAU render must fail");
        assert!(saw_progress, "UTAU render should report progress");
        assert!(!saw_audio, "cancelled UTAU render must not emit partial audio");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn utau_volume_scales_audio_and_pan_places_stereo_channels() {
        let dir = bank("volume-pan", "a.wav=a,0,10,20,20,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let base = renderer
            .render(&owner("a", None, 0.4), &AtomicBool::new(false))
            .unwrap();
        assert_eq!(base.audio.layout(), ChannelLayout::Mono);
        let base_peak = base
            .audio
            .samples()
            .iter()
            .map(|value| value.abs())
            .fold(0.0f32, f32::max);
        assert!(base_peak > 0.01);

        let mut half = owner("a", None, 0.4);
        half.notes[0]
            .attributes
            .insert("utauVolume".into(), serde_json::json!(50));
        let half = renderer.render(&half, &AtomicBool::new(false)).unwrap();
        let half_peak = half
            .audio
            .samples()
            .iter()
            .map(|value| value.abs())
            .fold(0.0f32, f32::max);
        assert!(
            (half_peak - base_peak * 0.5).abs() < 0.002,
            "volume 50% should halve audio: base {base_peak}, half {half_peak}"
        );

        let mut silent = owner("a", None, 0.4);
        silent.notes[0]
            .attributes
            .insert("utauVolume".into(), serde_json::json!(0));
        let silent = renderer.render(&silent, &AtomicBool::new(false));
        assert!(silent.is_err(), "volume 0 must not produce a successful silent render");
        assert!(silent.unwrap_err().to_string().contains("silent output"));

        let mut left = owner("a", None, 0.4);
        left.notes[0]
            .attributes
            .insert("utauPan".into(), serde_json::json!(-100));
        let left = renderer.render(&left, &AtomicBool::new(false)).unwrap();
        assert_eq!(left.audio.layout(), ChannelLayout::Stereo);
        let left_peak = left.audio.samples().iter().step_by(2).map(|v| v.abs()).fold(0.0f32, f32::max);
        let right_peak = left.audio.samples().iter().skip(1).step_by(2).map(|v| v.abs()).fold(0.0f32, f32::max);
        assert!(left_peak > 0.01);
        assert_eq!(right_peak, 0.0);

        let mut right = owner("a", None, 0.4);
        right.notes[0]
            .attributes
            .insert("utauPan".into(), serde_json::json!(100));
        let right = renderer.render(&right, &AtomicBool::new(false)).unwrap();
        assert_eq!(right.audio.layout(), ChannelLayout::Stereo);
        let right_left_peak = right.audio.samples().iter().step_by(2).map(|v| v.abs()).fold(0.0f32, f32::max);
        let right_right_peak = right.audio.samples().iter().skip(1).step_by(2).map(|v| v.abs()).fold(0.0f32, f32::max);
        assert_eq!(right_left_peak, 0.0);
        assert!(right_right_peak > 0.01);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn utau_velocity_changes_level_and_attack_and_clamps_to_range() {
        let dir = bank("velocity", "a.wav=a,0,10,20,20,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let render = |renderer: &mut StandardRenderer, velocity: f64| {
            let mut input = owner("a", None, 0.4);
            input.notes[0]
                .attributes
                .insert("utauVelocity".into(), serde_json::json!(velocity));
            renderer.render(&input, &AtomicBool::new(false)).unwrap()
        };
        let peak = |samples: &[f32]| samples.iter().map(|v| v.abs()).fold(0.0f32, f32::max);
        let attack_ratio = |clip: &crate::synthesis::rendered::RenderedClip| {
            let samples = clip.audio.samples();
            let rate = clip.audio.sample_rate() as usize;
            let early = peak(&samples[..rate / 40]);
            let body = peak(&samples[rate / 10..rate / 3]);
            early / body.max(1e-6)
        };

        let neutral = render(&mut renderer, 100.0);
        let default = renderer.render(&owner("a", None, 0.4), &AtomicBool::new(false)).unwrap();
        assert_eq!(neutral.audio.samples(), default.audio.samples());
        let soft = render(&mut renderer, 0.0);
        let strong = render(&mut renderer, 200.0);
        let clipped_low = render(&mut renderer, -50.0);
        let clipped_high = render(&mut renderer, 250.0);
        assert_eq!(clipped_low.audio.samples(), soft.audio.samples());
        assert_eq!(clipped_high.audio.samples(), strong.audio.samples());

        let body_peak = |clip: &crate::synthesis::rendered::RenderedClip| {
            let samples = clip.audio.samples();
            let rate = clip.audio.sample_rate() as usize;
            peak(&samples[rate / 10..rate / 3])
        };
        let p_neutral = body_peak(&neutral);
        let p_soft = body_peak(&soft);
        let p_strong = body_peak(&strong);
        assert!(p_soft < p_neutral && p_neutral < p_strong, "velocity level: {p_soft} {p_neutral} {p_strong}");
        assert!(p_soft > p_neutral * 0.7 && p_strong < p_neutral * 1.3, "velocity level must stay mild");
        assert!(peak(strong.audio.samples()) < 1.0, "velocity must not clip or distort");
        assert!(
            attack_ratio(&strong) > attack_ratio(&neutral)
                && attack_ratio(&neutral) > attack_ratio(&soft),
            "velocity attack emphasis: soft {} neutral {} strong {}",
            attack_ratio(&soft), attack_ratio(&neutral), attack_ratio(&strong)
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    fn vibrato_curve_owner(seconds: f32, modulation: f64) -> OwnerInput {
        let mut input = owner("a", None, seconds);
        let duration = input.notes[0].duration;
        let points = (0..=16)
            .map(|index| {
                (
                    duration * index / 16,
                    if index % 2 == 0 { 60.0 } else { 61.0 },
                )
            })
            .collect();
        input.pitch_controls = vec![PitchControl::Curve(crate::model::PitchCurve {
            pos: 0,
            pitch: 0.0,
            id: "vibrato".into(),
            points,
            extra: Default::default(),
        })];
        input.notes[0]
            .attributes
            .insert("utauModulation".into(), serde_json::json!(modulation));
        input
    }

    #[test]
    fn utau_modulation_scales_pitch_curve_and_zero_removes_vibrato() {
        let dir = bank("modulation", "a.wav=a,0,10,20,20,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let pitch_range = |clip: &crate::synthesis::rendered::RenderedClip| {
            let values = &clip.visuals.pitch.values;
            let max = values.iter().copied().fold(f32::MIN, f32::max);
            let min = values.iter().copied().fold(f32::MAX, f32::min);
            max - min
        };
        let flat = renderer
            .render(&owner("a", None, 1.0), &AtomicBool::new(false))
            .unwrap();
        let zero = renderer
            .render(&vibrato_curve_owner(1.0, 0.0), &AtomicBool::new(false))
            .unwrap();
        let neutral = renderer
            .render(&vibrato_curve_owner(1.0, 100.0), &AtomicBool::new(false))
            .unwrap();
        let doubled = renderer
            .render(&vibrato_curve_owner(1.0, 200.0), &AtomicBool::new(false))
            .unwrap();
        let clipped_low = renderer
            .render(&vibrato_curve_owner(1.0, -25.0), &AtomicBool::new(false))
            .unwrap();
        let clipped_high = renderer
            .render(&vibrato_curve_owner(1.0, 250.0), &AtomicBool::new(false))
            .unwrap();
        assert_eq!(clipped_low.audio.samples(), zero.audio.samples());
        assert_eq!(clipped_high.audio.samples(), doubled.audio.samples());

        let flat_range = pitch_range(&flat);
        let zero_range = pitch_range(&zero);
        let neutral_range = pitch_range(&neutral);
        let doubled_range = pitch_range(&doubled);
        assert!(flat_range < 1e-6, "flat note should not vibrate: {flat_range}");
        assert!(zero_range < 1e-6, "modulation 0 must remove curve vibration: {zero_range}");
        assert!(neutral_range > 0.5, "modulation 100 should keep the vibration: {neutral_range}");
        assert!(
            (doubled_range - neutral_range * 2.0).abs() < 0.05,
            "modulation 200 should double vibration: neutral {neutral_range}, doubled {doubled_range}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn utau_cache_key_includes_velocity_and_modulation_per_note() {
        let dir = bank(
            "velocity-mod-cache",
            "a.wav=a,0,10,20,20,0\nb.wav=b,0,10,20,20,0\n",
        );
        std::fs::copy(dir.join("a.wav"), dir.join("b.wav")).unwrap();
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let q = crate::model::QUARTER as i64;
        let input = notes_owner(&[("a", 0, 60, 0.25), ("b", q / 2, 64, 0.25)]);
        let _ = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let _ = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let (hits, misses) = renderer.utau_cache_stats().unwrap();
        assert_eq!((hits, misses), (2, 2));

        let mut changed = input.clone();
        changed.notes[1]
            .attributes
            .insert("utauVelocity".into(), serde_json::json!(150));
        let _ = renderer.render(&changed, &AtomicBool::new(false)).unwrap();
        let (hits, misses) = renderer.utau_cache_stats().unwrap();
        assert_eq!((hits, misses), (3, 3), "velocity change must re-render only note 2");

        changed.notes[1]
            .attributes
            .insert("utauModulation".into(), serde_json::json!(40));
        let _ = renderer.render(&changed, &AtomicBool::new(false)).unwrap();
        let (hits, misses) = renderer.utau_cache_stats().unwrap();
        assert_eq!((hits, misses), (4, 4), "modulation change must re-render only note 2");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn utau_envelope_v5_zero_silences_note() {
        let dir = bank("envelope-silence", "a.wav=a,0,10,20,20,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let mut envelope = crate::model::UtauEnvelope::default();
        envelope.v5 = 0.0;
        let mut input = owner("a", None, 0.4);
        input.notes[0].attributes.insert(
            "utauEnvelope".into(),
            serde_json::to_value(envelope).unwrap(),
        );
        let silent = renderer.render(&input, &AtomicBool::new(false));
        assert!(silent.is_err(), "v5=0 silent output must be reported as an error");
        assert!(silent.unwrap_err().to_string().contains("silent output"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn romaji_default_lyric_resolves_japanese_kana_alias_and_produces_audio() {
        let dir = bank("romaji-kana", "a.wav=ら,0,10,10,20,5\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let input = owner("la", Some("japanese"), 0.4);
        let clip = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        assert!(
            clip.audio.samples().iter().any(|sample| sample.abs() > 0.05),
            "valid Japanese bank must produce audible audio for default 'la' lyric"
        );
        assert!(!clip.audio.samples().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_alias_and_silent_sample_are_errors_not_silent_success() {
        let dir = bank("missing-alias", "a.wav=a,0,10,10,20,5\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let error = renderer
            .render(&owner("missing", None, 0.4), &AtomicBool::new(false))
            .unwrap_err()
            .to_string();
        assert!(error.contains("no audio"), "error should say no audio: {error}");
        assert!(error.contains("alias not found"), "error should name alias lookup: {error}");

        let silent_dir = temp_dir("silent-sample");
        write_silence(&silent_dir.join("s.wav"), 2.0);
        std::fs::write(silent_dir.join("oto.ini"), "s.wav=sa,0,10,10,20,5\n").unwrap();
        let mut silent_renderer = StandardRenderer::open(&silent_dir).unwrap();
        let error = silent_renderer
            .render(&owner("sa", None, 0.4), &AtomicBool::new(false))
            .unwrap_err()
            .to_string();
        assert!(error.contains("sample is silent"), "error should name silent sample: {error}");
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(silent_dir);
    }

    #[test]
    fn utau_envelope_scales_audio_and_composes_with_velocity() {
        let dir = bank("envelope-level", "a.wav=a,0,10,20,20,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let body_peak = |clip: &crate::synthesis::rendered::RenderedClip| {
            let samples = clip.audio.samples();
            let rate = clip.audio.sample_rate() as usize;
            samples[rate / 10..rate / 3]
                .iter()
                .map(|value| value.abs())
                .fold(0.0f32, f32::max)
        };
        let base = renderer
            .render(&owner("a", None, 0.4), &AtomicBool::new(false))
            .unwrap();
        let base_peak = body_peak(&base);
        assert!(base_peak > 0.01);

        let half = crate::model::UtauEnvelope {
            p1: 0.0, p2: 5.0, p3: 35.0, p4: 0.0, p5: 0.0,
            v1: 50.0, v2: 50.0, v3: 50.0, v4: 50.0, v5: 50.0,
        };
        let render_with = |renderer: &mut StandardRenderer, envelope: crate::model::UtauEnvelope, velocity: f64| {
            let mut input = owner("a", None, 0.4);
            input.notes[0].attributes.insert(
                "utauEnvelope".into(),
                serde_json::to_value(envelope).unwrap(),
            );
            input.notes[0]
                .attributes
                .insert("utauVelocity".into(), serde_json::json!(velocity));
            renderer.render(&input, &AtomicBool::new(false)).unwrap()
        };
        let half_neutral = render_with(&mut renderer, half, 100.0);
        let half_peak = body_peak(&half_neutral);
        assert!(
            (half_peak - base_peak * 0.5).abs() < 0.01,
            "envelope 50% should halve audio: base {base_peak}, half {half_peak}"
        );

        let half_soft = render_with(&mut renderer, half, 0.0);
        let half_strong = render_with(&mut renderer, half, 200.0);
        let soft_peak = body_peak(&half_soft);
        let strong_peak = body_peak(&half_strong);
        assert!(
            (soft_peak / half_peak - 0.85).abs() < 0.02,
            "envelope + velocity 0 should keep velocity 0.85 gain: {soft_peak} / {half_peak}"
        );
        assert!(
            (strong_peak / half_peak - 1.15).abs() < 0.02,
            "envelope + velocity 200 should keep velocity 1.15 gain: {strong_peak} / {half_peak}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn utau_cache_key_includes_envelope_per_note() {
        let dir = bank(
            "envelope-cache",
            "a.wav=a,0,10,20,20,0\nb.wav=b,0,10,20,20,0\n",
        );
        std::fs::copy(dir.join("a.wav"), dir.join("b.wav")).unwrap();
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let q = crate::model::QUARTER as i64;
        let input = notes_owner(&[("a", 0, 60, 0.25), ("b", q / 2, 64, 0.25)]);
        let _ = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let _ = renderer.render(&input, &AtomicBool::new(false)).unwrap();
        let (hits, misses) = renderer.utau_cache_stats().unwrap();
        assert_eq!((hits, misses), (2, 2));

        let mut envelope = crate::model::UtauEnvelope::default();
        envelope.v2 = 70.0;
        envelope.v3 = 70.0;
        envelope.v4 = 0.0;
        let mut changed = input.clone();
        changed.notes[1].attributes.insert(
            "utauEnvelope".into(),
            serde_json::to_value(envelope).unwrap(),
        );
        let _ = renderer.render(&changed, &AtomicBool::new(false)).unwrap();
        let (hits, misses) = renderer.utau_cache_stats().unwrap();
        assert_eq!((hits, misses), (3, 3), "envelope change must re-render only note 2");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn openutau_renderer_is_opt_in_and_keeps_turkish_lyrics_working() {
        let dir = bank("openutau-option", "a.wav=a,0,0,10,0,0\n");
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let mut classic = owner("a", Some("turkish"), 0.4);
        assert!(!classic.experiments.openutau_utau_renderer, "new path must stay off by default");
        let baseline = renderer
            .render(&classic, &AtomicBool::new(false))
            .unwrap();
        assert!(baseline.audio.samples().iter().any(|value| value.abs() > 0.05));

        classic.experiments.openutau_utau_renderer = true;
        let rendered = renderer
            .render(&classic, &AtomicBool::new(false))
            .unwrap();
        let samples = rendered.audio.samples();
        assert!(samples.len() > 5_000);
        assert!(samples.iter().any(|value| value.abs() > 0.05), "OpenUtau renderer should keep note audible");
        assert!(samples.iter().all(|value| value.is_finite()), "OpenUtau renderer must not emit NaN");
        let hz = peak_hz(samples, f64::from(rendered.audio.sample_rate()));
        assert!((hz - 1000.0).abs() < 120.0, "OpenUtau pitch frequency was {hz} Hz");
        assert_ne!(baseline.audio.samples(), samples, "turning the option on should use the new renderer");

        // Turkish lyric candidate conversion stays on the existing path.
        let candidates = crate::synthesis::voice::utau::alias_candidates("a", "", true);
        assert!(candidates.iter().any(|candidate| candidate == "a"));
        let _ = std::fs::remove_dir_all(dir);
    }

    fn rms(samples: &[f32]) -> f32 {
        if samples.is_empty() {
            return 0.0;
        }
        (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn romaji_and_turkish_aliases_work_in_both_renderers() {
        let oto = "\
            ら.wav=ら,0,10,10,20,5\n\
            り.wav=り,0,10,10,20,5\n\
            る.wav=る,0,10,10,20,5\n\
            れ.wav=れ,0,10,10,20,5\n\
            ろ.wav=ろ,0,10,10,20,5\n\
            ち.wav=chok,0,10,10,20,5\n";
        let dir = bank("alias-both", oto);
        for name in ["ら", "り", "る", "れ", "ろ", "ち"] {
            std::fs::copy(dir.join("a.wav"), dir.join(format!("{name}.wav"))).unwrap();
        }
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        for openutau in [false, true] {
            for lyric in [
                "la", "li", "lu", "le", "lo", "ra", "ri", "ru", "re", "ro", "çok",
            ] {
                let mut input = owner(lyric, Some("japanese"), 0.3);
                input.experiments.openutau_utau_renderer = openutau;
                let clip = renderer
                    .render(&input, &AtomicBool::new(false))
                    .unwrap_or_else(|error| panic!("openutau={openutau} lyric={lyric}: {error}"));
                assert!(
                    clip.audio
                        .samples()
                        .iter()
                        .any(|sample| sample.abs() > 0.05),
                    "openutau={openutau} lyric={lyric} should be audible"
                );
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_alias_error_is_bilingual_and_names_lyric_count_and_bank() {
        let dir = bank("missing-bilingual", "a.wav=あ,0,10,10,20,5\n");
        let bank_name = dir.file_name().unwrap().to_string_lossy().into_owned();
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        let q = crate::model::QUARTER as i64;
        let input = notes_owner(&[
            ("な", 0, 60, 0.2),
            ("な", q / 2, 62, 0.2),
            ("な", q, 64, 0.2),
        ]);
        let error = renderer
            .render(&input, &AtomicBool::new(false))
            .unwrap_err()
            .to_string();
        assert!(error.contains("alias not found"), "{error}");
        assert!(error.contains("bulunamadı"), "{error}");
        assert!(error.contains("な"), "{error}");
        assert!(error.contains(&bank_name), "{error}");
        assert!(error.contains("3 notes failed"), "{error}");
        assert!(error.contains("3 nota başarısız"), "{error}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn short_sample_sustains_to_note_end_in_both_renderers_with_positive_cutoff() {
        let dir = temp_dir("sustain");
        write_sine(&dir.join("a.wav"), 440.0, 0.62);
        std::fs::write(dir.join("oto.ini"), "a.wav=ら,0,40,75,20,10\n").unwrap();
        let mut renderer = StandardRenderer::open(&dir).unwrap();
        for openutau in [false, true] {
            let mut short = owner("la", Some("japanese"), 0.25);
            short.experiments.openutau_utau_renderer = openutau;
            let short_clip = renderer.render(&short, &AtomicBool::new(false)).unwrap();
            assert!(
                short_clip
                    .audio
                    .samples()
                    .iter()
                    .any(|sample| sample.abs() > 0.05)
            );
            let mut long = owner("la", Some("japanese"), 1.6);
            long.experiments.openutau_utau_renderer = openutau;
            let long_clip = renderer.render(&long, &AtomicBool::new(false)).unwrap();
            let samples = long_clip.audio.samples();
            assert!(samples.len() > short_clip.audio.samples().len());
            let tail = &samples[samples.len() * 3 / 4..];
            assert!(
                rms(tail) > 0.03,
                "openutau={openutau}: long note must sound through its final quarter, rms={}",
                rms(tail)
            );
            let early = &samples[samples.len() / 4..samples.len() / 2];
            assert!(
                rms(early) > 0.03,
                "openutau={openutau}: long note must sound in the middle, rms={}",
                rms(early)
            );
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    fn tiny_bmp(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbImage::from_fn(width, height, |x, y| {
            image::Rgb([(x % 255) as u8, (y % 255) as u8, 160])
        });
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgb8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Bmp,
            )
            .unwrap();
        bytes
    }

    fn tiny_png(width: u32, height: u32) -> Vec<u8> {
        let image = image::RgbaImage::from_fn(width, height, |x, y| {
            image::Rgba([(x % 255) as u8, (y % 255) as u8, 200, 255])
        });
        let mut bytes = Vec::new();
        image::DynamicImage::ImageRgba8(image)
            .write_to(
                &mut std::io::Cursor::new(&mut bytes),
                image::ImageFormat::Png,
            )
            .unwrap();
        bytes
    }

    fn stored_zip(entries: &[(Vec<u8>, Vec<u8>)]) -> Vec<u8> {
        let mut output = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = output.len() as u32;
            let mut crc = flate2::Crc::new();
            crc.update(data);
            let sum = crc.sum();
            output.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            output.extend_from_slice(&20u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(&sum.to_le_bytes());
            output.extend_from_slice(&(data.len() as u32).to_le_bytes());
            output.extend_from_slice(&(data.len() as u32).to_le_bytes());
            output.extend_from_slice(&(name.len() as u16).to_le_bytes());
            output.extend_from_slice(&0u16.to_le_bytes());
            output.extend_from_slice(name);
            output.extend_from_slice(data);
            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&20u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&sum.to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(data.len() as u32).to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u16.to_le_bytes());
            central.extend_from_slice(&0u32.to_le_bytes());
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name);
        }
        let central_offset = output.len() as u32;
        let central_size = central.len() as u32;
        output.extend_from_slice(&central);
        output.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        output.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        output.extend_from_slice(&central_size.to_le_bytes());
        output.extend_from_slice(&central_offset.to_le_bytes());
        output.extend_from_slice(&0u16.to_le_bytes());
        output
    }

    fn wav_bytes(hz: f32, seconds: f32) -> Vec<u8> {
        let dir = temp_dir("wav-bytes");
        let path = dir.join("x.wav");
        write_sine(&path, hz, seconds);
        let bytes = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_dir_all(dir);
        bytes
    }

    fn adachi_like_zip(path: &std::path::Path) {
        let prefix = "足立レイver3.5.0/";
        let name = |relative: &str| {
            encoding_rs::SHIFT_JIS
                .encode(&format!("{prefix}{relative}"))
                .0
                .into_owned()
        };
        let oto = encoding_rs::SHIFT_JIS
            .encode(
                "a.wav=,0.0,37.363,75.179,0.0,0.0\n\
                 ら.wav=,0.0,111.581,77.709,51.465,22.914\n",
            )
            .0
            .into_owned();
        let mut entries: Vec<(Vec<u8>, Vec<u8>)> = vec![
            (name("$read"), b"read".to_vec()),
            (name("desktop.ini"), b"[.ShellClassInfo]\r\n".to_vec()),
            (name("oto.ini"), oto),
            (name("a.wav"), wav_bytes(440.0, 0.6007)),
            (name("ら.wav"), wav_bytes(660.0, 0.6645)),
            (name("Rei.bmp"), tiny_bmp(100, 100)),
            (name("Adachi Rei.png"), tiny_png(200, 300)),
            (
                name("character.txt"),
                encoding_rs::SHIFT_JIS
                    .encode("name=足立レイ\nimage=Rei.bmp\n")
                    .0
                    .into_owned(),
            ),
            (
                name("character.yaml"),
                b"portrait: Adachi Rei.png\ndefault_phonemizer: JapanesePresampPhonemizer\n"
                    .to_vec(),
            ),
            (
                name("サンプル(sample)/oto.ini"),
                b"a.wav=,0,0,0,0,0\n".to_vec(),
            ),
            (name("サンプル(sample)/a.wav"), wav_bytes(440.0, 0.3)),
        ];
        entries.sort_by(|left, right| left.0.cmp(&right.0));
        std::fs::write(path, stored_zip(&entries)).unwrap();
    }

    fn assert_four_la_notes_render_and_sustain(installed: &std::path::Path) {
        let (entry, _) = crate::synthesis::voice::utau::catalog_entry(installed)
            .unwrap()
            .unwrap();
        assert!(entry.icon.is_some(), "character.txt BMP icon must be shown");
        assert!(
            entry.portrait.is_some(),
            "character.yaml PNG portrait must be shown"
        );
        let mut renderer = StandardRenderer::open(installed).unwrap();
        let q = crate::model::QUARTER as i64;
        let notes = notes_owner(&[
            ("la", 0, 60, 0.25),
            ("la", q / 2, 60, 0.4),
            ("la", q, 60, 0.8),
            ("la", q * 2, 60, 1.4),
        ]);
        for openutau in [false, true] {
            let mut input = notes.clone();
            input.experiments.openutau_utau_renderer = openutau;
            let clip = renderer
                .render(&input, &AtomicBool::new(false))
                .unwrap_or_else(|error| panic!("4 notes openutau={openutau}: {error}"));
            assert!(
                clip.audio
                    .samples()
                    .iter()
                    .any(|sample| sample.abs() > 0.05),
                "4 notes openutau={openutau} must be audible"
            );
            let mut long = owner("la", Some("japanese"), 1.5);
            long.experiments.openutau_utau_renderer = openutau;
            let clip = renderer
                .render(&long, &AtomicBool::new(false))
                .unwrap_or_else(|error| panic!("long note openutau={openutau}: {error}"));
            let samples = clip.audio.samples();
            let tail = &samples[samples.len() * 3 / 4..];
            assert!(
                rms(tail) > 0.02,
                "openutau={openutau}: long note must sound to its end, rms={}",
                rms(tail)
            );
        }
    }

    #[test]
    fn adachi_like_zip_installs_with_artwork_and_renders_four_la_notes() {
        let dir = temp_dir("adachi-like");
        let zip = dir.join("足立レイver3.5.0.zip");
        adachi_like_zip(&zip);
        let plan = crate::synthesis::voice::utau_install::inspect_zip(&zip).unwrap();
        assert_eq!(plan.folder_name, "足立レイver3.5.0");
        let destination = dir.join("installed");
        let cancel = AtomicBool::new(false);
        let outcome = crate::synthesis::voice::utau_install::extract_zip_bank(
            &plan,
            &destination,
            crate::synthesis::voice::utau_install::DuplicateChoice::Overwrite,
            &cancel,
            &mut |_| {},
        )
        .unwrap();
        let crate::synthesis::voice::utau_install::BankInstallOutcome::Installed(record) = outcome
        else {
            panic!("expected install");
        };
        let installed = destination.join("足立レイver3.5.0");
        assert_eq!(record.name, "足立レイver3.5.0");
        assert!(installed.join("character.txt").is_file());
        assert!(installed.join("character.yaml").is_file());
        assert!(installed.join("Rei.bmp").is_file());
        assert!(installed.join("Adachi Rei.png").is_file());
        assert_four_la_notes_render_and_sustain(&installed);

        // Installing again over the existing folder must merge and overwrite.
        std::fs::write(installed.join("keep-me.txt"), b"kept").unwrap();
        let again = crate::synthesis::voice::utau_install::extract_zip_bank(
            &plan,
            &destination,
            crate::synthesis::voice::utau_install::DuplicateChoice::Overwrite,
            &cancel,
            &mut |_| {},
        )
        .unwrap_or_else(|error| panic!("reinstall over existing folder failed: {error}"));
        assert!(matches!(
            again,
            crate::synthesis::voice::utau_install::BankInstallOutcome::Installed(_)
        ));
        assert_eq!(
            std::fs::read(installed.join("keep-me.txt")).unwrap(),
            b"kept"
        );
        assert!(installed.join("oto.ini").is_file());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn real_adachi_bank_zip_renders_four_la_notes_when_available() {
        let path = std::env::var_os("VOKALEDIT_REAL_UTAU_ZIP")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                let path = std::path::PathBuf::from("/tmp/adachi.zip");
                path.is_file().then_some(path)
            });
        let Some(path) = path.filter(|path| path.is_file()) else {
            eprintln!(
                "real Adachi bank zip is not available; synthetic Adachi-like test covers this structure"
            );
            return;
        };
        let plan = crate::synthesis::voice::utau_install::inspect_zip(&path).unwrap();
        let destination = temp_dir("real-adachi-install");
        let cancel = AtomicBool::new(false);
        let outcome = crate::synthesis::voice::utau_install::extract_zip_bank(
            &plan,
            &destination,
            crate::synthesis::voice::utau_install::DuplicateChoice::Overwrite,
            &cancel,
            &mut |_| {},
        )
        .unwrap();
        let crate::synthesis::voice::utau_install::BankInstallOutcome::Installed(record) = outcome
        else {
            panic!("expected real bank install");
        };
        assert_four_la_notes_render_and_sustain(&record.path);
        let _ = std::fs::remove_dir_all(destination);
    }
}
