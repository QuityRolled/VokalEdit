//! Frameless update window with the four approved states:
//! update available, downloading, installing and up to date.
//! It uses the same dark installer tokens and branding as the installer.

use crate::{
    i18n::{language, t},
    updater::{progress_percent, Phase},
};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use std::{
    sync::{Arc, Mutex, OnceLock},
    time::Instant,
};

const BG: Color32 = Color32::from_rgb(0x0e, 0x13, 0x20);
const SURFACE: Color32 = Color32::from_rgb(0x17, 0x1e, 0x30);
const SURFACE2: Color32 = Color32::from_rgb(0x1e, 0x27, 0x40);
const TEXT: Color32 = Color32::from_rgb(0xf2, 0xf5, 0xff);
const MUTED: Color32 = Color32::from_rgb(0x98, 0xa4, 0xc2);
const BORDER: Color32 = Color32::from_rgb(0x2a, 0x34, 0x50);
const PRIMARY: Color32 = Color32::from_rgb(0xff, 0x7a, 0xb6);
const ACCENT: Color32 = Color32::from_rgb(0xff, 0x9f, 0x5a);
const ON_PRIMARY: Color32 = Color32::from_rgb(0x1a, 0x20, 0x33);
const TRACK: Color32 = Color32::from_rgb(0x23, 0x2c, 0x45);
const LOGO_PNG: &[u8] = include_bytes!("../../assets/branding/vokaledit-icon.png");
const BANNER_PNG: &[u8] = include_bytes!("../../assets/branding/vokaledit-banner.png");
const WIDTH: f32 = 560.0;
const TITLE_H: f32 = 44.0;

struct Textures {
    logo: Arc<egui::TextureHandle>,
    banner: Arc<egui::TextureHandle>,
}

fn textures(ctx: &egui::Context) -> Textures {
    static CACHE: OnceLock<Mutex<Option<Textures>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(Textures {
            logo: Arc::new(load_texture(ctx, "update-logo", LOGO_PNG)),
            banner: Arc::new(load_texture(ctx, "update-banner", BANNER_PNG)),
        });
    }
    let textures = guard.as_ref().unwrap();
    Textures {
        logo: Arc::clone(&textures.logo),
        banner: Arc::clone(&textures.banner),
    }
}

fn load_texture(ctx: &egui::Context, name: &str, png: &[u8]) -> egui::TextureHandle {
    if let Ok(image) = image::load_from_memory(png) {
        let rgba = image.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        ctx.load_texture(name, color, egui::TextureOptions::LINEAR)
    } else {
        ctx.load_texture(
            name,
            egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT]),
            egui::TextureOptions::LINEAR,
        )
    }
}

fn turkish() -> bool {
    language().key().starts_with("tr")
}

fn text(tr: &'static str, en: &'static str) -> &'static str {
    if turkish() { tr } else { en }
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

fn draw_check(painter: &egui::Painter, center: Pos2, radius: f32, color: Color32) {
    let stroke = Stroke::new(2.2, color);
    let a = center + Vec2::new(-radius * 0.65, 0.0);
    let b = center + Vec2::new(-radius * 0.15, radius * 0.55);
    let c = center + Vec2::new(radius * 0.75, -radius * 0.55);
    painter.line_segment([a, b], stroke);
    painter.line_segment([b, c], stroke);
}

fn draw_download(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    let stroke = Stroke::new(2.0, color);
    let top = center + Vec2::new(0.0, -size);
    let bottom = center + Vec2::new(0.0, size * 0.35);
    painter.line_segment([top, bottom], stroke);
    painter.line_segment([bottom, center + Vec2::new(-size * 0.55, -size * 0.15)], stroke);
    painter.line_segment([bottom, center + Vec2::new(size * 0.55, -size * 0.15)], stroke);
    let tray = size * 1.0;
    painter.line_segment(
        [center + Vec2::new(-tray, size * 0.75), center + Vec2::new(tray, size * 0.75)],
        Stroke::new(2.0, color),
    );
}

fn draw_gradient_check_badge(painter: &egui::Painter, rect: Rect) {
    crate::ui::theme::gradient_rounded_rect(painter, rect, 16.0, PRIMARY, ACCENT, 135.0);
    draw_check(painter, rect.center(), rect.width() * 0.24, ON_PRIMARY);
}

fn draw_progress_bar(painter: &egui::Painter, rect: Rect, fraction: Option<f32>, time: f64) {
    painter.rect_filled(rect, rect.height() / 2.0, TRACK);
    match fraction {
        Some(fraction) => {
            let fraction = fraction.clamp(0.0, 1.0);
            if fraction <= 0.0 {
                return;
            }
            let fill = Rect::from_min_size(rect.min, Vec2::new(rect.width() * fraction, rect.height()));
            crate::ui::theme::gradient_rounded_rect(
                &painter.with_clip_rect(rect),
                fill,
                fill.height() / 2.0,
                PRIMARY,
                ACCENT,
                0.0,
            );
        }
        None => {
            let width = rect.width() * 0.32;
            let cycle = (time * 0.55).fract() as f32;
            let left = rect.left() - width + (rect.width() + width) * cycle;
            let fill = Rect::from_min_size(
                Pos2::new(left, rect.top()),
                Vec2::new(width, rect.height()),
            );
            crate::ui::theme::gradient_rounded_rect(
                &painter.with_clip_rect(rect),
                fill,
                fill.height() / 2.0,
                PRIMARY,
                ACCENT,
                0.0,
            );
        }
    }
}

fn draw_step(painter: &egui::Painter, origin: Pos2, label: &str, state: u8) {
    let center = origin + Vec2::new(9.0, 9.0);
    match state {
        2 => {
            painter.circle_filled(center, 9.0, ACCENT);
            draw_check(painter, center, 4.5, ON_PRIMARY);
        }
        1 => {
            painter.circle_stroke(center, 8.5, Stroke::new(1.5, PRIMARY));
            draw_download(painter, center + Vec2::new(0.0, 0.5), 4.0, PRIMARY);
        }
        _ => {
            painter.circle_stroke(center, 8.5, Stroke::new(1.5, BORDER));
        }
    }
    let color = match state {
        2 => TEXT,
        1 => TEXT,
        _ => MUTED,
    };
    painter.text(
        origin + Vec2::new(28.0, 0.0),
        Align2::LEFT_TOP,
        label,
        FontId::proportional(13.0),
        color,
    );
}

fn button(
    ui: &mut egui::Ui,
    rect: Rect,
    text: &str,
    primary: bool,
    icon: bool,
    enabled: bool,
) -> bool {
    let id = ui.make_persistent_id(("update-window-button", text, rect.left() as i32, rect.top() as i32));
    let response = ui.interact(rect, id, Sense::click());
    let interactive = enabled && response.hovered();
    let painter = ui.painter();
    let (label_color, galley) = if primary {
        if enabled {
            let (start, end) = if response.is_pointer_button_down_on() {
                (PRIMARY.gamma_multiply(0.85), ACCENT.gamma_multiply(0.85))
            } else if response.hovered() {
                (Color32::from_rgb(0xff, 0x96, 0xc6), Color32::from_rgb(0xff, 0xb0, 0x78))
            } else {
                (PRIMARY, ACCENT)
            };
            crate::ui::theme::gradient_rounded_rect(painter, rect, 10.0, start, end, 135.0);
        } else {
            painter.rect_filled(rect, 10.0, SURFACE2);
            painter.rect_stroke(
                rect,
                CornerRadius::same(10),
                Stroke::new(1.0, BORDER),
                egui::StrokeKind::Inside,
            );
        }
        let color = if enabled { ON_PRIMARY } else { MUTED };
        let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(13.0), color);
        if icon && enabled {
            let icon_center = rect.center() - Vec2::new(galley.size().x * 0.5 + 12.0, 0.0);
            draw_download(painter, icon_center, 4.2, color);
        }
        (color, galley)
    } else {
        painter.rect_filled(
            rect,
            10.0,
            if interactive {
                SURFACE2
            } else if response.is_pointer_button_down_on() && enabled {
                SURFACE
            } else {
                Color32::TRANSPARENT
            },
        );
        painter.rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        );
        let color = if enabled { TEXT } else { MUTED };
        (
            color,
            painter.layout_no_wrap(text.to_owned(), FontId::proportional(13.0), color),
        )
    };
    let mut text_pos = rect.center() - galley.size() * 0.5;
    if icon && primary && enabled {
        text_pos.x += 7.0;
    }
    painter.galley(text_pos, galley, label_color);
    enabled && response.clicked()
}

fn draw_title_bar(
    ui: &mut egui::Ui,
    rect: Rect,
    logo: &egui::TextureHandle,
    show_close: bool,
    close_hover: &mut bool,
) -> bool {
    let painter = ui.painter().clone();
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(rect.width(), TITLE_H)),
        CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 },
        SURFACE,
    );
    let logo_rect = Rect::from_min_size(rect.min + Vec2::new(20.0, 12.0), Vec2::splat(20.0));
    painter.image(
        logo.id(),
        logo_rect,
        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    painter.text(
        rect.min + Vec2::new(48.0, 14.0),
        Align2::LEFT_TOP,
        t("VokalEdit updates"),
        FontId::proportional(13.0),
        MUTED,
    );
    if !show_close {
        return false;
    }
    let close_rect = Rect::from_min_size(
        rect.min + Vec2::new(rect.width() - 44.0, 0.0),
        Vec2::new(44.0, TITLE_H),
    );
    let close_resp = ui.interact(close_rect, ui.make_persistent_id("update-window-close"), Sense::click());
    *close_hover = close_resp.hovered();
    painter.text(
        close_rect.center(),
        Align2::CENTER_CENTER,
        "×",
        FontId::proportional(20.0),
        if close_resp.hovered() { TEXT } else { MUTED },
    );
    close_resp.clicked()
}

fn note_lines(notes: &str) -> Vec<String> {
    notes
        .lines()
        .map(|line| {
            line.trim()
                .trim_start_matches(['-', '*', '#', '•'])
                .trim()
                .to_owned()
        })
        .filter(|line| !line.is_empty() && !line.starts_with("TR:"))
        .take(8)
        .collect()
}

fn draw_notes(painter: &egui::Painter, rect: Rect, notes: &str) {
    painter.rect_filled(rect, 10.0, SURFACE);
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );
    let lines = note_lines(notes);
    let inner = rect.shrink2(Vec2::new(14.0, 12.0));
    let clipped = painter.with_clip_rect(inner);
    if lines.is_empty() {
        clipped.text(
            inner.left_top(),
            Align2::LEFT_TOP,
            text("Yeni bir sürüm mevcut.", "A new version is available."),
            FontId::proportional(13.0),
            MUTED,
        );
        return;
    }
    let mut y = inner.top();
    for line in lines {
        let galley = clipped.layout(
            line,
            FontId::proportional(12.5),
            TEXT,
            inner.width().max(32.0),
        );
        if y + galley.size().y > inner.bottom() {
            break;
        }
        clipped.circle_filled(Pos2::new(inner.left() + 3.0, y + 9.0), 2.0, PRIMARY);
        clipped.galley(Pos2::new(inner.left() + 14.0, y), galley, TEXT);
        y += 22.0;
    }
}

enum Action {
    Dismiss,
    UpdateNow,
    Cancel,
    Restart,
    RestartApp,
    Retry,
}

enum Screen {
    Available {
        version: String,
        writable: bool,
        asset_name: String,
        asset_size: u64,
        notes: String,
    },
    Downloading {
        version: String,
        asset_name: String,
        downloaded: u64,
        total: u64,
        started: Instant,
    },
    Installing {
        version: String,
    },
    UpToDate {
        latest: String,
    },
    Error(String),
}

/// Shows the update window for the current updater phase.
pub fn show(ctx: &egui::Context) {
    let (phase, _busy) = crate::updater::current();
    let screen = match &phase {
        Phase::Available {
            version,
            writable,
            asset_name,
            asset_size,
            notes,
        } => Screen::Available {
            version: version.clone(),
            writable: *writable,
            asset_name: asset_name.clone(),
            asset_size: *asset_size,
            notes: notes.clone(),
        },
        Phase::Downloading {
            version,
            asset_name,
            downloaded,
            total,
            started,
        } => Screen::Downloading {
            version: version.clone(),
            asset_name: asset_name.clone(),
            downloaded: *downloaded,
            total: *total,
            started: *started,
        },
        Phase::Ready { version } => Screen::Installing {
            version: version.clone(),
        },
        Phase::UpToDate { latest, manual: true } => Screen::UpToDate {
            latest: latest.clone(),
        },
        Phase::Error(error) => Screen::Error(error.clone()),
        _ => return,
    };
    if matches!(&screen, Screen::Downloading { .. }) {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    let height = match &screen {
        Screen::Available { .. } | Screen::Downloading { .. } => 420.0,
        Screen::Installing { .. } | Screen::Error(_) => 360.0,
        Screen::UpToDate { .. } => 300.0,
    };
    let show_close = matches!(
        &screen,
        Screen::Available { .. } | Screen::UpToDate { .. } | Screen::Error(_)
    );
    let textures = textures(ctx);
    let mut action: Option<Action> = None;
    egui::Window::new(t("VokalEdit updates"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .fixed_size([WIDTH, height])
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(
            egui::Frame::new()
                .fill(BG)
                .corner_radius(12.0)
                .stroke(Stroke::new(1.0, BORDER))
                .inner_margin(0.0),
        )
        .show(ctx, |ui| {
            ui.set_min_size(Vec2::new(WIDTH, height));
            ui.set_max_size(Vec2::new(WIDTH, height));
            let rect = ui.max_rect();
            let mut close_hover = false;
            if draw_title_bar(ui, rect, &textures.logo, show_close, &mut close_hover) {
                action = Some(Action::Dismiss);
            }
            let painter = ui.painter().clone();
            let x = rect.left() + 32.0;
            let right = rect.right() - 32.0;
            let content_w = right - x;
            match &screen {
                Screen::Available {
                    version,
                    writable,
                    asset_name: _,
                    asset_size,
                    notes,
                } => {
                    // Branding banner above the heading, same asset as the installer.
                    let banner_w = 160.0;
                    let banner_h = 44.0;
                    let banner_rect = Rect::from_min_size(
                        Pos2::new(x, rect.top() + 58.0),
                        Vec2::new(banner_w, banner_h),
                    );
                    painter.image(
                        textures.banner.id(),
                        banner_rect,
                        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                    let heading = if turkish() {
                        format!("v{version} hazır")
                    } else {
                        format!("v{version} is ready")
                    };
                    painter.text(
                        Pos2::new(x, rect.top() + 114.0),
                        Align2::LEFT_TOP,
                        heading,
                        FontId::proportional(22.0),
                        TEXT,
                    );
                    let size = format_bytes(*asset_size);
                    let subtitle = if turkish() {
                        format!("Şu an v{} kullanıyorsun · Yeni sürüm {}", env!("CARGO_PKG_VERSION"), size)
                    } else {
                        format!("You are using v{} · New version {}", env!("CARGO_PKG_VERSION"), size)
                    };
                    painter.text(
                        Pos2::new(x, rect.top() + 148.0),
                        Align2::LEFT_TOP,
                        subtitle,
                        FontId::proportional(12.5),
                        MUTED,
                    );
                    let notes_rect = Rect::from_min_size(
                        Pos2::new(x, rect.top() + 178.0),
                        Vec2::new(content_w, 150.0),
                    );
                    draw_notes(&painter, notes_rect, notes);
                    let button_y = rect.bottom() - 30.0 - 36.0;
                    if !*writable {
                        painter.text(
                            Pos2::new(x, button_y - 22.0),
                            Align2::LEFT_TOP,
                            t("Install folder is not writable. Showing update available only."),
                            FontId::proportional(11.5),
                            ACCENT,
                        );
                    }
                    let primary_rect = Rect::from_min_size(
                        Pos2::new(right - 170.0, button_y),
                        Vec2::new(170.0, 36.0),
                    );
                    let later_rect = Rect::from_min_size(
                        Pos2::new(primary_rect.left() - 10.0 - 104.0, button_y),
                        Vec2::new(104.0, 36.0),
                    );
                    if button(ui, later_rect, t("Later"), false, false, true) {
                        action = Some(Action::Dismiss);
                    }
                    if button(ui, primary_rect, text("Şimdi güncelle", "Update now"), true, true, *writable) {
                        action = Some(Action::UpdateNow);
                    }
                }
                Screen::Downloading {
                    version,
                    asset_name,
                    downloaded,
                    total,
                    started,
                } => {
                    let time = ui.input(|input| input.time);
                    painter.text(
                        Pos2::new(x, rect.top() + 68.0),
                        Align2::LEFT_TOP,
                        text("İndiriliyor…", "Downloading..."),
                        FontId::proportional(22.0),
                        TEXT,
                    );
                    painter.text(
                        Pos2::new(x, rect.top() + 100.0),
                        Align2::LEFT_TOP,
                        format!("v{version} · {asset_name}"),
                        FontId::proportional(12.5),
                        MUTED,
                    );
                    let bar_rect = Rect::from_min_size(
                        Pos2::new(x, rect.top() + 136.0),
                        Vec2::new(content_w, 10.0),
                    );
                    let percent = progress_percent(*downloaded, *total);
                    draw_progress_bar(
                        &painter,
                        bar_rect,
                        percent.map(|value| value as f32 / 100.0),
                        time,
                    );
                    let percent_text = percent
                        .map(|value| format!("%{value}"))
                        .unwrap_or_else(|| text("İndiriliyor", "Downloading").to_owned());
                    painter.text(
                        Pos2::new(x, rect.top() + 160.0),
                        Align2::LEFT_TOP,
                        percent_text,
                        FontId::proportional(16.0),
                        PRIMARY,
                    );
                    let elapsed = started.elapsed().as_secs_f64();
                    let detail = if *total > 0 {
                        let eta = if *downloaded > 0 && elapsed > 0.4 && *total > *downloaded {
                            let rate = *downloaded as f64 / elapsed;
                            Some(((*total - *downloaded) as f64 / rate).ceil().max(1.0) as u64)
                        } else {
                            None
                        };
                        match eta {
                            Some(seconds) => {
                                let done = format_bytes(*downloaded);
                                let all = format_bytes(*total);
                                if turkish() {
                                    format!("{done} / {all} · kalan ~{seconds} sn")
                                } else {
                                    format!("{done} / {all} · ~{seconds} s left")
                                }
                            }
                            None => format!("{} / {}", format_bytes(*downloaded), format_bytes(*total)),
                        }
                    } else {
                        format_bytes(*downloaded)
                    };
                    painter.text(
                        Pos2::new(right, rect.top() + 163.0),
                        Align2::RIGHT_TOP,
                        detail,
                        FontId::proportional(12.0),
                        MUTED,
                    );
                    let steps_y = rect.top() + 204.0;
                    draw_step(
                        &painter,
                        Pos2::new(x, steps_y),
                        text("Güncelleme indiriliyor", "Downloading the update"),
                        1,
                    );
                    draw_step(
                        &painter,
                        Pos2::new(x, steps_y + 30.0),
                        text("SHA256 doğrulanıyor", "Verifying SHA256"),
                        0,
                    );
                    draw_step(
                        &painter,
                        Pos2::new(x, steps_y + 60.0),
                        text("Güncelleme kuruluyor", "Installing the update"),
                        0,
                    );
                    let footer_y = rect.bottom() - 30.0 - 36.0;
                    painter.text(
                        Pos2::new(x, footer_y + 11.0),
                        Align2::LEFT_TOP,
                        text(
                            "İndirme sürerken çalışmaya devam edebilirsin.",
                            "You can keep working while the update downloads.",
                        ),
                        FontId::proportional(11.5),
                        MUTED,
                    );
                    let cancel_rect = Rect::from_min_size(
                        Pos2::new(right - 104.0, footer_y),
                        Vec2::new(104.0, 36.0),
                    );
                    if button(ui, cancel_rect, t("Cancel"), false, false, true) {
                        action = Some(Action::Cancel);
                    }
                }
                Screen::Installing { version } => {
                    painter.text(
                        Pos2::new(x, rect.top() + 68.0),
                        Align2::LEFT_TOP,
                        text("Güncelleme kuruluyor…", "Installing update..."),
                        FontId::proportional(22.0),
                        TEXT,
                    );
                    painter.text(
                        Pos2::new(x, rect.top() + 100.0),
                        Align2::LEFT_TOP,
                        format!("v{version}"),
                        FontId::proportional(12.5),
                        MUTED,
                    );
                    let bar_rect = Rect::from_min_size(
                        Pos2::new(x, rect.top() + 136.0),
                        Vec2::new(content_w, 10.0),
                    );
                    draw_progress_bar(&painter, bar_rect, Some(0.8), 0.0);
                    painter.text(
                        Pos2::new(x, rect.top() + 160.0),
                        Align2::LEFT_TOP,
                        "%80",
                        FontId::proportional(16.0),
                        PRIMARY,
                    );
                    let steps_y = rect.top() + 202.0;
                    draw_step(
                        &painter,
                        Pos2::new(x, steps_y),
                        text("İndirildi ve SHA256 doğrulandı", "Downloaded and SHA256 verified"),
                        2,
                    );
                    draw_step(
                        &painter,
                        Pos2::new(x, steps_y + 30.0),
                        text("Dosyalar yerine yazılıyor", "Files are being replaced"),
                        1,
                    );
                    draw_step(
                        &painter,
                        Pos2::new(x, steps_y + 60.0),
                        text("VokalEdit yeniden başlatılacak", "VokalEdit will restart"),
                        0,
                    );
                    let footer_y = rect.bottom() - 30.0 - 36.0;
                    painter.text(
                        Pos2::new(x, footer_y + 11.0),
                        Align2::LEFT_TOP,
                        text(
                            "Pencereyi kapatma, güncelleme tamamlanıyor",
                            "Do not close this window, the update is finishing",
                        ),
                        FontId::proportional(11.5),
                        MUTED,
                    );
                    let restart_rect = Rect::from_min_size(
                        Pos2::new(right - 148.0, footer_y),
                        Vec2::new(148.0, 36.0),
                    );
                    if button(ui, restart_rect, text("Yeniden başlat", "Restart"), true, false, true) {
                        action = Some(Action::Restart);
                    }
                }
                Screen::UpToDate { latest } => {
                    let badge = Rect::from_min_size(
                        Pos2::new(x, rect.top() + 70.0),
                        Vec2::splat(56.0),
                    );
                    draw_gradient_check_badge(&painter, badge);
                    painter.text(
                        Pos2::new(x, rect.top() + 146.0),
                        Align2::LEFT_TOP,
                        text("VokalEdit güncel", "VokalEdit is up to date"),
                        FontId::proportional(22.0),
                        TEXT,
                    );
                    painter.text(
                        Pos2::new(x, rect.top() + 180.0),
                        Align2::LEFT_TOP,
                        if turkish() {
                            format!("v{latest} en son sürüm. Kontrol edildi, yeni bir şey yok.")
                        } else {
                            format!("v{latest} is the latest version. Checked, nothing new.")
                        },
                        FontId::proportional(12.5),
                        MUTED,
                    );
                    let restart_rect = Rect::from_min_size(
                        Pos2::new(right - 132.0, rect.bottom() - 30.0 - 36.0),
                        Vec2::new(132.0, 36.0),
                    );
                    if button(ui, restart_rect, text("Yeniden başlat", "Restart"), true, false, true) {
                        action = Some(Action::RestartApp);
                    }
                }
                Screen::Error(error) => {
                    painter.text(
                        Pos2::new(x, rect.top() + 70.0),
                        Align2::LEFT_TOP,
                        text("Güncelleme başarısız", "Update failed"),
                        FontId::proportional(22.0),
                        TEXT,
                    );
                    let message = crate::i18n::message(error);
                    let galley = painter.layout(
                        message,
                        FontId::proportional(13.0),
                        MUTED,
                        content_w.max(64.0),
                    );
                    painter.galley(Pos2::new(x, rect.top() + 108.0), galley, MUTED);
                    let button_y = rect.bottom() - 30.0 - 36.0;
                    let retry_rect = Rect::from_min_size(
                        Pos2::new(right - 176.0, button_y),
                        Vec2::new(176.0, 36.0),
                    );
                    let close_rect = Rect::from_min_size(
                        Pos2::new(retry_rect.left() - 10.0 - 84.0, button_y),
                        Vec2::new(84.0, 36.0),
                    );
                    if button(ui, close_rect, t("Close"), false, false, true) {
                        action = Some(Action::Dismiss);
                    }
                    if button(ui, retry_rect, t("Check for Updates"), true, false, true) {
                        action = Some(Action::Retry);
                    }
                }
            }
        });
    match action {
        Some(Action::Dismiss) => crate::updater::dismiss(),
        Some(Action::UpdateNow) => crate::updater::start_download(),
        Some(Action::Cancel) => crate::updater::cancel_download(),
        Some(Action::Restart) => {
            // The apply helper waits for this process to exit, then replaces
            // the files and relaunches VokalEdit.
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        Some(Action::RestartApp) => {
            crate::updater::dismiss();
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).spawn();
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        Some(Action::Retry) => crate::updater::request_manual_check(),
        None => {}
    }
}
