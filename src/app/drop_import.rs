//! Dropped-file classification, drop placement and the drop hint overlay.
//! Audio drops use the same decoder and Editor audio-track code as File > Import Audio.

use super::{App, FileAction, instrumental};
use crate::{
    model::{TimeAxis, ticks},
    project_import, storage,
};
use eframe::egui::{self, Align2, Color32, FontId, Id, LayerId, Order, Pos2, Rect, Stroke, Vec2};
use std::{cmp::Ordering, path::{Path, PathBuf}};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DropKind {
    /// An audio file that the existing instrumental importer decodes.
    Audio,
    /// A project format that goes through the Open or Import Project dialog.
    Project,
    /// The native RVP project that the old drop path opens directly.
    ProjectOpen,
    Unsupported,
}

/// Classification order matches the old single-file drop path:
/// RVP opens directly, other project formats use the project dialog, then audio.
pub(crate) fn classify(path: &Path) -> DropKind {
    if storage::ProjectFormat::from_path(path) == Some(storage::ProjectFormat::Rvp) {
        DropKind::ProjectOpen
    } else if project_import::supports(path) {
        DropKind::Project
    } else if instrumental::supports(path) {
        DropKind::Audio
    } else {
        DropKind::Unsupported
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct DropPlan {
    /// Audio files in file-name order (case-insensitive, then exact name).
    pub audio: Vec<PathBuf>,
    pub project: Vec<PathBuf>,
    pub project_open: Vec<PathBuf>,
    pub unsupported: Vec<PathBuf>,
}

pub(crate) fn audio_file_order(a: &Path, b: &Path) -> Ordering {
    let name = |path: &Path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
    };
    name(a)
        .cmp(&name(b))
        .then_with(|| a.file_name().cmp(&b.file_name()))
        .then_with(|| a.cmp(b))
}

pub(crate) fn plan(paths: impl IntoIterator<Item = PathBuf>) -> DropPlan {
    let mut plan = DropPlan::default();
    for path in paths {
        match classify(&path) {
            DropKind::Audio => plan.audio.push(path),
            DropKind::Project => plan.project.push(path),
            DropKind::ProjectOpen => plan.project_open.push(path),
            DropKind::Unsupported => plan.unsupported.push(path),
        }
    }
    plan.audio.sort_by(|a, b| audio_file_order(a, b));
    plan
}

/// Hovered files that have a native path. Plain text or URL drags have no path
/// and therefore never reach the file-drop handler.
pub(crate) fn hovered_paths(paths: impl IntoIterator<Item = Option<PathBuf>>) -> Vec<PathBuf> {
    paths
        .into_iter()
        .flatten()
        .filter(|path| !path.as_os_str().is_empty())
        .collect()
}

/// The arrangement body rectangle and horizontal timeline view at the last painted frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ArrangementDropGeometry {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
    pub view_start: f64,
    pub beat_width: f32,
}

/// Where a dropped audio clip starts:
/// inside the arrangement body -> timeline time under the pointer, optionally
/// snapped to the arrangement grid; anywhere else -> project start (0 s).
pub(crate) fn drop_onset_seconds(
    pointer: Option<(f32, f32)>,
    geometry: Option<ArrangementDropGeometry>,
    snap_step: Option<f64>,
    time: &TimeAxis,
) -> f64 {
    let (Some((x, y)), Some(geometry)) = (pointer, geometry) else {
        return 0.0;
    };
    if geometry.beat_width <= 0.0
        || x < geometry.left
        || x > geometry.right
        || y < geometry.top
        || y > geometry.bottom
    {
        return 0.0;
    }
    let mut beat = geometry.view_start + (x - geometry.left) as f64 / geometry.beat_width as f64;
    if let Some(step) = snap_step.filter(|step| *step > 0.0) {
        beat = (beat / step).round() * step;
    }
    time.seconds_at(ticks(beat.max(0.0))).max(0.0)
}

pub(crate) const ARRANGEMENT_GEOMETRY_ID: &str = "arrangement-drop-geometry";

impl App {
    fn drop_is_blocked(&self, ctx: &egui::Context) -> bool {
        self.pending.is_some()
            || self.dropped_project.is_some()
            || self.midi_import.is_some()
            || self.audio_import.is_some()
            || self.drop_audio_import.is_some()
            || self.project_import.is_some()
            || self.settings
            || self.about
            || self.voice_manager
            || self.instrument_manager
            || self.first_run.is_some()
            || self.unison_split.is_some()
            || self.error.is_some()
            || self.synthesis.is_synthesizing()
            || self.synthesis.context_import.dialog.is_some()
            || self.recording.has_dialog()
            || self.project_import_has_dialog()
            || self.rocoflex.owns_drop(ctx)
    }

    /// Handles OS file drops on the main window and arrangement.
    pub(super) fn handle_dropped_files(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        if paths.is_empty() {
            return;
        }
        if self.drop_is_blocked(ctx) {
            self.error = Some(
                crate::i18n::t("Finish the current import or close the dialog before dropping files.")
                    .into(),
            );
            return;
        }
        let plan = plan(paths);
        if let Some(path) = plan.unsupported.first() {
            self.error = Some(crate::i18n::format(
                "Unsupported file: {file}",
                format!("Unsupported file: {}", path.display()),
            ));
            return;
        }
        if plan.project.len() + plan.project_open.len() > 1 {
            self.error = Some(crate::i18n::t("Drop one project file at a time.").into());
            return;
        }
        let geometry = ctx.data(|data| {
            data.get_temp::<ArrangementDropGeometry>(Id::new(ARRANGEMENT_GEOMETRY_ID))
        });
        let pointer = ctx
            .input(|input| input.pointer.hover_pos())
            .map(|pos| (pos.x, pos.y));
        let time = &self.editor.project.time;
        let snap_step = self
            .view
            .arrangement_snap
            .then(|| self.view.arrangement_step(time));
        let onset = drop_onset_seconds(pointer, geometry, snap_step, time);
        let audio: Vec<(PathBuf, f64)> = plan.audio.into_iter().map(|path| (path, onset)).collect();
        let open_project = plan.project_open.into_iter().next();
        let project = plan.project.into_iter().next();
        if open_project.is_some() || project.is_some() {
            // Audio from a mixed drop waits until the project dialog or open
            // finishes; the project then receives the audio tracks.
            self.pending_drop_audio = audio;
            if let Some(path) = open_project {
                self.request_file(FileAction::OpenPath(path), ctx);
            } else if let Some(path) = project {
                self.dropped_project = Some(path);
            }
        } else if !audio.is_empty() {
            self.start_audio_drop(audio, ctx);
        }
    }

    /// Starts queued audio from a mixed drop after its project action settles.
    pub(super) fn poll_pending_audio_drop(&mut self, ctx: &egui::Context) {
        if self.pending_drop_audio.is_empty()
            || self.pending.is_some()
            || self.dropped_project.is_some()
            || self.midi_import.is_some()
            || self.audio_import.is_some()
            || self.drop_audio_import.is_some()
            || self.project_import.is_some()
            || self.project_import_has_dialog()
            || self.settings
            || self.about
            || self.error.is_some()
            || self.synthesis.context_import.dialog.is_some()
        {
            return;
        }
        let audio = std::mem::take(&mut self.pending_drop_audio);
        self.start_audio_drop(audio, ctx);
    }

    /// Draws an accent border and a short "drop here" label while files hover.
    pub(super) fn draw_drop_hint(&self, ctx: &egui::Context) {
        if self.drop_is_blocked(ctx) {
            return;
        }
        let hovered = ctx.input(|input| {
            hovered_paths(input.raw.hovered_files.iter().map(|file| file.path.clone()))
        });
        if hovered.is_empty() {
            return;
        }
        let plan = plan(hovered);
        let label = if !plan.audio.is_empty() {
            crate::i18n::t("Drop audio to import")
        } else if !plan.project.is_empty() || !plan.project_open.is_empty() {
            crate::i18n::t("Drop to open or import project")
        } else {
            return;
        };
        let painter = ctx.layer_painter(LayerId::new(Order::Foreground, Id::new("file-drop-hint")));
        let rect = ctx.content_rect().shrink(5.0);
        let accent = Color32::from_rgb(0xff, 0x7a, 0xb6);
        painter.rect_filled(rect, 6.0, Color32::from_rgba_unmultiplied(14, 19, 32, 90));
        painter.rect_stroke(rect, 6.0, Stroke::new(3.0, accent), egui::StrokeKind::Inside);
        let text_size = Vec2::new(340.0, 64.0);
        let pill = Rect::from_center_size(rect.center(), text_size);
        painter.rect_filled(pill, 12.0, crate::ui::theme::SURFACE());
        painter.rect_stroke(
            pill,
            12.0,
            Stroke::new(1.0, crate::ui::theme::BORDER()),
            egui::StrokeKind::Inside,
        );
        painter.circle_stroke(
            Pos2::new(pill.left() + 34.0, pill.center().y),
            12.0,
            Stroke::new(2.0, accent),
        );
        painter.line_segment(
            [
                Pos2::new(pill.left() + 34.0, pill.center().y - 6.0),
                Pos2::new(pill.left() + 34.0, pill.center().y + 4.0),
            ],
            Stroke::new(2.0, accent),
        );
        painter.line_segment(
            [
                Pos2::new(pill.left() + 28.0, pill.center().y - 1.0),
                Pos2::new(pill.left() + 34.0, pill.center().y + 5.0),
            ],
            Stroke::new(2.0, accent),
        );
        painter.line_segment(
            [
                Pos2::new(pill.left() + 40.0, pill.center().y - 1.0),
                Pos2::new(pill.left() + 34.0, pill.center().y + 5.0),
            ],
            Stroke::new(2.0, accent),
        );
        painter.text(
            Pos2::new(pill.left() + 58.0, pill.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(15.0),
            crate::ui::theme::TEXT(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn classify_ext(extension: &str) -> DropKind {
        classify(Path::new(&format!("file.{extension}")))
    }

    #[test]
    fn classifies_audio_project_and_unsupported_extensions() {
        for extension in ["wav", "WAV", "mp3", "flac", "ogg", "aif", "aiff"] {
            assert_eq!(classify_ext(extension), DropKind::Audio, "{extension}");
        }
        for extension in ["mp3", "wav", "flac", "ogg"] {
            assert_eq!(classify_ext(extension), DropKind::Audio);
        }
        assert_eq!(classify_ext("m4a"), DropKind::Unsupported);
        assert_eq!(classify_ext("mid"), DropKind::Project);
        assert_eq!(classify_ext("midi"), DropKind::Project);
        for extension in ["svp", "ixp", "tlp", "tlpx", "vsqx", "vpr", "ust", "musicxml", "mxl", "zip", "uar"] {
            assert_eq!(classify_ext(extension), DropKind::Project, "{extension}");
        }
        assert_eq!(classify_ext("rvp"), DropKind::ProjectOpen);
        for extension in ["txt", "png", "json", "exe", ""] {
            assert_eq!(classify_ext(extension), DropKind::Unsupported, "{extension}");
        }
        // Audio extensions are never mistaken for project files and vice versa.
        assert_ne!(classify_ext("wav"), DropKind::Project);
        assert_ne!(classify_ext("svp"), DropKind::Audio);
    }

    #[test]
    fn sorts_audio_files_by_file_name_and_keeps_other_groups_in_order() {
        let plan = plan([
            PathBuf::from("/music/zeta.wav"),
            PathBuf::from("/music/Alpha.mp3"),
            PathBuf::from("/music/beta.flac"),
            PathBuf::from("/music/alpha.WAV"),
        ]);
        let names: Vec<_> = plan.audio.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(names, ["Alpha.mp3", "alpha.WAV", "beta.flac", "zeta.wav"]);
        assert!(plan.project.is_empty() && plan.unsupported.is_empty());
    }

    #[test]
    fn classifies_filenames_without_extension_and_hidden_files_as_unsupported() {
        assert_eq!(classify(Path::new("wav")), DropKind::Unsupported);
        assert_eq!(classify(Path::new(".mp3")), DropKind::Unsupported);
        assert_eq!(classify(Path::new("song.final.wav")), DropKind::Audio);
        assert_eq!(classify(Path::new("project.final.svp")), DropKind::Project);
    }

    #[test]
    fn mixed_drop_groups_each_kind_and_reports_unsupported_separately() {
        let plan = plan([
            PathBuf::from("/d/second.wav"),
            PathBuf::from("/d/song.svp"),
            PathBuf::from("/d/notes.txt"),
            PathBuf::from("/d/first.wav"),
            PathBuf::from("/d/project.rvp"),
            PathBuf::from("/d/other.mid"),
        ]);
        let audio: Vec<_> = plan.audio.iter().map(|p| p.file_name().unwrap().to_string_lossy().to_string()).collect();
        assert_eq!(audio, ["first.wav", "second.wav"]);
        assert_eq!(plan.project, [PathBuf::from("/d/song.svp"), PathBuf::from("/d/other.mid")]);
        assert_eq!(plan.project_open, [PathBuf::from("/d/project.rvp")]);
        assert_eq!(plan.unsupported, [PathBuf::from("/d/notes.txt")]);
    }

    #[test]
    fn drop_position_uses_arrangement_time_inside_and_project_start_outside() {
        let time = TimeAxis::default();
        let geometry = ArrangementDropGeometry {
            left: 100.0,
            right: 900.0,
            top: 200.0,
            bottom: 500.0,
            view_start: 0.0,
            beat_width: 100.0,
        };
        // x=300 -> beat 2.0 -> seconds according to the project tempo.
        let expected = time.seconds_at(ticks(2.0));
        assert_eq!(drop_onset_seconds(Some((300.0, 300.0)), Some(geometry), None, &time), expected);
        // Outside the arrangement body -> project start.
        for pointer in [(90.0, 300.0), (920.0, 300.0), (300.0, 180.0), (300.0, 520.0)] {
            assert_eq!(drop_onset_seconds(Some(pointer), Some(geometry), None, &time), 0.0);
        }
        assert_eq!(drop_onset_seconds(None, Some(geometry), None, &time), 0.0);
        assert_eq!(drop_onset_seconds(Some((300.0, 300.0)), None, None, &time), 0.0);
        // View scrolled by 4 beats: x=100 is beat 4.
        let scrolled = ArrangementDropGeometry { view_start: 4.0, ..geometry };
        assert_eq!(
            drop_onset_seconds(Some((100.0, 300.0)), Some(scrolled), None, &time),
            time.seconds_at(ticks(4.0))
        );
        // Snapping rounds the beat to the given grid step.
        let snapped = drop_onset_seconds(Some((328.0, 300.0)), Some(geometry), Some(0.5), &time);
        assert_eq!(snapped, time.seconds_at(ticks(2.5)));
    }

    #[test]
    fn plain_text_hover_without_paths_is_not_a_file_drop() {
        assert!(hovered_paths([None, None]).is_empty());
        let paths = hovered_paths([
            None,
            Some(PathBuf::from("")),
            Some(PathBuf::from("/tmp/a.wav")),
            Some(PathBuf::from("/tmp/b.svp")),
        ]);
        assert_eq!(paths, [PathBuf::from("/tmp/a.wav"), PathBuf::from("/tmp/b.svp")]);
    }
}
