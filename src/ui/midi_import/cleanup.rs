use crate::midi::OverlapHandling;
use eframe::egui::*;

pub(super) fn show(ctx: &Context, selection: &mut Option<OverlapHandling>) -> Option<bool> {
    dialog(
        ctx,
        "midi-import-cleanup",
        "Import MIDI",
        Some("Automatic cleanup preserves grace notes and separates remaining chords into tracks."),
        selection,
    )
}

pub fn dialog(
    ctx: &Context,
    id: &str,
    title: &str,
    footnote: Option<&str>,
    selection: &mut Option<OverlapHandling>,
) -> Option<bool> {
    let mut answer = None;
    let selected = selection.get_or_insert(OverlapHandling::Automatic);
    let modal = Modal::new(Id::new(id))
        .frame(
            Frame::new()
                .fill(Color32::from_rgb(55, 55, 57))
                .corner_radius(4)
                .inner_margin(24),
        )
        .show(ctx, |ui| {
            ui.set_width(470.);
            ui.spacing_mut().item_spacing.y = 12.;
            ui.heading(crate::i18n::t(title));
            ui.label(crate::i18n::t(
                "The imported project contains many short silences and/or overlapping notes.",
            ));
            ui.radio_value(
                selected,
                OverlapHandling::Automatic,
                crate::i18n::t("Clean it up automatically."),
            );
            ui.radio_value(
                selected,
                OverlapHandling::Manual,
                crate::i18n::t("I will process it manually."),
            );
            if let Some(footnote) = footnote {
                ui.small(crate::i18n::t(footnote));
            }
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::t("Cancel")).clicked() {
                    answer = Some(false);
                }
                if ui.button(crate::i18n::t("OK")).clicked() {
                    answer = Some(true);
                }
            });
        });
    if modal.is_top_modal && !modal.any_popup_open {
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            answer = Some(false);
        } else if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter)) {
            answer = Some(true);
        }
    }
    answer
}
