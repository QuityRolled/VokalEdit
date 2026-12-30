use crate::ui::{icons::Icon, theme::*};
use eframe::egui::*;
use std::collections::BTreeSet;

pub(crate) fn padded(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    Frame::new().inner_margin(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 12.0;
        content(ui);
    });
}

const COLLAPSED_KEY: &str = "collapsed-panel-sections";

/// Loads the saved right-panel section state into this frame's temporary memory.
/// Existing live state wins so a toggle made in this session is never overwritten.
pub(crate) fn seed_collapsed(ctx: &Context, saved: &BTreeSet<String>) {
    ctx.data_mut(|data| {
        let id = Id::new(COLLAPSED_KEY);
        if data.get_temp::<BTreeSet<String>>(id).is_none() {
            data.insert_temp(id, saved.clone());
        }
    });
}

/// Current collapsed section ids, for saving into preferences.
pub(crate) fn collapsed_state(ctx: &Context) -> Option<BTreeSet<String>> {
    ctx.data(|data| data.get_temp::<BTreeSet<String>>(Id::new(COLLAPSED_KEY)))
}

pub(crate) fn is_collapsed(ctx: &Context, id: &str) -> bool {
    ctx.data(|data| {
        data.get_temp::<BTreeSet<String>>(Id::new(COLLAPSED_KEY))
            .is_some_and(|set| set.contains(id))
    })
}

fn set_collapsed(ctx: &Context, id: &str, collapsed: bool) {
    ctx.data_mut(|data| {
        let key = Id::new(COLLAPSED_KEY);
        let mut set = data.get_temp::<BTreeSet<String>>(key).unwrap_or_default();
        if collapsed {
            set.insert(id.to_owned());
        } else {
            set.remove(id);
        }
        data.insert_temp(key, set);
    });
}

/// A section header whose open/closed state is saved in preferences.
pub(crate) fn collapsing(
    ui: &mut Ui,
    id: &str,
    title: &str,
    header_extra: impl FnOnce(&mut Ui),
    content: impl FnOnce(&mut Ui),
) {
    let collapsed = is_collapsed(ui.ctx(), id);
    let persistent_id = ui.make_persistent_id(("panel-section", id));
    let state =
        collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), persistent_id, !collapsed);
    let ctx = ui.ctx().clone();
    let mut toggle = false;
    let mut header = state.show_header(ui, |ui| {
        toggle = ui
            .add(
                Label::new(RichText::new(title).font(section_title_font()))
                    .sense(Sense::click()),
            )
            .clicked();
        header_extra(ui);
    });
    if toggle {
        header.toggle();
    }
    let open = header.is_open();
    if open == collapsed {
        set_collapsed(&ctx, id, !open);
    }
    header.body_unindented(|ui| {
        ui.set_width(ui.available_width());
        content(ui);
    });
}

pub(crate) fn section(ui: &mut Ui, title: &str, content: impl FnOnce(&mut Ui)) {
    ui.painter().hline(
        ui.available_rect_before_wrap().x_range(),
        ui.next_widget_position().y,
        Stroke::new(1.0, EDGE()),
    );
    padded(ui, |ui| {
        collapsing(ui, title, title, |_| {}, content);
    });
}

pub(crate) fn field(ui: &mut Ui, text: &mut String) -> Response {
    filled_field(ui, text, BORDER())
}

/// A field inside a popup or dialog. `BORDER` nearly matches the `DIALOG` fill, so an
/// unfocused field would vanish; use the darker input fill the app's dialogs share.
pub(crate) fn popup_field(ui: &mut Ui, text: &mut String) -> Response {
    filled_field(ui, text, BACKGROUND())
}

fn filled_field(ui: &mut Ui, text: &mut String, fill: Color32) -> Response {
    ui.add_sized(
        vec2(ui.available_width(), 28.0),
        TextEdit::singleline(text)
            .vertical_align(Align::Center)
            .margin(vec2(7.0, 5.0))
            .background_color(fill),
    )
}

/// Center the visible text, including fonts whose ascenders leave a tall line box.
pub(crate) fn checkbox(ui: &mut Ui, checked: &mut bool, label: &str) -> Response {
    ui.horizontal(|ui| {
        let mut response = ui
            .scope(|ui| {
                ui.spacing_mut().interact_size.y = ui.spacing().icon_width;
                ui.add(Checkbox::without_text(checked))
            })
            .inner;
        let font = TextStyle::Button.resolve(ui.style());
        let galley = ui.painter().layout_no_wrap(label.to_owned(), font, TEXT());
        let width = ui.available_width().min(galley.size().x).max(0.0);
        let (rect, label_response) = ui.allocate_exact_size(vec2(width, ui.spacing().interact_size.y), Sense::click());
        if label_response.clicked() {
            *checked = !*checked;
            response.mark_changed();
        }
        let origin = pos2(rect.left(), rect.center().y - galley.mesh_bounds.center().y);
        ui.painter()
            .with_clip_rect(rect.intersect(ui.clip_rect()))
            .galley(origin, galley, TEXT());
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::Checkbox, ui.is_enabled(), *checked, label)
        });
        response | label_response
    })
    .inner
}

pub(super) fn pair(ui: &mut Ui, content: impl FnOnce(&mut Ui, f32)) {
    let width = ((ui.available_width() - ui.spacing().item_spacing.x) * 0.5).max(1.0);
    ui.horizontal(|ui| content(ui, width));
}

pub(super) fn error(ui: &mut Ui, message: &str) {
    ui.colored_label(
        Color32::from_rgb(218, 142, 126),
        crate::i18n::message(message),
    );
}

pub(super) fn combo<T: PartialEq + Clone>(
    ui: &mut Ui,
    id: &str,
    value: &mut T,
    options: &[(T, &str)],
) {
    let label = options
        .iter()
        .find(|(v, _)| v == value)
        .map_or(crate::i18n::t("Unsupported Value"), |(_, label)| *label);
    crate::ui::theme::dropdown(id)
        .width(ui.available_width())
        .selected_text(label)
        .show_ui(ui, |ui| {
            for (v, label) in options {
                ui.selectable_value(value, v.clone(), *label);
            }
        });
}

pub(crate) fn disabled_field(ui: &mut Ui, value: &str, dropdown: bool, reason: &str) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    ui.painter().rect(
        rect,
        4,
        crate::ui::theme::BORDER(),
        Stroke::new(0.6, BUTTON()),
        StrokeKind::Inside,
    );
    let text_rect = Rect::from_min_max(
        rect.min + vec2(8.0, 0.0),
        rect.max - vec2(if dropdown { 24.0 } else { 8.0 }, 0.0),
    );
    ui.painter()
        .with_clip_rect(text_rect.intersect(ui.clip_rect()))
        .text(
            text_rect.left_center(),
            Align2::LEFT_CENTER,
            value,
            TextStyle::Body.resolve(ui.style()),
            TEXT(),
        );
    if dropdown {
        Icon::ChevronDown.paint(
            ui,
            Rect::from_center_size(rect.right_center() - vec2(17.0, 0.0), Vec2::splat(12.0)),
            MUTED(),
        );
    }
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, false, value));
    response
        .on_hover_cursor(CursorIcon::NotAllowed)
        .on_hover_text(crate::i18n::message(reason));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapsed_section_state_persists_and_survives_language_sessions() {
        let first = Context::default();
        let mut saved = BTreeSet::new();
        saved.insert("Language".to_owned());
        seed_collapsed(&first, &saved);
        assert!(is_collapsed(&first, "Language"));
        assert!(!is_collapsed(&first, "Unison"));

        // Opening a section updates the live set that is written to preferences.
        set_collapsed(&first, "Language", false);
        set_collapsed(&first, "Parameters", true);
        let stored = collapsed_state(&first).unwrap();
        assert!(!stored.contains("Language"));
        assert!(stored.contains("Parameters"));

        // A new context (next launch) loads the stored state.
        let second = Context::default();
        seed_collapsed(&second, &stored);
        assert!(!is_collapsed(&second, "Language"));
        assert!(is_collapsed(&second, "Parameters"));
    }
}
