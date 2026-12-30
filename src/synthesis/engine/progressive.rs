mod cursor;
mod network;
mod pcm;
mod pipeline;
mod prepare;
mod ensemble;
mod dispatch;
mod diagnostics;
pub(crate) mod duration_preview;

use cursor::SingleCursor;
pub use cursor::F0CleanupSummary;
pub use dispatch::{Cursor, PreparedRender};
pub use pipeline::{VocoderTemplate, WaitState};
pub use network::Network;
pub use prepare::prepare;

use super::{OwnerSynthesis, PreparedRenderAcoustics, RenderResult};
use crate::synthesis::{
    audio::RenderedAudio,
    rendered::{PitchTrack, RenderVisuals, Waveform},
    voice::Result,
};
use network::PreparedFrames;
use pcm::PcmStore;
use std::{ops::Range, sync::OnceLock, time::Instant};

pub struct SingleRender {
    acoustic: PreparedRenderAcoustics,
    pcm: PcmStore,
    pitch: PitchTrack,
    timbre_frames: OnceLock<PreparedFrames>,
}

impl SingleRender {
    pub fn phoneme_track(&self)->crate::synthesis::rendered::PhonemeTrack {
        crate::synthesis::rendered::PhonemeTrack::new(&self.acoustic.prepared.phrase,&self.acoustic.duration)
    }

    pub fn pitch_track(&self) -> Result<PitchTrack> {
        Ok(self.pitch.clone())
    }

    pub fn ready_audio(&self) -> Result<Vec<RenderedAudio>> {
        self.pcm.ready_audio()
    }

    pub fn model_samples(&self) -> Range<i64> {
        self.pcm.model_samples()
    }

    pub fn needs_audio(&self, seconds: f64) -> bool {
        self.pcm.needs(seconds)
    }

    pub fn is_complete(&self) -> bool {
        self.pcm.is_complete()
    }

    pub fn note_location(&self) -> Option<(f64, f32)> {
        let phrase = &self.acoustic.prepared.phrase;
        let index = phrase
            .source_note_ids
            .iter()
            .position(Option::is_some)
            .unwrap_or(0);
        let note = phrase.notes.get(index)?;
        let frame: usize = self
            .acoustic
            .modulation()
            .iter()
            .take(index)
            .map(|note| note.frames)
            .sum();
        let start = phrase.start_seconds + frame as f64 * crate::synthesis::score::FRAME_SECONDS;
        Some((start, note.pitch + note.pitch_offset))
    }

    pub fn finish(self) -> Result<RenderResult> {
        let _profile = crate::synthesis::render_profile::stage("post_process.finish");
        let components = self.pcm.into_components()?;
        let phrase = &self.acoustic.prepared.phrase;
        let audio = components.publish(phrase.visible_begin_seconds, phrase.visible_end_seconds)?;
        let started = Instant::now();
        let visuals = RenderVisuals {
            phonemes:crate::synthesis::rendered::PhonemeTrack::new(phrase,&self.acoustic.duration),
            pitch: self.pitch,
            waveform: Waveform::new(&audio),
        };
        let mut timings = self.acoustic.timings;
        timings.visuals_ms = started.elapsed().as_secs_f64() * 1000.0;
        Ok(RenderResult {
            audio,
            visuals,
            timings,
            state: OwnerSynthesis {
                prepared: self.acoustic.prepared,
                duration: self.acoustic.duration,
                pitch: self.acoustic.pitch,
                components,
                ensemble: None,
            },
        })
    }

    pub(super) fn silence_in_place(&mut self, message: &str) -> Result<()> {
        let range = self.pcm.model_samples();
        let samples = usize::try_from(range.end.saturating_sub(range.start))
            .map_err(|_| crate::synthesis::voice::VoiceError::new("Silent fallback frame count overflow"))?;
        if samples == 0 {
            return Err(crate::synthesis::voice::VoiceError::new("Silent fallback has no model frames"));
        }
        let phrase = &mut self.acoustic.prepared.phrase;
        for note_id in phrase.source_note_ids.iter().flatten() {
            phrase.note_errors.entry(*note_id).or_insert_with(|| message.to_owned());
        }
        self.pcm = PcmStore::silent(range.start as f64 / f64::from(crate::synthesis::score::SAMPLE_RATE), samples)?;
        Ok(())
    }

    /// Render this note group as complete silence and mark every note with
    /// the supplied error, so one degenerate group does not stop the project.
    pub fn silence(mut self, message: &str) -> Result<RenderResult> {
        self.silence_in_place(message)?;
        self.finish()
    }

    pub(super) fn into_state(self) -> Result<OwnerSynthesis> {
        Ok(OwnerSynthesis {
            prepared: self.acoustic.prepared,
            duration: self.acoustic.duration,
            pitch: self.acoustic.pitch,
            components: self.pcm.into_components()?,
            ensemble: None,
        })
    }
}
