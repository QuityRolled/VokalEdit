use super::widgets::*;
use crate::{app::App, ui::state::Column};
use eframe::egui::*;

pub(super) fn general(app: &mut App, ui: &mut Ui) {
    toggle(ui, crate::i18n::t("Enable local agent bridge"), &mut app.preferences.agent_bridge);
    row(ui, crate::i18n::t("Interface Language"), |ui| {
        crate::ui::theme::dropdown("interface-language").width(ui.available_width())
            .selected_text(app.preferences.language.name()).show_ui(ui,|ui| {
                for language in crate::i18n::Language::ALL {
                    if ui.selectable_value(&mut app.preferences.language,language,language.name()).changed() {
                        crate::i18n::set_language(language);
                    }
                }
            });
    });
    row(ui, crate::i18n::t("Default initial track"), |ui| {
        crate::ui::theme::dropdown("default-initial-track")
            .width(ui.available_width())
            .selected_text(crate::i18n::t(if app.preferences.default_instrument_track { "Instrument Track" } else { "Voice track" }))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut app.preferences.default_instrument_track, false, crate::i18n::t("Voice track"));
                ui.selectable_value(&mut app.preferences.default_instrument_track, true, crate::i18n::t("Instrument Track"));
            });
    });
    row(ui, crate::i18n::t("Interface Scaling"), |ui| {
        let id = ui.make_persistent_id("zoom-draft");
        let mut percent = ui
            .ctx()
            .data_mut(|data| data.get_temp::<f32>(id))
            .unwrap_or(app.preferences.zoom * 100.0);
        let response = crate::ui::slider::value(ui,"zoom",&mut percent,25.,200.,super::Preferences::default().zoom*100.,5.,"%");
        if response.drag_stopped() || response.changed() && !response.dragged() {
            app.preferences.zoom = percent / 100.0;
        }
        if response.dragged() {
            ui.ctx().data_mut(|data| data.insert_temp(id, percent));
        } else {
            ui.ctx().data_mut(|data| data.remove::<f32>(id));
        }
    });
    fixed(
        ui,
        crate::i18n::t("Graphics Rendering"),
        "Direct3D 12",
        crate::i18n::t("GPU rendering is active; switching rendering backends is not implemented"),
    );
    section(ui, crate::i18n::t("Help and Guidance"));
    toggle(ui, crate::i18n::t("Show Status Bar"), &mut app.preferences.show_status_bar);
    toggle(ui, crate::i18n::t("Show Control Hints"), &mut app.preferences.control_hints);
    section(ui, crate::i18n::t("Workspace"));
    row(ui, crate::i18n::t("Tool Panel Width"), |ui| {
        crate::ui::slider::value(ui,"panel-width",&mut app.view.panel_width,140.,420.,crate::ui::state::ViewState::default().panel_width,1.," px");
    });
    row(ui, crate::i18n::t("Layout"), |ui| {
        if ui.button(crate::i18n::t("Reset Workspace Layout")).clicked() {
            app.view = Default::default();
        }
    });
    section(ui, "Rocoflex");
    row(ui, crate::i18n::t("ROCOFLEX_EXECUTABLE"), |ui| {
        let status = crate::ui::rocoflex::status(app).to_owned();
        if ui.button(crate::i18n::t("ROCOFLEX_BROWSE")).clicked() {
            crate::ui::rocoflex::choose_executable(app, ui.ctx());
        }
        if ui.add_enabled(crate::ui::rocoflex::can_unload(app), Button::new(crate::i18n::t("ROCOFLEX_UNLOAD"))).clicked() {
            crate::ui::rocoflex::unload(app, ui.ctx());
        }
        ui.add(Label::new(status).truncate());
    });
    if let Some(error) = crate::ui::rocoflex::diagnostic(app) {
        ui.label(RichText::new(crate::i18n::message(error)).color(crate::ui::theme::MUTED()));
    }
}

pub(super) fn editing(app: &mut App, ui: &mut Ui) {
    section(ui, crate::i18n::t("Parameter Display"));
    let mut settings = app.synthesis.library.settings.experiments;
    let before = settings;
    toggle(ui, crate::i18n::t("Double expression display range"), &mut settings.extended_expression);
    if settings != before {
        app.synthesis.set_experiments(settings);
    }
    section(ui, crate::i18n::t("Piano Roll"));
    row(ui, crate::i18n::t("Semitone Row Height"), |ui| {
        crate::ui::slider::value(ui,"row-height",&mut app.view.row_height,
            f64::from(crate::ui::piano::zoom::MIN_ROW_HEIGHT),f64::from(crate::ui::piano::zoom::MAX_ROW_HEIGHT),
            crate::ui::piano::zoom::DEFAULT_ROW_HEIGHT,2.," px");
    });
    toggle(ui, crate::i18n::t("Snap Notes to Grid"), &mut app.view.snap);
    row(ui, crate::i18n::t("Grid Resolution"), |ui| {
        crate::ui::theme::dropdown("settings-grid")
            .width(ui.available_width())
            .selected_text(crate::lformat!("1/{} note", app.view.grid))
            .show_ui(ui, |ui| {
                for value in [4, 8, 16, 32, 64, 128] {
                    ui.selectable_value(&mut app.view.grid, value, crate::lformat!("1/{value} note"));
                }
            });
    });
    toggle(ui, crate::i18n::t("Triplet Grid"), &mut app.view.triplet);
    toggle(
        ui,
        crate::i18n::t("Prevent Note Overlap During Dragging/Note Creation"),
        &mut app.preferences.prevent_note_overlap_drag,
    );
    toggle_hint(
        ui,
        crate::i18n::t("Prevent Note Overlap During Resizing"),
        Some(crate::i18n::t(
            "Automatically resize the neighboring note when you extend the head or tail of a note, to prevent notes from overlapping.",
        )),
        &mut app.preferences.prevent_note_overlap_resize,
    );
    section(ui, crate::i18n::t("Display"));
    toggle(ui, crate::i18n::t("Show Pitch Curve"), &mut app.show_pitch);
    toggle(ui, crate::i18n::t("Show Waveform"), &mut app.show_waveform);
    toggle(ui, crate::i18n::t("Arrangement Above Piano Roll"), &mut app.view.arrangement_first);
    toggle(ui, crate::i18n::t("Show Tempo and Time Signature Tracks"), &mut app.show_time_tracks);
    toggle_hint(
        ui,
        crate::i18n::t("Show Silence Indicators"),
        Some(crate::i18n::t(
            "Highlight the small gaps between notes to make them easier to spot.",
        )),
        &mut app.preferences.show_silence_indicators,
    );
    toggle(ui, crate::i18n::t("Automatically Detect Tempo After Importing Audio"), &mut app.preferences.auto_detect_tempo);
    section(ui, crate::i18n::t("Decorations"));
    toggle(ui, crate::i18n::t("Show Character Image"), &mut app.preferences.display_background_image);
    row(ui, crate::i18n::t("Image Transparency"), |ui| {
        let mut percent=app.preferences.background_transparency*100.;
        if crate::ui::slider::value(ui,"artwork-opacity",&mut percent,0.,100.,super::Preferences::default().background_transparency*100.,10.,"%").changed() {
            app.preferences.background_transparency=percent/100.;
        }
    });
}

pub(super) fn rendering(app: &mut App, ui: &mut Ui) {
    use crate::synthesis::disk_cache::{self, MAX_CACHE_GB_SLIDER, MAX_RENDER_THREADS, RenderCacheLevel};
    use std::time::{Duration, Instant};

    toggle_hint(
        ui,
        crate::i18n::t("Show Animated Rendering Status"),
        Some(crate::i18n::t(
            "Visualize the current rendering status by displaying an indicator and the progress on note groups and time axis.",
        )),
        &mut app.preferences.show_rendering_animation,
    );
    row_with_hint(
        ui,
        crate::i18n::t("Number of Threads Used for Rendering"),
        Some(crate::i18n::t("Set the number of CPU threads used for rendering.")),
        |ui| {
            let mut value = app.preferences.render_threads as f64;
            let output = crate::ui::slider::Slider::new(
                ui.make_persistent_id("render-threads"),
                "",
                value,
                0.0,
                MAX_RENDER_THREADS as f64,
                0.0,
            )
            .step(1.0)
            .numeric(true)
            .live()
            .format(&|v| {
                let rounded = v.round() as usize;
                if rounded == 0 {
                    crate::i18n::t("Auto").into()
                } else {
                    rounded.to_string()
                }
            })
            .show(ui);
            if let Some(change) = output.change {
                value = change.value.round().clamp(0.0, MAX_RENDER_THREADS as f64);
                app.preferences.render_threads = value as usize;
            }
            Some(output.response)
        },
    );

    section(ui, crate::i18n::t("Render Cache"));
    description(
        ui,
        crate::i18n::t(
            "Render Cache stores synthesized phoneme, pitch and audio data on the disk to speed up re-opening projects and reduce memory usage. The cache for all projects are stored in a central location and can grow over time.",
        ),
    );

    let size_id = Id::new("settings-render-cache-size");
    let now = Instant::now();
    let size_bytes = ui
        .ctx()
        .data(|data| data.get_temp::<(u64, Instant)>(size_id))
        .filter(|(_, sampled_at)| now.duration_since(*sampled_at) < Duration::from_secs(1))
        .map(|(bytes, _)| bytes)
        .unwrap_or_else(|| {
            let bytes = app.synthesis.render_cache_size_bytes();
            ui.ctx().data_mut(|data| data.insert_temp(size_id, (bytes, now)));
            bytes
        });

    row(
        ui,
        &format!("{}: {}", crate::i18n::t("Current cache size"), format_cache_size(size_bytes)),
        |ui| {
            if ui.button(crate::i18n::t("Clear Render Cache")).clicked() {
                app.confirm_clear_cache = true;
                ui.ctx().data_mut(|data| data.remove::<(u64, Instant)>(size_id));
            }
        },
    );
    let location_label = disk_cache::root_dir()
        .map(|root| format!("{}: {}", crate::i18n::t("Cache location"), root.display()))
        .unwrap_or_else(|| crate::i18n::t("Cache location").to_owned());
    row(ui, &location_label, |ui| {
        if ui.button(crate::i18n::t("Change Cache Location...")).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_title(crate::i18n::t("Change Cache Location..."))
                .pick_folder()
        {
            app.preferences.render_cache_location = Some(path);
            ui.ctx().data_mut(|data| data.remove::<(u64, Instant)>(size_id));
        }
        if app.preferences.render_cache_location.is_some()
            && ui.button(crate::i18n::t("Reset")).clicked()
        {
            app.preferences.render_cache_location = None;
            ui.ctx().data_mut(|data| data.remove::<(u64, Instant)>(size_id));
        }
    });

    row(ui, crate::i18n::t("Maximum Cache Size"), |ui| {
        let mut value = app.preferences.render_cache_max_gb as f64;
        let output = crate::ui::slider::Slider::new(
            ui.make_persistent_id("render-cache-max-gb"),
            "",
            value,
            0.0,
            MAX_CACHE_GB_SLIDER as f64,
            disk_cache::DEFAULT_CACHE_MAX_GB as f64,
        )
        .step(1.0)
        .numeric(true)
        .live()
        .format(&|v| {
            let gb = v.round() as usize;
            if gb == 0 {
                crate::i18n::t("Unlimited").into()
            } else {
                format!("{gb} GB")
            }
        })
        .show(ui);
        if let Some(change) = output.change {
            value = change.value.round().clamp(0.0, MAX_CACHE_GB_SLIDER as f64);
            app.preferences.render_cache_max_gb = value as usize;
        }
    });
    description(
        ui,
        crate::i18n::t(
            "Caches of projects that are not currently open are deleted at startup, least recently used first, until the total is within this limit.",
        ),
    );

    row(ui, crate::i18n::t("Render Cache Level"), |ui| {
        ComboBox::from_id_salt("render-cache-level")
            .width(ui.available_width())
            .selected_text(app.preferences.render_cache_level.label())
            .show_ui(ui, |ui| {
                for level in RenderCacheLevel::ALL {
                    ui.selectable_value(
                        &mut app.preferences.render_cache_level,
                        level,
                        level.label(),
                    );
                }
            });
    });

    section(ui, crate::i18n::t("Live Preview"));
    description(
        ui,
        crate::i18n::t(
            "Live Preview is for continuously re-rendering and visualizing the pitch when you modify a parameter or control point by dragging or freehand drawing. While offering quick visual feedback, it may cause performance issues when the area being modified is large. The following settings control the threshold for Live Preview to be enabled.",
        ),
    );
    row(ui, crate::i18n::t("Max Number of Notes to Trigger Re-render"), |ui| {
        let mut notes = app.preferences.live_preview_max_notes;
        if crate::ui::slider::value(ui, "live-preview-max-notes", &mut notes, 1., 16., 8, 1., "").changed() {
            app.preferences.live_preview_max_notes = notes.clamp(1, 16);
        }
    });
    row(ui, crate::i18n::t("Max Number of Quarters to Trigger Re-render"), |ui| {
        let mut quarters = app.preferences.live_preview_max_quarters;
        if crate::ui::slider::value(ui, "live-preview-max-quarters", &mut quarters, 1., 16., 8, 1., "").changed() {
            app.preferences.live_preview_max_quarters = quarters.clamp(1, 16);
        }
    });

    section(ui, crate::i18n::t("Audio Export"));
    row(ui, crate::i18n::t("Audio converter (FFmpeg)"), |ui| {
        if let Some(path) = &app.synthesis.library.settings.audio_converter {
            ui.add(Label::new(path.display().to_string()).wrap());
        } else {
            ui.weak(crate::i18n::t("Find automatically"));
        }
        ui.horizontal(|ui| {
            if ui.button(crate::i18n::t("Choose file…")).clicked()
                && let Some(path) = rfd::FileDialog::new().set_title("FFmpeg").pick_file() {
                app.synthesis.set_audio_converter(Some(path));
            }
            if app.synthesis.library.settings.audio_converter.is_some()
                && ui.button(crate::i18n::t("Find automatically")).clicked() {
                app.synthesis.set_audio_converter(None);
            }
        });
    });
    row(ui, crate::i18n::t("Export Settings"), |ui| {
        if ui.button(crate::i18n::t("Open Render Panel")).clicked() {
            if !app.view.columns.contains(&Column::Render) {
                app.view.toggle(Column::Render);
            }
            app.settings = false;
        }
    });
}

fn format_cache_size(bytes: u64) -> String {
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * MB;
    if bytes as f64 >= GB {
        format!("{:.2} GB", bytes as f64 / GB)
    } else {
        format!("{:.2} MB", bytes as f64 / MB)
    }
}
