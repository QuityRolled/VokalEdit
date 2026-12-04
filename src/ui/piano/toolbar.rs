use crate::{
    app::App,
    ui::{
        icons::{Icon, IconButton},
        state::DragPayload,
        theme::*,
    },
};
use eframe::egui::*;

pub fn toolbar(app: &mut App, ui: &mut Ui) {
    ui.style_mut().always_scroll_the_only_direction = true;
    let rect = ui.max_rect();
    let zoom = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), vec2(24.0, 24.0));
    let content_rect = Rect::from_min_max(rect.min, pos2((zoom.left() - 6.0).max(rect.left()), rect.bottom()));
    let mut content = crate::ui::child(ui, content_rect, "piano-toolbar-content");
    ScrollArea::horizontal()
        .id_salt("piano-toolbar-scroll")
        .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, false])
        .show(&mut content, |ui| contents(app, ui));
    super::zoom::control(app, ui, zoom);
}

fn contents(app: &mut App, ui: &mut Ui) {
    ui.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        title(app, ui);
        if app.editor.current_track().is_instrument(){crate::ui::instruments::toolbar(app,ui);}else{editing_tools(app, ui);}
        ui.add_space(15.0);
        for (icon, label, active) in [
            (Icon::Pitch, crate::i18n::t("Show Pitch Curve"), &mut app.show_pitch),
            (Icon::Waveform, crate::i18n::t("Show Rendered Waveform"), &mut app.show_waveform),
            (Icon::Retake, crate::i18n::t("Show AI Retakes Widget"), &mut app.show_retakes),
        ] {
            if ui
                .add(
                    IconButton::new(icon, label)
                        .framed()
                        .size(vec2(32.0, 24.0))
                        .selected(*active),
                )
                .clicked()
            {
                *active = !*active;
            }
            ui.add_space(7.0);
        }
        super::scale_guide::toggle(app, ui);
        ui.add_space(7.0);
        ui.label(RichText::new(crate::i18n::t("Grid")).color(MUTED()));
        ui.add_space(8.0);
        crate::ui::theme::dropdown("grid")
            .width(96.0)
            .selected_text(crate::lformat!(
                "1/{} {}",
                app.view.grid,
                if app.view.triplet {
                    crate::i18n::t("Triplet")
                } else {
                    crate::i18n::t("Notes")
                }
            ))
            .show_ui(ui, |ui| {
                for value in [4, 8, 16, 32, 64, 128] {
                    if ui
                        .selectable_label(
                            app.view.grid == value && !app.view.triplet,
                            crate::lformat!("1/{value} note"),
                        )
                        .clicked()
                    {
                        app.view.grid = value;
                        app.view.triplet = false;
                    }
                }
                for value in [8, 16, 32, 64] {
                    if ui
                        .selectable_label(
                            app.view.grid == value && app.view.triplet,
                            crate::lformat!("1/{value} triplet"),
                        )
                        .clicked()
                    {
                        app.view.grid = value;
                        app.view.triplet = true;
                    }
                }
            });
        ui.add_space(9.0);
        if ui
            .add(
                IconButton::new(Icon::Magnet, crate::i18n::t("Snap to Grid"))
                    .size(vec2(32.0, 24.0))
                    .framed()
                    .selected(app.view.snap),
            )
            .clicked()
        {
            app.view.snap = !app.view.snap;
        }
        crate::ui::scale::controls::toolbar(app, ui);
    });
}

fn title(app: &mut App, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(110.0, 28.0), Sense::hover());
    let mut header = crate::ui::child(ui, rect, "piano-title");
    header.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(4.0);
        if ui
            .add(
                IconButton::new(
                    if app.piano_collapsed {
                        Icon::ChevronRight
                    } else {
                        Icon::ChevronDown
                    },
                    crate::i18n::t("Expand / Collapse Piano Roll"),
                )
                .size(vec2(20.0, 24.0))
                .icon_size(12.0),
            )
            .clicked()
        {
            app.commit_lyric();
            app.piano_collapsed = !app.piano_collapsed;
            ui.ctx().request_repaint();
        }
        ui.add_space(3.0);
        crate::ui::section_title(ui, crate::i18n::t(if app.editor.current_track().is_instrument(){"Notes"}else{"Piano Roll"}), DragPayload::Piano);
    });
}

fn editing_tools(app: &mut App, ui: &mut Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(160.0, 24.0), Sense::hover());
    ui.painter().rect_filled(rect, CONTROL_RADIUS, BUTTON());
    let mut group = crate::ui::child(ui, rect, "piano-editing-tools");
    group.horizontal_centered(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        if ui
            .add(
                IconButton::new(Icon::NoteSelect, crate::i18n::t("Edit Notes (Alt+1)"))
                    .size(vec2(40.0, 24.0))
                    .grouped()
                    .selected(app.piano_tool == super::Tool::NoteSelect),
            )
            .clicked()
        {
            app.commit_lyric();
            app.piano_tool = super::Tool::NoteSelect;
            app.status.clear();
        }
        if ui
            .add(
                IconButton::new(Icon::NoteDraw, crate::i18n::t("Create Notes (Alt+2)"))
                    .size(vec2(40.0, 24.0))
                    .grouped()
                    .selected(app.piano_tool == super::Tool::NoteDraw),
            )
            .clicked()
        {
            app.commit_lyric();
            app.piano_tool = super::Tool::NoteDraw;
            app.status.clear();
        }
        if ui
            .add(
                IconButton::new(Icon::PitchAnchor, crate::i18n::t("Edit Pitch Control Points (Alt+3)"))
                    .size(vec2(40.0, 24.0))
                    .grouped()
                    .selected(app.piano_tool == super::Tool::PitchAnchor),
            )
            .clicked()
        {
            app.commit_lyric();
            app.piano_tool = super::Tool::PitchAnchor;
            app.editor.selected.clear();
            app.show_pitch = true;
            app.status.clear();
        }
        if ui
            .add(
                IconButton::new(Icon::PitchDraw, crate::i18n::t("Freehand Pitch (Alt+4): left-drag to draw, right-drag to erase"))
                    .size(vec2(40.0, 24.0))
                    .grouped()
                    .selected(app.piano_tool == super::Tool::PitchDraw),
            )
            .clicked()
        {
            app.commit_lyric();
            app.piano_tool = super::Tool::PitchDraw;
            app.show_pitch = true;
            app.status.clear();
        }
    });
}
