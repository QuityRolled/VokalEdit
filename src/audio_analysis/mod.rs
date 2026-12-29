pub mod a2s_model;
pub mod alignment;
pub mod game;
pub mod note_extract;
pub mod tempo;

use crate::synthesis::audio::RenderedAudio;

pub use note_extract::{
    ExtractAccuracy, ExtractLanguage, ExtractNotesOptions, ExtractUpdate, ExtractedNote,
    ExtractedScore, estimate_remaining, extract_notes_from_audio,
    extract_notes_from_audio_with_model_directory,
    extract_notes_from_audio_with_progress,
    extract_notes_from_audio_with_progress_and_model_directory,
};
pub use game::{ComparisonReport, ExtractEngine, GameModelVariant};
pub use tempo::{TempoAnalysis, detect_tempo, track_beats_for_bpm};

/// Downmixes interleaved `RenderedAudio` frames into a mono `f32` buffer.
pub fn to_mono(audio: &RenderedAudio) -> Vec<f32> {
    let channels = audio.layout().channels().max(1);
    let samples = audio.samples();
    if channels == 1 {
        return samples.to_vec();
    }
    let scale = 1.0 / channels as f32;
    samples
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() * scale)
        .collect()
}

pub mod tempo_file;
