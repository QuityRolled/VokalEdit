mod prepare;
pub(super) use prepare::prepare;

use super::{Network, PcmStore, SingleCursor, SingleRender};
use super::pipeline::VocoderTemplate;
use std::sync::Arc;
use crate::synthesis::{
    audio::RenderedAudio,
    engine::{RenderResult, RenderStage, StageTimings, prepared::EnsembleSynthesis},
    rendered::{PitchTrack, Waveform},
    voice::{PreparedVoice, Result, VoiceError},
};

pub struct Member {
    pub(super) render: SingleRender,
    pub(super) speaker: Option<usize>,
    pub(super) gain: [f32; 2],
}
pub struct EnsembleRender {
    pub(super) members: Vec<Member>,
    pub(super) pcm: PcmStore,
    pub(super) pitch: PitchTrack,
}
pub struct EnsembleCursor<'network, 'tree> {
    pub(super) members: Vec<Option<SingleCursor<'network, 'tree>>>,
    next: usize,
}

impl EnsembleCursor<'_, '_> {
    pub fn is_finished(&self) -> bool {
        self.members
            .iter()
            .all(|m| m.as_ref().is_none_or(SingleCursor::is_finished))
    }
    pub fn wait_state(&self) -> super::pipeline::WaitState {
        self.members
            .iter()
            .filter_map(Option::as_ref)
            .map(SingleCursor::wait_state)
            .fold(super::pipeline::WaitState::Idle, |state, other| state.merge(other))
    }
    pub fn covers_demand(&self, render: &EnsembleRender, seconds: f64) -> bool {
        self.members
            .iter()
            .zip(&render.members)
            .all(|(cursor, member)| {
                // A member that already published the target must not restart
                // while the remaining singers are still producing that block.
                !member.render.needs_audio(seconds)
                    || cursor
                        .as_ref()
                        .is_some_and(|cursor| cursor.covers_demand(seconds))
            })
    }
}
impl EnsembleRender {
    pub fn start<'network, 'tree>(
        &self,
        network: &'network Network<'tree>,
        voice: &'tree PreparedVoice,
        vocoder: &Arc<VocoderTemplate>,
        seconds: f64,
    ) -> Result<Option<EnsembleCursor<'network, 'tree>>> {
        if self.pcm.is_complete() {
            return Ok(None);
        }
        let mut jobs = self.members.iter().collect::<Vec<_>>();
        let members = crate::synthesis::engine::parallel::map(
            &mut jobs,
            |_| crate::synthesis::execution::checkpoint(),
            |member, _| {
                member
                    .render
                    .start(network.member(member.speaker)?, voice, vocoder, seconds)
            },
        )?;
        Ok(Some(EnsembleCursor { members, next: 0 }))
    }
    pub fn advance(
        &mut self,
        cursor: &mut EnsembleCursor<'_, '_>,
        max_frames: usize,
        checkpoint: impl FnMut(RenderStage) -> Result<()>,
    ) -> Result<Vec<RenderedAudio>> {
        self.advance_with_wait(cursor, max_frames, true, checkpoint)
    }
    pub(super) fn advance_with_wait(
        &mut self,
        cursor: &mut EnsembleCursor<'_, '_>,
        max_frames: usize,
        wait: bool,
        mut checkpoint: impl FnMut(RenderStage) -> Result<()>,
    ) -> Result<Vec<RenderedAudio>> {
        let mut jobs = self
            .members
            .iter_mut()
            .zip(cursor.members.iter_mut())
            .collect::<Vec<_>>();
        let ranges = crate::synthesis::engine::parallel::map(
            &mut jobs,
            &mut checkpoint,
            |(member, cursor), progress| {
                if let Some(cursor) = cursor.as_mut()
                    && !cursor.is_finished()
                {
                    member
                        .render
                        .advance_nonblocking(cursor, max_frames, progress)?;
                }
                Ok(member.render.pcm.take_updated_range())
            },
        )?;
        let mut changed = ranges
            .into_iter()
            .flatten()
            .reduce(|a, b| a.start.min(b.start)..a.end.max(b.end));
        if changed.is_none() && wait {
            // Wait once outside the compute pool, after every member has had an
            // opportunity to submit acoustic work. Never block one pool worker per singer.
            for offset in 0..self.members.len() {
                let index = (cursor.next + offset) % self.members.len();
                if let Some(member_cursor) = cursor.members[index].as_mut()
                    && !member_cursor.is_finished()
                {
                    checkpoint(RenderStage::Vocoder)?;
                    self.members[index].render.wait_for_output(member_cursor)?;
                    changed = self.members[index].render.pcm.take_updated_range();
                    cursor.next = (index + 1) % self.members.len();
                    break;
                }
            }
        }
        let Some(changed) = changed else {
            return Ok(Vec::new());
        };
        self.pcm.mix_ready(
            &self
                .members
                .iter()
                .map(|member| (&member.render.pcm, member.gain))
                .collect::<Vec<_>>(),
            changed,
        )
    }
    /// Render every choir member as complete silence for this group, marking
    /// all notes with the error, so one bad group does not fail the project.
    pub fn silence(mut self, message: &str) -> Result<RenderResult> {
        let range = self.pcm.model_samples();
        let samples = usize::try_from(range.end.saturating_sub(range.start))
            .map_err(|_| VoiceError::new("Silent fallback frame count overflow"))?;
        if samples == 0 {
            return Err(VoiceError::new("Silent fallback has no model frames"));
        }
        let layout = self.pcm.layout();
        for member in &mut self.members {
            member.render.silence_in_place(message)?;
        }
        self.pcm = PcmStore::silent_layout(
            range.start as f64 / f64::from(crate::synthesis::score::SAMPLE_RATE),
            samples,
            layout,
        )?;
        self.finish()
    }

    pub fn finish(self) -> Result<RenderResult> {
        let components = self.pcm.into_components()?;
        let mut timings = StageTimings::default();
        for member in &self.members {
            let t = &member.render.acoustic.timings;
            timings.duration_ms += t.duration_ms;
            timings.pitch_ms += t.pitch_ms;
            timings.timbre_ms += t.timbre_ms;
            timings.vocoder_ms += t.vocoder_ms;
            timings.visuals_ms += t.visuals_ms;
        }
        let mut members = self.members.into_iter();
        let first = members
            .next()
            .ok_or_else(|| VoiceError::new("Ensemble produced no members"))?;
        let mut speakers = vec![first.speaker];
        let mut result = first.render.finish()?;
        let first_components = result.state.components.clone();
        let mut remaining = Vec::new();
        for member in members {
            speakers.push(member.speaker);
            remaining.push(member.render.into_state()?);
        }
        result.state.ensemble = Some(Box::new(EnsembleSynthesis {
            speakers,
            first_components,
            remaining,
        }));
        let phrase = &result.state.prepared.phrase;
        result.audio =
            components.publish(phrase.visible_begin_seconds, phrase.visible_end_seconds)?;
        result.state.components = components;
        result.visuals.pitch = self.pitch;
        result.visuals.waveform = Waveform::new(&result.audio);
        result.timings = timings;
        Ok(result)
    }
}
