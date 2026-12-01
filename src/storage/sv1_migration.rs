use crate::model::{
    Automation, Extra, Group, Note, PitchControl, PitchCurve, PitchPoint, Project, QUARTER,
    TakeSet, TimeAxis,
};
use serde_json::Value;
use std::collections::BTreeMap;

/// Maximum `.svp` project format version created by Synthesizer V Studio 1 (`< 180`).
pub const SV1_VERSION_MAX: i32 = 179;

pub const SV1_MIGRATION_GUIDE_URL: &str =
    "https://svdocs.dreamtonics.com/synthv/upgrade/migration-guide";

/// Options shown in the Synthesizer V Studio 1 "Project Conversion" dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sv1MigrationOptions {
    pub convert_manual_mode: bool,
    pub convert_manual_pitch: bool,
    pub convert_pitch_deviation: bool,
    pub reset_ai_retakes: bool,
    pub remap_tension: bool,
    pub reset_phoneme_strength: bool,
}

impl Default for Sv1MigrationOptions {
    fn default() -> Self {
        Self {
            convert_manual_mode: true,
            convert_manual_pitch: true,
            convert_pitch_deviation: true,
            reset_ai_retakes: true,
            remap_tension: true,
            reset_phoneme_strength: true,
        }
    }
}

/// Applies the selected Synthesizer V Studio 1 -> R3 migration transforms across `project`.
/// Does nothing when all flags are `false` ("Import Without Changes"), preserving all R2 properties.
pub fn apply_sv1_migration(
    project: &mut Project,
    source_version: i32,
    options: Sv1MigrationOptions,
) {
    if options
        == (Sv1MigrationOptions {
            convert_manual_mode: false,
            convert_manual_pitch: false,
            convert_pitch_deviation: false,
            reset_ai_retakes: false,
            remap_tension: false,
            reset_phoneme_strength: false,
        })
    {
        return;
    }

    let default_manual = source_version < 120
        || project
            .extra
            .get("instantModeEnabled")
            .and_then(Value::as_bool)
            == Some(false);
    let time = project.time.clone();

    if options.reset_ai_retakes {
        for track in &mut project.tracks {
            for reference in std::iter::once(&mut track.main_ref).chain(&mut track.groups) {
                reference.extra.remove("pitchTakes");
                reference.extra.remove("timbreTakes");
            }
        }
    }

    for group in project
        .library
        .iter_mut()
        .chain(project.tracks.iter_mut().map(|track| &mut track.main_group))
    {
        migrate_group(group, &time, default_manual, options);
    }
}

fn is_manual_note(note: &Note, default_manual: bool) -> bool {
    if note.lyrics == "br" {
        return false;
    }
    match note.extra.get("instantMode").and_then(Value::as_bool) {
        Some(instant) => !instant,
        None => default_manual,
    }
}

fn migrate_group(
    group: &mut Group,
    time: &TimeAxis,
    default_manual: bool,
    options: Sv1MigrationOptions,
) {
    let manual_intervals = if options.convert_manual_pitch {
        collect_manual_intervals(&group.notes, default_manual)
    } else {
        Vec::new()
    };
    let deviation_spans = if options.convert_pitch_deviation {
        group
            .parameters
            .get("pitchDelta")
            .map(|curve| {
                find_nonzero_pitch_delta_spans(curve, &group.notes, &manual_intervals)
            })
            .unwrap_or_default()
    } else {
        Vec::new()
    };

    if !manual_intervals.is_empty() || !deviation_spans.is_empty() {
        let evaluator = Sv1PitchEvaluator::new(group, time, default_manual);
        if !manual_intervals.is_empty() {
            convert_manual_intervals(group, &evaluator, &manual_intervals);
        }
        if !deviation_spans.is_empty() {
            convert_deviation_spans(group, &evaluator, &deviation_spans);
        }
    }

    if options.convert_manual_mode {
        for note in &mut group.notes {
            if is_manual_note(note, default_manual) {
                note.attributes
                    .insert("expValueX".into(), Value::from(-1.0_f64));
                note.attributes
                    .insert("expValueY".into(), Value::from(-1.0_f64));
            }
        }
    }

    if options.remap_tension
        && let Some(curve) = group.parameters.get_mut("tension")
    {
        for (_, value) in &mut curve.points {
            *value = if *value > 0.0 {
                *value * 0.5
            } else {
                *value * 0.8
            };
        }
    }

    if options.reset_ai_retakes {
        group.extra.remove("pitchTakes");
        group.extra.remove("timbreTakes");
        let default_takes = TakeSet::default().to_value();
        for note in &mut group.notes {
            note.extra.insert("takes".into(), default_takes.clone());
            note.extra.remove("pitchTakes");
            note.extra.remove("timbreTakes");
        }
    }

    if options.reset_phoneme_strength {
        for note in &mut group.notes {
            note.attributes.remove("strength");
            if let Some(Value::Array(rows)) = note.attributes.get_mut("phonemes") {
                for row in rows {
                    if let Some(object) = row.as_object_mut() {
                        object.remove("strength");
                    }
                }
            }
        }
    }
}

fn collect_manual_intervals(notes: &[Note], default_manual: bool) -> Vec<(i64, i64)> {
    let pad = QUARTER / 4;
    let mut intervals: Vec<(i64, i64)> = notes
        .iter()
        .filter(|note| !note.muted() && is_manual_note(note, default_manual))
        .filter_map(|note| {
            let end = note.onset.checked_add(note.duration)?;
            Some((note.onset.saturating_sub(pad), end.saturating_add(pad)))
        })
        .collect();
    merge_intervals(&mut intervals);
    intervals
}

fn merge_intervals(intervals: &mut Vec<(i64, i64)>) {
    if intervals.len() < 2 {
        return;
    }
    intervals.sort_unstable();
    let mut merged: Vec<(i64, i64)> = Vec::with_capacity(intervals.len());
    for (start, end) in intervals.drain(..) {
        if let Some(last) = merged.last_mut()
            && start <= last.1
        {
            last.1 = last.1.max(end);
        } else {
            merged.push((start, end));
        }
    }
    *intervals = merged;
}

/// Finds non-zero `pitchDelta` spans (`|cents| > 1.0`) split at note boundaries.
fn find_nonzero_pitch_delta_spans(
    curve: &Automation,
    notes: &[Note],
    excluded_intervals: &[(i64, i64)],
) -> Vec<(i64, i64)> {
    const THRESHOLD: f64 = 1.0;
    let points = &curve.points;
    if points.is_empty() {
        return Vec::new();
    }
    let mut raw_spans = Vec::new();
    let mut active_start: Option<i64> = None;
    for (idx, &(time, value)) in points.iter().enumerate() {
        let nonzero = value.abs() > THRESHOLD;
        if nonzero {
            if active_start.is_none() {
                let start = if idx == 0 { time } else { points[idx - 1].0 };
                active_start = Some(start);
            }
            let next_quiet = idx + 1 >= points.len() || points[idx + 1].1.abs() <= THRESHOLD;
            if next_quiet {
                let end = if idx + 1 < points.len() {
                    points[idx + 1].0
                } else {
                    time
                };
                if let Some(start) = active_start.take()
                    && start < end
                {
                    raw_spans.push((start, end));
                }
            }
        }
    }
    merge_intervals(&mut raw_spans);

    // Exclude already-converted manual pitch intervals and split across note boundaries.
    let mut segments = Vec::new();
    for (span_start, span_end) in raw_spans {
        let mut cursor = span_start;
        for &(ex_start, ex_end) in excluded_intervals {
            if ex_end <= cursor {
                continue;
            }
            if ex_start >= span_end {
                break;
            }
            if cursor < ex_start {
                split_span_by_notes(cursor, ex_start.min(span_end), notes, &mut segments);
            }
            cursor = cursor.max(ex_end);
        }
        if cursor < span_end {
            split_span_by_notes(cursor, span_end, notes, &mut segments);
        }
    }
    segments
}

fn split_span_by_notes(start: i64, end: i64, notes: &[Note], out: &mut Vec<(i64, i64)>) {
    let mut cuts = vec![start, end];
    for note in notes {
        if note.lyrics == "br" {
            continue;
        }
        if note.onset > start && note.onset < end {
            cuts.push(note.onset);
        }
        if let Some(note_end) = note.onset.checked_add(note.duration)
            && note_end > start
            && note_end < end
        {
            cuts.push(note_end);
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    for pair in cuts.windows(2) {
        if pair[0] < pair[1] {
            out.push((pair[0], pair[1]));
        }
    }
}

fn convert_manual_intervals(
    group: &mut Group,
    evaluator: &Sv1PitchEvaluator,
    intervals: &[(i64, i64)],
) {
    const SAMPLE_STEP: i64 = QUARTER / 64;
    const CLEAR_PAD: i64 = QUARTER / 32;
    const VERTICAL_TOLERANCE: f64 = 0.2;
    const HORIZONTAL_TOLERANCE: i64 = QUARTER / 32;
    const COMPARISON_STEP: i64 = QUARTER / 512;

    if !evaluator.has_notes() {
        return;
    }

    let delta_curve = group.parameters.get("pitchDelta").cloned();
    for &(span_start, span_end) in intervals {
        let mut samples = Vec::new();
        let mut t = span_start;
        while t <= span_end {
            if let Some(base) = evaluator.baseline_pitch(t) {
                let delta = delta_curve
                    .as_ref()
                    .map_or(0.0, |curve| f64::from(curve.sample(t, 0.0)))
                    / 100.0;
                samples.push((t, base + delta));
            }
            if t == span_end {
                break;
            }
            t = t.saturating_add(SAMPLE_STEP).min(span_end);
        }
        for point in simplify_control_points(
            &samples,
            VERTICAL_TOLERANCE,
            HORIZONTAL_TOLERANCE,
            COMPARISON_STEP,
        ) {
            group.pitch_controls.push(PitchControl::Point(point));
        }
    }

    if let Some(curve) = group.parameters.get_mut("pitchDelta") {
        let clear_ranges: Vec<(i64, i64)> = intervals
            .iter()
            .filter_map(|&(s, e)| {
                let l = s.saturating_add(CLEAR_PAD);
                let r = e.saturating_sub(CLEAR_PAD);
                (l < r).then_some((l, r))
            })
            .collect();
        clear_pitch_delta_ranges(curve, &clear_ranges);
    }
}

fn convert_deviation_spans(
    group: &mut Group,
    evaluator: &Sv1PitchEvaluator,
    spans: &[(i64, i64)],
) {
    const SAMPLE_STEP: i64 = QUARTER / 64;
    const CLEAR_PAD: i64 = QUARTER / 256;
    if !evaluator.has_notes() {
        return;
    }
    let Some(delta_curve) = group.parameters.get("pitchDelta").cloned() else {
        return;
    };

    let mut converted_ranges = Vec::new();
    for &(seg_start, seg_end) in spans {
        let mut times = vec![seg_start, seg_end];
        let mut t = seg_start;
        while t < seg_end {
            times.push(t);
            t = t.saturating_add(SAMPLE_STEP);
        }
        for &(pt, _) in &delta_curve.points {
            if pt > seg_start && pt < seg_end {
                times.push(pt);
            }
        }
        times.sort_unstable();
        times.dedup();

        let mut samples = Vec::with_capacity(times.len());
        for time in times {
            let Some(base) = evaluator.baseline_pitch(time) else {
                continue;
            };
            let val = base + f64::from(delta_curve.sample(time, 0.0)) / 100.0;
            if val.is_finite() {
                samples.push((time, val));
            }
        }
        if samples.len() < 2 {
            continue;
        }
        let mean = samples.iter().map(|&(_, v)| v).sum::<f64>() / samples.len() as f64;
        let first_time = samples[0].0;
        let points: Option<Vec<(i64, f64)>> = samples
            .iter()
            .map(|&(time, val)| Some((time.checked_sub(first_time)?, val - mean)))
            .collect();
        if let Some(points) = points {
            let curve = PitchCurve {
                pos: first_time,
                pitch: mean,
                id: fresh_pitch_id(),
                points,
                extra: Extra::new(),
            };
            if curve.valid() {
                group.pitch_controls.push(PitchControl::Curve(curve));
                let clear_left = seg_start.saturating_add(CLEAR_PAD);
                let clear_right = seg_end.saturating_sub(CLEAR_PAD);
                if clear_left < clear_right {
                    converted_ranges.push((clear_left, clear_right));
                }
            }
        }
    }

    if let Some(curve) = group.parameters.get_mut("pitchDelta") {
        clear_pitch_delta_ranges(curve, &converted_ranges);
    }
}

fn clear_pitch_delta_ranges(curve: &mut Automation, ranges: &[(i64, i64)]) {
    if ranges.is_empty() || curve.points.is_empty() {
        return;
    }
    let mut points: BTreeMap<i64, f64> = BTreeMap::new();
    for &(t, v) in &curve.points {
        let inside = ranges.iter().any(|&(l, r)| t >= l && t <= r);
        if !inside {
            points.insert(t, v);
        }
    }
    for &(left, right) in ranges {
        let had_inside = curve.points.iter().any(|&(t, _)| t >= left && t <= right);
        if !had_inside {
            continue;
        }
        if points.iter().any(|(&t, &v)| t < left && v.abs() > 1e-6) {
            points.entry(left).or_insert(0.0);
        }
        if points.iter().any(|(&t, &v)| t > right && v.abs() > 1e-6) {
            points.entry(right).or_insert(0.0);
        }
    }
    curve.points = points.into_iter().collect();
}

fn simplify_control_points(
    samples: &[(i64, f64)],
    vertical_tol: f64,
    horizontal_tol: i64,
    comparison_step: i64,
) -> Vec<PitchPoint> {
    if samples.is_empty() {
        return Vec::new();
    }
    let mut keep = vec![false; samples.len()];
    keep[0] = true;
    keep[samples.len() - 1] = true;
    let mut pending = vec![(0_usize, samples.len() - 1, 0_usize)];
    while let Some((first, last, depth)) = pending.pop() {
        if first + 1 >= last {
            continue;
        }
        let mut worst = None;
        let mut best_error = vertical_tol;
        for index in first + 1..last {
            let error = point_residual(
                samples[first],
                samples[last],
                samples[index],
                horizontal_tol,
                comparison_step,
            );
            if error > best_error {
                best_error = error;
                worst = Some(index);
            }
        }
        if let Some(index) = worst {
            if depth >= 24 {
                keep[first + 1..last].fill(true);
            } else {
                keep[index] = true;
                pending.push((index, last, depth + 1));
                pending.push((first, index, depth + 1));
            }
        }
    }
    samples
        .iter()
        .zip(keep)
        .filter(|&(_, kept)| kept)
        .map(|(&(pos, pitch), _)| PitchPoint::new(pos, pitch))
        .collect()
}

fn point_residual(
    left: (i64, f64),
    right: (i64, f64),
    point: (i64, f64),
    horizontal_tol: i64,
    comparison_step: i64,
) -> f64 {
    let span = (i128::from(right.0) - i128::from(left.0)) as f64;
    let point_time = (i128::from(point.0) - i128::from(left.0)) as f64;
    let slope = (right.1 - left.1) / span;
    let at_point = left.1 + slope * point_time;
    if slope.abs() < f64::EPSILON {
        return (at_point - point.1).abs();
    }
    let step_pitch = slope * comparison_step as f64;
    let limit = (horizontal_tol / comparison_step) as f64;
    let offset = ((point.1 - at_point) / step_pitch)
        .round()
        .clamp(-limit, limit);
    let clamped_time = (point_time + offset * comparison_step as f64).clamp(0.0, span);
    (left.1 + slope * clamped_time - point.1).abs()
}

fn fresh_pitch_id() -> String {
    (uuid::Uuid::new_v4().as_u128() as u64).to_string()
}

#[derive(Clone, Copy)]
struct PitchEvalNote {
    start: i64,
    end: i64,
    pitch: f64,
    offset: f64,
    left: f64,
    right: f64,
    left_depth: f64,
    right_depth: f64,
    vbr_start: i64,
    vbr_left: i64,
    vbr_right: i64,
    vbr_depth: f64,
    vbr_hz: f64,
    vbr_phase: f64,
    manual: bool,
    ticks_per_second: f64,
}

struct Sv1PitchEvaluator {
    notes: Vec<PitchEvalNote>,
    vibrato_env: Option<Automation>,
}

impl Sv1PitchEvaluator {
    fn new(group: &Group, time: &TimeAxis, default_manual: bool) -> Self {
        let mut sorted: Vec<&Note> = group
            .notes
            .iter()
            .filter(|note| !note.muted() && note.lyrics != "br")
            .collect();
        sorted.sort_by_key(|note| (note.onset, note.id));
        let mut notes = Vec::with_capacity(sorted.len());
        for note in sorted {
            let Some(end) = note.onset.checked_add(note.duration) else {
                continue;
            };
            let bpm = time
                .tempo
                .iter()
                .rev()
                .find(|row| row.position <= note.onset)
                .or_else(|| time.tempo.first())
                .map_or(120.0, |row| row.bpm);
            let ticks_per_second = (bpm * QUARTER as f64 / 60.0).max(1.0);
            let generated = note
                .extra
                .get("systemAttributes")
                .and_then(Value::as_object);
            let read = |key: &str| -> Option<f64> {
                note.attributes
                    .get(key)
                    .or_else(|| generated.and_then(|g| g.get(key)))
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
            };
            let window = |key: &str| -> f64 {
                let width = read(key).map_or(QUARTER as f64 / 5.0, |s| s * ticks_per_second);
                (width * 0.3).max(QUARTER as f64 / 256.0)
            };
            let detune = note
                .extra
                .get("detune")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .unwrap_or(0.0);
            let vbr_depth = read("dF0Vbr").unwrap_or(0.0) * read("dF0VbrMod").unwrap_or(1.0);
            notes.push(PitchEvalNote {
                start: note.onset,
                end,
                pitch: f64::from(note.pitch) + detune / 100.0,
                offset: read("tF0Offset").unwrap_or(0.0) * ticks_per_second,
                left: window("tF0Left"),
                right: window("tF0Right"),
                left_depth: read("dF0Left").unwrap_or(0.5),
                right_depth: read("dF0Right").unwrap_or(0.5),
                vbr_start: (read("tF0VbrStart").unwrap_or(0.25) * ticks_per_second) as i64,
                vbr_left: (read("tF0VbrLeft").unwrap_or(0.2) * ticks_per_second) as i64,
                vbr_right: (read("tF0VbrRight").unwrap_or(0.2) * ticks_per_second) as i64,
                vbr_depth,
                vbr_hz: read("fF0Vbr").unwrap_or(5.5),
                vbr_phase: read("pF0Vbr").unwrap_or(0.0),
                manual: is_manual_note(note, default_manual),
                ticks_per_second,
            });
        }
        Self {
            notes,
            vibrato_env: group.parameters.get("vibratoEnv").cloned(),
        }
    }

    fn has_notes(&self) -> bool {
        !self.notes.is_empty()
    }

    fn baseline_pitch(&self, tick: i64) -> Option<f64> {
        if self.notes.is_empty() {
            return None;
        }
        let after = self.notes.partition_point(|note| note.start <= tick);
        let index = after.saturating_sub(1);
        let note = &self.notes[index];
        let previous = index.checked_sub(1).map(|i| &self.notes[i]);
        let next = self.notes.get(index + 1);
        let base = if tick >= note.end {
            match next {
                Some(next) if tick < next.start => transition(note, next, tick),
                _ => note.pitch,
            }
        } else if tick < note.start {
            note.pitch
        } else {
            let left_pitch = previous
                .filter(|p| p.end == note.start)
                .map_or(note.pitch, |p| transition(p, note, tick));
            let right_pitch = next
                .filter(|n| n.start == note.end)
                .map_or(note.pitch, |n| transition(note, n, tick));
            if previous.is_none() && next.is_some_and(|n| n.start == note.end) {
                right_pitch
            } else {
                blend(
                    left_pitch,
                    right_pitch,
                    ease(distance(tick, note.start) / distance(note.end, note.start)),
                )
            }
        };
        let vibrato = if note.manual && note.vbr_depth != 0.0 && tick >= note.start && tick <= note.end
        {
            self.eval_note_vibrato(note, tick)
        } else {
            0.0
        };
        Some(base + vibrato)
    }

    fn eval_note_vibrato(&self, note: &PitchEvalNote, tick: i64) -> f64 {
        let from_start = tick - note.start - note.vbr_start;
        if from_start <= 0 {
            return 0.0;
        }
        let rise = if note.vbr_left > 0 {
            (from_start as f64 / note.vbr_left as f64).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let to_end = note.end - tick;
        let fall = if note.vbr_right > 0 {
            (to_end as f64 / note.vbr_right as f64).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let env_param = self
            .vibrato_env
            .as_ref()
            .map_or(1.0, |curve| f64::from(curve.sample(tick, 1.0)));
        let seconds = from_start as f64 / note.ticks_per_second;
        let phase = 2.0 * std::f64::consts::PI * note.vbr_hz * seconds + note.vbr_phase;
        0.5 * note.vbr_depth * env_param * rise.min(fall) * phase.sin()
    }
}

fn distance(a: i64, b: i64) -> f64 {
    (i128::from(a) - i128::from(b)) as f64
}

fn blend(a: f64, b: f64, weight: f64) -> f64 {
    a + (b - a) * weight
}

fn ease(value: f64) -> f64 {
    (1.0 - (std::f64::consts::PI * value.clamp(0.0, 1.0)).cos()) * 0.5
}

fn transition(left: &PitchEvalNote, right: &PitchEvalNote, tick: i64) -> f64 {
    let gap = distance(right.start, left.end);
    if gap > 0.0 {
        let phase = (distance(tick, left.end) / gap - 0.5) * 20.0;
        return blend(left.pitch, right.pitch, 1.0 / (1.0 + (-phase).exp()));
    }
    let t = distance(tick, left.end) - right.offset;
    let phase = t * 3.0 / (left.right + right.left);
    let base = blend(left.pitch, right.pitch, 1.0 / (1.0 + (-phase).exp()));
    let u = t / left.right + 1.5;
    let v = t / right.left - 1.5;
    let left_depth = if right.pitch > left.pitch {
        -left.right_depth
    } else {
        left.right_depth
    };
    let right_depth = if right.pitch > left.pitch {
        right.left_depth
    } else {
        -right.left_depth
    };
    base + (-0.5 * u * u).exp() * left_depth + (-0.5 * v * v).exp() * right_depth
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sv1_project_sample() -> Project {
        let mut project = Project::default();
        let group = &mut project.tracks[0].main_group;
        let mut manual = Note::new(0, QUARTER, 60);
        manual.extra.insert("instantMode".into(), json!(false));
        manual.extra.insert(
            "takes".into(),
            json!({"activeTakeId": 1, "takes": [
                {"id": 0, "seedDuration": 0, "seedPitch": 0, "seedTimbre": 0, "liked": false},
                {"id": 1, "seedDuration": 11, "seedPitch": 22, "seedTimbre": 33, "liked": true}
            ]}),
        );
        manual.extra.insert("pitchTakes".into(), json!({"activeTakeId": 1}));
        manual
            .attributes
            .insert("strength".into(), json!([0.5, 0.2]));
        manual
            .attributes
            .insert("phonemes".into(), json!([{"strength": 0.4, "activity": 0.5}]));
        manual.attributes.insert("dF0Vbr".into(), json!(0.8));

        let mut sing = Note::new(QUARTER * 2, QUARTER * 2, 64);
        sing.extra.insert("instantMode".into(), json!(true));
        group.notes = vec![manual, sing];

        group.parameters.get_mut("tension").unwrap().points = vec![(0, 1.0), (QUARTER, -1.0)];
        group.parameters.get_mut("pitchDelta").unwrap().points = vec![
            (QUARTER * 2, 0.0),
            (QUARTER * 2 + QUARTER / 2, 150.0),
            (QUARTER * 3, 0.0),
        ];
        project
    }

    #[test]
    fn import_without_changes_keeps_all_r2_properties() {
        let mut project = sv1_project_sample();
        let snapshot = project.clone();
        apply_sv1_migration(
            &mut project,
            153,
            Sv1MigrationOptions {
                convert_manual_mode: false,
                convert_manual_pitch: false,
                convert_pitch_deviation: false,
                reset_ai_retakes: false,
                remap_tension: false,
                reset_phoneme_strength: false,
            },
        );
        assert_eq!(project, snapshot);
    }

    #[test]
    fn applies_all_six_sv1_migration_transforms() {
        let mut project = sv1_project_sample();
        apply_sv1_migration(&mut project, 153, Sv1MigrationOptions::default());
        let group = &project.tracks[0].main_group;

        // 1. Manual note converted to Rigid/Stable (-1.0, -1.0); sing note untouched.
        assert_eq!(group.notes[0].attributes.get("expValueX"), Some(&json!(-1.0)));
        assert_eq!(group.notes[0].attributes.get("expValueY"), Some(&json!(-1.0)));
        assert!(!group.notes[1].attributes.contains_key("expValueX"));

        // 2 & 3. Control points & curve created; pitchDelta cleared over converted span.
        assert!(group.pitch_controls.iter().any(|c| matches!(c, PitchControl::Point(_))));
        assert!(group.pitch_controls.iter().any(|c| matches!(c, PitchControl::Curve(_))));
        assert!(
            !group.parameters["pitchDelta"]
                .points
                .iter()
                .any(|&(_, v)| v.abs() > 1.0)
        );

        // 4. AI retakes reset.
        assert_eq!(
            TakeSet::from_extra(&group.notes[0].extra).unwrap(),
            TakeSet::default()
        );
        assert!(!group.notes[0].extra.contains_key("pitchTakes"));

        // 5. Tension remapped: positive * 0.5, negative * 0.8.
        assert_eq!(
            group.parameters["tension"].points,
            vec![(0, 0.5), (QUARTER, -0.8)]
        );

        // 6. Phoneme strength reset while preserving non-strength phoneme fields like `activity`.
        assert!(!group.notes[0].attributes.contains_key("strength"));
        assert_eq!(
            group.notes[0].attributes.get("phonemes"),
            Some(&json!([{"activity": 0.5}]))
        );
    }
}
