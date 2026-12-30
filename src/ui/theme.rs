use eframe::egui::*;
mod fonts;
mod dropdown;
pub mod library;
pub mod palette;
pub use fonts::install as fonts;
pub use palette::{Palette, Slot};

/// Corner radius of buttons, dropdowns and toggle groups, so adjacent controls round alike.
pub const CONTROL_RADIUS: u8 = 8;
/// Corner radius of cards, panels and dialogs in the Midnight design language.
pub const PANEL_RADIUS: u8 = 12;
/// Pill-shaped badges and progress tracks.
pub const PILL_RADIUS: u8 = 255;

/// Success check marks use the site accent color.
pub const GREEN: Color32 = Color32::from_rgb(0xff, 0x9f, 0x5a);
/// Vivid green that marks the active track in the arrangement.
pub const ACTIVE_TRACK: Color32 = Color32::from_rgb(0x35, 0xe0, 0x8a);
/// Thin focus outline for the focused panel, piano roll or arrangement.
pub const FOCUS_LINE: Color32 = Color32::from_rgb(0xff, 0x7a, 0xb6);

macro_rules! tokens {
    ($($name:ident => $field:ident),* $(,)?) => {
        $(
            #[allow(non_snake_case)]
            #[inline]
            pub fn $name() -> Color32 {
                palette::tokens().$field
            }
        )*
    };
}

tokens! {
    BACKGROUND => background,
    PANEL => panel,
    CANVAS => canvas,
    ROW => row,
    BLACK_ROW => black_row,
    GRID => grid,
    GRID_BACKGROUND => grid_background,
    NOTE_COLOR => note_color,
    NOTE_INACTIVE => note_inactive,
    NOTE_SELECTED => note_selected,
    NOTE_BORDER => note_border,
    ROW_LINE => row_line,
    BAR_LINE => bar_line,
    BEAT_LINE => beat_line,
    SUBDIVISION_LINE => subdivision_line,
    WHITE_KEY => white_key,
    WHITE_KEY_EDGE => white_key_edge,
    WHITE_KEY_LABEL => white_key_label,
    BLACK_KEY => black_key,
    TEXT => text,
    MUTED => muted,
    ICON_TOOL => icon_tool,
    EDGE => edge,
    BORDER => border,
    BUTTON => button,
    BUTTON_HOVER => button_hover,
    BUTTON_ACTIVE => button_active,
    DIALOG => dialog,
    DIALOG_BORDER => dialog_border,
    SURFACE => surface,
    SURFACE_2 => surface_2,
    DIVIDER => divider,
    PRIMARY => primary,
    ACCENT => accent,
    ON_PRIMARY => on_primary,
    TRACK => track,
    HERO_TOP => hero_top,
}

pub fn accent(ui: &Ui) -> Color32 {
    ui.visuals().selection.stroke.color
}

/// Accent of the track kind being edited, straight from the active theme.
pub fn track_accent(instrument: bool) -> Color32 {
    let palette = palette::tokens().palette;
    palette::rgb(if instrument { palette.instrument_accent } else { palette.voice_accent })
}

pub fn set_accent(ui: &mut Ui, instrument: bool) {
    let color = track_accent(instrument);
    let fill = color.lerp_to_gamma(SURFACE_2(), 0.68);
    if ui.ctx().style_of(Theme::Dark).visuals.selection.stroke.color != color {
        ui.ctx().style_mut_of(Theme::Dark, |style| {
            style.visuals.selection.stroke = Stroke::new(1.0, color);
            style.visuals.selection.bg_fill = fill;
        });
    }
    ui.visuals_mut().selection.stroke = Stroke::new(1.0, color);
    ui.visuals_mut().selection.bg_fill = fill;
}

pub fn section_title_font() -> FontId {
    FontId::new(12.0, FontFamily::Name("SectionTitle".into()))
}

/// Keep widget geometry identical while hovering, pressing, opening or disabling it.
pub fn set_widget_corner_radius(ui: &mut Ui, radius: u8) {
    let widgets = &mut ui.visuals_mut().widgets;
    for state in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        state.corner_radius = CornerRadius::same(radius);
    }
}

/// The app's combo box. Its options are drawn without a frame until highlighted, so the
/// theme's fractional border on that frame would nudge their text; the popup drops it.
pub fn dropdown(id_salt: impl AsIdSalt) -> dropdown::Dropdown {
    dropdown::Dropdown::new(id_salt)
}

/// Paints a rounded rectangle filled with a linear gradient in sRGB space.
/// 0° runs left-to-right; 135° runs from top-left toward bottom-right.
pub fn gradient_rounded_rect(
    painter: &Painter,
    rect: Rect,
    radius: f32,
    start: Color32,
    end: Color32,
    angle_degrees: f32,
) {
    if !rect.is_positive() {
        return;
    }
    let direction = angle_degrees.to_radians();
    let dir = vec2(direction.cos(), direction.sin());
    let center = rect.center();
    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()];
    let project = |point: Pos2| {
        let vector = point - center;
        vector.x * dir.x + vector.y * dir.y
    };
    let min = corners.iter().map(|&point| project(point)).fold(f32::INFINITY, f32::min);
    let max = corners.iter().map(|&point| project(point)).fold(f32::NEG_INFINITY, f32::max);
    let mix = |a: u8, b: u8, t: f32| -> u8 {
        (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round().clamp(0.0, 255.0) as u8
    };
    let color_at = |point: Pos2| -> Color32 {
        let t = if max > min {
            ((project(point) - min) / (max - min)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        Color32::from_rgb(
            mix(start.r(), end.r(), t),
            mix(start.g(), end.g(), t),
            mix(start.b(), end.b(), t),
        )
    };
    let radius = radius.min(rect.width() * 0.5).min(rect.height() * 0.5).max(0.0);
    let mut points = Vec::with_capacity(28);
    if radius > 0.0 {
        use std::f32::consts::{FRAC_PI_2, PI};
        for (cx, cy, first) in [
            (rect.left() + radius, rect.top() + radius, PI),
            (rect.right() - radius, rect.top() + radius, PI + FRAC_PI_2),
            (rect.right() - radius, rect.bottom() - radius, 0.0),
            (rect.left() + radius, rect.bottom() - radius, FRAC_PI_2),
        ] {
            for step in 0..=6 {
                let angle = first + step as f32 * FRAC_PI_2 / 6.0;
                points.push(pos2(cx + radius * angle.cos(), cy + radius * angle.sin()));
            }
        }
    } else {
        points.extend(corners);
    }
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color_at(center));
    for &point in &points {
        mesh.colored_vertex(point, color_at(point));
    }
    let count = points.len() as u32;
    for index in 0..count {
        mesh.add_triangle(0, index + 1, (index + 1) % count + 1);
    }
    painter.add(Shape::mesh(mesh));
}

/// Primary accent gradient used by notes and progress fills (horizontal 0°).
pub fn accent_gradient_horizontal(painter: &Painter, rect: Rect, radius: f32) {
    gradient_rounded_rect(painter, rect, radius, PRIMARY(), ACCENT(), 0.0);
}

/// Primary accent gradient used by primary buttons and badges (135°).
pub fn accent_gradient_diagonal(painter: &Painter, rect: Rect, radius: f32) {
    gradient_rounded_rect(painter, rect, radius, PRIMARY(), ACCENT(), 135.0);
}

/// A progress rail in the theme track color with a primary-to-accent horizontal fill.
pub fn progress_bar(ui: &mut Ui, fraction: f32, width: f32) -> Response {
    let height = 12.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width.max(40.0), height), Sense::hover());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let fraction = if fraction.is_finite() { fraction.clamp(0.0, 1.0) } else { 0.0 };
    ui.painter().rect_filled(rect, height * 0.5, TRACK());
    let inner = rect.shrink(2.0);
    let fill_width = inner.width() * fraction;
    if fill_width > 0.0 {
        let fill = Rect::from_min_size(inner.min, vec2(fill_width, inner.height()));
        accent_gradient_horizontal(ui.painter(), fill, inner.height() * 0.5);
    }
    response
}

/// Primary action button with the diagonal accent gradient and on-primary label.
pub fn gradient_button(ui: &mut Ui, text: &str, size: Vec2, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let response = response.on_hover_cursor(if enabled { CursorIcon::PointingHand } else { CursorIcon::Default });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let radius = f32::from(CONTROL_RADIUS);
    if enabled {
        let (start, end) = if response.is_pointer_button_down_on() {
            (PRIMARY().gamma_multiply(0.88), ACCENT().gamma_multiply(0.88))
        } else if response.hovered() {
            (PRIMARY().lerp_to_gamma(Color32::WHITE, 0.08), ACCENT().lerp_to_gamma(Color32::WHITE, 0.08))
        } else {
            (PRIMARY(), ACCENT())
        };
        gradient_rounded_rect(ui.painter(), rect, radius, start, end, 135.0);
    } else {
        ui.painter().rect_filled(rect, radius, SURFACE_2());
        ui.painter().rect_stroke(rect, CornerRadius::same(CONTROL_RADIUS), Stroke::new(1.0, BORDER()), StrokeKind::Inside);
    }
    let color = if enabled { ON_PRIMARY() } else { MUTED() };
    let galley = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(12.0), color);
    ui.painter().galley(rect.center() - galley.size() * 0.5, galley, color);
    response
}

pub fn install(ctx: &Context) {
    let mut style = Style {
        visuals: Visuals::dark(),
        ..Default::default()
    };
    let touch = cfg!(target_os = "android");
    style.spacing.item_spacing = vec2(if touch { 8.0 } else { 6.0 }, if touch { 8.0 } else { 6.0 });
    style.spacing.button_padding = vec2(if touch { 10.0 } else { 7.0 }, if touch { 8.0 } else { 4.0 });
    style.spacing.interact_size = if touch { vec2(44.0, 44.0) } else { vec2(40.0, 24.0) };
    let body = if touch { 15.0 } else { 12.0 };
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(body));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(body));
    ctx.set_theme(Theme::Dark);
    ctx.set_style_of(Theme::Dark, style);
    restyle(ctx);
}

/// Switches the live palette and repaints egui's own widget visuals from it.
pub fn apply(ctx: &Context, palette: Palette) {
    if palette::set(palette) {
        restyle(ctx);
        ctx.request_repaint();
    }
}

fn restyle(ctx: &Context) {
    ctx.style_mut_of(Theme::Dark, |style| {
        let visuals = &mut style.visuals;
        visuals.panel_fill = PANEL();
        visuals.window_fill = SURFACE();
        visuals.extreme_bg_color = TRACK();
        visuals.override_text_color = Some(TEXT());
        visuals.window_stroke = Stroke::new(1.0, BORDER());
        let accent = track_accent(false);
        visuals.selection.bg_fill = accent.lerp_to_gamma(SURFACE_2(), 0.68);
        visuals.selection.stroke = Stroke::new(1.0, accent);
        let widgets = &mut visuals.widgets;
        widgets.noninteractive.bg_fill = BACKGROUND();
        widgets.noninteractive.weak_bg_fill = BACKGROUND();
        widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER());
        widgets.noninteractive.fg_stroke = Stroke::new(1.0, MUTED());
        for (state, fill, foreground) in [
            (&mut widgets.inactive, BUTTON(), ICON_TOOL()),
            (&mut widgets.hovered, BUTTON_HOVER(), TEXT()),
            (&mut widgets.active, BUTTON_ACTIVE(), TEXT()),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::new(0.5, BORDER());
            state.fg_stroke.color = foreground;
            state.corner_radius = CornerRadius::same(CONTROL_RADIUS);
        }
        widgets.open.bg_fill = SURFACE();
        widgets.open.weak_bg_fill = SURFACE_2();
        widgets.open.fg_stroke.color = TEXT();
    });
}
