use super::Controls;
use crate::{
    model::Project,
    synthesis::{
        audio::{ChannelLayout, TrackGains},
        runtime::Runtime,
    },
};
use std::sync::Arc;

impl Runtime {
    /// Publish fader changes independently of synthesis and the undo transaction.
    pub fn sync_mixer(&mut self, project: &Project) {
        let solo_active = project.tracks.iter().any(|track| {
            track.mixer.get("solo").and_then(serde_json::Value::as_bool) == Some(true)
        });
        self.track_gains
            .retain(|id, _| project.tracks.iter().any(|track| track.id == *id));
        for track in &project.tracks {
            let Ok(controls) = Controls::values(&track.mixer) else {
                continue;
            };
            let gains = self
                .track_gains
                .entry(track.id)
                .or_insert_with(|| Arc::new(TrackGains::new()));
            let muted = controls.mute || (solo_active && !controls.solo);
            let for_layout = |layout| {
                if muted {
                    [0.0; 2]
                } else {
                    let (left, right) = controls.gains(layout);
                    [left as f32, right as f32]
                }
            };
            let mono = for_layout(ChannelLayout::Mono);
            gains.set(mono, for_layout(ChannelLayout::Stereo));
            for voice in self.voices.values() {
                if let Some(source) = voice
                    .live
                    .as_ref()
                    .and_then(|sources| sources.get(&track.id))
                {
                    source.output_gains.set(mono);
                }
            }
        }
    }
}
