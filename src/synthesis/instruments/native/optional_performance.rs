use super::super::Entry;
use super::{
    Result,
    score::{Note, Record},
    tensor::Tensor,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Serialize)]
struct ControllerNote<'a> {
    start: usize,
    length: usize,
    pitch: f64,
    direction: &'a str,
    articulation_seed: u32,
    dynamics_seed: u32,
}

#[derive(Serialize)]
struct Request<'a> {
    version: u32,
    notes: Vec<ControllerNote<'a>>,
    supported_articulations: &'a HashSet<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Controls {
    dynamic: f32,
    drift: f32,
    articulations: Vec<String>,
    vibrato_hz: Option<f32>,
    vibrato_phase: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    version: u32,
    controls: Vec<Controls>,
}

pub(super) fn prepare(
    entry: &Entry,
    notes: &mut [Note],
    records: &[Record],
    explicit_vibrato: bool,
    cancel: &AtomicBool,
) -> Result<Tensor> {
    let supported = if notes.iter().any(|note| note.automatic_articulations) {
        entry.articulations.supported().into_iter().collect()
    } else {
        HashSet::new()
    };
    let request = Request {
        version: 1,
        notes: notes
            .iter()
            .map(|note| ControllerNote {
                start: note.start,
                length: note.length,
                pitch: note.pitch,
                direction: &note.direction,
                articulation_seed: note.articulation_seed,
                dynamics_seed: note.dynamics_seed,
            })
            .collect(),
        supported_articulations: &supported,
    };
    let request = serde_json::to_vec(&request).map_err(|error| error.to_string())?;
    let output = super::super::controller::evaluate(&request, cancel)?;
    let response: Response = serde_json::from_slice(&output)
        .map_err(|error| format!("Invalid instrument controller response: {error}"))?;
    if response.version != 1 || response.controls.len() != notes.len() {
        return Err("Instrument controller response version or note count mismatch".into());
    }
    for control in &response.controls {
        if !control.dynamic.is_finite()
            || !(0.0..=1.0).contains(&control.dynamic)
            || !control.drift.is_finite()
            || !control.vibrato_phase.is_finite()
            || control
                .vibrato_hz
                .is_some_and(|hz| !hz.is_finite() || !(4.0..=8.0).contains(&hz))
            || control
                .articulations
                .iter()
                .any(|name| !supported.contains(name))
        {
            return Err("Instrument controller returned invalid performance controls".into());
        }
    }
    for (note, control) in notes.iter_mut().zip(&response.controls) {
        if note.automatic_articulations {
            note.articulations.clone_from(&control.articulations);
        }
    }
    let width = if explicit_vibrato { 5 } else { 2 };
    let mut data = vec![0.; records.len() * width];
    for (row, record) in records.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err("Instrument performance preparation cancelled".into());
        }
        let note = &notes[record.owner];
        let control = &response.controls[record.owner];
        let output = &mut data[row * width..(row + 1) * width];
        output[0] = if note.automatic_dynamics {
            control.dynamic
        } else {
            note.dynamic
        };
        output[1] = control.drift;
        if explicit_vibrato && let Some(hz) = control.vibrato_hz {
            output[2] = control.vibrato_phase.cos();
            output[3] = control.vibrato_phase.sin();
            output[4] = hz;
        }
    }
    Ok(Tensor::new(vec![1, records.len(), width], data))
}
