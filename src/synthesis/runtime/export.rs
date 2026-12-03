mod labels;
mod request;

pub use request::{ExportRequest, export_directory};

use super::{Runtime, events::WakeOnExit, mixer};
use std::{sync::mpsc, thread};

impl Runtime {
    pub fn export_ready(&self, revision: u64) -> bool {
        self.last_revision == Some(revision)
            && self.export.is_none()
            && self.recording_error.is_none()
            && self.morph_ready()
            && self.effects.ready()
            && self.instruments.ready()
            && self.recordings.pending.is_empty()
            && self.pending_voices.is_empty()
            && (self.planner.plan().requests.keys().all(|id| {
                !self.routes.contains_key(&id.reference())
                    && !self.binding_errors.contains_key(&id.reference())
            }) || (!self.is_busy() && self.stats.failed == 0 && self.error.is_none()))
            && (!self.export_owners.is_empty() || !self.recordings.layers.is_empty())
    }

    pub fn export_project(&mut self, request: ExportRequest, revision: u64) {
        if !self.export_ready(revision) {
            self.export_result = Some(Err(
                "Wait for the current project synthesis to finish before exporting".into(),
            ));
            return;
        }
        let owners = self.export_owners.clone();
        let mut recordings = self.recordings.layers.clone();
        recordings.extend(self.morph_layers());
        recordings.extend(self.effects.layers());
        let solo = self.solo_tracks.clone();
        let repaint = self.repaint.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        self.export_result = None;
        match thread::Builder::new()
            .name("audio-export".into())
            .spawn(move || {
                let _wake = WakeOnExit(repaint);
                let sender = tx;
                let result = (|| {

                    let mut sources = Vec::new();
                    for (path, track) in request.outputs {
                        let audio = if let Some(track) = track {
                            let stems: Vec<_> = owners
                                .iter()
                                .filter(|owner| owner.controls.track_id == track)
                                .cloned()
                                .collect();
                            let backing: Vec<_> = recordings
                                .iter()
                                .filter(|layer| layer.track_id == track)
                                .cloned()
                                .collect();
                            mixer::mix_with_recordings(&stems, &solo, &backing)?
                        } else {
                            mixer::mix_with_recordings(&owners, &solo, &recordings)?
                        };
                        let audio = audio.ok_or_else(|| {
                            format!(
                                "{} has no audio to export; check whether the track is empty, muted, or excluded by solo",
                                path.display()
                            )
                        })?;
                        sources.push((path, track, audio));
                    }
                    let mut label_files = Vec::new();
                    for (path, track) in request.labels {
                        let (_, _, audio) = sources.iter().find(|(_, id, _)| *id == Some(track))
                            .or_else(|| sources.iter().find(|(_, id, _)| id.is_none()))
                            .ok_or("No matching audio output for phoneme labels")?;
                        let text = labels::render(track, &owners, &solo, audio.duration_seconds())
                            .map_err(|error| format!("{}: {error}", path.display()))?;
                        label_files.push((path, text));
                    }
                    let mut written = Vec::new();
                    for (path, _, audio) in sources {
                        request.file_format.save(&path, &audio, request.format, request.converter.as_deref())
                            .map_err(|e| format!("{e} ({} files completed earlier)", written.len()))?;
                        written.push(path);
                    }
                    for (path, text) in label_files {
                        std::fs::write(&path, text)
                            .map_err(|error| format!("Could not write {}: {error} ({} files completed earlier)", path.display(), written.len()))?;
                        written.push(path);
                    }
                    Ok(written)
                })();
                let _ = sender.send(result);
            }) {
            Ok(_) => self.export = Some(rx),
            Err(error) => self.export_result = Some(Err(format!("Could not start audio export: {error}"))),
        }
    }
}
