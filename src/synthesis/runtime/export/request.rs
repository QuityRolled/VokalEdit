use crate::{
    model::Project,
    synthesis::audio::{AudioFileFormat, ChannelLayout, WaveFormat},
};
use std::path::{Path, PathBuf};

pub struct ExportRequest {
    pub outputs: Vec<(PathBuf, Option<u64>)>,
    pub(super) labels: Vec<(PathBuf, u64)>,
    pub(super) format: WaveFormat,
    pub(super) file_format: AudioFileFormat,
    pub(super) converter: Option<PathBuf>,
}

impl ExportRequest {
    pub fn from_project(
        project: &Project,
        project_path: Option<&Path>,
        converter: Option<&Path>,
    ) -> Result<Self, String> {
        let config = &project.render_config;
        crate::synthesis::mixing_options::validate_export_bypass(config)?;
        crate::synthesis::mixing_options::validate_project_mixer(
            project.extra.get("projectMixer"),
        )?;
        for track in &project.tracks {
            crate::synthesis::mixing_options::validate_track_mixer(track)
                .map_err(|error| format!("Track {}: {error}", track.name))?;
        }
        let text = |key: &str| {
            config
                .get(key)
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
        };
        let number = |key: &str| {
            config
                .get(key)
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0)
        };
        let directory = export_directory(text("destination"), project_path)?;
        if !directory.is_dir() {
            return Err("Select a valid destination folder".into());
        }
        let name = text("filename").trim();
        if name.is_empty()
            || name.ends_with(['.', ' '])
            || name
                .chars()
                .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c))
        {
            return Err("The file name is empty or contains invalid characters".into());
        }
        let file_format = AudioFileFormat::from_id(
            config
                .get("audioFormat")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("wav"),
        )?;
        let stem = name
            .rsplit_once('.')
            .filter(|(_, extension)| {
                AudioFileFormat::ALL
                    .iter()
                    .any(|format| extension.eq_ignore_ascii_case(format.id()))
                    || extension.eq_ignore_ascii_case("aif")
            })
            .map_or(name, |(stem, _)| stem);
        if stem.is_empty() || reserved_name(stem) {
            return Err("Use a valid file name".into());
        }
        let sample_rate = number("sampleRate");
        let bit_depth = number("bitDepth");
        if ![44100, 48000, 96000].contains(&sample_rate) || ![16, 24, 32].contains(&bit_depth) {
            return Err("Select a valid sample rate and bit depth".into());
        }
        if file_format == AudioFileFormat::Flac && bit_depth == 32 {
            return Err("Select 16-bit or 24-bit for FLAC".into());
        }
        if (file_format == AudioFileFormat::Opus && sample_rate != 48000)
            || (file_format == AudioFileFormat::Mp3 && sample_rate > 48000)
        {
            return Err("Select a sample rate supported by this file format".into());
        }
        let layout = match number("numChannels") {
            1 => ChannelLayout::Mono,
            2 => ChannelLayout::Stereo,
            _ => return Err("Select a valid channel count".into()),
        };
        if text("aspirationFormat") != "noAspiration" {
            return Err("Separate aspiration export is unsupported".into());
        }
        let mixdown = config
            .get("exportMixDown")
            .and_then(serde_json::Value::as_bool)
            == Some(true);
        let export_labels = config
            .get("exportLabels")
            .and_then(serde_json::Value::as_bool)
            == Some(true);
        let any_solo = project.tracks.iter().any(|track| {
            track.mixer.get("solo").and_then(serde_json::Value::as_bool) == Some(true)
        });
        let mut outputs = Vec::new();
        let mut labels = Vec::new();
        if mixdown {
            outputs.push((directory.join(format!("{stem}.{}", file_format.id())), None));
        }
        for (index, track) in project.tracks.iter().enumerate() {
            let selected = track
                .extra
                .get("renderEnabled")
                .and_then(serde_json::Value::as_bool)
                == Some(true);
            if !selected && !(mixdown && export_labels) {
                continue;
            }
            let safe: String = track
                .name
                .chars()
                .map(|c| {
                    if c.is_control() || "<>:\"/\\|?*".contains(c) {
                        '_'
                    } else {
                        c
                    }
                })
                .collect();
            let track_stem = format!(
                "{stem}-{:02}-{}",
                index + 1,
                safe.trim_end_matches(['.', ' '])
            );
            if selected {
                outputs.push((
                    directory.join(format!("{track_stem}.{}", file_format.id())),
                    Some(track.id),
                ));
            }
            if !export_labels || track.is_instrument() || track.is_instrumental() {
                continue;
            }
            let audible = track.mixer.get("mute").and_then(serde_json::Value::as_bool)
                != Some(true)
                && (!any_solo
                    || track.mixer.get("solo").and_then(serde_json::Value::as_bool) == Some(true));
            let has_notes = track.visible_references().any(|reference| {
                !reference.mute
                    && project.group(&reference.group_id).is_some_and(|group| {
                        group
                            .notes
                            .iter()
                            .any(|note| reference.note_range(note).is_some())
                    })
            });
            if audible && has_notes {
                labels.push((directory.join(format!("{track_stem}.lab")), track.id));
            }
        }
        if outputs.is_empty() {
            return Err("Select mixdown export or at least one track".into());
        }
        Ok(Self {
            outputs,
            labels,
            file_format,
            converter: file_format.converter(converter)?,
            format: WaveFormat {
                sample_rate: sample_rate as u32,
                layout,
                bit_depth: bit_depth as u16,
            },
        })
    }

    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.outputs
            .iter()
            .map(|(path, _)| path.as_path())
            .chain(self.labels.iter().map(|(path, _)| path.as_path()))
    }
}

pub fn export_directory(destination: &str, project_path: Option<&Path>) -> Result<PathBuf, String> {
    let destination = Path::new(if destination.is_empty() {
        "."
    } else {
        destination
    });
    if destination.is_absolute() {
        return Ok(destination.to_owned());
    }
    let project =
        project_path.ok_or("Save the project first, or choose an absolute export folder path.")?;
    let project = std::path::absolute(project).map_err(|e| e.to_string())?;
    let parent = project
        .parent()
        .ok_or("Cannot determine the project folder")?;
    Ok(parent.join(destination))
}

fn reserved_name(name: &str) -> bool {
    let base = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (1..=9).any(|n| base == format!("COM{n}") || base == format!("LPT{n}"))
}
