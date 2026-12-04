use crate::{
    app::App,
    model::{EntityId, Track},
    ui::track_color::TrackColors,
};
use eframe::egui::*;

// SV2 b06740: a full-height 10 px mouse target. 8a97f0 paints its rightmost 8 px.
pub(super) const HIT_WIDTH: f32 = 10.0;
const COLOR_INSET: f32 = 2.0;

#[derive(Clone)]
struct Drag {
    track: EntityId,
    original_order: Vec<EntityId>,
}

fn drag_id() -> Id {
    Id::new("arrangement-track-strip-drag")
}

pub(super) fn show(app: &mut App, ui: &mut Ui, header: Rect, track: &Track) {
    let hit = Rect::from_min_size(header.min, vec2(HIT_WIDTH, header.height()));
    let response = ui
        .interact(hit, Id::new(("track-strip", track.id)), Sense::drag())
        .on_hover_cursor(CursorIcon::Grabbing);
    let color_rect = Rect::from_min_max(hit.min + vec2(COLOR_INSET, 0.0), hit.max);
    paint_color(ui, color_rect, TrackColors::new(track).accent);

    // SV2 8a97f0: two columns of three 1 px grip dots, four pixels apart vertically.
    if ui.rect_contains_pointer(header) || response.dragged_by(PointerButton::Primary) {
        let center = color_rect.center();
        for x in [-1.5, 1.5] {
            for y in [-4.0, 0.0, 4.0] {
                ui.painter().rect_filled(
                    Rect::from_center_size(center + vec2(x, y + 0.5), Vec2::splat(1.0)),
                    0,
                    Color32::from_rgb(42, 43, 43),
                );
            }
        }
    }
    if response.drag_started_by(PointerButton::Primary) {
        app.commit_lyric();
        let drag = Drag {
            track: track.id,
            original_order: app
                .editor
                .project
                .tracks
                .iter()
                .map(|track| track.id)
                .collect(),
        };
        ui.ctx().data_mut(|data| data.insert_temp(drag_id(), drag));
    }
}

pub(in crate::ui) fn finish_drag(app: &mut App, ui: &Ui, rows: &[(EntityId, Rect)]) {
    let Some(drag) = ui.ctx().data(|data| data.get_temp::<Drag>(drag_id())) else {
        return;
    };
    let (focused, escape, held, released, pointer) = ui.input(|input| {
        (
            input.focused,
            input.key_pressed(Key::Escape),
            input.pointer.button_down(PointerButton::Primary),
            input.pointer.button_released(PointerButton::Primary),
            input.pointer.interact_pos(),
        )
    });
    let same_order = app
        .editor
        .project
        .tracks
        .iter()
        .map(|track| track.id)
        .eq(drag.original_order.iter().copied());
    let cancelled = !focused || escape || !same_order || (!held && !released);
    let source = rows.iter().position(|(id, _)| *id == drag.track);
    // SV2 b44410 uses the captured pointer's vertical position, independent of its X.
    let target = pointer
        .filter(|pointer| ui.clip_rect().y_range().contains(pointer.y))
        .and_then(|pointer| {
            rows.iter()
                .position(|(_, row)| row.top() <= pointer.y && pointer.y < row.bottom())
        });

    if !cancelled {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        if let (Some(source), Some(target)) = (source, target)
            && source != target
        {
            let boundary = if target < source {
                rows[target].1.top()
            } else {
                rows[target].1.bottom()
            };
            // SV2 b481d0 produces a 1 px boundary; b0a410 expands it by 1 px on each side.
            let top = (boundary - f32::from(target > source) - 1.0).clamp(
                ui.clip_rect().top(),
                (ui.clip_rect().bottom() - 3.0).max(ui.clip_rect().top()),
            );
            let marker = Rect::from_min_size(
                pos2(ui.max_rect().left(), top),
                vec2(ui.max_rect().width(), 3.0),
            );
            // SV2 theme 0xff0b002: translucent blue insertion highlight.
            ui.painter().rect_filled(
                marker,
                0,
                Color32::from_rgba_unmultiplied(66, 162, 200, 128),
            );
            if released {
                app.editor
                    .reorder_track(drag.track, target as isize - source as isize);
            }
        }
    }
    if cancelled || released {
        ui.ctx().data_mut(|data| data.remove::<Drag>(drag_id()));
        ui.ctx().stop_dragging();
    }
}

fn paint_color(ui: &Ui, rect: Rect, color: Color32) {
    let horizontal_radius = (rect.width() * 0.5).min(5.0);
    let vertical_radius = (rect.height() * 0.5).min(5.0);
    let left = rect.left();
    let top = rect.top();
    let bottom = rect.bottom();
    // SV2 8a97f0 rounds only the left corners, with separate X/Y radii and 0.45 controls.
    let curve = |points| {
        epaint::CubicBezierShape::from_points_stroke(
            points,
            false,
            Color32::TRANSPARENT,
            Stroke::NONE,
        )
        .flatten(Some(0.1))
    };
    let mut points = curve([
        pos2(left, top + vertical_radius),
        pos2(left, top + vertical_radius * 0.45),
        pos2(left + horizontal_radius * 0.45, top),
        pos2(left + horizontal_radius, top),
    ]);
    points.extend([
        rect.right_top(),
        rect.right_bottom(),
        pos2(left + horizontal_radius, bottom),
    ]);
    points.extend(curve([
        pos2(left + horizontal_radius, bottom),
        pos2(left + horizontal_radius * 0.45, bottom),
        pos2(left, bottom - vertical_radius * 0.45),
        pos2(left, bottom - vertical_radius),
    ]));
    ui.painter()
        .add(Shape::convex_polygon(points, color, Stroke::NONE));
}
