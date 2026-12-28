//! Frameless update window shown while an update downloads or is ready.
//! It uses the same dark installer tokens and the existing silent apply helper.

use crate::{i18n::{t, language}, updater::Phase};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use std::sync::{Mutex, OnceLock};

const BG: Color32 = Color32::from_rgb(0x0e, 0x13, 0x20);
const SURFACE: Color32 = Color32::from_rgb(0x17, 0x1e, 0x30);
const TEXT: Color32 = Color32::from_rgb(0xf2, 0xf5, 0xff);
const MUTED: Color32 = Color32::from_rgb(0x98, 0xa4, 0xc2);
const BORDER: Color32 = Color32::from_rgb(0x2a, 0x34, 0x50);
const PRIMARY: Color32 = Color32::from_rgb(0xff, 0x7a, 0xb6);
const ACCENT: Color32 = Color32::from_rgb(0xff, 0x9f, 0x5a);
const ON_PRIMARY: Color32 = Color32::from_rgb(0x1a, 0x20, 0x33);
const TRACK: Color32 = Color32::from_rgb(0x23, 0x2c, 0x45);

fn dismissed() -> &'static Mutex<Option<String>> {
    static DISMISSED: OnceLock<Mutex<Option<String>>> = OnceLock::new();
    DISMISSED.get_or_init(|| Mutex::new(None))
}

fn turkish() -> bool {
    language().key().starts_with("tr")
}

fn format_bytes(bytes: u64) -> String {
    let value = bytes as f64;
    let (amount, unit) = if value >= 1_000_000_000.0 {
        (value / 1_000_000_000.0, "GB")
    } else if value >= 1_000_000.0 {
        (value / 1_000_000.0, "MB")
    } else if value >= 1_000.0 {
        (value / 1_000.0, "KB")
    } else {
        return format!("{bytes} B");
    };
    let text = if (amount - amount.round()).abs() < 0.05 {
        format!("{amount:.0}")
    } else {
        format!("{amount:.1}")
    };
    let text = if turkish() { text.replace('.', ",") } else { text };
    format!("{text} {unit}")
}

fn button(ui: &mut egui::Ui, rect: Rect, text: &str, primary: bool, enabled: bool) -> egui::Response {
    let id = ui.make_persistent_id(("update-window-button", text, rect.left() as i32));
    let response = ui.interact(rect, id, Sense::click());
    let hovered = response.hovered() && enabled;
    let painter = ui.painter();
    if primary {
        if enabled {
            let (start, end) = if hovered {
                (Color32::from_rgb(0xff, 0x96, 0xc6), ACCENT.lerp_to_gamma(Color32::WHITE, 0.10))
            } else {
                (PRIMARY, ACCENT)
            };
            crate::ui::theme::gradient_rounded_rect(painter, rect, 10.0, start, end, 135.0);
        } else {
            painter.rect_filled(rect, 10.0, PRIMARY.gamma_multiply(0.35));
        }
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(13.0),
            if enabled { ON_PRIMARY } else { MUTED },
        );
    } else {
        painter.rect_filled(rect, 10.0, if hovered { Surface(0x1e, 0x27, 0x40) } else { Color32::TRANSPARENT });
        painter.rect_stroke(rect, 10.0, Stroke::new(1.0, BORDER), egui::StrokeKind::Inside);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(13.0),
            if enabled { TEXT } else { MUTED },
        );
    }
    response
}

#[allow(non_snake_case)]
fn Surface(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

fn progress_bar(painter: &egui::Painter, rect: Rect, fraction: f32) {
    painter.rect_filled(rect, rect.height() / 2.0, TRACK);
    let fraction = fraction.clamp(0.0, 1.0);
    if fraction <= 0.0 {
        return;
    }
    let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, rect.height()));
    let mix = Color32::from_rgb(
        ((u16::from(PRIMARY.r()) + u16::from(ACCENT.r())) / 2) as u8,
        ((u16::from(PRIMARY.g()) + u16::from(ACCENT.g())) / 2) as u8,
        ((u16::from(PRIMARY.b()) + u16::from(ACCENT.b())) / 2) as u8,
    );
    let mut mesh = egui::Mesh::default();
    let base = mesh.vertices.len() as u32;
    for (pos, color) in [
        (fill.left_top(), PRIMARY),
        (fill.right_top(), mix),
        (fill.left_bottom(), mix),
        (fill.right_bottom(), ACCENT),
    ] {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: egui::epaint::WHITE_UV,
            color,
        });
    }
    mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base + 1, base + 3, base + 2]);
    painter.with_clip_rect(fill).add(egui::Shape::mesh(mesh));
}

/// Shows the update window when an update is downloading or ready.
/// The user can postpone it with "Later"; it appears again when a new version
/// starts downloading.
pub fn show(ctx: &egui::Context) {
    let (phase, _busy) = crate::updater::current();
    let (version, downloaded, total, ready) = match &phase {
        Phase::Downloading { version, downloaded, total } => (version.clone(), *downloaded, *total, false),
        Phase::Ready { version } => (version.clone(), 1, 1, true),
        _ => {
            *dismissed().lock().unwrap_or_else(|e| e.into_inner()) = None;
            return;
        }
    };
    if dismissed().lock().map(|v| v.as_deref() == Some(version.as_str())).unwrap_or(false) {
        return;
    }
    if !ready {
        ctx.request_repaint_after(std::time::Duration::from_millis(120));
    }
    let mut later = false;
    let mut restart = false;
    egui::Window::new(t("VokalEdit updates"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .fixed_size([560.0, 340.0])
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(
            egui::Frame::new()
                .fill(BG)
                .corner_radius(12.0)
                .stroke(Stroke::new(1.0, BORDER))
                .inner_margin(0.0),
        )
        .show(ctx, |ui| {
            ui.set_min_size(Vec2::new(560.0, 340.0));
            ui.set_max_size(Vec2::new(560.0, 340.0));
            let rect = ui.max_rect();
            let painter = ui.painter().clone();
            painter.rect_filled(
                Rect::from_min_size(rect.min, Vec2::new(rect.width(), 44.0)),
                CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 },
                SURFACE,
            );
            let logo = Rect::from_min_size(rect.min + Vec2::new(20.0, 12.0), Vec2::splat(20.0));
            painter.rect_filled(logo, 5.0, PRIMARY);
            painter.text(logo.center(), Align2::CENTER_CENTER, "V", FontId::proportional(12.0), ON_PRIMARY);
            painter.text(
                rect.min + Vec2::new(48.0, 14.0),
                Align2::LEFT_TOP,
                t("VokalEdit updates"),
                FontId::proportional(13.0),
                MUTED,
            );
            let close_rect = Rect::from_min_size(rect.min + Vec2::new(rect.width() - 44.0, 0.0), Vec2::new(44.0, 44.0));
            let close_resp = ui.interact(close_rect, ui.make_persistent_id("update-window-close"), Sense::click());
            painter.text(
                close_rect.center(),
                Align2::CENTER_CENTER,
                "×",
                FontId::proportional(20.0),
                if close_resp.hovered() { TEXT } else { MUTED },
            );
            if close_resp.clicked() {
                later = true;
            }

            let x = rect.left() + 32.0;
            let y = rect.top() + 44.0 + 30.0;
            painter.circle_stroke(Pos2::new(x + 12.0, y + 12.0), 11.0, Stroke::new(2.0, PRIMARY));
            painter.line_segment([Pos2::new(x + 12.0, y + 5.0), Pos2::new(x + 12.0, y + 17.0)], Stroke::new(2.0, PRIMARY));
            painter.line_segment([Pos2::new(x + 7.0, y + 12.0), Pos2::new(x + 12.0, y + 18.0)], Stroke::new(2.0, PRIMARY));
            painter.line_segment([Pos2::new(x + 17.0, y + 12.0), Pos2::new(x + 12.0, y + 18.0)], Stroke::new(2.0, PRIMARY));
            let heading = crate::lformat!("v{} is ready", version);
            painter.text(
                Pos2::new(x + 36.0, y),
                Align2::LEFT_TOP,
                heading,
                FontId::proportional(20.0),
                TEXT,
            );
            painter.text(
                Pos2::new(x, y + 54.0),
                Align2::LEFT_TOP,
                t("The new version is downloaded. Restart to install the new version."),
                FontId::proportional(13.0),
                MUTED,
            );
            let fraction = if total > 0 {
                (downloaded as f32 / total as f32).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let bar = Rect::from_min_size(Pos2::new(x, y + 100.0), Vec2::new(rect.width() - 64.0, 8.0));
            progress_bar(&painter, bar, if ready { 1.0 } else { fraction });
            let left = if ready {
                t("Ready to install").to_owned()
            } else {
                format!("{} · %{}", t("Downloading"), (fraction * 100.0).round() as u32)
            };
            painter.text(
                Pos2::new(x, y + 118.0),
                Align2::LEFT_TOP,
                left,
                FontId::proportional(13.0),
                PRIMARY,
            );
            painter.text(
                Pos2::new(rect.right() - 32.0, y + 118.0),
                Align2::RIGHT_TOP,
                format!("{} / {}", format_bytes(downloaded), format_bytes(total)),
                FontId::proportional(12.0),
                MUTED,
            );
            let primary_rect = Rect::from_min_size(
                Pos2::new(rect.right() - 32.0 - 190.0, rect.bottom() - 32.0 - 38.0),
                Vec2::new(190.0, 38.0),
            );
            let later_rect = Rect::from_min_size(
                Pos2::new(primary_rect.left() - 12.0 - 100.0, primary_rect.top()),
                Vec2::new(100.0, 38.0),
            );
            if button(ui, later_rect, t("Later"), false, true).clicked() {
                later = true;
            }
            if button(ui, primary_rect, t("Restart and update"), true, ready).clicked() && ready {
                restart = true;
            }
        });
    if later {
        *dismissed().lock().unwrap_or_else(|e| e.into_inner()) = Some(version);
    }
    if restart {
        // The silent apply helper was already spawned after download; closing
        // the editor lets it replace the app files and relaunch.
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }
}
