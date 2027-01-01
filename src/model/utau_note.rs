//! UST per-note parameters (volume, pan, velocity, modulation, envelope) stored as note attributes.
use super::Extra;
use serde::{Deserialize, Serialize};

pub const UTAU_VOLUME_KEY: &str = "utauVolume";
pub const UTAU_FLAGS_KEY: &str = "utauFlags";
pub const KNOWN_UTAU_FLAGS: &[char] = &['g', 'B', 'Y', 'H', 'h', 'F', 'L', 'b', 't'];
pub const UTAU_PAN_KEY: &str = "utauPan";
pub const UTAU_VELOCITY_KEY: &str = "utauVelocity";
pub const UTAU_MODULATION_KEY: &str = "utauModulation";
pub const UTAU_ENVELOPE_KEY: &str = "utauEnvelope";
pub const UTAU_IMPORTED_ENVELOPE_KEY: &str = "utauImportedEnvelope";
pub const UTAU_RAW_LINES_KEY: &str = "utauRawLines";
pub const UTAU_IMPORTED_PITCH_KEY: &str = "utauImportedPitch";

/// UTAU note envelope points (`p1..p5`, milliseconds) and levels (`v1..v5`, percent).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UtauEnvelope {
    pub p1: f64,
    pub p2: f64,
    pub p3: f64,
    pub p4: f64,
    pub p5: f64,
    pub v1: f64,
    pub v2: f64,
    pub v3: f64,
    pub v4: f64,
    pub v5: f64,
}

impl Default for UtauEnvelope {
    fn default() -> Self {
        // UTAU default: (p1,v1)=(0,0), (p2,v2)=(5,100), (p3,v3)=(35,100),
        // (p4,v4)=(0,0), optional point 5 absent with level 100.
        Self {
            p1: 0.0,
            p2: 5.0,
            p3: 35.0,
            p4: 0.0,
            p5: 0.0,
            v1: 0.0,
            v2: 100.0,
            v3: 100.0,
            v4: 0.0,
            v5: 100.0,
        }
    }
}

impl UtauEnvelope {
    pub fn is_valid(&self) -> bool {
        let times = [self.p1, self.p2, self.p3, self.p4, self.p5];
        let levels = [self.v1, self.v2, self.v3, self.v4, self.v5];
        times
            .iter()
            .all(|value| value.is_finite() && (0.0..=600_000.0).contains(value))
            && levels
                .iter()
                .all(|value| value.is_finite() && (0.0..=200.0).contains(value))
    }

    pub fn clamped(mut self) -> Self {
        for value in [&mut self.p1, &mut self.p2, &mut self.p3, &mut self.p4, &mut self.p5] {
            *value = if value.is_finite() { value.clamp(0.0, 600_000.0) } else { 0.0 };
        }
        for value in [&mut self.v1, &mut self.v2, &mut self.v3, &mut self.v4, &mut self.v5] {
            *value = if value.is_finite() { value.clamp(0.0, 200.0) } else { 0.0 };
        }
        self
    }

    /// Samples the envelope at `elapsed_seconds` inside a clip of `duration_seconds`.
    /// Levels are percentages (100 = unity). `v5 == 0` silences the whole note.
    pub fn gain_at(&self, elapsed_seconds: f64, duration_seconds: f64) -> f32 {
        let envelope = self.clamped();
        if envelope.v5 <= 0.0 {
            return 0.0;
        }
        let duration_ms = (duration_seconds * 1000.0).max(1.0);
        let time_ms = (elapsed_seconds * 1000.0).clamp(0.0, duration_ms);
        let t1 = envelope.p1.clamp(0.0, duration_ms);
        let t2 = (t1 + envelope.p2).clamp(0.0, duration_ms);
        let t5 = (t2 + envelope.p5).clamp(0.0, duration_ms);
        let t4 = (duration_ms - envelope.p4).clamp(0.0, duration_ms);
        let t3 = (t4 - envelope.p3).clamp(0.0, duration_ms);
        let mut points = vec![
            (0.0, envelope.v1),
            (t1, envelope.v1),
            (t2, envelope.v2),
            (t5, envelope.v5),
            (t3, envelope.v3),
            (t4, envelope.v4),
            (duration_ms, envelope.v4),
        ];
        points.sort_by(|left, right| left.0.total_cmp(&right.0));
        let mut level = points[0].1;
        for pair in points.windows(2) {
            let (start_time, start_level) = pair[0];
            let (end_time, end_level) = pair[1];
            if time_ms <= start_time {
                level = start_level;
                break;
            }
            if time_ms <= end_time {
                let span = end_time - start_time;
                let fraction = if span <= f64::EPSILON {
                    1.0
                } else {
                    (time_ms - start_time) / span
                };
                level = start_level + (end_level - start_level) * fraction;
                break;
            }
            level = end_level;
        }
        (level / 100.0).clamp(0.0, 2.0) as f32
    }

    /// Normalized points `(0..1, 0..1)` for the small UI curve preview.
    pub fn preview_points(&self) -> Vec<(f64, f32)> {
        let total = (self.p1 + self.p2 + self.p5 + self.p3 + self.p4).max(200.0);
        (0..=64)
            .map(|index| {
                let fraction = index as f64 / 64.0;
                (
                    fraction,
                    (self.gain_at(fraction * total / 1000.0, total / 1000.0) / 2.0).clamp(0.0, 1.0),
                )
            })
            .collect()
    }
}

/// Parses a UST `Envelope` value.
///
/// Accepted forms:
/// - UTF/standard: `p1,p2,p3,v1,v2,v3,v4,%,p4,p5,v5` (p5/v5 may be omitted)
/// - short standard: `p1,p2,p3,v1,v2,v3,v4`
/// - legacy: ten numbers separated by spaces (or commas), `p1..v4,p4,p5,v5`
///
/// Invalid or incomplete values return `None`, so callers fall back to defaults.
pub fn parse_utau_envelope(text: &str) -> Option<UtauEnvelope> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let tokens: Vec<&str> = text
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.is_empty() {
        return None;
    }
    let marker_positions: Vec<usize> = tokens
        .iter()
        .enumerate()
        .filter_map(|(index, token)| (*token == "%").then_some(index))
        .collect();
    if marker_positions.len() > 1 {
        return None;
    }
    let parse_number = |token: &str| -> Option<f64> {
        if token == "%" {
            return None;
        }
        token
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
    };
    let values: [f64; 10];
    if let Some(&marker) = marker_positions.first() {
        let before = &tokens[..marker];
        let after = &tokens[marker + 1..];
        if before.len() != 7 || after.len() > 3 {
            return None;
        }
        let before: Vec<f64> = before.iter().map(|token| parse_number(token)).collect::<Option<_>>()?;
        let after: Vec<f64> = after.iter().map(|token| parse_number(token)).collect::<Option<_>>()?;
        let [p1, p2, p3, v1, v2, v3, v4] = [before[0], before[1], before[2], before[3], before[4], before[5], before[6]];
        values = [
            p1,
            p2,
            p3,
            after.first().copied().unwrap_or(0.0),
            after.get(1).copied().unwrap_or(0.0),
            v1,
            v2,
            v3,
            v4,
            after.get(2).copied().unwrap_or(100.0),
        ];
    } else {
        let numbers: Vec<f64> = tokens.iter().map(|token| parse_number(token)).collect::<Option<_>>()?;
        match numbers.len() {
            7 => {
                values = [
                    numbers[0], numbers[1], numbers[2], 0.0, 0.0,
                    numbers[3], numbers[4], numbers[5], numbers[6], 100.0,
                ];
            }
            10 => {
                values = [
                    numbers[0], numbers[1], numbers[2], numbers[7], numbers[8],
                    numbers[3], numbers[4], numbers[5], numbers[6], numbers[9],
                ];
            }
            _ => return None,
        }
    }
    let envelope = UtauEnvelope {
        p1: values[0],
        p2: values[1],
        p3: values[2],
        p4: values[3],
        p5: values[4],
        v1: values[5],
        v2: values[6],
        v3: values[7],
        v4: values[8],
        v5: values[9],
    };
    envelope.is_valid().then_some(envelope)
}

/// Formats an envelope for export. The original raw text decides the style:
/// legacy space-separated ten numbers stay in that form; standard `%` envelopes
/// keep the short `...,% ,p4` shape when p5/v5 are still defaults.
pub fn format_utau_envelope(envelope: &UtauEnvelope, original_raw: Option<&str>) -> String {
    let envelope = envelope.clamped();
    let fmt = |value: f64| -> String {
        let value = if value.is_finite() { value } else { 0.0 };
        if value == 0.0 {
            return "0".into();
        }
        let mut text = format!("{value:.3}");
        while text.contains('.') && text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
        text
    };
    if let Some(raw) = original_raw {
        let tokens: Vec<&str> = raw
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|token| !token.is_empty())
            .collect();
        if !raw.contains('%') && tokens.len() == 10 && !raw.contains(',') {
            return [
                envelope.p1, envelope.p2, envelope.p3, envelope.v1, envelope.v2,
                envelope.v3, envelope.v4, envelope.p4, envelope.p5, envelope.v5,
            ]
            .iter()
            .map(|value| fmt(*value))
            .collect::<Vec<_>>()
            .join(" ");
        }
        if !raw.contains('%') && tokens.len() == 10 {
            return [
                envelope.p1, envelope.p2, envelope.p3, envelope.v1, envelope.v2,
                envelope.v3, envelope.v4, envelope.p4, envelope.p5, envelope.v5,
            ]
            .iter()
            .map(|value| fmt(*value))
            .collect::<Vec<_>>()
            .join(",");
        }
        if let Some(marker) = tokens.iter().position(|token| *token == "%") {
            let after = tokens.len().saturating_sub(marker + 1);
            let needs_v5 = envelope.p5 != 0.0 || (envelope.v5 - 100.0).abs() > 1e-9;
            let tail = if after >= 3 || needs_v5 {
                format!(",{},{},{}", fmt(envelope.p4), fmt(envelope.p5), fmt(envelope.v5))
            } else if after == 2 {
                format!(",{},{}", fmt(envelope.p4), fmt(envelope.p5))
            } else {
                format!(",{}", fmt(envelope.p4))
            };
            return format!(
                "{},{},{},{},{},{},{},%{}",
                fmt(envelope.p1),
                fmt(envelope.p2),
                fmt(envelope.p3),
                fmt(envelope.v1),
                fmt(envelope.v2),
                fmt(envelope.v3),
                fmt(envelope.v4),
                tail
            );
        }
    }
    let needs_v5 = envelope.p5 != 0.0 || (envelope.v5 - 100.0).abs() > 1e-9;
    let tail = if needs_v5 {
        format!(",{},{},{}", fmt(envelope.p4), fmt(envelope.p5), fmt(envelope.v5))
    } else {
        format!(",{}", fmt(envelope.p4))
    };
    format!(
        "{},{},{},{},{},{},{},%{}",
        fmt(envelope.p1),
        fmt(envelope.p2),
        fmt(envelope.p3),
        fmt(envelope.v1),
        fmt(envelope.v2),
        fmt(envelope.v3),
        fmt(envelope.v4),
        tail
    )
}

fn envelope_from_value(value: &serde_json::Value) -> Option<UtauEnvelope> {
    let envelope = match value {
        serde_json::Value::String(text) => parse_utau_envelope(text)?,
        serde_json::Value::Array(items) if items.len() == 10 => {
            let numbers: Vec<f64> = items.iter().map(serde_json::Value::as_f64).collect::<Option<_>>()?;
            UtauEnvelope {
                p1: numbers[0],
                p2: numbers[1],
                p3: numbers[2],
                p4: numbers[3],
                p5: numbers[4],
                v1: numbers[5],
                v2: numbers[6],
                v3: numbers[7],
                v4: numbers[8],
                v5: numbers[9],
            }
        }
        _ => serde_json::from_value::<UtauEnvelope>(value.clone()).ok()?,
    };
    envelope.is_valid().then_some(envelope)
}

pub fn utau_attribute_number(attributes: &Extra, key: &str) -> Option<f64> {
    match attributes.get(key)? {
        serde_json::Value::Number(number) => number.as_f64().filter(|value| value.is_finite()),
        serde_json::Value::String(text) => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite()),
        _ => None,
    }
}

pub fn utau_volume(attributes: &Extra) -> f64 {
    utau_attribute_number(attributes, UTAU_VOLUME_KEY)
        .unwrap_or(100.0)
        .clamp(0.0, 200.0)
}

pub fn utau_pan(attributes: &Extra) -> f64 {
    utau_attribute_number(attributes, UTAU_PAN_KEY)
        .unwrap_or(0.0)
        .clamp(-100.0, 100.0)
}

pub fn utau_velocity(attributes: &Extra) -> f64 {
    utau_attribute_number(attributes, UTAU_VELOCITY_KEY)
        .unwrap_or(100.0)
        .clamp(0.0, 200.0)
}

pub fn utau_modulation(attributes: &Extra) -> f64 {
    utau_attribute_number(attributes, UTAU_MODULATION_KEY)
        .unwrap_or(100.0)
        .clamp(0.0, 200.0)
}

/// One parsed UTAU flag, keeping its original letter order and unknown letters.
#[derive(Clone, Debug, PartialEq)]
pub struct UtauFlag {
    pub letter: char,
    pub value: Option<f64>,
    pub raw: String,
    pub known: bool,
}

impl UtauFlag {
    pub fn number(&self) -> f64 {
        self.value.unwrap_or(0.0)
    }
}

pub fn is_known_utau_flag(letter: char) -> bool {
    KNOWN_UTAU_FLAGS.contains(&letter)
}

/// Parses a UST `Flags` string in source order. Unknown letters are kept with
/// `known = false`, and a flag without a numeric suffix has `value = None`.
pub fn parse_utau_flags(source: &str) -> Vec<UtauFlag> {
    let mut flags = Vec::new();
    let mut chars = source.chars().peekable();
    while let Some(letter) = chars.next() {
        if !letter.is_ascii_alphabetic() {
            continue;
        }
        let mut raw = String::new();
        raw.push(letter);
        let mut number = String::new();
        if chars
            .peek()
            .is_some_and(|next| matches!(next, '+' | '-' | '.' | '0'..='9'))
        {
            while let Some(&next) = chars.peek() {
                if matches!(next, '+' | '-' | '.' | '0'..='9') {
                    number.push(next);
                    raw.push(next);
                    chars.next();
                } else {
                    break;
                }
            }
        }
        let value = if number.is_empty() {
            None
        } else {
            number
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite())
        };
        flags.push(UtauFlag {
            letter,
            value,
            raw,
            known: is_known_utau_flag(letter),
        });
    }
    flags
}

pub fn format_utau_flags(flags: &[UtauFlag]) -> String {
    flags.iter().map(|flag| flag.raw.as_str()).collect()
}

/// Returns the last occurrence of a flag, matching UTAU's later-value-wins behavior.
pub fn utau_flag_entry(flags: &[UtauFlag], letter: char) -> Option<&UtauFlag> {
    flags.iter().rev().find(|flag| flag.letter == letter)
}

pub fn utau_flag_value(flags: &[UtauFlag], letter: char) -> Option<f64> {
    utau_flag_entry(flags, letter).map(UtauFlag::number)
}

pub fn utau_flags(attributes: &Extra) -> Vec<UtauFlag> {
    attributes
        .get(UTAU_FLAGS_KEY)
        .and_then(serde_json::Value::as_str)
        .map(parse_utau_flags)
        .unwrap_or_default()
}

/// Source i18n key for a recognized UTAU flag hint.
pub fn utau_flag_hint_key(letter: char) -> Option<&'static str> {
    match letter {
        'g' => Some("Flag g: gender / formant shift (approximate)"),
        'B' => Some("Flag B: pitch curve slope (approximate)"),
        'Y' => Some("Flag Y: tail curve"),
        'H' => Some("Flag H: start curve"),
        'h' => Some("Flag h: tail silence"),
        'F' => Some("Flag F: pitch shift (semitones)"),
        'L' => Some("Flag L: length scale (%)"),
        'b' => Some("Flag b: breath / noise"),
        't' => Some("Flag t: tail / transition (ms)"),
        _ => None,
    }
}

pub fn utau_envelope(attributes: &Extra) -> UtauEnvelope {
    attributes
        .get(UTAU_ENVELOPE_KEY)
        .and_then(envelope_from_value)
        .map(UtauEnvelope::clamped)
        .unwrap_or_default()
}

pub fn utau_imported_envelope(attributes: &Extra) -> Option<UtauEnvelope> {
    attributes
        .get(UTAU_IMPORTED_ENVELOPE_KEY)
        .and_then(envelope_from_value)
}

pub fn utau_raw_lines(attributes: &Extra) -> Vec<String> {
    attributes
        .get(UTAU_RAW_LINES_KEY)
        .and_then(serde_json::Value::as_array)
        .map(|lines| {
            lines
                .iter()
                .filter_map(serde_json::Value::as_str)
                .filter(|line| !line.contains(['\r', '\n', '\0']))
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

pub fn utau_imported_pitch(attributes: &Extra) -> Option<Vec<(i64, f64)>> {
    let value = attributes.get(UTAU_IMPORTED_PITCH_KEY)?;
    let points = serde_json::from_value::<Vec<(i64, f64)>>(value.clone()).ok()?;
    Some(points)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_flags_in_order_and_keeps_unknown_letters() {
        let flags = parse_utau_flags("gB10Y0H40hX99F4L-2bt");
        let letters: Vec<char> = flags.iter().map(|flag| flag.letter).collect();
        assert_eq!(letters, ['g', 'B', 'Y', 'H', 'h', 'X', 'F', 'L', 'b', 't']);
        assert_eq!(flags[0].value, None);
        assert_eq!(flags[1].value, Some(10.0));
        assert_eq!(flags[2].value, Some(0.0));
        assert_eq!(flags[4].value, None);
        assert!(flags[5].letter == 'X' && !flags[5].known && flags[5].raw == "X99");
        assert_eq!(flags[6].value, Some(4.0));
        assert_eq!(flags[7].value, Some(-2.0));
        assert!(flags.iter().filter(|flag| flag.letter != 'X').all(|flag| flag.known));
        assert_eq!(format_utau_flags(&flags), "gB10Y0H40hX99F4L-2bt");
        assert_eq!(utau_flag_value(&flags, 'L'), Some(-2.0));
        assert_eq!(utau_flag_value(&flags, 'g'), Some(0.0));
        assert!(utau_flag_hint_key('F').unwrap().contains("semitones"));
    }

    #[test]
    fn parses_utf_percent_and_short_envelopes() {
        let full = parse_utau_envelope("0,5,35,0,100,100,40,%,12,30,80").unwrap();
        assert_eq!(
            full,
            UtauEnvelope {
                p1: 0.0, p2: 5.0, p3: 35.0, p4: 12.0, p5: 30.0,
                v1: 0.0, v2: 100.0, v3: 100.0, v4: 40.0, v5: 80.0,
            }
        );
        let short = parse_utau_envelope("0,5,35,0,100,100,0,%,0").unwrap();
        assert_eq!(short.v5, 100.0);
        assert_eq!(short.p5, 0.0);
        let base = parse_utau_envelope("0,10,40,0,100,90,80").unwrap();
        assert_eq!(base.p2, 10.0);
        assert_eq!(base.v4, 80.0);
        assert_eq!(base.v5, 100.0);
        assert_eq!(base.p4, 0.0);
    }

    #[test]
    fn parses_legacy_space_separated_envelope() {
        let env = parse_utau_envelope("0 5 35 0 100 90 70 25 0 60").unwrap();
        assert_eq!(
            env,
            UtauEnvelope {
                p1: 0.0, p2: 5.0, p3: 35.0, p4: 25.0, p5: 0.0,
                v1: 0.0, v2: 100.0, v3: 90.0, v4: 70.0, v5: 60.0,
            }
        );
    }

    #[test]
    fn invalid_or_incomplete_envelope_falls_back_to_default() {
        assert!(parse_utau_envelope("").is_none());
        assert!(parse_utau_envelope("0,5,35,0,100,100,0").is_some());
        assert!(parse_utau_envelope("0,5,35,0,100,100,0,%,abc").is_none());
        assert!(parse_utau_envelope("0,5,35,0,100,100,0,%,0,10,20,30").is_none());
        assert!(parse_utau_envelope("0,5,35,0,100,100,0,%,-5").is_none());
        assert!(parse_utau_envelope("0,5,35,0,100,100,250,%,0").is_none());
        assert!(parse_utau_envelope("1 2 3 4 5 6 7 8 9").is_none());
        let mut attributes = Extra::new();
        attributes.insert(UTAU_ENVELOPE_KEY.into(), serde_json::json!("not an envelope"));
        assert_eq!(utau_envelope(&attributes), UtauEnvelope::default());
    }

    #[test]
    fn formats_like_original_style() {
        let default = UtauEnvelope::default();
        assert_eq!(
            format_utau_envelope(&default, Some("0,5,35,0,100,100,0,%,0")),
            "0,5,35,0,100,100,0,%,0"
        );
        assert_eq!(
            format_utau_envelope(&default, Some("0 5 35 0 100 100 0 0 0 100")),
            "0 5 35 0 100 100 0 0 0 100"
        );
        let mut changed = default;
        changed.p5 = 20.0;
        changed.v5 = 75.0;
        assert_eq!(
            format_utau_envelope(&changed, Some("0,5,35,0,100,100,0,%,0")),
            "0,5,35,0,100,100,0,%,0,20,75"
        );
        assert_eq!(
            format_utau_envelope(&changed, Some("0 5 35 0 100 100 0 0 0 100")),
            "0 5 35 0 100 100 0 0 20 75"
        );
    }

    #[test]
    fn gain_curve_and_v5_zero_silences() {
        let default = UtauEnvelope::default();
        assert_eq!(default.gain_at(0.0, 1.0), 0.0);
        assert!((default.gain_at(0.1, 1.0) - 1.0).abs() < 1e-6);
        assert!(default.gain_at(0.995, 1.0) < 0.2);
        let mut silent = default;
        silent.v5 = 0.0;
        assert_eq!(silent.gain_at(0.1, 1.0), 0.0);
        assert!(silent.preview_points().iter().all(|(_, value)| *value == 0.0));
    }
}
