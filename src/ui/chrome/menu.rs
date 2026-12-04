use crate::ui::theme::MUTED;
use eframe::egui::Ui;

pub(super) fn button(ui: &mut Ui, label: &str, contents: impl FnOnce(&mut Ui)) {
    let popup_style = ui.style().clone();
    ui.scope(|ui| {
        ui.visuals_mut().override_text_color = None;
        ui.visuals_mut().widgets.inactive.fg_stroke.color = MUTED();
        ui.menu_button(label, |ui| {
            ui.set_style(popup_style);
            contents(ui);
        });
    });
}
