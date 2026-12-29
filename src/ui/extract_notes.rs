use crate::{
    app::{App, ExtractNotesPhase},
    ui::theme::*,
};
use eframe::egui::*;
use rynthvx::audio_analysis::game::{self, ExtractEngine, GameDevice, GameModelVariant};
use rynthvx::audio_analysis::{ExtractAccuracy, ExtractLanguage};
use std::sync::atomic::Ordering;

fn format_clock(secs: u64) -> String {
    if secs >= 3600 {
        format!("{}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
    } else {
        format!("{}:{:02}", secs / 60, secs % 60)
    }
}

fn format_remaining(seconds: f64) -> String {
    format_clock(seconds.max(0.0).ceil() as u64)
}

fn format_elapsed(seconds: f64) -> String {
    format_clock(seconds.max(0.0).floor() as u64)
}

pub fn show(app: &mut App, ctx: &Context) {
    let Some(mut state) = app.extract_notes.take() else {
        return;
    };
    let mut cancel = false;
    let mut submit = false;
    let mut start_extraction = false;
    let mut needs_language = false;
    let mut download_clicked = false;
    let mut compare_clicked = false;
    let mut apply_engine: Option<ExtractEngine> = None;
    let mut close_report = false;
    let mut engine_changed = false;
    let mut model_changed = false;
    let mut device_changed = false;
    let mut threshold_changed = false;
    let is_running = matches!(state.phase, ExtractNotesPhase::Running(_));
    if is_running {
        // Keep the elapsed and remaining timers ticking between worker updates.
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    let can_submit = !is_running && !app.editor.is_editing();
    let width = (ctx.content_rect().width() - 96.0).clamp(280.0, 460.0);
    let game_compiled = game::is_compiled();
    let game_cpu_ok = game::runtime_cpu_supported();
    let game_installed = game::model_installed(state.game_model);
    let game_directml_ok = game::directml_available();
    let game_adapter_name = if game_directml_ok {
        game::directml_device_name()
    } else {
        None
    };
    let (game_backend, game_device_notice) =
        game::resolve_game_backend(state.game_device, game_directml_ok, game_cpu_ok);
    let game_device_label = match game_backend {
        Some(backend) => game::backend_label(backend, game_adapter_name.as_deref()),
        None => crate::i18n::t("SynthV fallback").to_string(),
    };
    let download = app
        .game_download
        .as_ref()
        .map(|job| (job.variant, job.stage(), job.received(), job.total));
    let download_cancel = app.game_download.as_ref().map(|job| std::sync::Arc::clone(&job.cancel));

    let modal = Modal::new(Id::new("extract-notes"))
        .frame(
            Frame::new()
                .fill(crate::ui::theme::DIALOG())
                .stroke(Stroke::new(1.0, crate::ui::theme::DIALOG_BORDER()))
                .corner_radius(crate::ui::theme::PANEL_RADIUS)
                .inner_margin(24),
        )
        .backdrop_color(Color32::from_black_alpha(30))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 12.0;
            ui.label(
                RichText::new(crate::i18n::t("Extract Notes from Audio"))
                    .font(FontId::new(18.0, FontFamily::Name("SectionTitle".into()))),
            );
            ui.label(
                RichText::new(&state.track_name)
                    .size(11.0)
                    .color(MUTED()),
            );

            match &state.phase {
                ExtractNotesPhase::Running(_) => {
                    let progress = &state.progress;
                    let elapsed = if is_running {
                        state
                            .started
                            .map(|started| started.elapsed().as_secs_f64())
                            .unwrap_or(progress.elapsed_seconds)
                    } else {
                        progress.elapsed_seconds
                    };
                    // Recompute from the live elapsed time, so the estimate never freezes
                    // at the value of an earlier worker update.
                    let remaining =
                        rynthvx::audio_analysis::estimate_remaining(progress.percent, elapsed);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if state.compare {
                            crate::i18n::t("Comparing engines...")
                        } else {
                            crate::i18n::t(progress.stage)
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if let Some(eta) = remaining {
                                ui.label(format!(
                                    "{}: {}",
                                    crate::i18n::t("Remaining"),
                                    format_remaining(eta)
                                ));
                                ui.add_space(10.0);
                            }
                            ui.label(format!(
                                "{}: {}",
                                crate::i18n::t("Running time"),
                                format_elapsed(elapsed)
                            ));
                        });
                    });
                    let fraction = (progress.percent / 100.0).clamp(0.0, 1.0);
                    let width = ui.available_width();
                            progress_bar(ui, fraction, width);
                    ui.label(format!("{}%", (fraction * 100.0).round() as u32));
                    ui.label(format!(
                        "{}: {}",
                        crate::i18n::t("Notes"),
                        progress.note_count
                    ));
                    ui.add_space(4.0);
                }
                ExtractNotesPhase::Ready => {
                    if !state.external {
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::t("Engine"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                crate::ui::theme::dropdown("extract-notes-engine")
                                    .width(180.0)
                                    .selected_text(crate::i18n::t(state.engine.label()))
                                    .show_ui(ui, |ui| {
                                        for engine in ExtractEngine::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut state.engine,
                                                    engine,
                                                    crate::i18n::t(engine.label()),
                                                )
                                                .changed()
                                            {
                                                engine_changed = true;
                                            }
                                        }
                                    });
                            });
                        });
                    }

                    if state.external {
                        let label = ui.label(crate::i18n::t("Lyrics (Optional)"));
                        ui.add(
                            TextEdit::multiline(&mut state.lyrics)
                                .desired_width(f32::INFINITY)
                                .desired_rows(2),
                        )
                        .labelled_by(label.id);
                        ui.checkbox(
                            &mut state.snap,
                            crate::i18n::t("Snap Nearby Note Boundaries to 1/32 Beat"),
                        );
                    } else if state.engine == ExtractEngine::Game {
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::t("Model"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                crate::ui::theme::dropdown("extract-notes-game-model")
                                    .width(200.0)
                                    .selected_text(crate::i18n::t(state.game_model.label()))
                                    .show_ui(ui, |ui| {
                                        for variant in GameModelVariant::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut state.game_model,
                                                    variant,
                                                    crate::i18n::t(variant.label()),
                                                )
                                                .changed()
                                            {
                                                model_changed = true;
                                            }
                                        }
                                    });
                            });
                        });
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::t("Compute"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                crate::ui::theme::dropdown("extract-notes-game-device")
                                    .width(180.0)
                                    .selected_text(crate::i18n::t(state.game_device.label()))
                                    .show_ui(ui, |ui| {
                                        for device in GameDevice::ALL {
                                            if ui
                                                .selectable_value(
                                                    &mut state.game_device,
                                                    device,
                                                    crate::i18n::t(device.label()),
                                                )
                                                .changed()
                                            {
                                                device_changed = true;
                                            }
                                        }
                                    });
                            });
                        });
                        ui.label(
                            RichText::new(format!(
                                "{}: {}",
                                crate::i18n::t("Compute unit"),
                                game_device_label
                            ))
                            .size(11.0)
                            .color(MUTED()),
                        );
                        if let Some(notice) = game_device_notice {
                            ui.label(
                                RichText::new(crate::i18n::t(notice))
                                    .size(11.0)
                                    .color(Color32::from_rgb(232, 147, 127)),
                            );
                        }
                        if matches!(game_backend, Some(game::GameBackend::DirectMl))
                            && let Some(warning) = game::gpu_memory_warning(state.game_model)
                        {
                            ui.label(
                                RichText::new(crate::i18n::t(warning))
                                    .size(11.0)
                                    .color(Color32::from_rgb(232, 147, 127)),
                            );
                        }
                        ui.label(
                            RichText::new(if game_installed {
                                crate::i18n::t("GAME model installed")
                            } else {
                                crate::i18n::t("GAME model not installed")
                            })
                            .size(11.0)
                            .color(if game_installed { MUTED() } else { Color32::from_rgb(232, 147, 127) }),
                        );
                        if let Some((variant, stage, received, total)) = download {
                            let fraction = if total > 0 { (received as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
                            ui.label(format!(
                                "{} ({}) {} / {}",
                                crate::i18n::t(stage.label()),
                                crate::i18n::t(variant.label()),
                                format_bytes(received),
                                format_bytes(total),
                            ));
                            let width = ui.available_width();
                            progress_bar(ui, fraction, width);
                            ui.label(format!("{}%", (fraction * 100.0).round() as u32));
                            if ui.button(crate::i18n::t("Cancel download")).clicked()
                                && let Some(flag) = &download_cancel
                            {
                                flag.store(true, Ordering::Relaxed);
                            }
                        } else if ui
                            .button(crate::i18n::t("Download GAME models"))
                            .clicked()
                        {
                            download_clicked = true;
                        }
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::t("Note Presence Threshold"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let mut percent = (state.game_presence_threshold * 100.0).round() as i32;
                                if ui
                                    .add(Slider::new(&mut percent, 0..=100).suffix("%").integer())
                                    .changed()
                                {
                                    state.game_presence_threshold = (percent as f32 / 100.0).clamp(0.0, 1.0);
                                    threshold_changed = true;
                                }
                            });
                        });
                        ui.checkbox(
                            &mut state.options.transfer_pitch,
                            crate::i18n::t("Transfer pitch onto converted notes"),
                        );
                        if !game_compiled {
                            ui.label(
                                RichText::new(crate::i18n::t(game::missing_build_message()))
                                    .size(11.0)
                                    .color(Color32::from_rgb(232, 147, 127)),
                            );
                        } else if !game_installed && download.is_none() {
                            ui.weak(crate::i18n::t("Download the GAME model to use this engine."));
                        }
                    } else {
                        ui.label(crate::i18n::t("Audio2Score Model Folder"));
                        ui.horizontal(|ui| {
                            if ui.button(crate::i18n::t("Choose Folder")).clicked() {
                                let mut dialog = rfd::FileDialog::new();
                                if let Some(path) = &app.preferences.audio2score_model_directory {
                                    dialog = dialog.set_directory(path);
                                }
                                if let Some(path) = dialog.pick_folder() {
                                    app.preferences.audio2score_model_directory = Some(path);
                                    state.error = None;
                                }
                            }
                            if app.preferences.audio2score_model_directory.is_some()
                                && ui.button(crate::i18n::t("Reset")).clicked()
                            {
                                app.preferences.audio2score_model_directory = None;
                                state.error = None;
                            }
                        });
                        ui.weak(app.preferences.audio2score_model_directory.as_deref()
                            .map(|path| path.display().to_string())
                            .unwrap_or_else(|| crate::i18n::t("Auto").to_owned()));
                        ui.weak("audio2score.dnni + audio2score-b.bin");
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::t("Note Detection Sensitivity"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add(
                                    Slider::new(&mut state.options.onset_sensitivity, 0..=100)
                                        .suffix("%")
                                        .integer(),
                                );
                            });
                        });

                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::t("Detail"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.add(
                                    Slider::new(&mut state.options.detail, 0..=100)
                                        .suffix("%")
                                        .integer(),
                                );
                            });
                        });

                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::t("Accuracy"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                crate::ui::theme::dropdown("extract-notes-accuracy")
                                    .width(150.0)
                                    .selected_text(crate::i18n::t(state.options.accuracy.label()))
                                    .show_ui(ui, |ui| {
                                        for preset in ExtractAccuracy::CHOICES {
                                            ui.selectable_value(
                                                &mut state.options.accuracy,
                                                preset,
                                                crate::i18n::t(preset.label()),
                                            );
                                        }
                                    });
                            });
                        });

                        ui.checkbox(
                            &mut state.options.transfer_pitch,
                            crate::i18n::t("Transfer pitch onto converted notes"),
                        );
                        ui.checkbox(
                            &mut state.options.pitch_correction,
                            crate::i18n::t("Round pitch to the nearest semitone"),
                        );
                        ui.checkbox(
                            &mut state.options.enable_lyrics,
                            crate::i18n::t("Phonetic lyrics transcription"),
                        );
                    }

                    // The external aligner needs a named language for lyrics, and
                    // has nothing to detect without them.
                    if state.engine == ExtractEngine::Game
                        || !state.external
                        || !state.lyrics.trim().is_empty()
                    {
                        needs_language =
                            state.external && state.options.language == ExtractLanguage::Auto;
                        ui.horizontal(|ui| {
                            ui.label(crate::i18n::t("Language"));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                crate::ui::theme::dropdown("extract-notes-language")
                                    .width(150.0)
                                    .selected_text(if needs_language {
                                        crate::i18n::t("Not Specified")
                                    } else {
                                        crate::i18n::t(state.options.language.label())
                                    })
                                    .show_ui(ui, |ui| {
                                        for lang in ExtractLanguage::CHOICES {
                                            if !state.external || lang != ExtractLanguage::Auto {
                                                ui.selectable_value(
                                                    &mut state.options.language,
                                                    lang,
                                                    crate::i18n::t(lang.label()),
                                                );
                                            }
                                        }
                                    });
                            });
                        });
                    }

                    if !state.external {
                        let can_compare = game_compiled && game_backend.is_some() && game_installed && can_submit;
                        ui.add_enabled_ui(can_compare, |ui| {
                            if ui.button(crate::i18n::t("Compare engines")).clicked() {
                                compare_clicked = true;
                            }
                        });
                    }
                }
            }

            if needs_language && state.error.is_none() {
                ui.weak(crate::i18n::t("Choose a language for the lyrics."));
            }

            if let Some(notice) = &state.notice {
                ui.label(
                    RichText::new(crate::i18n::message(notice))
                        .size(11.0)
                        .color(Color32::from_rgb(232, 147, 127)),
                );
            }

            if let Some(error) = &state.error {
                ui.label(
                    RichText::new(crate::i18n::message(error))
                        .color(Color32::from_rgb(232, 147, 127)),
                );
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let size = vec2((ui.available_width() - 10.0) / 2.0, 34.0);
                cancel = ui.add_sized(size, Button::new(crate::i18n::t("CANCEL"))).clicked();
                ui.add_space(2.0);
                submit = gradient_button(ui, &crate::i18n::t("OK"), size, can_submit).clicked();
            });
        });

    // Comparison report dialog: read-only, with an option to apply either result.
    if let Some(report) = &state.comparison {
        let report_modal = Modal::new(Id::new("extract-compare-report"))
            .frame(
                Frame::new()
                    .fill(crate::ui::theme::DIALOG())
                    .stroke(Stroke::new(1.0, crate::ui::theme::DIALOG_BORDER()))
                    .corner_radius(crate::ui::theme::PANEL_RADIUS)
                    .inner_margin(24),
            )
            .backdrop_color(Color32::from_black_alpha(40))
            .show(ctx, |ui| {
                ui.set_width((width + 140.0).min(ctx.content_rect().width() - 48.0).max(320.0));
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.label(
                    RichText::new(crate::i18n::t("Engine Comparison"))
                        .font(FontId::new(18.0, FontFamily::Name("SectionTitle".into()))),
                );
                ui.label(RichText::new(crate::i18n::t("The project is not changed until you apply a result.")).size(11.0).color(MUTED()));
                Grid::new("extract-compare-grid")
                    .num_columns(3)
                    .striped(true)
                    .spacing([18.0, 6.0])
                    .show(ui, |ui| {
                        ui.strong("");
                        ui.strong(format!("{} · {}", crate::i18n::t("SynthV audio2score"), report.synthv_device_label));
                        ui.strong(format!("{} · {}", crate::i18n::t("GAME"), report.game_device_label));
                        ui.end_row();
                        ui.label(crate::i18n::t("Note count"));
                        ui.label(format!("{}", report.synthv_note_count));
                        ui.label(format!("{}", report.game_note_count));
                        ui.end_row();
                        ui.label(crate::i18n::t("Average note length"));
                        ui.label(format!("{:.3} s", report.synthv_average_seconds));
                        ui.label(format!("{:.3} s", report.game_average_seconds));
                        ui.end_row();
                        ui.label(crate::i18n::t("Starts > 50 ms apart"));
                        ui.label("-");
                        ui.label(format!("{}", report.onset_mismatch_50ms));
                        ui.end_row();
                        ui.label(crate::i18n::t("Pitch > 50 cents apart"));
                        ui.label("-");
                        ui.label(format!("{}", report.pitch_mismatch_50cents));
                        ui.end_row();
                        ui.label(crate::i18n::t("Time"));
                        ui.label(format!("{:.0} ms ({})", report.synthv_elapsed_ms, report.synthv_device_label));
                        ui.label(format!("{:.0} ms ({})", report.game_elapsed_ms, report.game_device_label));
                        ui.end_row();
                    });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(crate::i18n::t("Apply SynthV result")).clicked() {
                        apply_engine = Some(ExtractEngine::SynthV);
                    }
                    if ui.button(crate::i18n::t("Apply GAME result")).clicked() {
                        apply_engine = Some(ExtractEngine::Game);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button(crate::i18n::t("Close")).clicked() {
                            close_report = true;
                        }
                    });
                });
            });
        let _ = report_modal;
    }

    if modal.is_top_modal && !modal.any_popup_open && state.comparison.is_none() {
        cancel |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        submit |= can_submit && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    }

    if cancel {
        if is_running {
            state.cancel.store(true, Ordering::Relaxed);
            if state.preview.take().is_some() {
                app.editor.cancel_extracted_preview();
            }
            if state.compare {
                state.compare = false;
                state.phase = ExtractNotesPhase::Ready;
                app.extract_notes = Some(state);
            } else {
                app.status = crate::i18n::t("Note extraction cancelled").into();
            }
        } else if state.comparison.take().is_some() {
            app.extract_notes = Some(state);
        }
        return;
    }

    if submit && can_submit {
        start_extraction = true;
    }

    if engine_changed {
        app.preferences.extract_engine = state.engine;
    }
    if model_changed {
        app.preferences.game_model = state.game_model;
    }
    if device_changed {
        app.preferences.game_device = state.game_device;
        state.notice = None;
    }
    if threshold_changed {
        app.preferences.game_presence_threshold = state.game_presence_threshold;
    }
    if close_report {
        state.comparison = None;
    }

    app.extract_notes = Some(state);
    if let Some(engine) = apply_engine {
        app.apply_comparison(engine);
        return;
    }
    if download_clicked {
        let variant = app.extract_notes.as_ref().map_or(GameModelVariant::Medium, |state| state.game_model);
        app.start_game_download(variant, ctx);
    }
    if compare_clicked {
        app.begin_compare_engines(ctx);
        return;
    }
    if start_extraction {
        app.begin_extract_notes(ctx);
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else if bytes >= 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}
