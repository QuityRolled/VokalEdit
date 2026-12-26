use crate::{
    app::{App, ExtractNotesPhase},
    ui::theme::*,
};
use eframe::egui::*;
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
    let is_running = matches!(state.phase, ExtractNotesPhase::Running(_));
    if is_running {
        // Keep the elapsed and remaining timers ticking between worker updates.
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
    }
    let can_submit = !is_running && !app.editor.is_editing();
    let width = (ctx.content_rect().width() - 96.0).clamp(280.0, 460.0);

    let modal = Modal::new(Id::new("extract-notes"))
        .frame(
            Frame::new()
                .fill(crate::ui::theme::DIALOG())
                .stroke(Stroke::new(1.0, crate::ui::theme::DIALOG_BORDER()))
                .corner_radius(4)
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
                        ui.label(crate::i18n::t(progress.stage));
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
                    ui.add(
                        ProgressBar::new((progress.percent / 100.0).clamp(0.0, 1.0))
                            .show_percentage(),
                    );
                    ui.label(format!(
                        "{}: {}",
                        crate::i18n::t("Notes"),
                        progress.note_count
                    ));
                    ui.add_space(4.0);
                }
                ExtractNotesPhase::Ready => {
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
                    } else {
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
                    if !state.external || !state.lyrics.trim().is_empty() {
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
                }
            }

            if needs_language && state.error.is_none() {
                ui.weak(crate::i18n::t("Choose a language for the lyrics."));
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
                let accent = accent(ui);
                let confirm = Button::new(RichText::new(crate::i18n::t("OK")).color(CANVAS()));
                submit = super::prompt::action_button(ui, confirm, size, can_submit, accent).clicked();
            });
        });

    if modal.is_top_modal && !modal.any_popup_open {
        cancel |= ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        submit |= can_submit && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter));
    }

    if cancel {
        if is_running {
            state.cancel.store(true, Ordering::Relaxed);
            if state.preview.take().is_some() {
                app.editor.cancel_extracted_preview();
            }
            app.status = crate::i18n::t("Note extraction cancelled").into();
        }
        return;
    }

    if submit && can_submit {
        start_extraction = true;
    }

    app.extract_notes = Some(state);
    if start_extraction {
        app.begin_extract_notes(ctx);
    }
}
