use super::{super::language_name, INK, State};
use crate::app::App;
use crate::ui::resource_manager::{self, Category};
use eframe::egui::*;
use std::collections::BTreeSet;

pub(super) fn show(app: &mut App, ui: &mut Ui, state: &mut State) {
    resource_manager::toolbar_style(ui);
    let wide = ui.available_width() >= 670.0;
    if wide {
        ui.horizontal(|ui| {
            resource_manager::search_products(
                app, ui, &mut state.query, 350.0, Category::Voices,
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                actions(app, ui, state)
            });
        });
    } else {
        resource_manager::search_products(
            app, ui, &mut state.query, ui.available_width(), Category::Voices,
        );
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| actions(app, ui, state));
    }
}

fn filters(app: &App, ui: &mut Ui, state: &mut State) {
    let count = usize::from(!state.language.is_empty()) + usize::from(!state.vendor.is_empty());
    let filter = ui.add(
        Button::new(if count == 0 {
            crate::i18n::t("Filter").into()
        } else {
            crate::lformat!("Filter · {count}")
        })
        .min_size(vec2(76.0, 36.0))
        .corner_radius(4),
    );
    Popup::from_toggle_button_response(&filter)
        .width(240.0)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                let mut languages = BTreeSet::new();
                let mut vendors = BTreeSet::new();
                if let Some(catalog) = app.synthesis.library.catalog() {
                    for entry in &catalog.entries {
                        languages.extend(entry.languages.iter().cloned());
                        if !entry.vendor.is_empty() {
                            vendors.insert(entry.vendor.clone());
                        }
                    }
                }
                ui.label(
                    RichText::new(crate::i18n::t("Filter Voices"))
                        .strong()
                        .color(INK),
                );
                ui.weak(crate::i18n::t("Voice Language"));
                crate::ui::theme::dropdown("manager-language-filter")
                    .width(ui.available_width())
                    .selected_text(if state.language.is_empty() {
                        crate::i18n::t("All Languages")
                    } else {
                        language_name(&state.language)
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut state.language,
                            String::new(),
                            crate::i18n::t("All Languages"),
                        );
                        for language in languages {
                            let label = language_name(&language).to_owned();
                            ui.selectable_value(&mut state.language, language, label);
                        }
                    });
                ui.weak(crate::i18n::t("Vendor"));
                crate::ui::theme::dropdown("manager-vendor-filter")
                    .width(ui.available_width())
                    .selected_text(if state.vendor.is_empty() {
                        crate::i18n::t("All Vendors")
                    } else {
                        &state.vendor
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut state.vendor,
                            String::new(),
                            crate::i18n::t("All Vendors"),
                        );
                        for vendor in vendors {
                            ui.selectable_value(&mut state.vendor, vendor.clone(), vendor);
                        }
                    });
                if ui.button(crate::i18n::t("Clear Filters")).clicked() {
                    state.language.clear();
                    state.vendor.clear();
                }
            });
        });
    if count > 0 {
        filter
            .on_hover_text(crate::i18n::t("Filters enabled"))
            .highlight();
    }
}

fn actions(app: &mut App, ui: &mut Ui, state: &mut State) {
    let reverse = ui.layout().main_dir() == Direction::RightToLeft;
    if reverse {
        filters(app, ui, state);
        sorting(ui, state, true);
        refresh(app, ui);
    } else {
        refresh(app, ui);
        sorting(ui, state, false);
        filters(app, ui, state);
    }
}

fn sorting(ui: &mut Ui, state: &mut State, _reverse: bool) { crate::ui::resource_manager::sorting(ui,&mut state.sort); }

fn refresh(app: &mut App, ui: &mut Ui) {
    if ui
        .add_enabled(
            !app.synthesis.library.is_scanning() && app.synthesis.library.settings.has_databases(),
            Button::new(crate::i18n::t("Refresh")).min_size(vec2(52.0, 36.0)),
        )
        .clicked()
    {
        app.synthesis.rescan_voices();
    }
}
