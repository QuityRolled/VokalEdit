use super::{App, MidiImportMode};
use crate::{editor::Editor, ui};
use eframe::egui::Context;
use rynthv::{
    midi::OverlapHandling,
    project_import::Imported,
    storage::{ProjectFormat, Sv1MigrationOptions, apply_sv1_migration},
};
use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, TryRecvError},
};

enum Phase {
    Loading(Receiver<Result<(Imported, Option<PathBuf>), String>>),
    Sv1Migration {
        imported: Imported,
        saved_path: Option<PathBuf>,
        options: Sv1MigrationOptions,
        is_native_svp: bool,
    },
    Cleanup {
        imported: Imported,
        saved_path: Option<PathBuf>,
        handling: Option<OverlapHandling>,
    },
}

pub(super) struct Import {
    source: PathBuf,
    mode: MidiImportMode,
    phase: Phase,
    revision: u64,
    mark_imported_on_open: bool,
}

impl Import {
    pub(super) fn has_dialog(&self) -> bool {
        !matches!(self.phase, Phase::Loading(_))
    }
}

impl App {
    pub(super) fn project_import_has_dialog(&self) -> bool {
        self.project_import
            .as_ref()
            .is_some_and(Import::has_dialog)
    }

    pub(super) fn queue_sv1_open(&mut self, path: PathBuf, project: crate::model::Project, version: i32) {
        self.project_import = Some(Import {
            source: path.clone(),
            mode: MidiImportMode::NewProject,
            phase: Phase::Sv1Migration {
                imported: Imported {
                    project,
                    assets: Vec::new(),
                    source: path,
                    svp_source_version: Some(version),
                },
                saved_path: None,
                options: Sv1MigrationOptions::default(),
                is_native_svp: true,
            },
            revision: self.editor.revision,
            mark_imported_on_open: false,
        });
    }

    pub(super) fn begin_project_import(&mut self, path: PathBuf, mode: MidiImportMode, ctx: &Context) {
        if self.project_import.is_some() {
            self.error = Some(crate::i18n::t("已有工程正在导入。").into());
            return;
        }
        let (tx, rx) = mpsc::channel();
        let source = path.clone();
        let wake = ctx.clone();
        match std::thread::Builder::new()
            .name("project-import".into())
            .spawn(move || {
                let _ = tx.send(rynthv::project_import::convert(&source).map(|p| (p, None)));
                wake.request_repaint();
            }) {
            Ok(_) => {
                self.project_import = Some(Import {
                    source: path,
                    mode,
                    phase: Phase::Loading(rx),
                    revision: self.editor.revision,
                    mark_imported_on_open: true,
                });
                self.status = crate::i18n::t("正在导入工程…").into();
            }
            Err(e) => self.error = Some(crate::lformat!("无法启动工程导入：{e}")),
        }
    }

    pub(super) fn poll_project_import(&mut self, ctx: &Context) {
        let Some(import) = self.project_import.take() else {
            return;
        };
        let rx = match import.phase {
            Phase::Loading(rx) => rx,
            other => {
                self.project_import = Some(Import {
                    phase: other,
                    ..import
                });
                return;
            }
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                self.project_import = Some(Import {
                    phase: Phase::Loading(rx),
                    ..import
                });
                return;
            }
            Err(TryRecvError::Disconnected) => Err(crate::i18n::t("工程导入线程意外停止。").into()),
        };
        let (mut converted, path) = match result {
            Ok(r) => r,
            Err(e) => {
                self.status.clear();
                self.error = Some(e);
                return;
            }
        };
        if matches!(import.mode, MidiImportMode::NewProject) && self.editor.revision != import.revision {
            self.status.clear();
            self.error = Some(
                crate::i18n::t(
                    "导入期间当前工程已更改，已保留当前工程。请保存后重新打开要导入的文件。",
                )
                .into(),
            );
            return;
        }
        if !converted.assets.is_empty() {
            let Some(destination) = rfd::FileDialog::new()
                .set_title(crate::i18n::t("选择导入工程与音频的保存文件夹"))
                .pick_folder()
            else {
                self.status = crate::i18n::t("已取消导入").into();
                return;
            };
            let (tx, rx) = mpsc::channel();
            let wake = ctx.clone();
            let new_project = import.mode == MidiImportMode::NewProject;
            match std::thread::Builder::new()
                .name("project-audio-extract".into())
                .spawn(move || {
                    let result = (|| {
                        let folder = converted.extract(&destination)?;
                        if !new_project {
                            return Ok((converted, None));
                        }
                        let stem = converted.source.file_stem().unwrap_or_default();
                        let path = folder.join(format!("{}.rvp", stem.to_string_lossy()));
                        crate::storage::save(&path, &converted.project)?;
                        Ok((converted, Some(path)))
                    })();
                    let _ = tx.send(result);
                    wake.request_repaint();
                }) {
                Ok(_) => {
                    self.project_import = Some(Import {
                        phase: Phase::Loading(rx),
                        ..import
                    });
                }
                Err(e) => self.error = Some(crate::lformat!("无法启动音频解压：{e}")),
            }
            return;
        }

        let is_native_svp = matches!(
            ProjectFormat::from_path(&import.source),
            Some(ProjectFormat::Rvp | ProjectFormat::Svp)
        );
        self.advance_project_import(
            import.source,
            import.mode,
            import.mark_imported_on_open,
            converted,
            path,
            is_native_svp,
            true,
            true,
        );
    }

    pub(super) fn project_import_dialogs(&mut self, ctx: &Context) {
        let Some(import) = self.project_import.take() else {
            return;
        };
        match import.phase {
            Phase::Sv1Migration {
                mut imported,
                saved_path,
                mut options,
                is_native_svp,
            } => match ui::sv1_migration::dialog(ctx, &mut options) {
                Some(ui::sv1_migration::ConversionAction::ApplyChanges) => {
                    let source_version = imported.svp_source_version.unwrap_or(179);
                    apply_sv1_migration(&mut imported.project, source_version, options);
                    self.advance_project_import(
                        import.source,
                        import.mode,
                        import.mark_imported_on_open,
                        imported,
                        saved_path,
                        is_native_svp,
                        false,
                        true,
                    );
                }
                Some(ui::sv1_migration::ConversionAction::ImportWithoutChanges) => {
                    self.advance_project_import(
                        import.source,
                        import.mode,
                        import.mark_imported_on_open,
                        imported,
                        saved_path,
                        is_native_svp,
                        false,
                        true,
                    );
                }
                Some(ui::sv1_migration::ConversionAction::Cancel) => {
                    self.status.clear();
                }
                None => {
                    self.project_import = Some(Import {
                        phase: Phase::Sv1Migration {
                            imported,
                            saved_path,
                            options,
                            is_native_svp,
                        },
                        ..import
                    });
                }
            },
            Phase::Cleanup {
                mut imported,
                saved_path,
                mut handling,
            } => match ui::midi_import::cleanup::dialog(
                ctx,
                "project-import-cleanup",
                "Import Project",
                None,
                &mut handling,
            ) {
                Some(true) => {
                    if handling.unwrap_or(OverlapHandling::Manual) == OverlapHandling::Automatic {
                        crate::editor::cleanup_project(&mut imported.project);
                    }
                    self.finalize_project_import(
                        import.source,
                        import.mode,
                        import.mark_imported_on_open,
                        imported,
                        saved_path,
                    );
                }
                Some(false) => {
                    self.status = crate::i18n::t("已取消导入").into();
                }
                None => {
                    self.project_import = Some(Import {
                        phase: Phase::Cleanup {
                            imported,
                            saved_path,
                            handling,
                        },
                        ..import
                    });
                }
            },
            Phase::Loading(rx) => {
                self.project_import = Some(Import {
                    phase: Phase::Loading(rx),
                    ..import
                });
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn advance_project_import(
        &mut self,
        source: PathBuf,
        mode: MidiImportMode,
        mark_imported_on_open: bool,
        imported: Imported,
        saved_path: Option<PathBuf>,
        is_native_svp: bool,
        check_sv1: bool,
        check_cleanup: bool,
    ) {
        if check_sv1 && imported.needs_sv1_migration() {
            self.project_import = Some(Import {
                source,
                mode,
                phase: Phase::Sv1Migration {
                    imported,
                    saved_path,
                    options: Sv1MigrationOptions::default(),
                    is_native_svp,
                },
                revision: self.editor.revision,
                mark_imported_on_open,
            });
            return;
        }
        if check_cleanup && !is_native_svp && crate::editor::project_needs_cleanup(&imported.project)
        {
            self.project_import = Some(Import {
                source,
                mode,
                phase: Phase::Cleanup {
                    imported,
                    saved_path,
                    handling: Some(OverlapHandling::Automatic),
                },
                revision: self.editor.revision,
                mark_imported_on_open,
            });
            return;
        }
        self.finalize_project_import(source, mode, mark_imported_on_open, imported, saved_path);
    }

    fn finalize_project_import(
        &mut self,
        source: PathBuf,
        mode: MidiImportMode,
        mark_imported_on_open: bool,
        converted: Imported,
        saved_path: Option<PathBuf>,
    ) {
        match mode {
            MidiImportMode::NewProject => {
                self.scripts.stop();
                self.synthesis.reset_project();
                self.rocoflex.clear();
                self.editor = Editor::new(converted.project);
                self.restore_transport_choices();
                if saved_path.is_none() && mark_imported_on_open {
                    self.editor.mark_imported();
                }
                self.preferences.remember_project(&source);
                self.path = saved_path.or_else(|| Some(source.clone()));
                self.gesture = None;
                self.group_gesture = None;
                self.audio_drag = None;
                self.audio_import = None;
                self.piano_anchor = ui::piano::AnchorSelection::default();
                self.parameter_lane = Default::default();
                self.phoneme_focus = None;
                self.view_pan = ui::view_pan::ViewPan::default();
                self.rename = None;
                self.time_edit = None;
                self.bpm_edit = None;
                self.lyric = None;
                self.fill_lyrics = None;
                self.modify_dialog = None;
            }
            MidiImportMode::Tracks => self.editor.import_project_tracks(converted.project),
        }

        self.piano_collapsed = false;
        self.view.arrangement_collapsed = false;
        if let Some(first) = self.editor.notes().first() {
            let reference = self.editor.active_ref();
            let offset = reference.map_or(0, |r| r.blick_offset);
            let pitch = first.pitch + reference.map_or(0, |r| r.pitch_offset);
            let start = crate::model::beats(first.onset + offset).floor().max(0.0);
            self.view.piano.start = start;
            self.view.arrangement.start = start;
            self.view.top_pitch = (pitch + 9).clamp(12, 127) as f32;
        } else if let Some(clip) = self.editor.current_track().audio_clip() {
            self.view.arrangement.start = crate::model::beats(
                self.editor.project.time.position_at(clip.onset_seconds),
            )
            .max(0.0);
        }
        self.status = if mark_imported_on_open {
            crate::lformat!(
                "已导入 {}",
                source.file_name().unwrap_or_default().to_string_lossy()
            )
        } else {
            String::new()
        };
    }
}
