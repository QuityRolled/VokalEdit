use super::scene::SceneGroup;
use crate::{
    app::App,
    model::*,
    ui::{group_geometry::clip_rect, timeline::*},
};
use eframe::egui::*;

/// Maximum silence duration highlighted in the piano roll (`QUARTER / 4` = 176,400,000 blicks);
/// gaps strictly shorter than `SILENCE_INDICATOR_MAX_GAP + 1` blicks are shown as clickable merge indicators.
pub const SILENCE_INDICATOR_MAX_GAP: i64 = QUARTER / 4;

#[derive(Clone, Copy, Debug)]
pub struct SilenceGap {
    pub reference_id: EntityId,
    pub prev_note_id: EntityId,
    pub next_onset: i64,
    pub rect: Rect,
}

/// Collects visible small-gap silence indicators for the active group on the piano roll.
pub fn collect(app: &App, canvas: Rect, groups: &[SceneGroup]) -> Vec<SilenceGap> {
    if !app.preferences.show_silence_indicators
        || app.piano_tool.is_pitch()
        || app.editor.current_track().is_instrumental()
    {
        return Vec::new();
    }
    let Some(active_id) = app.editor.reference else {
        return Vec::new();
    };
    let Some(group) = groups.iter().find(|g| g.reference.id == active_id) else {
        return Vec::new();
    };
    let reference = &group.reference;
    let group_clip = clip_rect(reference, canvas, &app.view.piano).intersect(canvas);
    if group_clip.width() <= 0.0 {
        return Vec::new();
    }

    let mut ordered: Vec<&Note> = group.notes.iter().collect();
    ordered.sort_by_key(|note| (note.onset, note.id));

    let mut gaps = Vec::new();
    for pair in ordered.windows(2) {
        let prev = pair[0];
        let next = pair[1];
        if prev.muted() || next.muted() {
            continue;
        }
        let Some(prev_end) = prev.onset.checked_add(prev.duration) else {
            continue;
        };
        let gap = next.onset - prev_end;
        if gap <= 0 || gap >= SILENCE_INDICATOR_MAX_GAP {
            continue;
        }
        let Some(gap_start_global) = prev_end.checked_add(reference.blick_offset) else {
            continue;
        };
        let Some(gap_end_global) = next.onset.checked_add(reference.blick_offset) else {
            continue;
        };
        let visible_start = gap_start_global.max(reference.blick_absolute_begin);
        let visible_end = gap_end_global.min(reference.visible_end());
        if visible_start >= visible_end {
            continue;
        }

        let x0 = x_at(canvas, &app.view.piano, beats(visible_start));
        let x1 = x_at(canvas, &app.view.piano, beats(visible_end));
        let left = x0.max(group_clip.left());
        let right = x1.max(x0 + 1.5).min(group_clip.right());
        if right <= left {
            continue;
        }

        let low = prev.pitch.min(next.pitch) + reference.pitch_offset;
        let high = prev.pitch.max(next.pitch) + reference.pitch_offset;
        let y0 = canvas.top() + (app.view.top_pitch - high as f32) * app.view.row_height;
        let y1 = canvas.top() + (app.view.top_pitch - (low - 1) as f32) * app.view.row_height;
        let top = y0.max(canvas.top());
        let bottom = y1.min(canvas.bottom());
        if bottom <= top {
            continue;
        }

        gaps.push(SilenceGap {
            reference_id: reference.id,
            prev_note_id: prev.id,
            next_onset: next.onset,
            rect: Rect::from_min_max(pos2(left, top), pos2(right, bottom)),
        });
    }
    gaps
}

pub fn hit(gaps: &[SilenceGap], pos: Pos2) -> Option<SilenceGap> {
    gaps.iter().copied().find(|gap| gap.rect.contains(pos))
}

pub fn draw(app: &App, ui: &Ui, canvas: Rect, groups: &[SceneGroup], hovered_gap: Option<EntityId>) {
    let gaps = collect(app, canvas, groups);
    if gaps.is_empty() {
        return;
    }
    let Some(group) = groups.iter().find(|g| Some(g.reference.id) == app.editor.reference) else {
        return;
    };
    let painter = ui
        .painter()
        .with_clip_rect(clip_rect(&group.reference, canvas, &app.view.piano).intersect(ui.clip_rect()));
    for gap in gaps {
        let hovered = hovered_gap == Some(gap.prev_note_id);
        let fill = Color32::from_white_alpha(if hovered { 38 } else { 26 });
        let edge = Color32::from_white_alpha(if hovered { 90 } else { 48 });
        painter.rect_filled(gap.rect, 0.0, fill);
        if gap.rect.width() >= 2.0 {
            let left_edge =
                Rect::from_min_max(gap.rect.min, pos2(gap.rect.left() + 1.0, gap.rect.bottom()));
            let right_edge =
                Rect::from_min_max(pos2(gap.rect.right() - 1.0, gap.rect.top()), gap.rect.max);
            painter.rect_filled(left_edge, 0.0, edge);
            painter.rect_filled(right_edge, 0.0, edge);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gap_present(notes: Vec<Note>) -> bool {
        let mut ordered = notes;
        ordered.sort_by_key(|note| (note.onset, note.id));
        ordered.windows(2).any(|pair| {
            !pair[0].muted()
                && !pair[1].muted()
                && pair[0]
                    .onset
                    .checked_add(pair[0].duration)
                    .is_some_and(|end| {
                        let gap = pair[1].onset - end;
                        gap > 0 && gap < SILENCE_INDICATOR_MAX_GAP
                    })
        })
    }

    #[test]
    fn highlights_gaps_strictly_below_quarter_over_four() {
        let mut n1 = Note::new(0, QUARTER - QUARTER / 8, 60);
        let n2 = Note::new(QUARTER, QUARTER, 62);
        assert!(gap_present(vec![n1.clone(), n2.clone()]));

        // Equal to QUARTER / 4 is not highlighted.
        n1.duration = QUARTER - QUARTER / 4;
        assert!(!gap_present(vec![n1.clone(), n2.clone()]));

        // Muted notes do not display silence indicators.
        n1.duration = QUARTER - QUARTER / 8;
        n1.attributes.insert("muted".into(), true.into());
        assert!(!gap_present(vec![n1, n2]));
    }
}
