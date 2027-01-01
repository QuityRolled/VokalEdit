//! Frameless update window with the four approved states:
//! update available, downloading, ready to install and up to date.
//! It uses the same dark installer tokens and branding as the installer.

use crate::{
    i18n::{language, t},
    updater::{progress_percent, Phase},
};
use eframe::egui::{self, Align2, Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, Vec2};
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
const BANNER_PNG: &[u8] = include_bytes!("../../assets/branding/vokaledit-banner.png");
const WIDTH: f32 = 560.0;
const TITLE_H: f32 = 44.0;
/// Above Settings (Foreground) but below prompts, which use [`crate::ui::prompt::PROMPT_ORDER`].
pub(crate) const WINDOW_ORDER: egui::Order = egui::Order::Tooltip;
const WINDOW_ID: &str = "update-window";
const POSITION_ID: &str = "update-window-position";
const TITLE_DRAG_ID: &str = "update-window-title-drag";

struct Textures {
    banner: Arc<egui::TextureHandle>,
}

fn textures(ctx: &egui::Context) -> Textures {
    static CACHE: OnceLock<Mutex<Option<Textures>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    if guard.is_none() {
        *guard = Some(Textures {
            banner: Arc::new(load_texture(ctx, "update-banner", BANNER_PNG)),
        });
    }
    let textures = guard.as_ref().unwrap();
    Textures {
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

fn clamp_position(pos: Pos2, bounds: Rect, size: Vec2) -> Pos2 {
    let max_x = (bounds.right() - size.x).max(bounds.left());
    let max_y = (bounds.bottom() - size.y).max(bounds.top());
    Pos2::new(
        pos.x.clamp(bounds.left(), max_x),
        pos.y.clamp(bounds.top(), max_y),
    )
}

fn draw_title_bar(
    ui: &mut egui::Ui,
    rect: Rect,
    banner: &egui::TextureHandle,
    show_close: bool,
    close_hover: &mut bool,
) -> bool {
    let painter = ui.painter().clone();
    painter.rect_filled(
        Rect::from_min_size(rect.min, Vec2::new(rect.width(), TITLE_H)),
        CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 },
        SURFACE,
    );
    let drag_rect = if show_close {
        Rect::from_min_max(
            rect.min,
            Pos2::new(rect.right() - 44.0, rect.top() + TITLE_H),
        )
    } else {
        Rect::from_min_size(rect.min, Vec2::new(rect.width(), TITLE_H))
    };
    let drag = ui.interact(drag_rect, egui::Id::new(TITLE_DRAG_ID), Sense::click_and_drag());
    let cursor = if drag.dragged() { CursorIcon::Grabbing } else { CursorIcon::Grab };
    let _ = drag.on_hover_cursor(cursor);
    let banner_size = Vec2::new(20.0 * 513.0 / 136.0, 20.0);
    let banner_rect = Rect::from_min_size(
        rect.min + Vec2::new(20.0, 12.0),
        banner_size,
    );
    painter.image(
        banner.id(),
        banner_rect,
        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    painter.text(
        rect.min + Vec2::new(20.0 + banner_size.x + 12.0, 14.0),
        Align2::LEFT_TOP,
        t("Updates"),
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

const NOTES_PAD_X: f32 = 14.0;
const NOTES_PAD_Y: f32 = 12.0;
const NOTES_BULLET_INDENT: f32 = 14.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoteKind {
    Heading,
    Bullet,
    Plain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NoteBlock {
    kind: NoteKind,
    text: String,
}

fn strip_bullet_marker(line: &str) -> Option<&str> {
    let rest = line.strip_prefix(['-', '*', '•'])?;
    rest.as_bytes()
        .first()
        .is_some_and(|byte| byte.is_ascii_whitespace())
        .then(|| rest.trim_start())
}

fn strip_inline_markdown(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < line.len() {
        if bytes[i] == b'[' {
            if let Some(close_rel) = line[i + 1..].find(']') {
                let label_end = i + 1 + close_rel;
                if bytes.get(label_end + 1) == Some(&b'(') {
                    if let Some(end_rel) = line[label_end + 2..].find(')') {
                        out.push_str(&line[i + 1..label_end]);
                        i = label_end + 2 + end_rel + 1;
                        continue;
                    }
                }
            }
        }
        if bytes[i] == b'`' {
            i += 1;
            continue;
        }
        if line[i..].starts_with("**") {
            i += 2;
            continue;
        }
        let ch = line[i..].chars().next().expect("valid UTF-8 boundary");
        out.push(ch);
        i += ch.len_utf8();
    }
    out.trim().to_owned()
}

fn note_blocks(notes: &str) -> Vec<NoteBlock> {
    let mut blocks = Vec::new();
    for raw in notes.lines() {
        let line = raw.trim();
        if line.is_empty()
            || line.starts_with("TR:")
            || (line.len() >= 3 && line.bytes().all(|byte| byte == b'-'))
        {
            continue;
        }
        let hashes = line.bytes().take_while(|byte| *byte == b'#').count();
        if (1..=6).contains(&hashes)
            && line.as_bytes().get(hashes).is_some_and(|byte| byte.is_ascii_whitespace())
        {
            let text = strip_inline_markdown(line[hashes..].trim());
            if !text.is_empty() {
                blocks.push(NoteBlock { kind: NoteKind::Heading, text });
            }
            continue;
        }
        let (kind, source) = match strip_bullet_marker(line) {
            Some(rest) => (NoteKind::Bullet, rest),
            None => (NoteKind::Plain, line),
        };
        let text = strip_inline_markdown(source);
        if !text.is_empty() {
            blocks.push(NoteBlock { kind, text });
        }
    }
    blocks
}

struct NoteLine {
    kind: NoteKind,
    galley: Arc<egui::Galley>,
    gap_before: f32,
}

fn note_style(kind: NoteKind) -> (FontId, Color32, f32, f32) {
    match kind {
        NoteKind::Heading => (
            FontId::proportional(14.0),
            Color32::WHITE,
            0.25,
            10.0,
        ),
        NoteKind::Bullet | NoteKind::Plain => (FontId::proportional(12.5), TEXT, 0.0, 3.0),
    }
}

fn layout_notes(
    fonts: &mut egui::epaint::text::FontsView<'_>,
    notes: &str,
    inner_width: f32,
) -> Vec<NoteLine> {
    let mut lines = Vec::new();
    for block in note_blocks(notes) {
        let (font, color, spacing, gap) = note_style(block.kind);
        let indent = if block.kind == NoteKind::Bullet {
            NOTES_BULLET_INDENT
        } else {
            0.0
        };
        let width = (inner_width - indent).max(32.0);
        let mut job = egui::text::LayoutJob::simple(block.text, font, color, width);
        job.sections[0].format.extra_letter_spacing = spacing;
        job.wrap.max_width = width;
        job.wrap.max_rows = usize::MAX;
        job.wrap.break_anywhere = true;
        let galley = fonts.layout_job(job);
        let gap_before = if lines.is_empty() { 0.0 } else { gap };
        lines.push(NoteLine {
            kind: block.kind,
            galley,
            gap_before,
        });
    }
    lines
}

fn notes_content_height(lines: &[NoteLine]) -> f32 {
    lines
        .iter()
        .map(|line| line.gap_before + line.galley.size().y)
        .sum()
}

fn draw_notes(
    painter: &egui::Painter,
    rect: Rect,
    lines: &[NoteLine],
    scroll: f32,
    max_scroll: f32,
) {
    painter.rect_filled(rect, 10.0, SURFACE);
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );
    let inner = rect.shrink2(Vec2::new(NOTES_PAD_X, NOTES_PAD_Y));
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
    let mut y = inner.top() - scroll;
    for line in lines {
        let row_y = y + line.gap_before;
        let height = line.galley.size().y;
        let row_bottom = row_y + height;
        y = row_bottom;
        if row_bottom < inner.top() || row_y > inner.bottom() {
            continue;
        }
        let text_x = inner.left()
            + if line.kind == NoteKind::Bullet {
                NOTES_BULLET_INDENT
            } else {
                0.0
            };
        if line.kind == NoteKind::Bullet {
            let first_line_center = line
                .galley
                .rows
                .first()
                .map(|row| row.rect().center().y)
                .unwrap_or(height * 0.5);
            clipped.circle_filled(
                Pos2::new(inner.left() + 3.0, row_y + first_line_center),
                2.0,
                PRIMARY,
            );
        }
        clipped.galley(Pos2::new(text_x, row_y), line.galley.clone(), TEXT);
    }
    if max_scroll > 0.0 {
        let track = Rect::from_min_size(
            Pos2::new(rect.right() - 7.0, inner.top()),
            Vec2::new(3.0, inner.height()),
        );
        painter.rect_filled(track, 1.5, TRACK);
        let visible = inner.height() / (inner.height() + max_scroll);
        let thumb_h = (inner.height() * visible).max(18.0);
        let travel = (inner.height() - thumb_h).max(0.0);
        let offset = if max_scroll > 0.0 {
            (scroll / max_scroll).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let thumb = Rect::from_min_size(
            Pos2::new(track.left(), inner.top() + travel * offset),
            Vec2::new(track.width(), thumb_h),
        );
        painter.rect_filled(thumb, 1.5, PRIMARY.gamma_multiply(0.8));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Dismiss,
    UpdateNow,
    Cancel,
    Restart,
    Retry,
}

enum Screen {
    Available {
        version: String,
        writable: bool,
        #[allow(dead_code)]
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
    Ready {
        version: String,
    },
    UpToDate {
        latest: String,
    },
    Error(String),
}

fn close_action(screen: &Screen) -> Action {
    match screen {
        Screen::Downloading { .. } => Action::Cancel,
        _ => Action::Dismiss,
    }
}

/// Shows the update window for the current updater phase.
pub fn show(ctx: &egui::Context, app: &mut crate::app::App) {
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
        Phase::Ready { version } => Screen::Ready {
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
    let notes_inner_width = WIDTH - 64.0 - NOTES_PAD_X * 2.0;
    let mut notes_lines = Vec::new();
    let mut notes_viewport_h = 150.0;
    let height = match &screen {
        Screen::Available { notes, writable, .. } => {
            notes_lines = ctx.fonts_mut(|fonts| layout_notes(fonts, notes, notes_inner_width));
            let content_h = notes_content_height(&notes_lines);
            let notes_h = (content_h + NOTES_PAD_Y * 2.0).max(44.0);
            let extra_footer = if *writable { 0.0 } else { 22.0 };
            let desired = 178.0 + notes_h + 26.0 + 36.0 + 30.0 + extra_footer;
            let max_height = (ctx.content_rect().height() - 24.0).max(300.0);
            let height = desired.min(max_height);
            notes_viewport_h = (height - 178.0 - 26.0 - 36.0 - 30.0 - extra_footer).max(44.0);
            height
        }
        Screen::Downloading { .. } => 420.0,
        Screen::Ready { .. } => 372.0,
        Screen::Error(_) => 360.0,
        Screen::UpToDate { .. } => 300.0,
    };
    let textures = textures(ctx);
    let mut action: Option<Action> = None;
    let close = close_action(&screen);
    if ctx.input_mut(|input| {
        input.consume_key(egui::Modifiers::NONE, egui::Key::Escape)
    }) {
        action = Some(close);
    }
    let bounds = ctx.content_rect();
    let size = Vec2::new(WIDTH, height);
    let position_id = egui::Id::new(POSITION_ID);
    let centered = Pos2::new(
        bounds.center().x - WIDTH * 0.5,
        bounds.center().y - height * 0.5,
    );
    let mut pos = ctx
        .data(|data| data.get_temp::<Pos2>(position_id))
        .unwrap_or(centered);
    // Apply the title-bar drag from the previous frame before placing the window.
    if let Some(response) = ctx.read_response(egui::Id::new(TITLE_DRAG_ID))
        && response.dragged()
    {
        let delta = ctx.input(|input| input.pointer.delta());
        if delta != Vec2::ZERO {
            pos += delta;
        }
    }
    pos = clamp_position(pos, bounds, size);
    ctx.data_mut(|data| data.insert_temp(position_id, pos));
    egui::Window::new(t("VokalEdit updates"))
        .id(egui::Id::new(WINDOW_ID))
        .order(WINDOW_ORDER)
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .movable(false)
        .fixed_size([WIDTH, height])
        .current_pos(pos)
        .constrain_to(bounds)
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
            if draw_title_bar(ui, rect, &textures.banner, true, &mut close_hover) {
                action = Some(close);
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
                    notes: _,
                } => {
                    // Branding banner above the heading, same asset as the installer.
                    let banner_w = 160.0;
                    let banner_h = banner_w * 136.0 / 513.0;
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
                        Vec2::new(content_w, notes_viewport_h),
                    );
                    let content_h = notes_content_height(&notes_lines);
                    let max_scroll = (content_h - notes_viewport_h + NOTES_PAD_Y * 2.0).max(0.0);
                    let scroll_id = ui.make_persistent_id(("update-notes-scroll", version.as_str()));
                    let scroll_delta = if ui.rect_contains_pointer(notes_rect) {
                        ui.input(|input| input.smooth_scroll_delta.y)
                    } else {
                        0.0
                    };
                    let mut scroll = ui
                        .ctx()
                        .data_mut(|data| *data.get_temp_mut_or_default::<f32>(scroll_id));
                    if scroll_delta != 0.0 {
                        scroll = (scroll - scroll_delta).clamp(0.0, max_scroll);
                    }
                    scroll = scroll.clamp(0.0, max_scroll);
                    ui.ctx().data_mut(|data| data.insert_temp(scroll_id, scroll));
                    draw_notes(&painter, notes_rect, &notes_lines, scroll, max_scroll);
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
                Screen::Ready { version } => {
                    painter.text(
                        Pos2::new(x, rect.top() + 68.0),
                        Align2::LEFT_TOP,
                        text("Güncelleme hazır", "Update ready"),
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
                    let steps_y = rect.top() + 148.0;
                    draw_step(
                        &painter,
                        Pos2::new(x, steps_y),
                        text("İndirildi ve SHA256 doğrulandı", "Downloaded and SHA256 verified"),
                        2,
                    );
                    draw_step(
                        &painter,
                        Pos2::new(x, steps_y + 30.0),
                        text(
                            "Yeniden başlatınca dosyalar değiştirilecek",
                            "Files will be replaced when you restart",
                        ),
                        0,
                    );
                    let footer_y = rect.bottom() - 30.0 - 36.0;
                    let footer_w = (right - x - 148.0 - 16.0).max(120.0);
                    let footer = painter.layout(
                        text(
                            "Yeniden başlat'a bastığında VokalEdit kapanır, dosyalar yeni sürümle değiştirilir ve VokalEdit yeniden açılır.",
                            "When you press Restart, VokalEdit closes, its files are replaced with the new version, and VokalEdit opens again.",
                        )
                        .to_owned(),
                        FontId::proportional(11.5),
                        MUTED,
                        footer_w,
                    );
                    let footer_text_y = footer_y + (36.0 - footer.size().y) * 0.5;
                    painter.galley(Pos2::new(x, footer_text_y), footer, MUTED);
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
                    let done_rect = Rect::from_min_size(
                        Pos2::new(right - 104.0, rect.bottom() - 30.0 - 36.0),
                        Vec2::new(104.0, 36.0),
                    );
                    if button(ui, done_rect, text("Tamam", "Done"), true, false, true) {
                        action = Some(Action::Dismiss);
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
        Some(Action::Restart) => app.request_update_restart(ctx),
        Some(Action::Retry) => crate::updater::request_manual_check(),
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V027_BODY: &str = r##"VokalEdit cloud build from run 194 (commit 943de09cf3eec2277835a38eeef481becf557bb3).
VokalEdit bulut derlemesi: çalıştırma 194 (commit 943de09cf3eec2277835a38eeef481becf557bb3).

## [v0.2.7] - 2026-12-30

Release: [v0.2.7](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.7)

### English

#### Changed

- Document render profiling flag
- Keep synthetic load work in release builds
- Set v0.2.7 release tag

#### Performance

- Profile stages, cache models and reuse unchanged groups

### Türkçe

#### Değişenler

- Document render profiling flag
- Performans oran testindeki sentetik yükü release derlemesinde de koru.
- Set v0.2.7 release tag

#### Performans

- VOKALEDIT_RENDER_PROFILE=1 ile model yükleme, akustik çıkarım, vocoder, son işlem ve dosya yazma aşamalarını zamanla. Standart renderer'ı banka, sürüm, dil ve cihaza göre önbelleğe al (son iki model), değişmeyen nota gruplarında önceki çıktıyı kullan ve render kuyruğunu çalmadan bağımsız tut. Önbellek kullanımı, değişmeyen gruplar, kuyruk sırası, çalma isteği, performans oranı ve bit-birebir çıktı için testler ekle.

### Downloads / İndirmeler

- Windows x64: VokalEdit-win-x64.zip is the main download. Unpack the archive and run vokaledit.exe.
- Windows x64: VokalEdit-win-x64.zip ana indirmedir. Arşivi açıp vokaledit.exe dosyasını çalıştırın.
- Windows installer: vokaledit-setup.exe installs for the current user only. Silent mode: vokaledit-setup.exe /S (optional /D=Folder).
- Windows kurucu: vokaledit-setup.exe yalnızca mevcut kullanıcı için kurar. Sessiz mod: vokaledit-setup.exe /S (isteğe bağlı /D=Klasör).
- Linux x64: unpack VokalEdit-linux-x64.tar.gz and run ./install.sh, or run ./vokaledit directly.
- Linux x64: VokalEdit-linux-x64.tar.gz arşivini açıp ./install.sh betiğini çalıştırın ya da doğrudan ./vokaledit dosyasını açın.
- Checksums: SHA256SUMS (used by the built-in updater).
- Sağlama toplamları: SHA256SUMS (uygulamanın kendi güncelleyicisi kullanır).

Keep the std-resources folder next to the app. Voice banks, models and phoneme data are not included; add your own resources.
std-resources klasörünü uygulamanın yanında tutun. Ses bankaları, modeller ve fonem verileri pakete dahil değildir; kendi kaynaklarınızı ekleyin.

VokalEdit is a fork of RynthVX (MIT). See LICENSE and NOTICE in the package.
VokalEdit, RynthVX (MIT) projesinin bir çatalıdır. LICENSE ve NOTICE dosyaları paketin içindedir."##;

    fn layout(body: &str) -> Vec<NoteLine> {
        let ctx = egui::Context::default();
        let mut frame = ctx.run_ui(Default::default(), |_| {});
        frame.textures_delta.clear();
        ctx.fonts_mut(|fonts| layout_notes(fonts, body, 468.0))
    }

    #[test]
    fn position_stays_inside_screen() {
        let bounds = Rect::from_min_size(Pos2::ZERO, Vec2::new(1000.0, 700.0));
        let size = Vec2::new(WIDTH, 372.0);
        assert_eq!(clamp_position(Pos2::new(-100.0, -50.0), bounds, size), Pos2::new(0.0, 0.0));
        assert_eq!(
            clamp_position(Pos2::new(900.0, 650.0), bounds, size),
            Pos2::new(440.0, 328.0)
        );
        let inside = Pos2::new(120.0, 80.0);
        assert_eq!(clamp_position(inside, bounds, size), inside);
        let small = Rect::from_min_size(Pos2::ZERO, Vec2::new(400.0, 300.0));
        assert_eq!(
            clamp_position(Pos2::new(50.0, 20.0), small, size),
            Pos2::new(0.0, 0.0)
        );
    }

    #[test]
    fn window_sits_above_settings_and_below_prompts() {
        assert!(WINDOW_ORDER > egui::Order::Foreground);
        assert!(crate::ui::prompt::PROMPT_ORDER > WINDOW_ORDER);
    }

    #[test]
    fn ready_and_downloading_windows_can_be_closed_with_x_or_escape() {
        let ready = Screen::Ready { version: "1.0.0".into() };
        assert_eq!(close_action(&ready), Action::Dismiss);
        let downloading = Screen::Downloading {
            version: "1.0.0".into(),
            asset_name: "VokalEdit-win-x64.zip".into(),
            downloaded: 0,
            total: 100,
            started: Instant::now(),
        };
        assert_eq!(close_action(&downloading), Action::Cancel);
    }

    #[test]
    fn markdown_headings_bullets_and_links_are_clean() {
        let blocks = note_blocks(
            "VokalEdit cloud build from run 194 (commit 943de09cf3eec2277835a38eeef481becf557bb3).\n\n\
             ## [v0.2.7] - 2026-12-30\n\n\
             Release: [v0.2.7](https://github.com/QuityRolled/VokalEdit/releases/tag/v0.2.7)\n\n\
             ### English\n\n#### Changed\n\n\
             - Document `render` profiling flag\n* Keep synthetic load work\n• Bullet item\n\n\
             TR: gizli çeviri satırı",
        );
        assert!(!blocks.is_empty());
        for block in &blocks {
            assert!(!block.text.contains('#'), "markdown heading leaked: {:?}", block.text);
            assert!(!block.text.contains('`'), "markdown code leaked: {:?}", block.text);
            assert!(!block.text.starts_with("- "), "markdown bullet leaked: {:?}", block.text);
            assert!(!block.text.starts_with("* "), "markdown bullet leaked: {:?}", block.text);
        }
        assert!(blocks.iter().all(|block| !block.text.starts_with("TR:")));
        assert_eq!(blocks[0].kind, NoteKind::Plain);
        assert_eq!(blocks[1].kind, NoteKind::Heading);
        assert_eq!(blocks[2].text, "Release: v0.2.7");
        assert_eq!(blocks[3].text, "English");
        assert_eq!(blocks[3].kind, NoteKind::Heading);
        assert_eq!(blocks[4].text, "Changed");
        assert_eq!(blocks[4].kind, NoteKind::Heading);
        assert_eq!(blocks[5].text, "Document render profiling flag");
        assert_eq!(blocks[5].kind, NoteKind::Bullet);
        assert_eq!(blocks[6].kind, NoteKind::Bullet);
        assert_eq!(blocks[7].kind, NoteKind::Bullet);
        assert_eq!(blocks[7].text, "Bullet item");
    }

    #[test]
    fn long_release_body_wraps_without_overlap_or_clipping() {
        let lines = layout(V027_BODY);
        assert!(lines.len() > 25, "expected all non-empty markdown lines, got {}", lines.len());
        let max_width = 468.0;
        let mut total_height = 0.0;
        let mut total_rows = 0;
        for line in &lines {
            let width = line.galley.size().x;
            let height = line.galley.size().y;
            assert!(height > 0.0, "empty galley for {:?}", line.kind);
            assert!(
                width <= max_width + 0.5,
                "text wider than the notes box: {width} > {max_width}"
            );
            let rows = line.galley.rows.len();
            assert!(rows >= 1);
            let expected_min = rows as f32 * 10.0;
            assert!(height >= expected_min, "galley height does not cover its rows");
            total_rows += rows;
            total_height += line.gap_before + height;
            assert!(line.gap_before >= 0.0);
        }
        assert!(total_rows > lines.len(), "long lines must wrap, got {total_rows} rows for {} blocks", lines.len());
        assert!(total_rows >= 45, "expected the full release body rows, got {total_rows}");
        assert!(total_height > 700.0, "long notes should be scrollable, got {total_height}");
        let blocks = note_blocks(V027_BODY);
        assert!(blocks.iter().any(|block| block.text == "Release: v0.2.7"));
        assert!(blocks.iter().any(|block| block.text == "Downloads / İndirmeler"));
        assert!(blocks.iter().all(|block| !block.text.starts_with('#')));
        assert!(blocks.iter().all(|block| !block.text.starts_with("- ")));
    }

    #[test]
    fn short_notes_stay_compact() {
        let short = "## [v0.2.9] - 2026-12-30\n\n### English\n\n- First item\n- Second item\n- Third item";
        let lines = layout(short);
        let height = notes_content_height(&lines);
        assert_eq!(lines.len(), 5);
        assert!(height < 150.0, "short notes should not leave a huge blank area: {height}");
        assert!(height > 40.0);
        let long_height = notes_content_height(&layout(V027_BODY));
        assert!(long_height > height * 4.0);
    }

    #[test]
    fn long_unbroken_url_breaks_inside_the_notes_box() {
        let long = format!(
            "https://github.com/QuityRolled/VokalEdit/releases/tag/{}",
            "v0.2.9-".repeat(30)
        );
        let lines = layout(&long);
        assert_eq!(lines.len(), 1);
        assert!(lines[0].galley.rows.len() > 1, "the long URL must wrap");
        assert!(lines[0].galley.size().x <= 468.5);
        assert!(lines[0].galley.size().y > 20.0);
    }
}
