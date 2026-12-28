use crate::{app::App, synthesis::tuning::{self, Benchmark, BestConfig, TunerResult}};
use eframe::egui::*;

#[derive(Default)]
pub struct State {
    pub open: bool,
    benchmark: Option<Benchmark>,
    applied: bool,
}

impl State {
    pub fn start(&mut self, app: &App) {
        if let Some(benchmark) = &self.benchmark {
            if !benchmark.snapshot().finished {
                return;
            }
        }
        self.benchmark = Some(tuning::spawn_benchmark(
            app.preferences.compute_device.clone(),
            app.preferences.render_threads,
            app.preferences.gpu_tile_profile,
            app.preferences.power_mode,
            app.preferences.render_mode,
            app.preferences.playback_buffer_blocks,
        ));
        self.applied = false;
    }
}

pub fn show(app: &mut App, ctx: &Context) {
    if !app.neural_tuner.open {
        return;
    }
    let mut state = std::mem::take(&mut app.neural_tuner);
    state_show(app, ctx, &mut state);
    app.neural_tuner = state;
}

fn state_show(app: &mut App, ctx: &Context, state: &mut State) {
    let mut close = false;
    let snapshot = state.benchmark.as_ref().map(Benchmark::snapshot);
    let hardware = snapshot.as_ref().map(|p| p.hardware.clone()).unwrap_or_else(tuning::hardware_info);
    let modal = Modal::new(Id::new("neural-engine-tuner"))
        .frame(super::prompt::form_frame())
        .show(ctx, |ui| {
            ui.set_width(700.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new(crate::i18n::t("Neural Engine Tuner")).size(20.0).strong());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(crate::i18n::t("Close")).clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(6.0);
            ui.label(crate::i18n::t("Benchmarks real synthesis stages (affine, convolution, GRU, normalization, activation and attention) on this PC, then saves the fastest settings. You can edit them later in Settings > Rendering."));
            ui.add_space(8.0);
            Frame::new().fill(super::theme::PANEL()).corner_radius(super::theme::PANEL_RADIUS).inner_margin(10.0).show(ui, |ui| {
                Grid::new("neural-tuner-hardware").num_columns(2).spacing(vec2(14.0, 4.0)).show(ui, |ui| {
                    for (label, value) in [
                        ("OS", hardware.os.clone()),
                        ("CPU", hardware.cpu.clone()),
                        ("CPU threads", hardware.cores.to_string()),
                        ("GPU adapters", if hardware.adapters.is_empty() { crate::i18n::t("None found by the engine").to_string() } else { hardware.adapters.join("; ") }),
                        ("GPU capabilities", hardware.capabilities.join("\n")),
                        ("Engine now", hardware.engine.clone()),
                    ] {
                        ui.label(RichText::new(crate::i18n::t(label)).color(super::theme::MUTED()));
                        ui.add(Label::new(value).wrap());
                        ui.end_row();
                    }
                });
            });
            ui.add_space(8.0);

            let running = state.benchmark.is_some() && snapshot.as_ref().is_some_and(|p| !p.finished);
            ui.horizontal(|ui| {
                let run_label = if snapshot.as_ref().is_some_and(|p| !p.results.is_empty()) {
                    crate::i18n::t("Run Again")
                } else {
                    crate::i18n::t("Run Benchmark")
                };
                if ui.add_enabled(!running, Button::new(run_label)).clicked() {
                    state.start(app);
                }
                if running {
                    ui.spinner();
                    let progress = snapshot.as_ref().unwrap();
                    ui.label(RichText::new(crate::i18n::t(&progress.stage)).strong());
                    ui.label(crate::lformat!("{} / {}", progress.done, progress.total));
                }
            });
            if let Some(progress) = &snapshot {
                if progress.total > 0 {
                    let width = ui.available_width();
                    super::theme::progress_bar(ui, progress.done as f32 / progress.total as f32, width);
                }
                if let Some(error) = &progress.error {
                    ui.colored_label(Color32::LIGHT_RED, crate::i18n::message(error));
                }
                if !progress.results.is_empty() {
                    ui.add_space(6.0);
                    ScrollArea::vertical().max_height(240.0).id_salt("neural-tuner-results").show(ui, |ui| {
                        Grid::new("neural-tuner-table").striped(true).num_columns(6).spacing(vec2(12.0, 5.0)).show(ui, |ui| {
                            for header in ["Configuration", "Backend", "Threads", "ms per audio second", "Realtime factor", "Result"] {
                                ui.label(RichText::new(crate::i18n::t(header)).strong());
                            }
                            ui.end_row();
                            let best_id = progress.best.as_ref().and_then(|best| best_id(best, &progress.results));
                            for result in &progress.results {
                                let chosen = best_id.as_deref() == Some(result.id.as_str());
                                let label = if chosen {
                                    RichText::new(format!("{} ({})", result.label, crate::i18n::t("chosen"))).strong().color(super::theme::accent(ui))
                                } else {
                                    RichText::new(&result.label)
                                };
                                ui.label(label);
                                ui.label(result.backend.to_uppercase());
                                ui.label(result.threads.to_string());
                                if result.ok {
                                    ui.label(format!("{:.1} ms/s", result.ms_per_audio_second));
                                    ui.label(format!("{:.2}x", result.realtime_factor));
                                    ui.label(crate::i18n::t("OK"));
                                } else {
                                    ui.label("-");
                                    ui.label("-");
                                    ui.add(Label::new(RichText::new(crate::i18n::message(&result.note)).color(super::theme::MUTED())).truncate()).on_hover_text(crate::i18n::message(&result.note));
                                }
                                ui.end_row();
                            }
                        });
                    });
                }
                if progress.finished {
                    if let Some(best) = &progress.best {
                        if !state.applied {
                            apply(app, best);
                            state.applied = true;
                        }
                        let chosen = best_id(best, &progress.results);
                        let label = progress.results.iter().find(|r| Some(r.id.as_str()) == chosen.as_deref()).map_or(best.backend.to_uppercase(), |r| r.label.clone());
                        ui.add_space(6.0);
                        ui.label(RichText::new(crate::lformat!("Saved best settings: {} · {} threads · Power Management: {} · Render Mode: {} · Playback Buffer: {} blocks · Render Cache: {}", label, best.threads, crate::i18n::t(best.power_mode.label()), crate::i18n::t(best.render_mode.label()), best.playback_buffer_blocks, crate::i18n::t(if best.cache { "On" } else { "Off" }))).color(super::theme::TEXT()));
                        if let Some(best_result) = progress.results.iter().filter(|r| r.ok).min_by(|a, b| a.ms_per_audio_second.total_cmp(&b.ms_per_audio_second)) {
                            if !best_result.stages.is_empty() {
                                let slowest = best_result.stages.iter().max_by(|a, b| a.1.total_cmp(&b.1));
                                let parts: Vec<String> = best_result.stages.iter().map(|(name, ms)| format!("{} {:.1} ms/s", crate::i18n::t(name), ms)).collect();
                                ui.label(RichText::new(crate::lformat!("Stages: {} · slowest: {}", parts.join(" · "), slowest.map(|s| crate::i18n::t(s.0.as_str())).unwrap_or("-"))).color(super::theme::TEXT()));
                            }
                        }
                        ui.label(RichText::new(crate::i18n::t("You can change these by hand in Settings > Rendering. Run the tuner again any time.")).color(super::theme::MUTED()));
                    }
                }
            }
        });
    if close || modal.should_close() {
        if let Some(benchmark) = &state.benchmark {
            if !benchmark.snapshot().finished {
                benchmark.cancel();
            }
        }
        state.benchmark = None;
        state.open = false;
    }
}

fn best_id(best: &BestConfig, results: &[TunerResult]) -> Option<String> {
    results
        .iter()
        .filter(|r| r.ok && r.backend == best.backend && r.threads == best.threads)
        .min_by(|a, b| a.ms_per_audio_second.total_cmp(&b.ms_per_audio_second))
        .map(|r| r.id.clone())
}

fn apply(app: &mut App, best: &BestConfig) {
    app.preferences.compute_device = if best.backend == "gpu" {
        super::settings::ComputeDevice::Automatic
    } else {
        super::settings::ComputeDevice::CpuOnly
    };
    app.preferences.render_threads = best.threads.clamp(1, crate::synthesis::disk_cache::MAX_RENDER_THREADS);
    app.preferences.gpu_tile_profile = best.profile;
    app.preferences.power_mode = best.power_mode;
    app.preferences.render_mode = best.render_mode;
    app.preferences.playback_buffer_blocks = best.playback_buffer_blocks.clamp(2, 8);
    app.preferences.render_cache_level = if best.cache {
        crate::synthesis::disk_cache::RenderCacheLevel::All
    } else {
        crate::synthesis::disk_cache::RenderCacheLevel::None
    };
    app.preferences.apply(app.egui_context());
    app.sync_rendering_preferences(false);
    app.persist_layout();
}
