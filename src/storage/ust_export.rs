use crate::model::{
    Group, GroupRef, Note, Parameter, PitchControl, Project, QUARTER, Track,
};
use crate::synthesis::voice::utau::{UtauBank, UtauNoteDetails};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

const UST_PPQN: i64 = 480;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UstEncoding {
    #[default]
    Utf8,
    ShiftJis,
}

impl UstEncoding {
    pub fn label(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::ShiftJis => "Shift-JIS",
        }
    }

    pub fn encode(self, text: &str) -> Result<Vec<u8>, String> {
        match self {
            Self::Utf8 => Ok(text.as_bytes().to_vec()),
            Self::ShiftJis => {
                let (bytes, _, had_errors) = encoding_rs::SHIFT_JIS.encode(text);
                if had_errors {
                    return Err(
                        "Some characters cannot be encoded as Shift-JIS. Choose UTF-8 or remove them."
                            .into(),
                    );
                }
                Ok(bytes.into_owned())
            }
        }
    }
}

fn blick_to_ust_tick(blick: i64) -> i64 {
    let clamped = blick.max(0) as i128;
    let half = (QUARTER as i128) / 2;
    ((clamped * i128::from(UST_PPQN) + half) / (QUARTER as i128)) as i64
}

fn clean_inline_text(text: &str) -> String {
    text.chars()
        .map(|c| if matches!(c, '\r' | '\n' | '\0') { ' ' } else { c })
        .collect()
}

fn fmt_number(value: f64) -> String {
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
}

fn note_attribute_number(note: &Note, keys: &[&str]) -> Option<f64> {
    keys.iter().find_map(|key| {
        note.attributes
            .get(*key)
            .and_then(serde_json::Value::as_f64)
            .filter(|value| value.is_finite())
    })
}

fn note_attribute_text(note: &Note, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        note.attributes
            .get(*key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
    })
}

fn note_language_turkish(track: &Track, reference: &GroupRef, note: &Note) -> bool {
    let override_language = |value: &serde_json::Value| {
        value
            .get("languageOverride")
            .and_then(serde_json::Value::as_str)
            .filter(|language| !language.is_empty())
            .map(str::to_owned)
    };
    note.attributes
        .get("languageOverride")
        .and_then(serde_json::Value::as_str)
        .filter(|language| !language.is_empty())
        .map(str::to_owned)
        .or_else(|| override_language(&reference.database))
        .or_else(|| override_language(&track.main_ref.database))
        .is_some_and(|language| language.eq_ignore_ascii_case("turkish"))
}

fn note_pitch_points(
    project: &Project,
    group: &Group,
    reference: &GroupRef,
    note: &Note,
    start: i64,
    end: i64,
    tone: i32,
) -> Vec<(i64, f64)> {
    let _ = (project, note);
    let offset = reference.blick_offset;
    let mut absolute = BTreeMap::<i64, f64>::new();
    for control in &group.pitch_controls {
        match control {
            PitchControl::Point(point) => {
                let time = point.pos.saturating_add(offset);
                if (start..=end).contains(&time) {
                    absolute.insert(time, point.pitch + f64::from(reference.pitch_offset));
                }
            }
            PitchControl::Curve(curve) => {
                let Some((first, last)) = curve.range() else {
                    continue;
                };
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
                absolute
                    .entry(time)
                    .or_insert_with(|| f64::from(tone) + cents / 100.0);
            }
        }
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
    absolute.into_iter().collect()
}

struct PitchBendFields {
    pbs: String,
    pbw: String,
    pby: String,
    pbm: String,
}

fn pitch_bend_fields(
    project: &Project,
    points: &[(i64, f64)],
    note_start: i64,
    tone: i32,
    tempo: f64,
) -> Option<PitchBendFields> {
    if points.len() < 2 {
        return None;
    }
    let shifts: Vec<(i64, f64)> = points
        .iter()
        .map(|(time, pitch)| (*time, pitch - f64::from(tone)))
        .collect();
    if !shifts.iter().any(|(_, shift)| shift.abs() > 1e-6) {
        return None;
    }
    let base_seconds = project.time.seconds_at(note_start);
    let mut milliseconds = Vec::with_capacity(shifts.len());
    for (time, shift) in &shifts {
        let _ = shift;
        milliseconds.push(((project.time.seconds_at(*time) - base_seconds) * 1000.0).max(0.0));
    }
    if milliseconds.windows(2).any(|pair| pair[0] > pair[1] + 1e-9) {
        return None;
    }
    let _ = tempo;
    let start_ms = milliseconds.first().copied().unwrap_or(0.0);
    let start_shift = shifts.first().map(|(_, shift)| *shift).unwrap_or(0.0);
    let mut widths = Vec::new();
    let mut next_shifts = Vec::new();
    let mut last_ms = start_ms;
    for (index, (time, shift)) in shifts.iter().enumerate().skip(1) {
        let _ = time;
        let ms = milliseconds[index];
        widths.push((ms - last_ms).max(0.0));
        next_shifts.push(*shift);
        last_ms = ms;
    }
    if widths.is_empty() {
        return None;
    }
    let widths = widths
        .iter()
        .map(|value| fmt_number(*value))
        .collect::<Vec<_>>()
        .join(",");
    let next_shifts = next_shifts
        .iter()
        .map(|value| fmt_number(*value * 10.0))
        .collect::<Vec<_>>()
        .join(",");
    let pbm = if next_shifts.matches(',').count() == 0 {
        String::new()
    } else {
        ",".repeat(next_shifts.matches(',').count())
    };
    Some(PitchBendFields {
        pbs: format!("{};{}", fmt_number(start_ms), fmt_number(start_shift * 10.0)),
        pbw: widths,
        pby: next_shifts,
        pbm,
    })
}

fn is_pitch_line(line: &str) -> bool {
    line.split_once('=').is_some_and(|(key, _)| {
        ["PBS", "PBW", "PBY", "PBM", "PBStart", "PBType", "PitchBend", "Pitches", "Piches"]
            .iter()
            .any(|known| key.trim().eq_ignore_ascii_case(known))
    })
}

fn is_envelope_line(line: &str) -> bool {
    line.split_once('=')
        .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case("Envelope"))
}

fn same_pitch_points(left: &[(i64, f64)], right: &[(i64, f64)]) -> bool {
    left.len() == right.len()
        && left.iter().zip(right).all(|((lt, lp), (rt, rp))| {
            lt == rt && (lp - rp).abs() <= 1e-6
        })
}

struct UstNote {
    start_blick: i64,
    end_blick: i64,
    tone: i32,
    lyric: String,
    flags: String,
    preutterance: Option<f64>,
    overlap: Option<f64>,
    prefix: String,
    suffix: String,
    pitch_points: Vec<(i64, f64)>,
    volume: f64,
    pan: f64,
    velocity: f64,
    modulation: f64,
    envelope: crate::model::UtauEnvelope,
    envelope_raw_line: Option<String>,
    use_raw_envelope: bool,
    has_envelope_attribute: bool,
    raw_lines: Vec<String>,
    raw_pitch_lines: Vec<String>,
    use_raw_pitch: bool,
}

fn collect_track_notes(
    project: &Project,
    track: &Track,
    only_reference: Option<&GroupRef>,
    bank: Option<&UtauBank>,
) -> Vec<UstNote> {
    let mut notes = Vec::new();
    for reference in track.visible_references() {
        if let Some(filter) = only_reference
            && reference.id != filter.id
        {
            continue;
        }
        let Some(group) = project.group(&reference.group_id) else {
            continue;
        };
        for note in &group.notes {
            let Some((start_b, end_b)) = reference.note_range(note) else {
                continue;
            };
            let tone = (note.pitch + reference.pitch_offset).clamp(0, 127);
            let lyric = clean_inline_text(note.lyrics.trim());
            let lyric = if lyric.is_empty() { "a".into() } else { lyric };
            let project_flags = project
                .extra
                .get("utauFlags")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(str::to_owned);
            let flags = note_attribute_text(note, &["utauFlags"])
                .or(project_flags)
                .unwrap_or_default();
            let details: Option<UtauNoteDetails> = bank.and_then(|bank| {
                bank.note_details(
                    &lyric,
                    &note.phonemes,
                    note_language_turkish(track, reference, note),
                    tone,
                )
            });
            let preutterance = note_attribute_number(
                note,
                &["utauPreUtterance", "preutterance", "preUtterance", "PreUtterance"],
            )
            .or_else(|| details.as_ref().map(|details| details.preutterance_ms));
            let overlap = note_attribute_number(
                note,
                &["utauVoiceOverlap", "voiceOverlap", "VoiceOverlap"],
            )
            .or_else(|| details.as_ref().map(|details| details.overlap_ms));
            let prefix = note_attribute_text(note, &["utauPrefix", "prefix", "Prefix"])
                .or_else(|| {
                    details
                        .as_ref()
                        .map(|details| details.prefix.clone())
                        .filter(|value| !value.is_empty())
                })
                .unwrap_or_default();
            let suffix = note_attribute_text(note, &["utauSuffix", "suffix", "Suffix"])
                .or_else(|| {
                    details
                        .as_ref()
                        .map(|details| details.suffix.clone())
                        .filter(|value| !value.is_empty())
                })
                .unwrap_or_default();
            let pitch_points =
                note_pitch_points(project, group, reference, note, start_b, end_b, tone);
            let raw_lines = crate::model::utau_raw_lines(&note.attributes);
            let raw_pitch_lines: Vec<String> = raw_lines
                .iter()
                .filter(|line| is_pitch_line(line))
                .cloned()
                .collect();
            let use_raw_pitch = !raw_pitch_lines.is_empty()
                && crate::model::utau_imported_pitch(&note.attributes)
                    .is_some_and(|snapshot| same_pitch_points(&snapshot, &pitch_points));
            let envelope = crate::model::utau_envelope(&note.attributes);
            let envelope_raw_line = raw_lines.iter().find(|line| is_envelope_line(line)).cloned();
            let use_raw_envelope = envelope_raw_line.is_some()
                && crate::model::utau_imported_envelope(&note.attributes)
                    .is_some_and(|snapshot| snapshot == envelope);
            let has_envelope_attribute = note
                .attributes
                .contains_key(crate::model::UTAU_ENVELOPE_KEY);
            notes.push(UstNote {
                start_blick: start_b,
                end_blick: end_b,
                tone,
                lyric,
                flags,
                preutterance,
                overlap,
                prefix,
                suffix,
                pitch_points,
                volume: crate::model::utau_volume(&note.attributes),
                pan: crate::model::utau_pan(&note.attributes),
                velocity: crate::model::utau_velocity(&note.attributes),
                modulation: crate::model::utau_modulation(&note.attributes),
                envelope,
                envelope_raw_line,
                use_raw_envelope,
                has_envelope_attribute,
                raw_lines,
                raw_pitch_lines,
                use_raw_pitch,
            });
        }
    }
    notes.sort_by_key(|note| (note.start_blick, note.tone));
    notes
}

fn track_has_notes(project: &Project, track: &Track) -> bool {
    !track.is_instrumental()
        && !track.is_instrument()
        && track.rocoflex.is_none()
        && track.visible_references().any(|reference| {
            project.group(&reference.group_id).is_some_and(|group| {
                group
                    .notes
                    .iter()
                    .any(|note| reference.note_range(note).is_some())
            })
        })
}

fn encode_track_ust(
    project: &Project,
    track: &Track,
    name: &str,
    track_name: &str,
    origin_blick: i64,
    only_reference: Option<&GroupRef>,
    bank: Option<&UtauBank>,
) -> Result<String, String> {
    if track.is_instrumental() || track.is_instrument() {
        return Err("Instrumental tracks cannot be exported as UST".into());
    }
    let notes = collect_track_notes(project, track, only_reference, bank);
    if notes.is_empty() {
        return Err("No exportable notes in current group".into());
    }
    let name = clean_inline_text(name.trim());
    let name = if name.is_empty() { "Song".into() } else { name };
    let track_name = clean_inline_text(track_name.trim());
    let initial_bpm = project.time.bpm_at(origin_blick);
    let mut out = String::new();
    let _ = writeln!(out, "[#VERSION]");
    let _ = writeln!(out, "UST Version1.2");
    let _ = writeln!(out, "[#SETTING]");
    let _ = writeln!(out, "Tempo={initial_bpm:.2}");
    let _ = writeln!(out, "Tracks=1");
    let _ = writeln!(out, "ProjectName={name}");
    let _ = writeln!(out, "Title={name}");
    let _ = writeln!(out, "SongTitle={name}");
    if !track_name.is_empty() {
        let _ = writeln!(out, "TrackName={track_name}");
    }
    let _ = writeln!(out, "Mode2=True");
    if let Some(flags) = project
        .extra
        .get("utauFlags")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let _ = writeln!(out, "Flags={}", clean_inline_text(flags));
    }

    let mut cursor_tick = blick_to_ust_tick(origin_blick);
    let mut entry_index = 0_usize;
    let mut last_bpm = initial_bpm;

    for note in notes {
        let note_start = blick_to_ust_tick(note.start_blick).max(cursor_tick);
        let note_end = blick_to_ust_tick(note.end_blick).max(note_start + 1);
        if note_start > cursor_tick {
            let rest_len = note_start - cursor_tick;
            let _ = writeln!(out, "[#{entry_index:04}]");
            let _ = writeln!(out, "Length={rest_len}");
            let _ = writeln!(out, "Lyric=R");
            let _ = writeln!(out, "NoteNum=60");
            let _ = writeln!(out, "PreUtterance=");
            let _ = writeln!(out, "VoiceOverlap=");
            let _ = writeln!(out, "Flags=");
            let bpm_here = project.time.bpm_at(note.start_blick);
            if (bpm_here - last_bpm).abs() > 1e-3 {
                let _ = writeln!(out, "Tempo={bpm_here:.2}");
                last_bpm = bpm_here;
            }
            entry_index += 1;
        }
        let note_len = note_end - note_start;
        let _ = writeln!(out, "[#{entry_index:04}]");
        let _ = writeln!(out, "Length={note_len}");
        let _ = writeln!(out, "Lyric={}", note.lyric);
        let _ = writeln!(out, "NoteNum={}", note.tone);
        let _ = writeln!(
            out,
            "PreUtterance={}",
            note.preutterance.map(fmt_number).unwrap_or_default()
        );
        let _ = writeln!(
            out,
            "VoiceOverlap={}",
            note.overlap.map(fmt_number).unwrap_or_default()
        );
        let _ = writeln!(out, "Flags={}", note.flags);
        if !note.prefix.is_empty() {
            let _ = writeln!(out, "Prefix={}", clean_inline_text(&note.prefix));
        }
        if !note.suffix.is_empty() {
            let _ = writeln!(out, "Suffix={}", clean_inline_text(&note.suffix));
        }
        let bpm_here = project.time.bpm_at(note.start_blick);
        if (bpm_here - last_bpm).abs() > 1e-3 {
            let _ = writeln!(out, "Tempo={bpm_here:.2}");
            last_bpm = bpm_here;
        }
        if let Some(bend) = pitch_bend_fields(
            project,
            &note.pitch_points,
            note.start_blick,
            note.tone,
            bpm_here,
        ) {
            if note.use_raw_pitch {
                for line in &note.raw_pitch_lines {
                    let _ = writeln!(out, "{}", clean_inline_text(line));
                }
            } else {
                let _ = writeln!(out, "PBS={}", bend.pbs);
                let _ = writeln!(out, "PBW={}", bend.pbw);
                let _ = writeln!(out, "PBY={}", bend.pby);
                let _ = writeln!(out, "PBM={}", bend.pbm);
            }
            for line in &note.raw_lines {
                if is_pitch_line(line)
                    || (note.has_envelope_attribute && is_envelope_line(line))
                {
                    continue;
                }
                let _ = writeln!(out, "{}", clean_inline_text(line));
            }
        } else {
            for line in &note.raw_lines {
                if note.has_envelope_attribute && is_envelope_line(line) {
                    continue;
                }
                let _ = writeln!(out, "{}", clean_inline_text(line));
            }
        }
        if note.has_envelope_attribute {
            if note.use_raw_envelope {
                if let Some(line) = &note.envelope_raw_line {
                    let _ = writeln!(out, "{}", clean_inline_text(line));
                }
            } else {
                let _ = writeln!(
                    out,
                    "Envelope={}",
                    crate::model::format_utau_envelope(
                        &note.envelope,
                        note.envelope_raw_line.as_deref()
                    )
                );
            }
        }
        let _ = writeln!(out, "Volume={}", fmt_number(note.volume));
        let _ = writeln!(out, "Intensity={}", fmt_number(note.volume));
        let _ = writeln!(out, "Pan={}", fmt_number(note.pan));
        let _ = writeln!(out, "Velocity={}", fmt_number(note.velocity));
        let _ = writeln!(out, "Modulation={}", fmt_number(note.modulation));
        entry_index += 1;
        cursor_tick = note_end;
    }

    let _ = writeln!(out, "[#TRACKEND]");
    Ok(out)
}

/// Encodes the visible notes inside `reference` on `track` as a UTAU `.ust` (v1.2) document.
pub fn encode_group_ust(
    project: &Project,
    track: &Track,
    reference: &GroupRef,
) -> Result<String, String> {
    let Some(group) = project.group(&reference.group_id) else {
        return Err("Selected note group does not exist".into());
    };
    let origin = reference.blick_absolute_begin.max(0);
    encode_track_ust(
        project,
        track,
        &track.group_display_name(group),
        &track.name,
        origin,
        Some(reference),
        None,
    )
}

/// Encodes a project track as a UTAU `.ust` (v1.2) document. Uses the first
/// vocal track with visible notes when `track_index` is not given.
pub fn encode_project_ust(
    project: &Project,
    name: &str,
    encoding: UstEncoding,
) -> Result<String, String> {
    encode_project_ust_with_bank(project, name, encoding, None)
}

pub(crate) fn encode_project_ust_with_bank(
    project: &Project,
    name: &str,
    encoding: UstEncoding,
    bank: Option<&UtauBank>,
) -> Result<String, String> {
    let track = project
        .tracks
        .iter()
        .find(|track| track_has_notes(project, track))
        .ok_or_else(|| "No exportable notes in current group".to_owned())?;
    let _ = encoding;
    encode_track_ust(project, track, name, &track.name, 0, None, bank)
}

pub(crate) fn encode_project_track_ust_with_bank(
    project: &Project,
    track_index: usize,
    name: &str,
    encoding: UstEncoding,
    bank: Option<&UtauBank>,
) -> Result<String, String> {
    let track = project
        .tracks
        .get(track_index)
        .ok_or_else(|| "Selected track does not exist".to_owned())?;
    if !track_has_notes(project, track) {
        return Err("No exportable notes in current group".into());
    }
    let _ = encoding;
    encode_track_ust(project, track, name, &track.name, 0, None, bank)
}

fn write_encoded(path: &Path, text: &str, encoding: UstEncoding) -> Result<(), String> {
    let bytes = encoding.encode(text)?;
    super::atomic_write(path, &bytes)
}

/// Exports the active group of `track` in `project` to `path` as a `.ust` file.
pub fn export_group_ust(
    path: &Path,
    project: &Project,
    track: &Track,
    reference: &GroupRef,
) -> Result<(), String> {
    let text = encode_group_ust(project, track, reference)?;
    super::atomic_write(path, text.as_bytes())
}

/// Exports the first exportable vocal track of `project` to `path` as a `.ust` file.
pub fn export_project_ust(
    path: &Path,
    project: &Project,
    name: &str,
    encoding: UstEncoding,
) -> Result<(), String> {
    export_project_ust_with_bank(path, project, name, encoding, None)
}

pub(crate) fn export_project_ust_with_bank(
    path: &Path,
    project: &Project,
    name: &str,
    encoding: UstEncoding,
    bank: Option<&UtauBank>,
) -> Result<(), String> {
    let text = encode_project_ust_with_bank(project, name, encoding, bank)?;
    write_encoded(path, &text, encoding)
}

pub(crate) fn export_project_track_ust_with_bank(
    path: &Path,
    project: &Project,
    track_index: usize,
    name: &str,
    encoding: UstEncoding,
    bank: Option<&UtauBank>,
) -> Result<(), String> {
    let text = encode_project_track_ust_with_bank(project, track_index, name, encoding, bank)?;
    write_encoded(path, &text, encoding)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Note;

    #[test]
    fn encodes_rest_and_notes_for_group() {
        let mut project = Project::default();
        project.time.tempo[0].bpm = 128.0;
        let reference = {
            let track = &mut project.tracks[0];
            track.name = "Vocal".into();
            let mut first = Note::new(QUARTER, QUARTER, 64);
            first.lyrics = "ka".into();
            let mut second = Note::new(QUARTER * 3, QUARTER * 2, 67);
            second.lyrics = "ra".into();
            track.main_group.notes = vec![first, second];
            track.main_ref.clone()
        };

        let ust = encode_group_ust(&project, &project.tracks[0], &reference)
            .expect("ust export succeeds");
        assert!(ust.contains("UST Version1.2"));
        assert!(ust.contains("Tempo=128.00"));
        assert!(ust.contains("ProjectName=Vocal 1"));
        assert!(ust.contains("[#0000]\nLength=480\nLyric=R\nNoteNum=60"));
        assert!(ust.contains("[#0001]\nLength=480\nLyric=ka\nNoteNum=64"));
        assert!(ust.contains("[#0002]\nLength=480\nLyric=R\nNoteNum=60"));
        assert!(ust.contains("[#0003]\nLength=960\nLyric=ra\nNoteNum=67"));
        assert!(ust.ends_with("[#TRACKEND]\n"));
    }

    #[test]
    fn rejects_empty_group() {
        let project = Project::default();
        let track = &project.tracks[0];
        assert!(encode_group_ust(&project, track, &track.main_ref).is_err());
    }

    fn roundtrip_project() -> Project {
        let mut project = Project::default();
        project.time.tempo[0].bpm = 132.0;
        let track = &mut project.tracks[0];
        track.name = "Lead".into();
        let mut first = Note::new(0, QUARTER, 60);
        first.lyrics = "あ".into();
        first
            .attributes
            .insert("utauFlags".into(), serde_json::json!("g-5B20Y10H15h5"));
        let mut second = Note::new(QUARTER * 2, QUARTER * 2, 67);
        second.lyrics = "か".into();
        track.main_group.notes = vec![first, second];
        track
            .main_group
            .pitch_controls
            .push(PitchControl::Curve(crate::model::PitchCurve {
                pos: 0,
                pitch: 0.0,
                id: "1".into(),
                points: vec![(0, 60.0), (QUARTER / 2, 61.0), (QUARTER, 60.0)],
                extra: BTreeMap::new(),
            }));
        project
    }

    #[test]
    fn project_ust_contains_required_fields_and_roundtrips_utf8() {
        let project = roundtrip_project();
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-ust-roundtrip-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Song.ust");
        export_project_ust(&path, &project, "My Song", UstEncoding::Utf8).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(std::str::from_utf8(&bytes).is_ok());
        let text = String::from_utf8(bytes).unwrap();
        assert!(text.contains("ProjectName=My Song"));
        assert!(text.contains("Title=My Song"));
        assert!(text.contains("Lyric=あ"));
        assert!(text.contains("PreUtterance="));
        assert!(text.contains("VoiceOverlap="));
        assert!(text.contains("Flags=g-5B20Y10H15h5"));
        assert!(text.contains("PBS=0;0"));
        assert!(text.contains("PBW="));
        assert!(text.contains("PBY="));
        assert!(text.contains("PBM="));

        let imported = crate::project_import::convert(&path).expect("reimport UST");
        let p = imported.project;
        assert_eq!(p.time.tempo[0].bpm, 132.0);
        assert_eq!(p.tracks[0].main_group.notes.len(), 2);
        let notes = &p.tracks[0].main_group.notes;
        assert_eq!(notes[0].lyrics, "あ");
        assert_eq!(notes[0].pitch, 60);
        assert_eq!(notes[0].duration, QUARTER);
        assert_eq!(notes[1].lyrics, "か");
        assert_eq!(notes[1].pitch, 67);
        assert_eq!(notes[1].onset, QUARTER * 2);
        assert_eq!(
            notes[0].attributes.get("utauFlags").and_then(|v| v.as_str()),
            Some("g-5B20Y10H15h5")
        );
        let curve = p.tracks[0]
            .main_group
            .pitch_controls
            .iter()
            .find_map(|control| match control {
                PitchControl::Curve(curve) => Some(curve),
                _ => None,
            })
            .expect("pitch curve after roundtrip");
        assert!(curve.points.len() >= 2);
        assert_eq!(curve.points.first().map(|p| p.1), Some(60.0));
        assert_eq!(curve.points.last().map(|p| p.1), Some(60.0));
        assert!(curve.points.iter().any(|(_, pitch)| (*pitch - 61.0).abs() < 0.01));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shift_jis_export_roundtrips_japanese_lyrics() {
        let project = roundtrip_project();
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-ust-sjis-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Song.ust");
        export_project_ust(&path, &project, "曲", UstEncoding::ShiftJis).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(std::str::from_utf8(&bytes).is_err());
        let (decoded, _, errors) = encoding_rs::SHIFT_JIS.decode(&bytes);
        assert!(!errors);
        assert!(decoded.contains("Lyric=あ"));
        let imported = crate::project_import::convert(&path).expect("reimport Shift-JIS UST");
        assert_eq!(imported.project.tracks[0].main_group.notes.len(), 2);
        assert_eq!(imported.project.tracks[0].main_group.notes[0].lyrics, "あ");
        assert_eq!(imported.project.tracks[0].main_group.notes[1].lyrics, "か");
        assert_eq!(imported.project.time.tempo[0].bpm, 132.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_uses_oto_preutterance_overlap_and_prefix_suffix_when_bank_available() {
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-ust-bank-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("oto.ini"),
            "a.wav=弱あ尾,0,10,-20,25,15\n",
        )
        .unwrap();
        std::fs::write(dir.join("prefix.map"), "あ C4 弱*尾\n").unwrap();
        let bank = UtauBank::load(&dir).unwrap();
        let mut project = Project::default();
        project.time.tempo[0].bpm = 120.0;
        let mut note = Note::new(0, QUARTER, 60);
        note.lyrics = "あ".into();
        project.tracks[0].main_group.notes.push(note);
        let text = encode_project_ust_with_bank(
            &project,
            "Bank Song",
            UstEncoding::Utf8,
            Some(&bank),
        )
        .unwrap();
        assert!(text.contains("PreUtterance=25"));
        assert!(text.contains("VoiceOverlap=15"));
        assert!(text.contains("Prefix=弱"));
        assert!(text.contains("Suffix=尾"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ust_volume_pan_velocity_modulation_roundtrip_and_keep_extra_fields() {
        let ust = "[#VERSION]\r\nUST Version1.2\r\n[#SETTING]\r\nTempo=120.00\r\nTracks=1\r\nProjectName=Params\r\nMode2=True\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=60\r\nPreUtterance=25\r\nVoiceOverlap=15\r\nEnvelope=0,5,35,0,100,100,0,%,0\r\nVBR=65,160,35,20,20,0,0,0,0\r\nStartPoint=12\r\nLabel=keepme\r\nPBS=0;0\r\nPBW=120,120\r\nPBY=0,0\r\nPBM=,s\r\nVolume=70\r\nPan=-40\r\nVelocity=130\r\nModulation=55\r\n??? unreadable line ???\r\n[#0001]\r\nLength=480\r\nLyric=ka\r\nNoteNum=62\r\nVolume=0\r\nPan=25\r\nVelocity=0\r\nModulation=0\r\n[#TRACKEND]\r\n";
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-ust-params-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Params.ust");
        std::fs::write(&path, ust).unwrap();
        let imported = crate::project_import::convert(&path).expect("import params UST");
        let project = imported.project;
        let notes = &project.tracks[0].main_group.notes;
        assert_eq!(notes.len(), 2);
        assert_eq!(crate::model::utau_volume(&notes[0].attributes), 70.0);
        assert_eq!(crate::model::utau_pan(&notes[0].attributes), -40.0);
        assert_eq!(crate::model::utau_velocity(&notes[0].attributes), 130.0);
        assert_eq!(crate::model::utau_modulation(&notes[0].attributes), 55.0);
        assert_eq!(crate::model::utau_volume(&notes[1].attributes), 0.0);
        assert_eq!(crate::model::utau_velocity(&notes[1].attributes), 0.0);
        assert_eq!(crate::model::utau_modulation(&notes[1].attributes), 0.0);

        let exported = encode_project_ust(&project, "Params", UstEncoding::Utf8).unwrap();
        assert!(exported.contains("Volume=70"));
        assert!(exported.contains("Pan=-40"));
        assert!(exported.contains("Velocity=130"));
        assert!(exported.contains("Modulation=55"));
        assert!(exported.contains("Volume=0"));
        assert!(exported.contains("Pan=25"));
        assert!(exported.contains("Velocity=0"));
        assert!(exported.contains("Modulation=0"));
        for preserved in [
            "PreUtterance=25",
            "VoiceOverlap=15",
            "Envelope=0,5,35,0,100,100,0,%,0",
            "VBR=65,160,35,20,20,0,0,0,0",
            "StartPoint=12",
            "Label=keepme",
            "PBS=0;0",
            "PBW=120,120",
            "PBY=0,0",
            "PBM=,s",
            "??? unreadable line ???",
        ] {
            assert!(exported.contains(preserved), "missing preserved line: {preserved}\n{exported}");
        }
        let path2 = dir.join("Roundtrip.ust");
        std::fs::write(&path2, &exported).unwrap();
        let again = crate::project_import::convert(&path2).expect("reimport exported UST");
        let notes = &again.project.tracks[0].main_group.notes;
        assert_eq!(crate::model::utau_volume(&notes[0].attributes), 70.0);
        assert_eq!(crate::model::utau_pan(&notes[0].attributes), -40.0);
        assert_eq!(crate::model::utau_velocity(&notes[0].attributes), 130.0);
        assert_eq!(crate::model::utau_modulation(&notes[0].attributes), 55.0);
        assert_eq!(crate::model::utau_volume(&notes[1].attributes), 0.0);
        assert_eq!(crate::model::utau_pan(&notes[1].attributes), 25.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_ust_note_parameters_use_defaults() {
        let ust = "[#VERSION]\r\nUST Version1.2\r\n[#SETTING]\r\nTempo=120.00\r\nTracks=1\r\nProjectName=Defaults\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=60\r\n[#TRACKEND]\r\n";
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-ust-defaults-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Defaults.ust");
        std::fs::write(&path, ust).unwrap();
        let project = crate::project_import::convert(&path).unwrap().project;
        let note = &project.tracks[0].main_group.notes[0];
        assert_eq!(crate::model::utau_volume(&note.attributes), 100.0);
        assert_eq!(crate::model::utau_pan(&note.attributes), 0.0);
        assert_eq!(crate::model::utau_velocity(&note.attributes), 100.0);
        assert_eq!(crate::model::utau_modulation(&note.attributes), 100.0);
        let exported = encode_project_ust(&project, "Defaults", UstEncoding::Utf8).unwrap();
        assert!(exported.contains("Volume=100"));
        assert!(exported.contains("Pan=0"));
        assert!(exported.contains("Velocity=100"));
        assert!(exported.contains("Modulation=100"));
        assert_eq!(
            crate::model::utau_envelope(&note.attributes),
            crate::model::UtauEnvelope::default()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ust_envelope_roundtrip_preserves_raw_and_formats_edits_in_original_style() {
        let ust = "[#VERSION]\r\nUST Version1.2\r\n[#SETTING]\r\nTempo=120.00\r\nTracks=1\r\nProjectName=Envelopes\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=60\r\nEnvelope=0,5,35,0,100,100,0,%,0,15,60\r\n[#0001]\r\nLength=480\r\nLyric=i\r\nNoteNum=62\r\nEnvelope=0 8 30 0 100 90 70 5 20 55\r\n[#0002]\r\nLength=480\r\nLyric=u\r\nNoteNum=64\r\nEnvelope=oops\r\n[#0003]\r\nLength=480\r\nLyric=e\r\nNoteNum=65\r\n[#TRACKEND]\r\n";
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-ust-envelope-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Envelopes.ust");
        std::fs::write(&path, ust).unwrap();
        let mut project = crate::project_import::convert(&path).expect("import envelope UST").project;
        let notes = &project.tracks[0].main_group.notes;
        assert_eq!(notes.len(), 4);
        let first = crate::model::utau_envelope(&notes[0].attributes);
        assert_eq!(
            first,
            crate::model::UtauEnvelope {
                p1: 0.0, p2: 5.0, p3: 35.0, p4: 0.0, p5: 15.0,
                v1: 0.0, v2: 100.0, v3: 100.0, v4: 0.0, v5: 60.0,
            }
        );
        let second = crate::model::utau_envelope(&notes[1].attributes);
        assert_eq!(
            second,
            crate::model::UtauEnvelope {
                p1: 0.0, p2: 8.0, p3: 30.0, p4: 5.0, p5: 20.0,
                v1: 0.0, v2: 100.0, v3: 90.0, v4: 70.0, v5: 55.0,
            }
        );
        assert_eq!(
            crate::model::utau_envelope(&notes[2].attributes),
            crate::model::UtauEnvelope::default()
        );
        assert_eq!(
            crate::model::utau_envelope(&notes[3].attributes),
            crate::model::UtauEnvelope::default()
        );

        let untouched = encode_project_ust(&project, "Envelopes", UstEncoding::Utf8).unwrap();
        assert!(untouched.contains("Envelope=0,5,35,0,100,100,0,%,0,15,60"));
        assert!(untouched.contains("Envelope=0 8 30 0 100 90 70 5 20 55"));
        assert!(untouched.contains("Envelope=oops"));

        fn edit_note(note: &mut Note, edit: impl FnOnce(&mut crate::model::UtauEnvelope)) {
            let mut envelope = crate::model::utau_envelope(&note.attributes);
            edit(&mut envelope);
            note.attributes.insert(
                crate::model::UTAU_ENVELOPE_KEY.into(),
                serde_json::to_value(envelope).unwrap(),
            );
        }
        let notes = &mut project.tracks[0].main_group.notes;
        edit_note(&mut notes[0], |envelope| {
            envelope.p3 = 22.0;
            envelope.v3 = 90.0;
            envelope.p5 = 25.0;
            envelope.v5 = 40.0;
        });
        edit_note(&mut notes[1], |envelope| {
            envelope.v4 = 50.0;
        });
        let changed = encode_project_ust(&project, "Envelopes", UstEncoding::Utf8).unwrap();
        assert!(changed.contains("Envelope=0,5,22,0,100,90,0,%,0,25,40"));
        assert!(changed.contains("Envelope=0 8 30 0 100 90 50 5 20 55"));
        assert!(changed.contains("Envelope=oops"));

        let path2 = dir.join("Changed.ust");
        std::fs::write(&path2, &changed).unwrap();
        let again = crate::project_import::convert(&path2).unwrap().project;
        let notes = &again.tracks[0].main_group.notes;
        assert_eq!(crate::model::utau_envelope(&notes[0].attributes).v5, 40.0);
        assert_eq!(crate::model::utau_envelope(&notes[0].attributes).p3, 22.0);
        assert_eq!(crate::model::utau_envelope(&notes[1].attributes).v4, 50.0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ust_flags_roundtrip_keeps_order_unknown_letters_and_project_fallback() {
        let ust = "[#VERSION]\r\nUST Version1.2\r\n[#SETTING]\r\nTempo=120.00\r\nTracks=1\r\nProjectName=FlagSong\r\nFlags=g10Xq\r\nMode2=True\r\n[#0000]\r\nLength=480\r\nLyric=a\r\nNoteNum=60\r\n[#0001]\r\nLength=480\r\nLyric=i\r\nNoteNum=62\r\nFlags=gB10Y0H40hX99F4L-2\r\n[#TRACKEND]\r\n";
        let dir = std::env::temp_dir().join(format!(
            "vokaledit-ust-flags-roundtrip-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("FlagSong.ust");
        std::fs::write(&path, ust).unwrap();
        let project = crate::project_import::convert(&path)
            .expect("import flags UST")
            .project;
        assert_eq!(
            project
                .extra
                .get("utauFlags")
                .and_then(serde_json::Value::as_str),
            Some("g10Xq")
        );
        let notes = &project.tracks[0].main_group.notes;
        assert_eq!(notes.len(), 2);
        assert!(notes[0].attributes.get("utauFlags").is_none());
        assert_eq!(
            notes[1]
                .attributes
                .get("utauFlags")
                .and_then(serde_json::Value::as_str),
            Some("gB10Y0H40hX99F4L-2")
        );

        let exported = encode_project_ust(&project, "FlagSong", UstEncoding::Utf8).unwrap();
        assert!(exported.contains("Flags=g10Xq\n"), "project setting must be exported");
        assert!(
            exported.contains("Flags=gB10Y0H40hX99F4L-2"),
            "note flags must be written verbatim\n{exported}"
        );
        // The note without its own Flags uses the project setting.
        let first_note = exported.split("[#0000]").nth(1).unwrap();
        assert!(first_note.contains("Flags=g10Xq"), "project fallback missing\n{first_note}");

        let path2 = dir.join("Roundtrip.ust");
        std::fs::write(&path2, &exported).unwrap();
        let again = crate::project_import::convert(&path2)
            .expect("reimport exported flags")
            .project;
        assert_eq!(
            again
                .extra
                .get("utauFlags")
                .and_then(serde_json::Value::as_str),
            Some("g10Xq")
        );
        let notes = &again.tracks[0].main_group.notes;
        assert_eq!(
            notes[1]
                .attributes
                .get("utauFlags")
                .and_then(serde_json::Value::as_str),
            Some("gB10Y0H40hX99F4L-2")
        );
        assert_eq!(crate::model::utau_flags(&notes[1].attributes).len(), 8);
        assert!(
            crate::model::utau_flags(&notes[1].attributes)
                .iter()
                .any(|flag| flag.letter == 'X' && !flag.known)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
