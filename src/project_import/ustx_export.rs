//! OpenUtau project (`.ustx`) writer.
//!
//! The output follows the current OpenUtau USTX schema (`ustx_version: 0.10`):
//! tempo/time-signature maps, tracks, voice parts, notes with relative pitch
//! points (`x` in milliseconds, `y` in 0.1 semitones) and UTAU flags stored as
//! OpenUtau expression values. Empty optional data is omitted.

use crate::model::{Group, GroupRef, Parameter, PitchControl, Project, QUARTER, Track};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write as _,
    path::Path,
};

pub const USTX_VERSION: &str = "0.10";
const PPQN: i128 = 480;
const DEFAULT_PHONEMIZER: &str = "OpenUtau.Core.DefaultPhonemizer";

fn tick(blick: i64) -> i64 {
    let clamped = blick.max(0) as i128;
    ((clamped * PPQN + i128::from(QUARTER) / 2) / i128::from(QUARTER)) as i64
}

fn clean_text(text: &str) -> String {
    text.chars()
        .map(|c| if matches!(c, '\r' | '\n' | '\0') { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

fn finite_or(value: f64, fallback: f64) -> f64 {
    if value.is_finite() { value } else { fallback }
}

fn fmt_num(value: f64) -> String {
    let value = if value.is_finite() { value } else { 0.0 };
    if value == 0.0 {
        return "0".into();
    }
    if value.fract().abs() < 1e-9 {
        return format!("{}", value as i64);
    }
    let mut text = format!("{value:.6}");
    while text.ends_with('0') {
        text.pop();
    }
    let _ = text.strip_suffix('.');
    text
}

fn can_plain(text: &str) -> bool {
    if text.is_empty() || text != text.trim() {
        return false;
    }
    if matches!(
        text.to_ascii_lowercase().as_str(),
        "null" | "true" | "false" | "yes" | "no" | "on" | "off" | "~"
            | ".nan" | "-.inf" | "+.inf" | ".inf"
    ) {
        return false;
    }
    if text.parse::<f64>().is_ok() {
        return false;
    }
    let first = text.chars().next().unwrap();
    if matches!(first, '-' | '?' | ':' | ',' | '[' | ']' | '{' | '}' | '#' | '&' | '*'
        | '!' | '|' | '>' | '\'' | '"' | '%' | '@' | '`' | '.') {
        return false;
    }
    text.chars().all(|c| c.is_alphanumeric() || matches!(c, ' ' | '_' | '-' | '.' | '(' | ')' | '/' | '+'))
}

fn yaml_string(text: &str) -> String {
    if can_plain(text) {
        return text.to_string();
    }
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn parse_flags(source: &str) -> BTreeMap<char, f64> {
    let mut flags = BTreeMap::new();
    let mut chars = source.chars().peekable();
    while let Some(ch) = chars.next() {
        if !ch.is_ascii_alphabetic() {
            continue;
        }
        let mut number = String::new();
        if chars.peek().is_some_and(|next| matches!(next, '+' | '-' | '.' | '0'..='9')) {
            while let Some(&next) = chars.peek() {
                if matches!(next, '+' | '-' | '.' | '0'..='9') {
                    number.push(next);
                    chars.next();
                } else {
                    break;
                }
            }
        }
        let value = if number.is_empty() {
            0.0
        } else {
            number.parse::<f64>().ok().filter(|value| value.is_finite()).unwrap_or(0.0)
        };
        if matches!(ch, 'g' | 'B' | 'Y' | 'H' | 'h' | 'F' | 'L' | 'b' | 't') {
            flags.insert(ch, value);
        }
    }
    flags
}

struct NoteExport {
    position: i64,
    duration: i64,
    tone: i32,
    lyric: String,
    pitch: Vec<(f64, f64)>,
    expressions: Vec<(&'static str, f64)>,
}

struct TrackExport {
    name: String,
    notes: Vec<NoteExport>,
    duration: i64,
}

fn collect_pitch(
    project: &Project,
    group: &Group,
    reference: &GroupRef,
    start: i64,
    end: i64,
    tone: i32,
) -> Vec<(f64, f64)> {
    let offset = reference.blick_offset;
    let mut absolute = BTreeMap::<i64, f64>::new();
    let mut relative = BTreeMap::<i64, f64>::new();
    for control in &group.pitch_controls {
        match control {
            PitchControl::Point(point) => {
                let time = point.pos.saturating_add(offset);
                if (start..=end).contains(&time) {
                    absolute.insert(time, point.pitch + f64::from(reference.pitch_offset));
                }
            }
            PitchControl::Curve(curve) => {
                let Some((first, last)) = curve.range() else { continue };
                let first = first.saturating_add(offset);
                let last = last.saturating_add(offset);
                if last < start || first > end {
                    continue;
                }
                if let Some(value) = curve.sample((start - offset) as f64) {
                    absolute.insert(start, value + f64::from(reference.pitch_offset));
                }
                for (local, pitch) in curve.absolute_points() {
                    let time = local.saturating_add(offset);
                    if (start..=end).contains(&time) {
                        absolute.insert(time, pitch + f64::from(reference.pitch_offset));
                    }
                }
                if let Some(value) = curve.sample((end - offset) as f64) {
                    absolute.insert(end, value + f64::from(reference.pitch_offset));
                }
            }
            PitchControl::Unsupported(_) => {}
        }
    }
    if let Some(automation) = group.automation(&Parameter::Pitch) {
        for &(local, cents) in &automation.points {
            let time = local.saturating_add(offset);
            if (start..=end).contains(&time) {
                relative.entry(time).or_insert_with(|| f64::from(tone) + cents / 100.0);
            }
        }
    }
    for (time, pitch) in relative {
        absolute.entry(time).or_insert(pitch);
    }
    if absolute.is_empty() {
        return Vec::new();
    }
    let first_value = *absolute.values().next().unwrap();
    let last_value = *absolute.values().next_back().unwrap();
    let first_time = *absolute.keys().next().unwrap();
    let last_time = *absolute.keys().next_back().unwrap();
    if first_time > start {
        absolute.insert(start, first_value);
    }
    if last_time < end {
        absolute.insert(end, last_value);
    }
    let start_seconds = project.time.seconds_at(start);
    absolute
        .into_iter()
        .map(|(time, pitch)| {
            let x = ((project.time.seconds_at(time) - start_seconds) * 1000.0).max(0.0);
            let y = (pitch - f64::from(tone)) * 10.0;
            (x, y)
        })
        .collect()
}

fn export_track(project: &Project, track: &Track, index: usize, used: &mut BTreeSet<&'static str>) -> TrackExport {
    let name = clean_text(&track.name);
    let name = if name.is_empty() { format!("Track {}", index + 1) } else { name };
    let mut notes = Vec::new();
    for reference in track.visible_references() {
        let Some(group) = project.group(&reference.group_id) else { continue };
        for note in &group.notes {
            let Some((start, end)) = reference.note_range(note) else { continue };
            let start_tick = tick(start);
            let end_tick = tick(end).max(start_tick + 1);
            let tone = (note.pitch + reference.pitch_offset).clamp(0, 127);
            let lyric = clean_text(&note.lyrics);
            let lyric = if lyric.is_empty() { "a".into() } else { lyric };
            let flags = note
                .attributes
                .get("utauFlags")
                .and_then(serde_json::Value::as_str)
                .map(parse_flags)
                .unwrap_or_default();
            let mut expressions = Vec::new();
            if let Some(&value) = flags.get(&'g') {
                expressions.push(("gen", value.clamp(-100.0, 100.0)));
            }
            if let Some(&value) = flags.get(&'B') {
                expressions.push(("bre", value.clamp(0.0, 100.0)));
            }
            if let Some(&value) = flags.get(&'H') {
                expressions.push(("lpf", value.clamp(0.0, 100.0)));
            }
            if let Some(&value) = flags.get(&'Y') {
                expressions.push(("shft", (value / 10.0).clamp(-36.0, 36.0)));
            }
            if let Some(&value) = flags.get(&'h') {
                expressions.push(("utauh", value.abs().clamp(0.0, 1000.0)));
            }
            for (abbr, _) in &expressions {
                used.insert(abbr);
            }
            let pitch = collect_pitch(project, group, reference, start, end, tone);
            notes.push(NoteExport {
                position: start_tick,
                duration: end_tick - start_tick,
                tone,
                lyric,
                pitch,
                expressions,
            });
        }
    }
    notes.sort_by_key(|note| (note.position, note.tone));
    let duration = notes
        .iter()
        .map(|note| note.position.saturating_add(note.duration))
        .max()
        .unwrap_or(0);
    TrackExport { name, notes, duration }
}

fn descriptor(out: &mut String, abbr: &str) {
    let (name, min, max, default, is_flag, flag) = match abbr {
        "gen" => ("gender", -100.0, 100.0, 0.0, true, "g"),
        "bre" => ("breath", 0.0, 100.0, 0.0, true, "B"),
        "lpf" => ("lowpass", 0.0, 100.0, 0.0, true, "H"),
        "shft" => ("tone shift", -36.0, 36.0, 0.0, false, ""),
        "utauh" => ("UTAU h", 0.0, 1000.0, 0.0, true, "h"),
        _ => return,
    };
    let _ = writeln!(out, "  {abbr}:");
    let _ = writeln!(out, "    name: {name}");
    let _ = writeln!(out, "    abbr: {abbr}");
    let _ = writeln!(out, "    type: Numerical");
    let _ = writeln!(out, "    min: {}", fmt_num(min));
    let _ = writeln!(out, "    max: {}", fmt_num(max));
    let _ = writeln!(out, "    default_value: {}", fmt_num(default));
    let _ = writeln!(out, "    is_flag: {is_flag}");
    let _ = writeln!(out, "    flag: {}", yaml_string(flag));
}

/// Encodes `project` as an OpenUtau `.ustx` YAML document.
pub fn encode(project: &Project, name: &str) -> Result<String, String> {
    let name = clean_text(name);
    let name = if name.is_empty() { "Song".into() } else { name };

    let meters: Vec<_> = if project.time.meter.is_empty() {
        vec![(0, 4u32, 4u32)]
    } else {
        project.time.meter.iter().map(|m| (m.index, m.numerator, m.denominator)).collect()
    };
    let tempos: Vec<_> = if project.time.tempo.is_empty() {
        vec![(0, 120.0f64)]
    } else {
        project.time.tempo.iter().map(|t| (tick(t.position), finite_or(t.bpm, 120.0))).collect()
    };
    let bpm = tempos.first().map(|t| t.1).unwrap_or(120.0);
    let (beat_per_bar, beat_unit) = meters.first().map(|m| (m.1, m.2)).unwrap_or((4, 4));

    let mut used = BTreeSet::new();
    let mut tracks = Vec::new();
    for track in &project.tracks {
        if track.is_instrumental() || track.is_instrument() || track.rocoflex.is_some() {
            continue;
        }
        tracks.push(export_track(project, track, tracks.len(), &mut used));
    }
    if tracks.is_empty() {
        tracks.push(TrackExport { name: "Track 1".into(), notes: Vec::new(), duration: 0 });
    }

    let mut out = String::new();
    let _ = writeln!(out, "name: {}", yaml_string(&name));
    let _ = writeln!(out, "ustx_version: {USTX_VERSION}");
    let _ = writeln!(out, "bpm: {}", fmt_num(bpm));
    let _ = writeln!(out, "beat_per_bar: {beat_per_bar}");
    let _ = writeln!(out, "beat_unit: {beat_unit}");
    let _ = writeln!(out, "resolution: 480");
    out.push_str("time_signatures:\n");
    for (bar, numerator, denominator) in &meters {
        let _ = writeln!(out, "  - bar_position: {bar}");
        let _ = writeln!(out, "    beat_per_bar: {numerator}");
        let _ = writeln!(out, "    beat_unit: {denominator}");
    }
    out.push_str("tempos:\n");
    for (position, tempo) in &tempos {
        let _ = writeln!(out, "  - position: {position}");
        let _ = writeln!(out, "    bpm: {}", fmt_num(*tempo));
    }
    if !used.is_empty() {
        out.push_str("expressions:\n");
        for abbr in &used {
            descriptor(&mut out, abbr);
        }
    }
    out.push_str("tracks:\n");
    for track in &tracks {
        let _ = writeln!(out, "  - phonemizer: {DEFAULT_PHONEMIZER}");
        let _ = writeln!(out, "    track_name: {}", yaml_string(&track.name));
    }
    out.push_str("voice_parts:\n");
    for (track_no, track) in tracks.iter().enumerate() {
        let _ = writeln!(out, "  - name: {}", yaml_string(&track.name));
        let _ = writeln!(out, "    track_no: {track_no}");
        out.push_str("    position: 0\n");
        let _ = writeln!(out, "    duration: {}", track.duration);
        if track.notes.is_empty() {
            out.push_str("    notes: []\n");
        } else {
            out.push_str("    notes:\n");
            for note in &track.notes {
                let _ = writeln!(out, "      - position: {}", note.position);
                let _ = writeln!(out, "        duration: {}", note.duration);
                let _ = writeln!(out, "        tone: {}", note.tone);
                let _ = writeln!(out, "        lyric: {}", yaml_string(&note.lyric));
                out.push_str("        pitch:\n");
                if note.pitch.is_empty() {
                    out.push_str("          data: []\n");
                } else {
                    out.push_str("          data:\n");
                    for (x, y) in &note.pitch {
                        let _ = writeln!(
                            out,
                            "            - {{x: {}, y: {}, shape: l}}",
                            fmt_num(*x),
                            fmt_num(*y)
                        );
                    }
                }
                out.push_str("          snap_first: true\n");
                out.push_str("        vibrato: {length: 0, period: 175, depth: 25, in: 10, out: 10, shift: 0, drift: 0, vol_link: 0}\n");
                if !note.expressions.is_empty() {
                    out.push_str("        phoneme_expressions:\n");
                    for (abbr, value) in &note.expressions {
                        let _ = writeln!(
                            out,
                            "          - {{index: 0, abbr: {abbr}, value: {}}}",
                            fmt_num(*value)
                        );
                    }
                }
            }
        }
        out.push_str("    curves: []\n");
    }
    Ok(out)
}

/// Writes `project` to `path` as an OpenUtau `.ustx` file.
pub fn export(project: &Project, path: &Path, name: &str) -> Result<(), String> {
    let text = encode(project, name)?;
    super::super::storage::atomic_write(path, text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Note, PitchCurve, Project};
    use std::path::PathBuf;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vokaledit-ustx-{tag}-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn writes_openutau_yaml_with_pitch_and_utau_flags() {
        let mut project = Project::default();
        project.time.tempo[0].bpm = 128.0;
        project.time.meter[0].numerator = 3;
        let track = &mut project.tracks[0];
        track.name = "Lead Vox".into();
        let mut note = Note::new(0, QUARTER * 2, 64);
        note.lyrics = "ka".into();
        note.attributes.insert("utauFlags".into(), serde_json::json!("g-5B20Y10H15h5"));
        track.main_group.notes.push(note);
        track.main_group.pitch_controls.push(PitchControl::Curve(PitchCurve {
            pos: 0,
            pitch: 0.0,
            id: "1".into(),
            points: vec![(0, 64.0), (QUARTER, 65.0), (QUARTER * 2, 64.0)],
            extra: BTreeMap::new(),
        }));

        let dir = temp_dir("write");
        let path = dir.join("song.ustx");
        crate::storage::save(&path, &project).expect("save as ustx");
        let yaml = std::fs::read_to_string(&path).unwrap();

        assert!(yaml.contains("ustx_version: 0.10"));
        assert!(yaml.contains("bpm: 128"));
        assert!(yaml.contains("beat_per_bar: 3"));
        assert!(yaml.contains("beat_unit: 4"));
        assert!(yaml.contains("track_name: Lead Vox"));
        assert!(yaml.contains("duration: 960"));
        assert!(yaml.contains("tone: 64"));
        assert!(yaml.contains("lyric: ka"));
        assert!(yaml.contains("pitch:\n          data:\n            - {x: 0, y: 0, shape: l}"));
        assert!(yaml.contains("{x: 468.75, y: 10, shape: l}"));
        assert!(yaml.contains("phoneme_expressions:"));
        assert!(yaml.contains("abbr: gen, value: -5"));
        assert!(yaml.contains("abbr: bre, value: 20"));
        assert!(yaml.contains("abbr: lpf, value: 15"));
        assert!(yaml.contains("abbr: shft, value: 1"));
        assert!(yaml.contains("abbr: utauh, value: 5"));
        assert!(yaml.contains("flag: g"));
        assert!(yaml.contains("flag: h"));
        assert!(!yaml.contains("NaN") && !yaml.contains("nan"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ustx_round_trips_through_existing_reader() {
        let mut project = Project::default();
        project.time.tempo[0].bpm = 96.0;
        project.time.meter[0].numerator = 6;
        project.time.meter[0].denominator = 8;
        {
            let track = &mut project.tracks[0];
            track.name = "Vocal Lead".into();
            let mut first = Note::new(0, QUARTER, 60);
            first.lyrics = "la".into();
            let mut second = Note::new(QUARTER * 2, QUARTER * 2, 67);
            second.lyrics = "li".into();
            track.main_group.notes = vec![first, second];
        }
        let dir = temp_dir("roundtrip");
        let path = dir.join("roundtrip.ustx");
        crate::project_import::vocals::export(project, &path, "ustx").expect("export ustx");
        let imported = crate::project_import::convert(&path).expect("reimport ustx");
        assert_eq!(imported.project.tracks.len(), 1);
        assert_eq!(imported.project.tracks[0].name, "Vocal Lead");
        assert_eq!(imported.project.tracks[0].main_group.notes.len(), 2);
        assert_eq!(imported.project.tracks[0].main_group.notes[0].lyrics, "la");
        assert_eq!(imported.project.tracks[0].main_group.notes[0].pitch, 60);
        assert_eq!(imported.project.tracks[0].main_group.notes[1].pitch, 67);
        assert_eq!(imported.project.time.tempo[0].bpm, 96.0);
        assert_eq!(imported.project.time.meter[0].numerator, 6);
        assert_eq!(imported.project.time.meter[0].denominator, 8);
        // The reader must still see both notes when there are multiple tracks.
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_project_writes_valid_ustx_without_error() {
        let dir = temp_dir("empty");
        let path = dir.join("empty.ustx");
        let project = Project::default();
        crate::project_import::vocals::export(project, &path, "ustx").expect("empty export");
        let yaml = std::fs::read_to_string(&path).unwrap();
        assert!(yaml.contains("ustx_version: 0.10"));
        assert!(yaml.contains("tracks:\n  - phonemizer:"));
        assert!(yaml.contains("notes: []"));
        assert!(!yaml.contains("notes: null"));
        let imported = crate::storage::load(&path).expect("empty roundtrip");
        assert_eq!(imported.tracks[0].main_group.notes.len(), 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
