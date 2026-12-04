use crate::{app::App, model::beats, ui::timeline};
use eframe::egui::*;
fn x(app: &App, r: Rect, seconds: f64) -> f32 {
    timeline::x_at(
        r,
        &app.view.piano,
        beats(app.editor.project.time.position_at(seconds)),
    )
}
pub fn show(app: &App, ui: &Ui, r: Rect, pitch: bool) {
    let p = ui.painter().with_clip_rect(r.intersect(ui.clip_rect()));
    for output in app.synthesis.instruments.outputs.values() {
        if output.track != app.editor.track {
            continue;
        }
        if pitch {
            let color = Color32::from_rgba_unmultiplied(215, 213, 220, 170);
            let seconds_at=|px|app.editor.project.time.seconds_at(crate::model::ticks(
                timeline::beat_at(r,&app.view.piano,px)));
            let first=((seconds_at(r.left())-output.origin)*200.).floor().max(0.) as usize;
            let last=((seconds_at(r.right())-output.origin)*200.).ceil().max(0.) as usize;
            let first_frame = first.saturating_sub(1);
            let last_frame = last.saturating_add(2).min(output.pitch.len());
            let audible: Vec<bool> = (first_frame..last_frame)
                .map(|frame| pitch_audible(app, output.track, output.origin + frame as f64 / 200.0))
                .collect();
            let curves:Vec<&[f32]>=if output.member_pitch.len()>1 {
                output.member_pitch.iter().map(Vec::as_slice).collect()
            }else{vec![&output.pitch]};
            for curve in curves {
            let mut line = Vec::new();
            for (i, control_point) in curve.iter().enumerate().take(last.saturating_add(2).min(curve.len())).skip(first.saturating_sub(1)) {
                let hz=*control_point;
                let seconds = output.origin + i as f64 / 200.0;
                let px = x(app, r, seconds);
                if px < r.left() - 2.0 || px > r.right() + 2.0 {
                    continue;
                }
                let midi = 69.0 + 12.0 * (hz / 440.0).log2();
                if !midi.is_finite()
                    || !audible.get(i.saturating_sub(first_frame)).copied().unwrap_or(false)
                {
                    if line.len()>1{p.add(Shape::line(std::mem::take(&mut line),Stroke::new(1.,color)));}
                    line.clear();
                    continue;
                }
                let y = r.top() + (app.view.top_pitch - midi + 0.5) * app.view.row_height;
                line.push(pos2(px, y));
            }
            if line.len() > 1 {
                p.add(Shape::line(line, Stroke::new(1.0, color)));
            }
            }
        }
    }
}

fn pitch_audible(app: &App, track: u64, seconds: f64) -> bool {
    app.synthesis.instruments.mixer.tracks.get(&track).is_some_and(|output| output.pitch_visible(seconds))
}

pub fn waveform_lane(app: &App, ui: &Ui) {
    let r = ui.max_rect();
    let canvas = Rect::from_min_max(r.min + vec2(crate::ui::timeline::GUTTER, 0.0), r.max);
    ui.painter().rect_filled(r, 0, crate::ui::theme::CANVAS());
    timeline::grid(
        ui,
        canvas,
        &app.view.piano,
        &app.editor.project.time,
        app.view.step(),
    );
    let p = ui
        .painter()
        .with_clip_rect(canvas.intersect(ui.clip_rect()));
    let color = crate::ui::track_color::TrackColors::new(app.editor.current_track())
        .accent
        .gamma_multiply(0.55);
    if let Some(output) = app.synthesis.instruments.mixer.tracks.get(&app.editor.track) {
        let seconds = |pos| {
            app.editor.project.time.seconds_at(crate::model::ticks(
                timeline::beat_at(canvas, &app.view.piano, pos)))
        };
        for waveform in &output.waveforms {
            let mut px = x(app, canvas, waveform.start_seconds()).max(canvas.left());
            let end = x(app, canvas, waveform.end_seconds()).min(canvas.right());
            while px < end {
                if let Some((minimum, maximum)) = waveform.peak_range(seconds(px), seconds(px + 1.0)) {
                    let scale = canvas.height() * 1.5;
                    let top = (canvas.center().y - maximum * scale).clamp(canvas.top(), canvas.bottom());
                    let bottom = (canvas.center().y - minimum * scale).clamp(canvas.top(), canvas.bottom());
                    p.line_segment([pos2(px, top), pos2(px, bottom)], Stroke::new(1.0, color));
                }
                px += 1.0;
            }
        }
    }
    timeline::playhead_line(ui, canvas, &app.view.piano, app.editor.transport.position);
}
