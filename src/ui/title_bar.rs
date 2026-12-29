//! Application-drawn title bar for the borderless Windows main window.
//!
//! On Linux and Android the system frame stays in place. The title bar uses
//! only existing egui/winit viewport commands for drag, minimize, maximize,
//! restore, close and edge resizing.

use eframe::egui::{
    self, Align2, Color32, Context, CursorIcon, FontId, Id, Pos2, Rect, ResizeDirection, Sense,
    Stroke, StrokeKind, TextureHandle, Ui, Vec2, ViewportCommand,
};
use std::{
    sync::{Mutex, OnceLock},
};

use super::theme;

pub(crate) const HEIGHT: f32 = 30.0;
const EDGE: f32 = 6.0;
const CORNER: f32 = 12.0;
const BUTTON_WIDTH: f32 = 46.0;
const LOGO_PNG: &[u8] = include_bytes!("../../assets/branding/vokaledit-icon.png");
const CLOSE_HOVER: Color32 = Color32::from_rgb(0xe8, 0x3a, 0x4f);

/// True when the standalone main window draws its own title bar.
pub(crate) fn enabled() -> bool {
    cfg!(windows)
}

/// Content rectangle below the custom title bar.
pub(crate) fn content_rect(window: Rect) -> Rect {
    if enabled() {
        Rect::from_min_max(
            Pos2::new(window.left(), window.top() + HEIGHT),
            window.max,
        )
    } else {
        window
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TitleBarAction {
    Minimize,
    ToggleMaximize,
    Close,
}

impl TitleBarAction {
    /// Map an action to a viewport command. Close returns `None` because the
    /// app must route it through the normal unsaved-changes close flow.
    pub(crate) fn viewport_command(self, maximized: bool) -> Option<ViewportCommand> {
        match self {
            Self::Minimize => Some(ViewportCommand::Minimized(true)),
            Self::ToggleMaximize => Some(ViewportCommand::Maximized(!maximized)),
            Self::Close => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MaxButtonIcon {
    Maximize,
    Restore,
}

/// Icon on the middle title bar button for the current window state.
pub(crate) fn max_button_icon(maximized: bool) -> MaxButtonIcon {
    if maximized {
        MaxButtonIcon::Restore
    } else {
        MaxButtonIcon::Maximize
    }
}

fn logo(ctx: &Context) -> TextureHandle {
    static CACHE: OnceLock<Mutex<Option<TextureHandle>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    let mut guard = cache.lock().unwrap_or_else(|error| error.into_inner());
    if guard.is_none() {
        let texture = if let Ok(image) = image::load_from_memory(LOGO_PNG) {
            let rgba = image.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let color = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
            ctx.load_texture("vokaledit-titlebar-logo", color, egui::TextureOptions::LINEAR)
        } else {
            ctx.load_texture(
                "vokaledit-titlebar-logo",
                egui::ColorImage::new([1, 1], vec![Color32::TRANSPARENT]),
                egui::TextureOptions::LINEAR,
            )
        };
        *guard = Some(texture);
    }
    guard.as_ref().expect("title bar logo texture").clone()
}

fn draw_minimize(painter: &egui::Painter, center: Pos2, color: Color32) {
    let y = center.y + 4.0;
    painter.line_segment(
        [Pos2::new(center.x - 5.0, y), Pos2::new(center.x + 5.0, y)],
        Stroke::new(1.2, color),
    );
}

fn draw_maximize(painter: &egui::Painter, center: Pos2, color: Color32) {
    let rect = Rect::from_center_size(center, Vec2::splat(9.0));
    painter.rect_stroke(rect, 0.0, Stroke::new(1.2, color), StrokeKind::Inside);
}

fn draw_restore(painter: &egui::Painter, center: Pos2, color: Color32) {
    let back = Rect::from_min_size(
        Pos2::new(center.x - 3.0, center.y - 5.0),
        Vec2::splat(8.0),
    );
    painter.rect_stroke(back, 0.0, Stroke::new(1.2, color), StrokeKind::Inside);
    let front = Rect::from_min_size(
        Pos2::new(center.x - 5.0, center.y - 3.0),
        Vec2::splat(8.0),
    );
    painter.rect_filled(front, 0.0, theme::SURFACE());
    painter.rect_stroke(front, 0.0, Stroke::new(1.2, color), StrokeKind::Inside);
}

fn draw_close(painter: &egui::Painter, center: Pos2, color: Color32) {
    let r = 4.5;
    let stroke = Stroke::new(1.3, color);
    painter.line_segment(
        [
            Pos2::new(center.x - r, center.y - r),
            Pos2::new(center.x + r, center.y + r),
        ],
        stroke,
    );
    painter.line_segment(
        [
            Pos2::new(center.x + r, center.y - r),
            Pos2::new(center.x - r, center.y + r),
        ],
        stroke,
    );
}

fn title_button(
    ui: &mut Ui,
    rect: Rect,
    id: &'static str,
    hover_fill: Color32,
    paint: impl FnOnce(&egui::Painter, Pos2, Color32),
) -> bool {
    let response = ui.interact(rect, Id::new(id), Sense::click());
    let hovered = response.hovered();
    if hovered {
        ui.painter().rect_filled(rect, 0.0, hover_fill);
    }
    let color = if hovered {
        Color32::WHITE
    } else {
        theme::TEXT()
    };
    paint(ui.painter(), rect.center(), color);
    response.clicked()
}

/// Draw the custom title bar and return the clicked action, if any.
pub(crate) fn show(
    ui: &mut Ui,
    title: &str,
    ctx: &Context,
    maximized: bool,
) -> Option<TitleBarAction> {
    if !enabled() {
        return None;
    }
    let window = ui.max_rect();
    let bar = Rect::from_min_size(window.min, Vec2::new(window.width(), HEIGHT));
    let painter = ui.painter();
    painter.rect_filled(bar, 0.0, theme::SURFACE());
    painter.line_segment(
        [bar.left_bottom(), bar.right_bottom()],
        Stroke::new(1.0, theme::BORDER()),
    );
    let logo_size = 18.0;
    let logo_rect = Rect::from_center_size(
        Pos2::new(bar.left() + 10.0 + logo_size * 0.5, bar.center().y),
        Vec2::splat(logo_size),
    );
    painter.image(
        logo(ctx).id(),
        logo_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    let close_rect = Rect::from_min_size(
        Pos2::new(bar.right() - BUTTON_WIDTH, bar.top()),
        Vec2::new(BUTTON_WIDTH, HEIGHT),
    );
    let max_rect = close_rect.translate(Vec2::new(-BUTTON_WIDTH, 0.0));
    let min_rect = max_rect.translate(Vec2::new(-BUTTON_WIDTH, 0.0));
    let title_rect = Rect::from_min_max(
        Pos2::new(bar.left() + 36.0, bar.top()),
        Pos2::new(min_rect.left() - 8.0, bar.bottom()),
    );
    if title_rect.width() > 8.0 {
        ui.painter().with_clip_rect(title_rect).text(
            Pos2::new(title_rect.left(), bar.center().y),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(12.5),
            theme::MUTED(),
        );
    }
    let drag_rect = Rect::from_min_max(bar.min, Pos2::new(min_rect.left(), bar.bottom()));
    let drag = ui.interact(
        drag_rect,
        ui.make_persistent_id("vokaledit-title-drag"),
        Sense::click_and_drag(),
    );
    let hover_fill = theme::SURFACE_2();
    let mut action = None;
    if title_button(ui, min_rect, "vokaledit-title-minimize", hover_fill, |painter, center, color| {
        draw_minimize(painter, center, color);
    }) {
        action = Some(TitleBarAction::Minimize);
    }
    let icon = max_button_icon(maximized);
    if title_button(ui, max_rect, "vokaledit-title-maximize", hover_fill, |painter, center, color| {
        match icon {
            MaxButtonIcon::Maximize => draw_maximize(painter, center, color),
            MaxButtonIcon::Restore => draw_restore(painter, center, color),
        }
    }) {
        action = Some(TitleBarAction::ToggleMaximize);
    }
    if title_button(ui, close_rect, "vokaledit-title-close", CLOSE_HOVER, draw_close) {
        action = Some(TitleBarAction::Close);
    }
    if action.is_none() {
        if drag.double_clicked() {
            action = Some(TitleBarAction::ToggleMaximize);
        } else if drag.dragged() && !maximized {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
    }
    action
}

/// Invisible resize handles on the edges and corners of the borderless window.
pub(crate) fn resize_handles(ui: &mut Ui, ctx: &Context, maximized: bool) {
    if !enabled() || maximized {
        return;
    }
    let r = ui.max_rect();
    let corners = [
        ("nw", ResizeDirection::NorthWest, CursorIcon::ResizeNwSe),
        ("ne", ResizeDirection::NorthEast, CursorIcon::ResizeNeSw),
        ("sw", ResizeDirection::SouthWest, CursorIcon::ResizeNeSw),
        ("se", ResizeDirection::SouthEast, CursorIcon::ResizeNwSe),
    ];
    let edges = [
        (
            "n",
            ResizeDirection::North,
            CursorIcon::ResizeVertical,
            Rect::from_min_max(
                Pos2::new(r.left() + CORNER, r.top()),
                Pos2::new(r.right() - CORNER, r.top() + EDGE),
            ),
        ),
        (
            "s",
            ResizeDirection::South,
            CursorIcon::ResizeVertical,
            Rect::from_min_max(
                Pos2::new(r.left() + CORNER, r.bottom() - EDGE),
                Pos2::new(r.right() - CORNER, r.bottom()),
            ),
        ),
        (
            "w",
            ResizeDirection::West,
            CursorIcon::ResizeHorizontal,
            Rect::from_min_max(
                Pos2::new(r.left(), r.top() + CORNER),
                Pos2::new(r.left() + EDGE, r.bottom() - CORNER),
            ),
        ),
        (
            "e",
            ResizeDirection::East,
            CursorIcon::ResizeHorizontal,
            Rect::from_min_max(
                Pos2::new(r.right() - EDGE, r.top() + CORNER),
                Pos2::new(r.right(), r.bottom() - CORNER),
            ),
        ),
    ];
    let corner_rects = [
        Rect::from_min_max(r.min, Pos2::new(r.left() + CORNER, r.top() + CORNER)),
        Rect::from_min_max(
            Pos2::new(r.right() - CORNER, r.top()),
            Pos2::new(r.right(), r.top() + CORNER),
        ),
        Rect::from_min_max(
            Pos2::new(r.left(), r.bottom() - CORNER),
            Pos2::new(r.left() + CORNER, r.bottom()),
        ),
        Rect::from_min_max(
            Pos2::new(r.right() - CORNER, r.bottom() - CORNER),
            r.max,
        ),
    ];
    for (name, direction, cursor, rect) in edges {
        let response = ui.interact(rect, Id::new(("vokaledit-resize", name)), Sense::drag());
        if response.hovered() {
            ctx.set_cursor_icon(cursor);
        }
        if response.is_pointer_button_down_on()
            && ui.input(|input| input.pointer.primary_pressed())
        {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
    for ((name, direction, cursor), rect) in corners.into_iter().zip(corner_rects) {
        let response = ui.interact(rect, Id::new(("vokaledit-resize", name)), Sense::drag());
        if response.hovered() {
            ctx.set_cursor_icon(cursor);
        }
        if response.is_pointer_button_down_on()
            && ui.input(|input| input.pointer.primary_pressed())
        {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn max_button_icon_follows_window_state() {
        assert_eq!(max_button_icon(false), MaxButtonIcon::Maximize);
        assert_eq!(max_button_icon(true), MaxButtonIcon::Restore);
    }

    #[test]
    fn maximize_action_toggles_state() {
        assert_eq!(
            TitleBarAction::ToggleMaximize.viewport_command(false),
            Some(ViewportCommand::Maximized(true))
        );
        assert_eq!(
            TitleBarAction::ToggleMaximize.viewport_command(true),
            Some(ViewportCommand::Maximized(false))
        );
    }

    #[test]
    fn minimize_action_minimizes_window() {
        assert_eq!(
            TitleBarAction::Minimize.viewport_command(false),
            Some(ViewportCommand::Minimized(true))
        );
    }

    #[test]
    fn close_action_uses_app_close_flow_not_a_direct_close() {
        assert_eq!(TitleBarAction::Close.viewport_command(false), None);
        assert_eq!(TitleBarAction::Close.viewport_command(true), None);
    }

    #[test]
    fn content_rect_starts_below_title_bar_when_enabled() {
        let window = Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(800.0, 600.0));
        let content = content_rect(window);
        if enabled() {
            assert_eq!(content.min, Pos2::new(10.0, 20.0 + HEIGHT));
            assert_eq!(content.max, window.max);
        } else {
            assert_eq!(content, window);
        }
    }
}
