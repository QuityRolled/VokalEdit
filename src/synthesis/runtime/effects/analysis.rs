use super::super::Runtime;
use crate::synthesis::effects::analysis::Analysis;

impl Runtime {
    pub fn effect_analysis(&self, track: u64) -> Vec<(f64, Analysis)> {
        let Some(seconds) = self.playback_clock(true) else {
            return Vec::new();
        };
        let end = (seconds * 48000.0) as i64;
        if let Some(track) = self.effects.tracks.get(&track) {
            return track.analysis.range(end.saturating_sub(48000 * 3), end);
        }
        self.instruments
            .mixer
            .tracks
            .get(&track)
            .map(|track| track.effect_analysis(end))
            .unwrap_or_default()
    }
}
