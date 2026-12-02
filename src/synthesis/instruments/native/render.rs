use super::super::{Entry, InstrumentSettings};
use super::{
    Result,
    archive::Archive,
    fail, id,
    program::Program,
    score::{self, Note},
    tensor::Tensor,
    wave_stream::WaveStream,
};
use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::AtomicBool,
    },
};
pub(super) const WAVE_PROGRAM: &str = "b91417eb25d7f3796045f72ff65617cd";
pub(super) const PROGRAMS: [&str; 8] = [
    "6995abb671c2e5f5b08621023e47c736",
    "6d673c66a228e5d47c9a714619edef29",
    "23427d13c400cd9437f395c86a04446a",
    "304a86b7e7f09fa529dcd663d97bcd3c",
    "1ecb4be14e20de0bcb9a0e7651a12d71",
    "5eb9686f7ad39224759662e106fc3ecb",
    "df17b7b15e9945762a89f92323bde349",
    WAVE_PROGRAM,
];
fn take(mut outputs: HashMap<u32, Tensor>, tag: u32) -> Result<Tensor> {
    outputs
        .remove(&tag)
        .ok_or_else(|| format!("Instrument output {tag} absent"))
}
pub(super) fn prepare_member(
    settings: &InstrumentSettings,
    entry: &Entry,
    mut notes: Vec<Note>,
    tone: &[f32],
    ambient: u32,
    players: usize,
    cancel: Arc<AtomicBool>,
    main: &Arc<Archive>,
    aux: Option<&Arc<Archive>>,
    wave_archive: Arc<Archive>,
) -> Result<WaveStream> {
    let protocol = super::protocol::Protocol::from_main(main)?;
    let recs = score::records(&notes)?;
    let frames = notes.last().unwrap().start + notes.last().unwrap().length + 100;
    let stage = |i: usize,
                 a: &Arc<Archive>,
                 inputs: Vec<(u32, Tensor)>,
                 bound: &[u32]|
     -> Result<HashMap<u32, Tensor>> {
        Program::new(a.clone(), id(PROGRAMS[i]), cancel.clone())?
            .run(inputs, bound)
            .map_err(|e| format!("Instrument stage {i}: {e}"))
    };
    let mut timing = super::performance::prepare(
        settings, entry, aux, &mut notes, &recs, protocol.explicit_vibrato(), cancel.clone(),
    )?;
    let timing_width = if protocol.explicit_vibrato() { 5 } else { 2 };
    if timing.shape!=[1,recs.len(),timing_width]{return fail("Instrument timing output shape");}
    let mut effective_controls:Vec<_>=notes.iter().map(|note|super::super::EffectiveNote {
        id:note.id,dynamic:note.dynamic,articulations:note.articulations.clone(),
        vibrato_hz: None, vibrato_phase: None,
    }).collect();
    for (row,record) in recs.iter().enumerate() {
        if let Some(index)=record.note && notes[index].automatic_dynamics {
            let value=timing.get(row*timing_width);
            if !value.is_finite() || !(0.0..=1.0).contains(&value) {return fail("Invalid instrument dynamics prediction");}
            notes[index].dynamic=value;
            effective_controls[index].dynamic=value;
        }
    }
    if protocol.explicit_vibrato() {
        for (row, record) in recs.iter().enumerate() {
            if let Some(index) = record.note {
                if let Some((hz, phase)) = super::features::vibrato(&timing, row, &notes[index]) {
                    effective_controls[index].vibrato_hz = Some(hz);
                    effective_controls[index].vibrato_phase = Some(phase);
                }
            }
        }
    }
    if players > 1 {
        let values=Arc::make_mut(&mut timing.data);
        for (row,record) in recs.iter().enumerate() {
            if let Some(index)=record.note {
                let value=&mut values[row*timing_width+1];
                if value.is_nan(){*value=0.;}
                *value*=notes[index].time_dispersion;
            }
        }
    }
    let width = 8 + super::super::articulation::Vocabularies::MAIN_CHANNELS;
    let pitch_basic = score::basic(&recs, width, &notes, &entry.articulations.pitch)?;
    let latent_basic = score::basic(&recs, width, &notes, &entry.articulations.latent)?;
    let pitch_encoded = take(stage(2, main, vec![(100, pitch_basic)], &[])?, 110)?;
    let latent_encoded = take(stage(3, main, vec![(300, latent_basic)], &[])?, 310)?;
    let (pf, ps) = if protocol.explicit_vibrato() {
        super::features::pitch(&notes, &recs, &pitch_encoded, &timing, settings.trill_vibrato, players)
    } else {
        score::pitch_features(&notes, &recs, &pitch_encoded, &timing, settings.trill_vibrato, players)
    };
    let raw = take(stage(4, main, vec![(200, pf), (201, ps)], &[])?, 210)?;
    let pitch = score::assemble(&raw, &notes, frames);
    let waveform_seeds = score::wave_seeds(&notes, frames, ambient);
    let features = score::latent::Features::new(notes, recs, latent_encoded, timing, frames, players, protocol.explicit_vibrato());
    let mut stream = WaveStream::new(
        main.clone(), wave_archive,
        features, waveform_seeds, pitch, tone, ambient, cancel,
    )?;
    stream.controls = effective_controls;
    Ok(stream)
}
