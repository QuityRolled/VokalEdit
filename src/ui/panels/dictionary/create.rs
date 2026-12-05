use crate::{app::App, model::Language, ui::theme::*};
use eframe::egui::*;

#[derive(Clone)]
pub(super) struct Draft {
    name: String,
    language: Option<Language>,
    error: Option<String>,
    focus_name: bool,
    language_open: bool,
}

impl Draft {
    pub(super) fn new(app: &App) -> Self {
        Self {
            name: String::new(),
            language: crate::ui::phoneme_candidates::inherited_language(app),
            error: None,
            focus_name: true,
            language_open: false,
        }
    }
}

pub(super) fn show(
    app: &mut App,
    ui: &Ui,
    anchor: &Response,
    width: f32,
    creation: &mut Option<Draft>,
) {
    let Some(draft) = creation.as_mut() else {
        return;
    };
    let mut create = false;
    let mut cancel = false;
    let child_was_open = draft.language_open;
    draft.language_open = false;
    let frame = Frame::new()
        .fill(DIALOG())
        .stroke(Stroke::new(1.0, DIALOG_BORDER()))
        .corner_radius(4)
        .inner_margin(12);
    let content_width = (width - frame.total_margin().sum().x).max(1.0);
    // Keep the parent independent of popup memory: opening a ComboBox must not
    // replace the dictionary popup's open state or dismiss its draft.
    let popup = Popup::from_response(anchor)
        .id(ui.make_persistent_id("new-pronunciation-dictionary"))
        .close_behavior(PopupCloseBehavior::IgnoreClicks)
        .layout(Layout::top_down(Align::Min))
        .width(width)
        .frame(frame)
        .show(|ui| {
            ui.set_width(content_width);
            ui.spacing_mut().item_spacing.y = 10.0;
            ui.add(
                Label::new(
                    RichText::new(crate::i18n::t("New Pronunciation Dictionary"))
                        .font(section_title_font()),
                )
                .wrap(),
            );
            let name = super::super::controls::field(ui, &mut draft.name);
            if draft.focus_name {
                name.request_focus();
                draft.focus_name = false;
            }
            let language = dropdown("dictionary-language")
                .width(ui.available_width())
                .wrap_mode(TextWrapMode::Truncate)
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
            draft.language_open = language.inner.is_some();
            if let Some(message) = &draft.error {
                super::super::controls::error(ui, message);
            }
            ui.horizontal_wrapped(|ui| {
                create = ui
                    .add_enabled(
                        !draft.name.trim().is_empty() && draft.language.is_some(),
                        Button::new(crate::i18n::t("Create")),
                    )
                    .clicked();
                cancel = ui.button(crate::i18n::t("Cancel")).clicked();
            });
        });
    let child_open = child_was_open || draft.language_open;
    if !anchor.clicked() {
        cancel |= popup.as_ref().is_some_and(|popup| crate::ui::popup::released_outside(&popup.response));
    }
    if !child_open && !anchor.clicked() {
        cancel |= ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
        if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter)) {
            create = !draft.name.trim().is_empty() && draft.language.is_some();
        }
    }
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
    if cancel {
        *creation = None;
    }
}
