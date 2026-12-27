use super::{Network, SingleRender, network::Stream, pcm::Segment, pipeline};
use std::sync::Arc;
use crate::synthesis::{
    audio::RenderedAudio,
    engine::{PcmComponents, RenderStage},
    score::{FRAME_SECONDS, SAMPLE_RATE},
    stages::timbre::TimbreOutput,
    voice::{PreparedVoice, Result, VoiceError},
};
use std::time::Instant;

pub struct SingleCursor<'network, 'tree> {
    timbre: Stream<'network, 'tree>,
    vocoder: pipeline::Pipeline,
    segment: Segment,
    pcm_origin: f64,
    produced_samples: usize,
    setup_timbre_ms: f64,
    pending: Option<TimbreOutput>,
    pending_offset: usize,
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
        Ok(Some(SingleCursor {
            timbre,
            vocoder,
            segment: self.pcm.segment(plan),
            pcm_origin,
            produced_samples: 0,
            setup_timbre_ms,
            pending: None,
            pending_offset: 0,
        }))
    }

    pub fn advance(
        &mut self,
        cursor: &mut SingleCursor<'_, '_>,
        max_frames: usize,
        mut checkpoint: impl FnMut(RenderStage) -> Result<()>,
    ) -> Result<Vec<RenderedAudio>> {
        self.advance_with_wait(cursor, max_frames, true, &mut checkpoint)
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
                cursor.pending = Some(cursor.timbre.next(budget)?);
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
            let acoustics = pending.acoustics.slice_frames(frames.clone())?;
            let controls = pending
                .controls
                .as_ref()
                .map(|controls| controls.slice_frames(frames))
                .transpose()?;
            let drained = end == pending.acoustics.frames;
            let natural_final = drained && cursor.timbre.is_finished();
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
