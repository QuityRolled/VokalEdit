use super::widgets::section;
use crate::ui::theme::*;
use eframe::egui::*;

pub(super) fn show(ui: &mut Ui) {
    for (title, entries) in [
        (
            crate::i18n::t("Project"),
            &[
                (crate::i18n::t("New"), "Ctrl+N"),
                (crate::i18n::t("Open"), "Ctrl+O"),
                (crate::i18n::t("Save"), "Ctrl+S"),
                (crate::i18n::t("Save As"), "Ctrl+Shift+S"),
            ][..],
        ),
        (
            crate::i18n::t("Edit"),
            &[
                (crate::i18n::t("Undo"), "Ctrl+Z"),
                (crate::i18n::t("Redo"), "Ctrl+Y / Ctrl+Shift+Z"),
                (crate::i18n::t("Select All Notes"), "Ctrl+A"),
                (crate::i18n::t("Copy / Cut / Paste"), "Ctrl+C / X / V"),
                (crate::i18n::t("Duplicate Notes"), "Ctrl+D"),
                (crate::i18n::t("Delete Note"), "Delete"),
                (crate::i18n::t("Unselect"), "Esc"),
                (crate::i18n::t("Insert Lyrics"), "Ctrl+L"),
                (crate::i18n::t("Shift Lyrics to the Left / Right"), "Ctrl+Shift+← / →"),
                (crate::i18n::t("Mute Note"), "Ctrl+M"),
                (crate::i18n::t("Simplify Parameters"), "Alt+S"),
                (crate::i18n::t("Create Anchor Points"), "Alt+A"),
                (crate::i18n::t("Snap to Grid"), "Ctrl+G"),
                (crate::i18n::t("Transpose..."), "Ctrl+T"),
                (crate::i18n::t("Shift Up / Down by one semitone"), "↑ / ↓"),
                (crate::i18n::t("Generate a New Take"), "Alt+T"),
                (crate::i18n::t("Crop to Active Takes"), "Shift+Alt+T"),
                (crate::i18n::t("Raise / Lower Octave"), "Ctrl+↑ / ↓"),
                (crate::i18n::t("Note Properties Panel"), "Ctrl+B"),
            ][..],
        ),
        (
            crate::i18n::t("Transport"),
            &[
                (crate::i18n::t("Play / Pause"), "Space"),
                (crate::i18n::t("Record MIDI"), "R"),
                (crate::i18n::t("Stop"), "Ctrl+Space"),
                (crate::i18n::t("Seek to the End"), "Ctrl+End"),
                (crate::i18n::t("Move Playhead by Grid"), "← / →"),
            ][..],
        ),
        (
            crate::i18n::t("Tools and Navigation"),
            &[
                (crate::i18n::t("Selection / Pencil Tool"), "Alt+1 / Alt+2"),
                (crate::i18n::t("Create Notes / Edit Lyrics"), crate::i18n::t("Double Click")),
                (crate::i18n::t("Pan View"), crate::i18n::t("Drag (middle button)")),
                (crate::i18n::t("Horizontal Navigation"), crate::i18n::t("Shift+mouse wheel")),
                (crate::i18n::t("Zoom"), crate::i18n::t("Ctrl+mouse wheel")),
            ][..],
        ),
    ] {
        section(ui, title);
        for (label, key) in entries {
            ui.horizontal(|ui| {
                ui.set_min_height(28.0);
                ui.label(*label);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    Frame::new()
                        .fill(BUTTON())
                        .corner_radius(3)
                        .inner_margin(Margin::symmetric(8, 4))
                        .show(ui, |ui| {
                            ui.label(RichText::new(crate::ui::chrome::shortcut_text(key)).color(TEXT()));
                        });
                });
            });
        }
    }
}
