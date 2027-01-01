use crate::ui::theme::TEXT;
use eframe::egui::*;

pub(super) struct TitleRow {
    pub rect: Rect,
    pub controls: Rect,
}

// Heading row: 8 px vertical margins, with controls sharing its center line.
pub(super) fn show(ui: &mut Ui, title: &str) -> TitleRow {
    let text = ui
        .painter()
        .layout_no_wrap(title.to_owned(), super::settings_font(15.0), TEXT());
    let spacing = ui.spacing().item_spacing.y;
    ui.spacing_mut().item_spacing.y = 0.0;
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width(), (text.size().y + 16.0).max(28.0)),
        Sense::hover(),
    );
    ui.spacing_mut().item_spacing.y = spacing;
    let controls = Rect::from_min_max(
        pos2(
            (rect.left() + text.size().x + 16.0).min(rect.right()),
            rect.top(),
        ),
        rect.max,
    );
    ui.painter().galley(
        pos2(rect.left(), rect.center().y - text.size().y * 0.5),
        text,
        TEXT(),
    );
    TitleRow { rect, controls }
}

pub(super) fn dialog_title(ui: &Ui, header: Rect, title: &str) {
    let painter = ui.painter();
    // Submit Settings heading at size 18 and center its visible bounds on the icon line.
    let font = FontId::new(18.0, crate::ui::theme::section_title_font().family);
    let text = painter.layout_no_wrap(title.to_owned(), font, crate::ui::theme::TEXT());
    let text_top = header.center().y - text.mesh_bounds.center().y;
    let banner_size = crate::ui::branding::size_for_height(20.0);
    let banner = Rect::from_min_size(
        pos2(header.left() + 24.0, header.center().y - banner_size.y * 0.5),
        banner_size,
    );
    painter.image(
        crate::ui::branding::texture(ui.ctx()).id(),
        banner,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    painter.galley(
        pos2(
            banner.right() + 12.0,
            text_top.round(),
        ),
        text,
        crate::ui::theme::TEXT(),
    );
}
