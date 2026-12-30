use super::{Network, SingleRender, network::Stream, pcm::Segment, pipeline};
use std::sync::Arc;
use crate::synthesis::{
    audio::RenderedAudio,
    engine::{PcmComponents, PreparedRenderAcoustics, RenderStage},
    inference::Sequence,
    score::{FRAME_SECONDS, SAMPLE_RATE},
    stages::{
        timbre::TimbreOutput,
        vocoder::{F0Range, clean_f0_with_range},
    },
    voice::{PreparedVoice, Result, VoiceError},
};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default)]
pub struct F0CleanupSummary {
    pub replaced_invalid: usize,
    pub clamped: usize,
    pub fallback: usize,
    pub note_start_seconds: f64,
    pub note_pitch: f32,
}
impl F0CleanupSummary {
    pub fn changed(&self) -> usize {
        self.replaced_invalid.saturating_add(self.clamped)
    }
}

struct F0CleanupState {
    note_hz: Vec<f32>,
    range: F0Range,
    phrase_start: f64,
    notes: Vec<(usize, f32)>,
    report: crate::synthesis::stages::vocoder::f0_cleanup::F0Cleanup,
    first_frame: Option<usize>,
}

impl F0CleanupState {
    fn prepare(acoustic: &PreparedRenderAcoustics) -> Option<Self> {
        let phrase = &acoustic.prepared.phrase;
        let total = acoustic.pitch.pitch.len();
        if total == 0 {
            return None;
        }
        let modulation = acoustic.modulation();
        let mut note_hz = Vec::with_capacity(total);
        let mut notes = Vec::new();
        let mut frame = 0_usize;
        for (note, modulated) in phrase.notes.iter().zip(&modulation) {
            let start = frame.min(total);
            let end = frame.saturating_add(modulated.frames).min(total);
            let midi = note.pitch + note.pitch_offset;
            let hz = if midi.is_finite() && (0.0..=127.0).contains(&midi) {
                (440.0 * 2.0_f64.powf((f64::from(midi) - 69.0) / 12.0)) as f32
            } else {
                f32::NAN
            };
            note_hz.extend(std::iter::repeat(hz).take(end.saturating_sub(start)));
            notes.push((start, midi));
            frame = end;
        }
        let fill = note_hz
            .iter()
            .rev()
            .copied()
            .find(|value| value.is_finite() && *value > 0.0)
            .unwrap_or(440.0);
        note_hz.resize(total, fill);
        notes.retain(|(start, _)| *start < total);
        let range = F0Range::from_notes(&note_hz).unwrap_or(F0Range {
            min_hz: 80.0,
            max_hz: 1_100.0,
        });
        Some(Self {
            note_hz,
            range,
            phrase_start: phrase.start_seconds,
            notes,
            report: Default::default(),
            first_frame: None,
        })
    }

    fn clean(&mut self, global_start: usize, acoustics: &mut Sequence) {
        if acoustics.channels < 2 || acoustics.frames == 0 {
            return;
        }
        let mut values: Vec<f32> = acoustics
            .values
            .chunks_exact(acoustics.channels)
            .map(|frame| frame[1])
            .collect();
        let before: Vec<u32> = values.iter().map(|value| value.to_bits()).collect();
        let end = global_start.saturating_add(values.len()).min(self.note_hz.len());
        let note_slice: &[f32] = if global_start < end {
            &self.note_hz[global_start..end]
        } else {
            &[]
        };
        let report = clean_f0_with_range(&mut values, note_slice, self.range);
        if report.changed() == 0 {
            return;
        }
        let first_changed = values
            .iter()
            .zip(&before)
            .position(|(value, old)| value.to_bits() != *old);
        for (frame, value) in acoustics
            .values
            .chunks_exact_mut(acoustics.channels)
            .zip(values)
        {
            frame[1] = value;
        }
        self.report.merge(report);
        if let Some(index) = first_changed {
            let frame = global_start.saturating_add(index);
            self.first_frame = Some(self.first_frame.map_or(frame, |first| first.min(frame)));
        }
    }

    fn summary(&self) -> Option<F0CleanupSummary> {
        if self.report.is_clean() {
            return None;
        }
        let frame = self.first_frame.unwrap_or(0);
        let (note_start, note_pitch) = self
            .notes
            .iter()
            .rev()
            .find(|(start, _)| *start <= frame)
            .copied()
            .unwrap_or((frame, 0.0));
        Some(F0CleanupSummary {
            replaced_invalid: self.report.replaced_invalid,
            clamped: self.report.clamped,
            fallback: self.report.fallback,
            note_start_seconds: self.phrase_start + note_start as f64 * FRAME_SECONDS,
            note_pitch,
        })
    }
}

pub struct SingleCursor<'network, 'tree> {
    timbre: Stream<'network, 'tree>,
    vocoder: pipeline::Pipeline,
    segment: Segment,
    pcm_origin: f64,
    produced_samples: usize,
    setup_timbre_ms: f64,
    pending: Option<TimbreOutput>,
    pending_offset: usize,
    f0: Option<F0CleanupState>,
}

impl SingleCursor<'_, '_> {
    pub(super) fn diagnostics(&self) -> serde_json::Value {
        serde_json::json!({
            "segment": self.segment.diagnostics(),
            "vocoder": self.vocoder.diagnostics(),
            "produced_samples": self.produced_samples,
            "pcm_origin_seconds": self.pcm_origin,
            "timbre_finished": self.timbre.is_finished(),
            "pending_timbre_frames": self.pending.as_ref()
                .map_or(0, |pending| pending.acoustics.frames - self.pending_offset),
        })
    }

    pub fn is_finished(&self) -> bool {
        self.segment.is_finished()
    }

    pub fn covers_demand(&self, seconds: f64) -> bool {
        self.segment.covers_demand(seconds)
    }

    pub fn wait_state(&self) -> pipeline::WaitState {
        self.vocoder.wait_state()
    }

    pub(super) fn f0_cleanup(&self) -> Option<F0CleanupSummary> {
        self.f0.as_ref().and_then(F0CleanupState::summary)
    }
}

impl SingleRender {

    pub fn start<'network, 'tree>(
        &self,
        network: &'network Network<'tree>,
        voice: &'tree PreparedVoice,
        vocoder: &Arc<pipeline::VocoderTemplate>,
        seconds: f64,
    ) -> Result<Option<SingleCursor<'network, 'tree>>> {
        let _floating_point = crate::synthesis::execution::FloatingPointScope::new();
        let Some(plan) = self.pcm.start_plan(seconds) else {
            return Ok(None);
        };
        let started = Instant::now();
        let _render_profile = crate::synthesis::render_profile::stage("render.cursor.start");
        let prepared = &self.acoustic.prepared;
        let phrase = &prepared.phrase;
        let requested_frame = if voice.family == crate::synthesis::voice::VoiceFamily::Sv1 {
            0
        } else {
            ((plan.requested_seconds - phrase.start_seconds) / FRAME_SECONDS)
                .floor()
                .max(0.0) as usize
        };
        if self.timbre_frames.get().is_none() {
            let frames = network.prepare_frames(&self.acoustic)?;
            let _ = self.timbre_frames.set(frames);
        }
        let timbre = network.start(
            &self.acoustic,
            self.timbre_frames
                .get()
                .expect("frame conditions prepared above"),
            requested_frame,
        )?;
        let pcm_origin = phrase.start_seconds + timbre.first_frame() as f64 * FRAME_SECONDS;
        let setup_timbre_ms = started.elapsed().as_secs_f64() * 1000.0;
        let effects=(voice.family==crate::synthesis::voice::VoiceFamily::Sv2
            || (voice.family==crate::synthesis::voice::VoiceFamily::Sv1
                && crate::synthesis::parameters::needs_dds_effects(phrase)))
            .then(||crate::synthesis::stages::vocoder::effects::EffectTimeline::new(phrase,pcm_origin));
        let seeds=if voice.family==crate::synthesis::voice::VoiceFamily::Sv2 {
            Some(crate::synthesis::stages::vocoder::noise_seeds::for_phrase(phrase,timbre.first_frame())?.into())
        }else{None};
        let vocoder = pipeline::Pipeline::new(Arc::clone(vocoder),effects,
            voice.family==crate::synthesis::voice::VoiceFamily::Sv2Compatible,
            voice.family==crate::synthesis::voice::VoiceFamily::Sv1,seeds)?;
        let f0 = F0CleanupState::prepare(&self.acoustic);
        Ok(Some(SingleCursor {
            timbre,
            vocoder,
            segment: self.pcm.segment(plan),
            pcm_origin,
            produced_samples: 0,
            setup_timbre_ms,
            pending: None,
            pending_offset: 0,
            f0,
        }))
    }

    pub fn advance(
        &mut self,
        cursor: &mut SingleCursor<'_, '_>,
        max_frames: usize,
        mut checkpoint: impl FnMut(RenderStage) -> Result<()>,
    ) -> Result<Vec<RenderedAudio>> {
        self.advance_with_wait_internal(cursor, max_frames, true, &mut checkpoint)
    }

    pub(super) fn advance_with_wait_internal(
        &mut self, cursor: &mut SingleCursor<'_, '_>, max_frames: usize, wait: bool,
        checkpoint: impl FnMut(RenderStage) -> Result<()>,
    ) -> Result<Vec<RenderedAudio>> {
        self.advance_with_wait(cursor, max_frames, wait, checkpoint)
    }

    pub(super) fn advance_nonblocking(
        &mut self, cursor: &mut SingleCursor<'_, '_>, max_frames: usize,
        checkpoint: impl FnMut(RenderStage) -> Result<()>,
    ) -> Result<Vec<RenderedAudio>> {
        self.advance_with_wait(cursor, max_frames, false, checkpoint)
    }

    pub(super) fn wait_for_output(&mut self, cursor: &mut SingleCursor<'_, '_>) -> Result<Vec<RenderedAudio>> {
        cursor.vocoder.wait()?.map_or_else(|| Ok(Vec::new()), |output| self.publish_output(cursor, output))
    }

    fn advance_with_wait(
        &mut self, cursor: &mut SingleCursor<'_, '_>, max_frames: usize, wait: bool,
        mut checkpoint: impl FnMut(RenderStage) -> Result<()>,
    ) -> Result<Vec<RenderedAudio>> {
        let _floating_point = crate::synthesis::execution::FloatingPointScope::new();
        if cursor.is_finished() {
            return Err(VoiceError::new("Progressive cursor has already finished"));
        }
        if max_frames == 0 {
            return Err(VoiceError::new("Progressive frame budget must be positive"));
        }
        self.acoustic.timings.timbre_ms += std::mem::take(&mut cursor.setup_timbre_ms);
        let mut outputs = Vec::new();
        // Drain any completed vocoder work before producing more acoustic frames.
        while let Some(output) = cursor.vocoder.poll()? {
            outputs.extend(self.publish_output(cursor, output)?);
            if cursor.is_finished() {
                return Ok(outputs);
            }
        }
        // Produce one acoustic batch (up to max_frames) and feed it to the vocoder
        // in 128-frame chunks. The timbre and vocoder stages therefore run in
        // batches instead of alternating after every small chunk.
        let mut budget = max_frames;
        let mut vocoder_checkpoint = false;
        while budget > 0 {
            if cursor.pending.is_none() {
                if cursor.timbre.is_finished() {
                    break;
                }
                checkpoint(RenderStage::Timbre)?;
                let started = Instant::now();
                cursor.pending = Some({
                    let _profile = crate::synthesis::render_profile::stage("acoustic.timbre_stream");
                    cursor.timbre.next(budget)?
                });
                cursor.pending_offset = 0;
                self.acoustic.timings.timbre_ms += started.elapsed().as_secs_f64() * 1000.0;
            }
            let Some(pending) = cursor.pending.as_ref() else {
                break;
            };
            if cursor.pending_offset >= pending.acoustics.frames {
                cursor.pending = None;
                continue;
            }
            if !cursor.vocoder.can_submit() {
                if !wait {
                    break;
                }
                match cursor.vocoder.wait()? {
                    Some(output) => {
                        outputs.extend(self.publish_output(cursor, output)?);
                        if cursor.is_finished() {
                            return Ok(outputs);
                        }
                    }
                    None => break,
                }
                continue;
            }
            if !vocoder_checkpoint {
                checkpoint(RenderStage::Vocoder)?;
                vocoder_checkpoint = true;
            }
            crate::synthesis::execution::checkpoint()?;
            let pending = cursor
                .pending
                .as_ref()
                .expect("acoustic output prepared above");
            let chunk = budget.min(128);
            let end = (cursor.pending_offset + chunk).min(pending.acoustics.frames);
            let frames = cursor.pending_offset..end;
            let global_start = pending.first_frame + cursor.pending_offset;
            let mut acoustics = pending.acoustics.slice_frames(frames.clone())?;
            let controls = pending
                .controls
                .as_ref()
                .map(|controls| controls.slice_frames(frames))
                .transpose()?;
            let drained = end == pending.acoustics.frames;
            let natural_final = drained && cursor.timbre.is_finished();
            if let Some(f0) = cursor.f0.as_mut() {
                f0.clean(global_start, &mut acoustics);
            }
            cursor.vocoder.submit(acoustics, controls, natural_final)?;
            budget -= end - cursor.pending_offset;
            cursor.pending_offset = end;
            if drained {
                cursor.pending = None;
            }
            while let Some(output) = cursor.vocoder.poll()? {
                outputs.extend(self.publish_output(cursor, output)?);
                if cursor.is_finished() {
                    return Ok(outputs);
                }
            }
        }
        Ok(outputs)
    }

    fn publish_output(
        &mut self,
        cursor: &mut SingleCursor<'_, '_>,
        output: pipeline::Output,
    ) -> Result<Vec<RenderedAudio>> {
        self.acoustic.timings.vocoder_ms += output.elapsed_ms;
        let origin = cursor.pcm_origin + cursor.produced_samples as f64 / f64::from(SAMPLE_RATE);
        cursor.produced_samples = cursor
            .produced_samples
            .checked_add(output.pcm.primary.values.len())
            .ok_or_else(|| VoiceError::new("Progressive PCM sample count overflow"))?;
        let fresh = PcmComponents::new(origin, output.pcm)?;
        let chunks = self
            .pcm
            .push(&mut cursor.segment, &fresh, output.natural_final)?;
        if cursor.segment.is_finished() {

            cursor.vocoder.stop();
        }
        Ok(chunks)
    }
}
