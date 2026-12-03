use crate::ui::theme::*;
use eframe::egui::*;

pub(super) fn show(ui: &mut Ui, labels: [(&str, &'static [u8]); 3]) -> Option<usize> {
    // Inst X 1.1.0b1, 111c1a0: three columns, four-pixel gaps, 56-pixel rows.
    let width = ((ui.available_width() - 8.0) / 3.0).max(1.0);
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (index, (key, svg)) in labels.into_iter().enumerate() {
            let text = crate::i18n::t(key);
            let (rect, response) = ui.allocate_exact_size(vec2(width, 56.0), Sense::click());
            response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), text));
            ui.painter().rect_filled(
                rect,
                3,
                if response.hovered() && ui.is_enabled() {
                    BUTTON_HOVER()
                } else {
                    BORDER()
                },
            );
            let mut clipped = ui.new_child(UiBuilder::new().max_rect(rect));
            clipped.set_clip_rect(rect.intersect(ui.clip_rect()));
            Image::from_bytes(format!("bytes://rinstx-retake-{key}.svg"), svg)
                .tint(accent(ui).gamma_multiply(if ui.is_enabled() { 0.3 } else { 0.15 }))
                .fit_to_exact_size(rect.size())
                .paint_at(&clipped, rect);
            // 1119dc0 sets a 15-pixel font and draws centered text through
            // 1267930/1267cf0 with ellipsis disabled. Clip to this card, never its neighbors.
            let color = if ui.is_enabled() { TEXT() } else { MUTED() };
            let mut job = text::LayoutJob::simple_singleline(
                text.to_owned(),
                FontId::proportional(15.0),
                color,
            );
            job.wrap = text::TextWrapping {
                max_width: rect.width(),
                max_rows: 1,
                break_anywhere: true,
                overflow_character: None,
            };
            let galley = ui.painter().layout_job(job);
            clipped
                .painter()
                .galley(rect.center() - galley.size() * 0.5, galley, color);
            if response.clicked() {
                clicked = Some(index);
            }
        }
    });
    clicked
}
