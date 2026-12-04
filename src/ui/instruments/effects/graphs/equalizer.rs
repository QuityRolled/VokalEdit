use crate::{
    synthesis::effects::{
        analysis::Analysis,
        equalizer::{Kind, Parameters},
    },
    ui::theme::*,
};
use eframe::egui::*;
use rustfft::num_complex::Complex64;
use serde_json::{Value, json};

fn frequency(position: f32) -> f64 {
    19.0 * (24000.0_f64 / 19.0).powf(f64::from(position.clamp(0.0, 1.0)))
}

fn position(frequency: f64) -> f32 {
    ((frequency.max(19.0) / 19.0).ln() / (24000.0_f64 / 19.0).ln()) as f32
}

fn parameters(value: &Value) -> [Parameters; 4] {
    std::array::from_fn(|index| {
        let band = if index == 0 {
            &value["lowShelf"]
        } else {
            &value["filters"][index - 1]
        };
        Parameters {
            kind: if index == 0 {
                Kind::LowShelf
            } else {
                Kind::Peak
            },
            frequency: super::super::number(band, "freq", 25.0) as f32,
            gain: super::super::number(band, "gain", 0.0) as f32,
            q: if index == 0 {
                1.0
            } else {
                super::super::number(band, "q", 0.71) as f32
            },
        }
    })
}

fn response(parameters: Parameters, frequency: f64) -> f64 {
    let [a, b, c, m0, m1, m2] = parameters.coefficients(48000).map(f64::from);
    let z = Complex64::from_polar(1.0, std::f64::consts::TAU * frequency / 48000.0);
    let a11 = 2.0 * a - 1.0;
    let a12 = -2.0 * b;
    let a21 = 2.0 * b;
    let a22 = 1.0 - 2.0 * c;
    let determinant = (z - a11) * (z - a22) - a12 * a21;
    let state1 = ((z - a22) * (2.0 * b) + a12 * (2.0 * c)) / determinant;
    let state2 = (a21 * (2.0 * b) + (z - a11) * (2.0 * c)) / determinant;
    let output =
        m0 + m1 * b + m2 * c + state1 * (m1 * a + m2 * b) + state2 * (-m1 * b + m2 * (1.0 - c));
    20.0 * output.norm().max(1e-12).log10()
}

pub(in crate::ui::instruments::effects) struct Equalizer {
    rect: Rect,
    pub selected: usize,
}

impl Equalizer {
    pub fn interact(ui: &mut Ui, value: &mut Value) -> Self {
        let id = ui.make_persistent_id("eq-band");
        let mut selected = ui
            .ctx()
            .data(|data| data.get_temp::<usize>(id))
            .unwrap_or(1)
            .min(3);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 148.0), Sense::hover());
        let area = rect.shrink(7.0);
        let bands = parameters(value);
        for index in 0..bands.len() {
            let band = bands[index];
            let point = pos2(
                lerp(rect.x_range(), position(f64::from(band.frequency))),
                area.center().y - band.gain / 48.0 * area.height(),
            );
            let response = ui
                .interact(
                    Rect::from_center_size(point, Vec2::splat(18.0)).intersect(rect),
                    id.with(index),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::Grab);
            if response.clicked() || response.drag_started() {
                selected = index;
            }
            if (response.dragged() || response.drag_stopped())
                && let Some(pointer) = response.interact_pointer_pos()
            {
                let frequency =
                    frequency((pointer.x - rect.left()) / rect.width()).clamp(24.0, 19000.0);
                let gain =
                    ((area.center().y - pointer.y) / area.height() * 48.0).clamp(-24.0, 24.0);
                let band = if index == 0 {
                    &mut value["lowShelf"]
                } else {
                    &mut value["filters"][index - 1]
                };
                band["freq"] = json!(frequency as f32);
                band["gain"] = json!(gain);
            }
        }
        ui.ctx().data_mut(|data| data.insert_temp(id, selected));
        Self { rect, selected }
    }

    pub fn paint(&self, ui: &Ui, value: &Value, analysis: Option<&Analysis>) {
        let rect = self.rect;
        let area = rect.shrink(7.0);
        let painter = super::background(ui, rect);
        let y = |gain: f32| area.center().y - gain / 48.0 * area.height();
        if ui.is_enabled()
            && let Some(analysis) = analysis
        {
            let points: Vec<_> = analysis
                .spectrum
                .iter()
                .enumerate()
                .map(|(index, db)| {
                    pos2(
                        lerp(
                            rect.x_range(),
                            index as f32 / (analysis.spectrum.len() - 1) as f32,
                        ),
                        rect.bottom() - ((db + 120.0) / 120.0).clamp(0.0, 1.0) * rect.height(),
                    )
                })
                .collect();
            super::filled_curve(
                &painter,
                &points,
                rect.bottom(),
                MUTED().gamma_multiply(0.25),
            );
        }
        for (frequency, label) in [(100.0, "100"), (1000.0, "1K"), (10000.0, "10K")] {
            let x = lerp(rect.x_range(), position(frequency));
            painter.vline(x, rect.y_range(), Stroke::new(0.5, BORDER()));
            painter.text(
                pos2(x + 4.0, rect.bottom() - 5.0),
                Align2::LEFT_BOTTOM,
                label,
                FontId::proportional(9.0),
                MUTED(),
            );
        }
        let bands = parameters(value);
        let curve: Vec<_> = (0..=200)
            .map(|index| {
                let t = index as f32 / 200.0;
                let gain = bands
                    .iter()
                    .map(|band| response(*band, frequency(t)))
                    .sum::<f64>() as f32;
                pos2(lerp(rect.x_range(), t), y(gain))
            })
            .collect();
        let color = if ui.is_enabled() { TEXT() } else { MUTED() };
        if ui.is_enabled() {
            super::filled_curve(&painter, &curve, area.center().y, color.gamma_multiply(0.1));
        }
        painter.add(Shape::line(curve, Stroke::new(1.0, color)));
        for (index, band) in bands.iter().enumerate() {
            let point = pos2(
                lerp(rect.x_range(), position(f64::from(band.frequency))),
                y(band.gain),
            );
            painter.circle_filled(
                point,
                7.0,
                if index == self.selected && ui.is_enabled() {
                    TEXT()
                } else {
                    MUTED()
                },
            );
            if index == 0 {
                painter.line_segment(
                    [point - vec2(3.0, 0.0), point + vec2(3.0, 0.0)],
                    Stroke::new(1.0, CANVAS()),
                );
                painter.line_segment(
                    [point - vec2(1.0, 3.0), point + vec2(2.0, 0.0)],
                    Stroke::new(1.0, CANVAS()),
                );
            } else {
                painter.text(
                    point,
                    Align2::CENTER_CENTER,
                    index.to_string(),
                    FontId::proportional(10.0),
                    CANVAS(),
                );
            }
        }
    }
}
