use crate::ui::theme::*;
use eframe::egui::*;

#[derive(Clone)]
struct DragState {
    raw_value: f64,
    fine: bool,
}

impl DragState {
    fn update(
        &mut self,
        value: f64,
        movement: f32,
        elapsed: f32,
        shift: bool,
        min: f64,
        max: f64,
        baseline: f64,
    ) -> f64 {
        let speed = movement.abs() / elapsed.max(0.001);
        let fine = shift || speed < 80.0;
        if fine && !self.fine {
            self.raw_value = value;
        }
        self.fine = fine;
        let sensitivity = (max - min) / 160.0;
        let previous = self.raw_value;
        self.raw_value = (self.raw_value
            - f64::from(movement) * sensitivity * if shift { 0.1 } else { 1.0 })
        .clamp(min, max);
        let crossed = (previous < baseline && self.raw_value >= baseline)
            || (previous > baseline && self.raw_value <= baseline);
        // A two-pixel detent, with raw movement retained so it never gets stuck.
        if !fine && (crossed || (self.raw_value - baseline).abs() <= sensitivity * 2.0) {
            baseline
        } else {
            self.raw_value
        }
    }
}

pub(super) fn show(
    ui: &mut Ui,
    id: (u64, &str),
    center: Pos2,
    value: f64,
    min: f64,
    max: f64,
    baseline: f64,
    label: &str,
) -> (f64, Response) {
    let rect = Rect::from_center_size(center, vec2(21.0, 25.0));
    let response = ui.interact(rect, Id::new(id), Sense::click_and_drag());
    let state_id = response.id.with("drag");
    let next = if response.double_clicked() {
        baseline
    } else if response.dragged() {
        let mut state = ui
            .ctx()
            .data(|data| data.get_temp::<DragState>(state_id))
            .unwrap_or(DragState {
                raw_value: value,
                fine: false,
            });
        let (elapsed, shift) = ui.input(|input| (input.unstable_dt, input.modifiers.shift));
        let next = state.update(
            value,
            response.drag_delta().y,
            elapsed,
            shift,
            min,
            max,
            baseline,
        );
        ui.ctx().data_mut(|data| data.insert_temp(state_id, state));
        next
    } else {
        ui.ctx().data_mut(|data| data.remove::<DragState>(state_id));
        value
    };
    let painter = ui.painter();
    painter.circle_filled(
        center,
        9.5,
        if response.hovered() || response.dragged() {
            BUTTON_HOVER()
        } else {
            crate::ui::theme::BUTTON().lerp_to_gamma(crate::ui::theme::BUTTON_HOVER(), 0.9)
        },
    );
    let normalized = if next <= baseline {
        ((next - baseline) / (baseline - min).max(1e-6)) * 0.5 + 0.5
    } else {
        ((next - baseline) / (max - baseline).max(1e-6)) * 0.5 + 0.5
    };
    let angle = (-225.0 + normalized as f32 * 270.0).to_radians();
    painter.line_segment(
        [center, center + vec2(angle.cos(), angle.sin()) * 8.0],
        Stroke::new(1.0, MUTED()),
    );
    if response.hovered() || response.dragged() {
        readout(ui, &response, label, id.1, next);
    }
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Slider, ui.is_enabled(), label));
    (next, response)
}

fn readout(ui: &Ui, response: &Response, label: &str, field: &str, value: f64) {
    let text = if field == "pan" {
        format!("{label}  {:+.1}%", value * 100.0)
    } else {
        format!("{label}  {value:+.1} dB")
    };
    // Foreground painting avoids the track header's clipping and remains visible
    // while the pointer is dragged outside the control.
    let painter = ui
        .ctx()
        .layer_painter(LayerId::new(Order::Tooltip, response.id.with("readout")));
    let galley = painter.layout_no_wrap(text, FontId::proportional(12.0), TEXT());
    let size = galley.size() + vec2(14.0, 10.0);
    let screen = ui.ctx().content_rect();
    let left = (response.rect.left() - size.x - 8.0).max(screen.left() + 4.0);
    let top = (response.rect.center().y - size.y * 0.5)
        .clamp(screen.top(), (screen.bottom() - size.y).max(screen.top()));
    let rect = Rect::from_min_size(pos2(left, top), size);
    painter.rect_filled(rect, 4, PANEL());
    painter.rect_stroke(rect, 4, Stroke::new(1.0, BORDER()), StrokeKind::Inside);
    painter.galley(rect.min + vec2(7.0, 5.0), galley, TEXT());
}
