use super::{
    child,
    icons::{Icon, IconButton},
    state::Column,
    theme::*,
};
use crate::app::App;
use eframe::egui::*;
mod docking;
pub use docking::{GAP, Slot, cards_area, edge_rect, resolve, show as dock};

pub const WIDTH: f32 = 42.0;

fn show(app: &mut App, ui: &mut Ui) -> Response {
    let rect = ui.max_rect();

    ui.painter().rect_filled(rect, 4, PANEL());
    ui.painter()
        .rect_stroke(rect, 4, Stroke::new(1.0, BORDER()), StrokeKind::Inside);

    let grip = Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(rect.width() - 6.0, 10.0));
    let mut drag = ui.interact(grip, Id::new("tool-rail-grip"), Sense::drag());
    for x in [-5.0, 0.0, 5.0] {
        ui.painter()
            .circle_filled(grip.center() + vec2(x, 0.0), 1.0, MUTED());
    }
    let content_rect = Rect::from_min_max(
        pos2(rect.left() + 3.0, grip.bottom() + 5.0),
        rect.max - vec2(3.0, 5.0),
    );
    let mut content = child(ui, content_rect, "rail-content");
    content.spacing_mut().item_spacing.y = 12.0;
    let instrument = app.editor.current_track().is_instrument();
    let panels: &[_] = if instrument {
        &[
            Column::Voice,
            Column::Note,
            Column::Dictionary,
            Column::Effects,
            Column::Render,
            Column::Script,
        ]
    } else {
        &Column::PANELS
    };
    for &panel in panels {
        if content
            .add(
                button(
                    if instrument {
                        super::instruments::icon(panel)
                    } else {
                        panel.icon()
                    },
                    if instrument {
                        super::instruments::label(panel)
                    } else {
                        panel.label()
                    },
                )
                .selected(
                    app.view.columns.contains(&panel) && !app.view.auto_hidden.contains(&panel),
                ),
            )
            .clicked()
        {
            if instrument && panel == Column::Dictionary {
                app.instrument_mixer = true;
            } else {
                app.view.toggle(panel);
            }
        }
    }

    if !instrument {
        let mut lab =
            button(Icon::Retake, crate::i18n::t("VOICE_LAB")).selected(app.voice_finetuning.open);
        if app.voice_finetuning.open {
            lab = lab.background(crate::ui::theme::accent(ui).gamma_multiply(0.58));
        }
        if content
            .add_enabled(app.rocoflex.provider.is_some(), lab)
            .on_disabled_hover_text(crate::i18n::t("ROCOFLEX_UNAVAILABLE"))
            .clicked()
        {
            app.voice_finetuning.open = !app.voice_finetuning.open;
        }
    }
    content.add_space(7.0);
    let (separator, _) = content.allocate_exact_size(vec2(WIDTH - 6.0, 1.0), Sense::hover());
    content.painter().hline(
        separator.x_range(),
        separator.center().y,
        Stroke::new(1.0, EDGE()),
    );
    content.add_space(5.0);
    if content
        .add(button(Icon::Product, crate::i18n::t("Product Manager")))
        .clicked()
    {
        if instrument {
            app.instrument_manager = true;
        } else {
            app.voice_manager = true;
        }
    }
    if content
        .add(button(Icon::Settings, crate::i18n::t("Settings")))
        .clicked()
    {
        app.settings = true;
    }
    let blank = Rect::from_min_max(
        pos2(rect.left() + 3.0, content.min_rect().bottom() + 4.0),
        rect.max - vec2(3.0, 3.0),
    );
    if blank.is_positive() {
        drag = drag.union(ui.interact(blank, Id::new("tool-rail-blank"), Sense::drag()));
    }
    drag.on_hover_cursor(CursorIcon::Grab)
}

fn button(icon: Icon, label: &'static str) -> IconButton {
    IconButton::new(icon, label)
        .size(Vec2::splat(WIDTH - 6.0))
        .icon_size(20.0)
}
