use crate::{app::App, model::Language, ui::theme::*};
use eframe::egui::*;

#[derive(Clone)]
pub(super) struct Draft {
    name: String,
    language: Option<Language>,
    error: Option<String>,
    focus_name: bool,
}

impl Draft {
    pub(super) fn new(app: &App) -> Self {
        Self {
            name: String::new(),
            language: crate::ui::phoneme_candidates::inherited_language(app),
            error: None,
            focus_name: true,
        }
    }
}

pub(super) fn show(app: &mut App, ctx: &Context, creation: &mut Option<Draft>) {
    let Some(draft) = creation.as_mut() else {
        return;
    };
    let mut create = false;
    let mut cancel = false;
    let modal = Modal::new(Id::new("new-pronunciation-dictionary"))
        .frame(
            Frame::new()
                .fill(DIALOG())
                .stroke(Stroke::new(1.0, DIALOG_BORDER()))
                .corner_radius(4)
                .inner_margin(20),
        )
        .show(ctx, |ui| {
            ui.set_width(280.0_f32.min((ctx.content_rect().width() - 48.0).max(120.0)));
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.label(
                RichText::new(crate::i18n::t("New Pronunciation Dictionary"))
                    .font(section_title_font()),
            );
            let name = super::super::controls::field(ui, &mut draft.name);
            if draft.focus_name {
                name.request_focus();
                draft.focus_name = false;
            }
            dropdown("dictionary-language")
                .width(ui.available_width())
                .selected_text(
                    draft
                        .language
                        .map_or(crate::i18n::t("Select Language"), |l| {
                            crate::i18n::t(l.label())
                        }),
                )
                .show_ui(ui, |ui| {
                    for language in Language::ALL {
                        ui.selectable_value(
                            &mut draft.language,
                            Some(language),
                            crate::i18n::t(language.label()),
                        );
                    }
                });
            if let Some(message) = &draft.error {
                super::super::controls::error(ui, message);
            }
            ui.horizontal(|ui| {
                create = ui
                    .add_enabled(
                        !draft.name.trim().is_empty() && draft.language.is_some(),
                        Button::new(crate::i18n::t("Create")),
                    )
                    .clicked();
                cancel = ui.button(crate::i18n::t("Cancel")).clicked();
            });
        });
    if create && let Some(language) = draft.language {
        app.commit_lyric();
        match app.editor.create_dictionary(&draft.name, language) {
            Ok(()) => {
                *creation = None;
                return;
            }
            Err(error) => draft.error = Some(error),
        }
    }
    if cancel || modal.should_close() {
        *creation = None;
    }
}
