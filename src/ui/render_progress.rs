use crate::{app::App, model::{beats, ticks}, ui::{theme::{ACCENT, TEXT, TRACK}, timeline}};
use eframe::egui::*;

pub fn paint(app: &App, ui: &Ui, track: u64, reference: u64, region: Rect, canvas: Rect,
    view: &super::state::Viewport) {
    if !app.preferences.show_rendering_animation {
        return;
    }
    let clip = region.intersect(canvas).intersect(ui.clip_rect());
    if !clip.is_positive() {
        return;
    }
    let time = &app.editor.project.time;
    let seconds = |x| time.seconds_at(ticks(timeline::beat_at(canvas, view, x)));
    let painter = ui.painter().with_clip_rect(clip);
    let mut pending_spans: Vec<(f32, f32)> = Vec::new();
    for range in app.synthesis.rendering_ranges(track, reference, seconds(clip.left())..seconds(clip.right())) {
        let left = timeline::x_at(canvas, view, beats(time.position_at(range.start))).clamp(clip.left(), clip.right());
        let right = if range.end.is_finite() {
            timeline::x_at(canvas, view, beats(time.position_at(range.end))).clamp(clip.left(), clip.right())
        } else {
            region.right().clamp(clip.left(), clip.right())
        };
        if right <= left {
            continue;
        }
        pending_spans.push((left, right));
        let pending = Rect::from_min_max(pos2(left, region.top()), pos2(right, region.bottom()));
        // Pending spans use the theme track color with a 5 px leading highlight gradient.
        let track_color = TRACK();
        let tint = Color32::from_rgba_unmultiplied(track_color.r(), track_color.g(), track_color.b(), 150);
        painter.rect_filled(pending, 0, tint);
        painter.rect_stroke(pending.shrink(0.5), 0,
            Stroke::new(1.0, Color32::from_black_alpha(18)), StrokeKind::Inside);
        let edge = Rect::from_min_max(pending.min, pos2((left + 5.0).min(right), pending.bottom()));
        let mut mesh = Mesh::default();
        let highlight = TEXT();
        for (pos, color) in [(edge.left_top(), highlight), (edge.right_top(), tint),
            (edge.right_bottom(), tint), (edge.left_bottom(), highlight)] {
            mesh.colored_vertex(pos, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(mesh);
    }
    pending_spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut merged: Vec<(f32, f32)> = Vec::new();
    for (left, right) in pending_spans {
        if let Some(last) = merged.last_mut() && left <= last.1 + 0.5 {
            last.1 = last.1.max(right);
        } else {
            merged.push((left, right));
        }
    }
    // Rendered spans get a thin accent marker along the bottom edge so ready
    // regions and waiting regions are easy to tell apart at a glance.
    let ready_color = ACCENT();
    let mut cursor = clip.left();
    let ready_rect = |left: f32, right: f32| -> Option<Rect> {
        (right - left > 1.0).then(|| Rect::from_min_max(
            pos2(left, clip.bottom() - 2.5),
            pos2(right, clip.bottom()),
        ))
    };
    for (left, right) in merged {
        if left > cursor && let Some(rect) = ready_rect(cursor, left) {
            painter.rect_filled(rect, 1.0, ready_color);
        }
        cursor = cursor.max(right);
    }
    if cursor < clip.right() && let Some(rect) = ready_rect(cursor, clip.right()) {
        painter.rect_filled(rect, 1.0, ready_color);
    }
}

/// Paints pending synthesis ranges and an active progress indicator along the timeline axis.
pub fn paint_ruler(app: &App, ui: &Ui, ruler: Rect, view: &super::state::Viewport) {
    if !app.preferences.show_rendering_animation {
        return;
    }
    let clip = ruler.intersect(ui.clip_rect());
    if !clip.is_positive() {
        return;
    }
    let time = &app.editor.project.time;
    let start_sec = time.seconds_at(ticks(timeline::beat_at(ruler, view, clip.left())));
    let end_sec = time.seconds_at(ticks(timeline::beat_at(ruler, view, clip.right())));
    let painter = ui.painter().with_clip_rect(clip);
    let accent = super::theme::accent(ui);
    let mut painted = false;
    for track in &app.editor.project.tracks {
        for reference in track.visible_references() {
            if reference.mute {
                continue;
            }
            for range in app
                .synthesis
                .rendering_ranges(track.id, reference.id, start_sec..end_sec)
            {
                let left = timeline::x_at(ruler, view, beats(time.position_at(range.start)));
                let right = if range.end.is_finite() {
                    timeline::x_at(ruler, view, beats(time.position_at(range.end)))
                } else {
                    ruler.right()
                };
                let bar = Rect::from_min_max(
                    pos2(left.max(ruler.left()), (ruler.bottom() - 3.0).max(ruler.top())),
                    pos2(right.min(ruler.right()), ruler.bottom()),
                );
                if bar.is_positive() {
                    painter.rect_filled(bar, 0.0, accent.gamma_multiply(0.85));
                    painted = true;
                }
            }
        }
    }
    if painted {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    }
}
