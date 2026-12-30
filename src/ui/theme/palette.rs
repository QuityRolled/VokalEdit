//! The editable theme colors and the interface tokens derived from them.
//!
//! A [`Palette`] holds the eleven colors the Appearance page edits. Every other
//! interface color (hover states, borders, secondary text, grid subdivisions…) is
//! derived from those so a theme stays coherent with only a handful of choices.

use eframe::egui::Color32;
use serde::{Deserialize, Deserializer, Serialize, de::Error as _};
use std::sync::RwLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Palette {
    #[serde(with = "hex")]
    pub panels: [u8; 3],
    #[serde(with = "hex")]
    pub controls: [u8; 3],
    #[serde(with = "hex")]
    pub voice_accent: [u8; 3],
    #[serde(with = "hex")]
    pub instrument_accent: [u8; 3],
    #[serde(with = "hex")]
    pub grid_light: [u8; 3],
    #[serde(with = "hex")]
    pub grid_dark: [u8; 3],
    #[serde(with = "hex")]
    pub piano_light: [u8; 3],
    #[serde(with = "hex")]
    pub piano_dark: [u8; 3],
    #[serde(with = "hex")]
    pub text: [u8; 3],
    #[serde(with = "hex")]
    pub grid_lines: [u8; 3],
    #[serde(with = "hex")]
    pub chrome: [u8; 3],
    #[serde(with = "hex")]
    pub note_color: [u8; 3],
    #[serde(with = "hex")]
    pub note_inactive: [u8; 3],
    #[serde(with = "hex")]
    pub note_selected: [u8; 3],
    #[serde(with = "hex")]
    pub note_border: [u8; 3],
    #[serde(with = "hex")]
    pub grid_background: [u8; 3],
    #[serde(with = "hex")]
    pub surface: [u8; 3],
    #[serde(with = "hex")]
    pub border: [u8; 3],
    #[serde(with = "hex")]
    pub muted: [u8; 3],
    #[serde(with = "hex")]
    pub accent: [u8; 3],
    #[serde(with = "hex")]
    pub on_primary: [u8; 3],
    #[serde(with = "hex")]
    pub track: [u8; 3],
    #[serde(with = "hex")]
    pub hero_top: [u8; 3],
}

#[derive(Deserialize)]
struct PaletteRaw {
    #[serde(with = "hex")]
    panels: [u8; 3],
    #[serde(with = "hex")]
    controls: [u8; 3],
    #[serde(with = "hex")]
    voice_accent: [u8; 3],
    #[serde(with = "hex")]
    instrument_accent: [u8; 3],
    #[serde(with = "hex")]
    grid_light: [u8; 3],
    #[serde(with = "hex")]
    grid_dark: [u8; 3],
    #[serde(with = "hex")]
    piano_light: [u8; 3],
    #[serde(with = "hex")]
    piano_dark: [u8; 3],
    #[serde(with = "hex")]
    text: [u8; 3],
    #[serde(with = "hex")]
    grid_lines: [u8; 3],
    #[serde(with = "hex")]
    chrome: [u8; 3],
    #[serde(default)]
    note_color: Option<String>,
    #[serde(default)]
    note_inactive: Option<String>,
    #[serde(default)]
    note_selected: Option<String>,
    #[serde(default)]
    note_border: Option<String>,
    #[serde(default)]
    grid_background: Option<String>,
    #[serde(default)]
    surface: Option<String>,
    #[serde(default)]
    border: Option<String>,
    #[serde(default)]
    muted: Option<String>,
    #[serde(default)]
    accent: Option<String>,
    #[serde(default)]
    on_primary: Option<String>,
    #[serde(default)]
    track: Option<String>,
    #[serde(default)]
    hero_top: Option<String>,
}

fn parse_hex(text: &str) -> Result<[u8; 3], String> {
    let digits = text
        .strip_prefix('#')
        .filter(|digits| digits.len() == 6 && digits.is_ascii())
        .ok_or_else(|| format!("invalid color {text:?}, expected #RRGGBB"))?;
    let channel = |index: usize| {
        u8::from_str_radix(&digits[index..index + 2], 16)
            .map_err(|_| format!("invalid color {text:?}"))
    };
    Ok([channel(0)?, channel(2)?, channel(4)?])
}

impl<'de> Deserialize<'de> for Palette {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = PaletteRaw::deserialize(deserializer)?;
        let fill = |value: Option<String>, fallback: [u8; 3]| -> Result<[u8; 3], D::Error> {
            match value {
                Some(text) => parse_hex(&text).map_err(D::Error::custom),
                None => Ok(fallback),
            }
        };
        let note_color = fill(raw.note_color, raw.voice_accent)?;
        let note_inactive = fill(
            raw.note_inactive,
            [
                raw.voice_accent[0].saturating_mul(7) / 10,
                raw.voice_accent[1].saturating_mul(7) / 10,
                raw.voice_accent[2].saturating_mul(7) / 10,
            ],
        )?;
        let note_selected = fill(
            raw.note_selected,
            [
                raw.voice_accent[0].saturating_add(40),
                raw.voice_accent[1].saturating_add(40),
                raw.voice_accent[2].saturating_add(40),
            ],
        )?;
        let note_border = fill(raw.note_border, note_color)?;
        let grid_background = fill(raw.grid_background, raw.grid_dark)?;
        let mix = |a: [u8; 3], b: [u8; 3], amount: f32| -> [u8; 3] {
            let mixed = rgb(a).lerp_to_gamma(rgb(b), amount);
            [mixed.r(), mixed.g(), mixed.b()]
        };
        let surface = fill(raw.surface, mix(raw.panels, raw.text, 0.10))?;
        let border = fill(raw.border, mix(raw.panels, raw.text, 0.077))?;
        let muted = fill(raw.muted, mix(raw.text, raw.panels, 0.42))?;
        let accent = fill(raw.accent, raw.voice_accent)?;
        let on_primary = fill(raw.on_primary, mix(raw.chrome, raw.panels, 0.45))?;
        let track = fill(raw.track, raw.controls)?;
        let hero_top = fill(raw.hero_top, raw.chrome)?;
        Ok(Self {
            panels: raw.panels,
            controls: raw.controls,
            voice_accent: raw.voice_accent,
            instrument_accent: raw.instrument_accent,
            grid_light: raw.grid_light,
            grid_dark: raw.grid_dark,
            piano_light: raw.piano_light,
            piano_dark: raw.piano_dark,
            text: raw.text,
            grid_lines: raw.grid_lines,
            chrome: raw.chrome,
            note_color,
            note_inactive,
            note_selected,
            note_border,
            grid_background,
            surface,
            border,
            muted,
            accent,
            on_primary,
            track,
            hero_top,
        })
    }
}

impl Default for Palette {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Panels,
    Controls,
    VoiceAccent,
    InstrumentAccent,
    GridLight,
    GridDark,
    PianoLight,
    PianoDark,
    Text,
    GridLines,
    Chrome,
    NoteColor,
    NoteInactive,
    NoteSelected,
    NoteBorder,
    GridBackground,
    Surface,
    Border,
    Muted,
    Accent,
    OnPrimary,
    Track,
    HeroTop,
}

impl Slot {
    pub const ALL: [Self; 23] = [
        Self::Panels,
        Self::Controls,
        Self::VoiceAccent,
        Self::InstrumentAccent,
        Self::GridLight,
        Self::GridDark,
        Self::PianoLight,
        Self::PianoDark,
        Self::Text,
        Self::GridLines,
        Self::Chrome,
        Self::NoteColor,
        Self::NoteInactive,
        Self::NoteSelected,
        Self::NoteBorder,
        Self::GridBackground,
        Self::Surface,
        Self::Border,
        Self::Muted,
        Self::Accent,
        Self::OnPrimary,
        Self::Track,
        Self::HeroTop,
    ];

    pub fn label(self) -> &'static str {
        crate::i18n::t(match self {
            Self::Panels => "Main Panels",
            Self::Controls => "Buttons / Controls",
            Self::VoiceAccent => "Voice Accent",
            Self::InstrumentAccent => "Instrument Accent",
            Self::GridLight => "Grid (Light Rows)",
            Self::GridDark => "Grid (Dark Rows)",
            Self::PianoLight => "Piano (Light Keys)",
            Self::PianoDark => "Piano (Dark Keys)",
            Self::Text => "Text",
            Self::GridLines => "Grid Lines",
            Self::Chrome => "Tabs / Menu Bar",
            Self::NoteColor => "Note / Pitch Color",
            Self::NoteInactive => "Inactive Note",
            Self::NoteSelected => "Selected Note",
            Self::NoteBorder => "Note Border",
            Self::GridBackground => "Grid Background",
            Self::Surface => "Surface",
            Self::Border => "Border",
            Self::Muted => "Muted Text",
            Self::Accent => "Accent",
            Self::OnPrimary => "On-Primary Text",
            Self::Track => "Progress Track",
            Self::HeroTop => "Hero Top",
        })
    }
}

impl Palette {
    /// The Midnight palette from the VokalEdit website design.
    pub const DEFAULT: Self = Self {
        panels: [0x17, 0x1e, 0x30],
        controls: [0x1e, 0x27, 0x40],
        voice_accent: [0xff, 0x7a, 0xb6],
        instrument_accent: [0xff, 0x9f, 0x5a],
        grid_light: [0x1e, 0x27, 0x40],
        grid_dark: [0x0e, 0x13, 0x20],
        piano_light: [0xf2, 0xf5, 0xff],
        piano_dark: [0x17, 0x1e, 0x30],
        text: [0xf2, 0xf5, 0xff],
        grid_lines: [0x2a, 0x34, 0x50],
        chrome: [0x0e, 0x13, 0x20],
        note_color: [0xff, 0x7a, 0xb6],
        note_inactive: [0xb2, 0x55, 0x7f],
        note_selected: [0xff, 0x9f, 0x5a],
        note_border: [0x1a, 0x20, 0x33],
        grid_background: [0x17, 0x1e, 0x30],
        surface: [0x17, 0x1e, 0x30],
        border: [0x2a, 0x34, 0x50],
        muted: [0x98, 0xa4, 0xc2],
        accent: [0xff, 0x9f, 0x5a],
        on_primary: [0x1a, 0x20, 0x33],
        track: [0x23, 0x2c, 0x45],
        hero_top: [0x1b, 0x23, 0x38],
    };

    /// Palette stored by releases before v0.1.95 (the old Default preset).
    pub const LEGACY_DEFAULT: Self = Self {
        panels: [45, 43, 46],
        controls: [68, 66, 71],
        voice_accent: [125, 178, 53],
        instrument_accent: [72, 156, 229],
        grid_light: [39, 39, 41],
        grid_dark: [31, 31, 33],
        piano_light: [147, 145, 155],
        piano_dark: [31, 31, 33],
        text: [201, 199, 204],
        grid_lines: [105, 102, 108],
        chrome: [27, 27, 29],
        note_color: [125, 178, 53],
        note_inactive: [87, 124, 37],
        note_selected: [165, 218, 93],
        note_border: [125, 178, 53],
        grid_background: [31, 31, 33],
        surface: [0, 0, 0],
        border: [0, 0, 0],
        muted: [0, 0, 0],
        accent: [0, 0, 0],
        on_primary: [0, 0, 0],
        track: [0, 0, 0],
        hero_top: [0, 0, 0],
    };

    /// Palette stored by the old built-in Midnight preset.
    pub const LEGACY_MIDNIGHT: Self = Self {
        panels: [0x1e, 0x22, 0x2e],
        controls: [0x2f, 0x35, 0x48],
        voice_accent: [0x70, 0xcc, 0x96],
        instrument_accent: [0x68, 0x9c, 0xff],
        grid_light: [0x1b, 0x1f, 0x2a],
        grid_dark: [0x15, 0x18, 0x21],
        piano_light: [0x9e, 0xa6, 0xbe],
        piano_dark: [0x17, 0x1a, 0x24],
        text: [0xce, 0xd5, 0xe8],
        grid_lines: [0x54, 0x5e, 0x7c],
        chrome: [0x10, 0x12, 0x1a],
        note_color: [0x70, 0xcc, 0x96],
        note_inactive: [78, 142, 105],
        note_selected: [152, 244, 190],
        note_border: [0x70, 0xcc, 0x96],
        grid_background: [0x15, 0x18, 0x21],
        surface: [0, 0, 0],
        border: [0, 0, 0],
        muted: [0, 0, 0],
        accent: [0, 0, 0],
        on_primary: [0, 0, 0],
        track: [0, 0, 0],
        hero_top: [0, 0, 0],
    };

    /// Compares only the original palette fields stored by older preferences.
    pub fn same_legacy_colors(&self, other: &Self) -> bool {
        self.panels == other.panels
            && self.controls == other.controls
            && self.voice_accent == other.voice_accent
            && self.instrument_accent == other.instrument_accent
            && self.grid_light == other.grid_light
            && self.grid_dark == other.grid_dark
            && self.piano_light == other.piano_light
            && self.piano_dark == other.piano_dark
            && self.text == other.text
            && self.grid_lines == other.grid_lines
            && self.chrome == other.chrome
            && self.note_color == other.note_color
            && self.note_inactive == other.note_inactive
            && self.note_selected == other.note_selected
            && self.note_border == other.note_border
            && self.grid_background == other.grid_background
    }

    pub fn get(&self, slot: Slot) -> [u8; 3] {
        *self.slot(slot)
    }

    pub fn slot_mut(&mut self, slot: Slot) -> &mut [u8; 3] {
        match slot {
            Slot::Panels => &mut self.panels,
            Slot::Controls => &mut self.controls,
            Slot::VoiceAccent => &mut self.voice_accent,
            Slot::InstrumentAccent => &mut self.instrument_accent,
            Slot::GridLight => &mut self.grid_light,
            Slot::GridDark => &mut self.grid_dark,
            Slot::PianoLight => &mut self.piano_light,
            Slot::PianoDark => &mut self.piano_dark,
            Slot::Text => &mut self.text,
            Slot::GridLines => &mut self.grid_lines,
            Slot::Chrome => &mut self.chrome,
            Slot::NoteColor => &mut self.note_color,
            Slot::NoteInactive => &mut self.note_inactive,
            Slot::NoteSelected => &mut self.note_selected,
            Slot::NoteBorder => &mut self.note_border,
            Slot::GridBackground => &mut self.grid_background,
            Slot::Surface => &mut self.surface,
            Slot::Border => &mut self.border,
            Slot::Muted => &mut self.muted,
            Slot::Accent => &mut self.accent,
            Slot::OnPrimary => &mut self.on_primary,
            Slot::Track => &mut self.track,
            Slot::HeroTop => &mut self.hero_top,
        }
    }

    fn slot(&self, slot: Slot) -> &[u8; 3] {
        match slot {
            Slot::Panels => &self.panels,
            Slot::Controls => &self.controls,
            Slot::VoiceAccent => &self.voice_accent,
            Slot::InstrumentAccent => &self.instrument_accent,
            Slot::GridLight => &self.grid_light,
            Slot::GridDark => &self.grid_dark,
            Slot::PianoLight => &self.piano_light,
            Slot::PianoDark => &self.piano_dark,
            Slot::Text => &self.text,
            Slot::GridLines => &self.grid_lines,
            Slot::Chrome => &self.chrome,
            Slot::NoteColor => &self.note_color,
            Slot::NoteInactive => &self.note_inactive,
            Slot::NoteSelected => &self.note_selected,
            Slot::NoteBorder => &self.note_border,
            Slot::GridBackground => &self.grid_background,
            Slot::Surface => &self.surface,
            Slot::Border => &self.border,
            Slot::Muted => &self.muted,
            Slot::Accent => &self.accent,
            Slot::OnPrimary => &self.on_primary,
            Slot::Track => &self.track,
            Slot::HeroTop => &self.hero_top,
        }
    }

    pub fn color(&self, slot: Slot) -> Color32 {
        rgb(self.get(slot))
    }
}

pub fn rgb([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Every color the interface paints with, resolved once whenever the palette changes.
#[derive(Clone, Copy)]
pub struct Tokens {
    pub palette: Palette,
    pub background: Color32,
    pub panel: Color32,
    pub canvas: Color32,
    pub row: Color32,
    pub black_row: Color32,
    pub grid: Color32,
    pub grid_background: Color32,
    pub note_color: Color32,
    pub note_inactive: Color32,
    pub note_selected: Color32,
    pub note_border: Color32,
    pub row_line: Color32,
    pub bar_line: Color32,
    pub beat_line: Color32,
    pub subdivision_line: Color32,
    pub white_key: Color32,
    pub white_key_edge: Color32,
    pub white_key_label: Color32,
    pub black_key: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub icon_tool: Color32,
    pub edge: Color32,
    pub border: Color32,
    pub button: Color32,
    pub button_hover: Color32,
    pub button_active: Color32,
    pub dialog: Color32,
    pub dialog_border: Color32,
    pub surface: Color32,
    pub surface_2: Color32,
    pub divider: Color32,
    pub primary: Color32,
    pub accent: Color32,
    pub on_primary: Color32,
    pub track: Color32,
    pub hero_top: Color32,
}

impl Tokens {
    pub fn resolve(palette: Palette) -> Self {
        let p = |slot| palette.color(slot);
        let (panel, controls, text, chrome) =
            (p(Slot::Panels), p(Slot::Controls), p(Slot::Text), p(Slot::Chrome));
        let (grid_dark, lines, white_key, black_key) =
            (p(Slot::GridDark), p(Slot::GridLines), p(Slot::PianoLight), p(Slot::PianoDark));
        let (surface, border, muted, accent, on_primary, track, hero_top) = (
            p(Slot::Surface),
            p(Slot::Border),
            p(Slot::Muted),
            p(Slot::Accent),
            p(Slot::OnPrimary),
            p(Slot::Track),
            p(Slot::HeroTop),
        );
        Self {
            palette,
            background: chrome,
            panel,
            canvas: chrome,
            row: p(Slot::GridLight),
            black_row: grid_dark,
            grid: lines.lerp_to_gamma(grid_dark, 0.64),
            grid_background: p(Slot::GridBackground),
            note_color: p(Slot::NoteColor),
            note_inactive: p(Slot::NoteInactive),
            note_selected: p(Slot::NoteSelected),
            note_border: p(Slot::NoteBorder),
            // FL's note separators sit just below the dark-row color, making
            // adjacent natural-note rows distinct without bright grid stripes.
            row_line: Color32::from_rgb(
                grid_dark.r().saturating_sub(3),
                grid_dark.g().saturating_sub(3),
                grid_dark.b().saturating_sub(3),
            ),
            bar_line: lines,
            beat_line: lines.lerp_to_gamma(grid_dark, 0.47),
            subdivision_line: lines.lerp_to_gamma(grid_dark, 0.70),
            white_key,
            white_key_edge: white_key.lerp_to_gamma(black_key, 0.58),
            white_key_label: white_key.lerp_to_gamma(black_key, 0.68),
            black_key,
            text,
            muted,
            icon_tool: text.lerp_to_gamma(panel, 0.13),
            edge: border,
            border,
            button: controls,
            surface_2: controls,
            button_hover: controls.lerp_to_gamma(text, 0.075),
            button_active: controls.lerp_to_gamma(text, 0.113),
            // Window surfaces follow the site surface and border tokens.
            dialog: surface,
            dialog_border: border,
            surface,
            divider: border,
            primary: p(Slot::VoiceAccent),
            accent,
            on_primary,
            track,
            hero_top,
        }
    }
}

static CURRENT: RwLock<Option<Tokens>> = RwLock::new(None);

pub fn tokens() -> Tokens {
    let current = *CURRENT.read().unwrap_or_else(|e| e.into_inner());
    current.unwrap_or_else(|| Tokens::resolve(Palette::DEFAULT))
}

/// Replaces the live palette; returns false when it was already current.
pub fn set(palette: Palette) -> bool {
    let mut current = CURRENT.write().unwrap_or_else(|e| e.into_inner());
    if current.is_some_and(|tokens| tokens.palette == palette) {
        return false;
    }
    *current = Some(Tokens::resolve(palette));
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_theme_without_note_fields_uses_voice_accent_fallbacks() {
        let old = r##"{"panels":"#2D2B2E","controls":"#444247","voice_accent":"#7DB235","instrument_accent":"#489CE5","grid_light":"#272729","grid_dark":"#1F1F21","piano_light":"#93919B","piano_dark":"#1F1F21","text":"#C9C7CC","grid_lines":"#69666C","chrome":"#1B1B1D"}"##;
        let palette: Palette = serde_json::from_str(old).unwrap();
        assert_eq!(palette.note_color, palette.voice_accent);
        assert_eq!(palette.note_border, palette.voice_accent);
        assert_eq!(palette.grid_background, palette.grid_dark);
        assert_eq!(palette.note_selected, [165, 218, 93]);
    }

    #[test]
    fn note_fields_roundtrip() {
        let mut palette = Palette::DEFAULT;
        palette.note_color = [1, 2, 3];
        palette.note_inactive = [4, 5, 6];
        palette.note_selected = [7, 8, 9];
        palette.note_border = [10, 11, 12];
        palette.grid_background = [13, 14, 15];
        let text = serde_json::to_string(&palette).unwrap();
        let loaded: Palette = serde_json::from_str(&text).unwrap();
        assert_eq!(loaded, palette);
    }

    #[test]
    fn midnight_theme_locks_the_website_palette() {
        let tokens = Tokens::resolve(Palette::DEFAULT);
        assert_eq!(tokens.background, rgb([0x0e, 0x13, 0x20]));
        assert_eq!(tokens.panel, rgb([0x17, 0x1e, 0x30]));
        assert_eq!(tokens.surface, rgb([0x17, 0x1e, 0x30]));
        assert_eq!(tokens.surface_2, rgb([0x1e, 0x27, 0x40]));
        assert_eq!(tokens.border, rgb([0x2a, 0x34, 0x50]));
        assert_eq!(tokens.text, rgb([0xf2, 0xf5, 0xff]));
        assert_eq!(tokens.muted, rgb([0x98, 0xa4, 0xc2]));
        assert_eq!(tokens.primary, rgb([0xff, 0x7a, 0xb6]));
        assert_eq!(tokens.accent, rgb([0xff, 0x9f, 0x5a]));
        assert_eq!(tokens.on_primary, rgb([0x1a, 0x20, 0x33]));
        assert_eq!(tokens.track, rgb([0x23, 0x2c, 0x45]));
        assert_eq!(tokens.hero_top, rgb([0x1b, 0x23, 0x38]));
        assert_eq!(tokens.note_color, tokens.primary);
        assert_eq!(tokens.note_selected, tokens.accent);
        assert_eq!(tokens.grid_background, tokens.surface);
    }

    #[test]
    fn midnight_text_and_primary_contrast_is_readable() {
        fn channel(value: u8) -> f32 {
            let value = f32::from(value) / 255.0;
            if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        }
        fn luminance(color: Color32) -> f32 {
            0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
        }
        fn contrast(a: Color32, b: Color32) -> f32 {
            let (a, b) = (luminance(a), luminance(b));
            (a.max(b) + 0.05) / (a.min(b) + 0.05)
        }
        let t = Tokens::resolve(Palette::DEFAULT);
        for surface in [t.background, t.panel, t.surface, t.surface_2, t.dialog] {
            assert!(contrast(t.text, surface) >= 7.0, "text is readable on {surface:?}");
            assert!(contrast(t.muted, surface) >= 4.5, "muted text is readable on {surface:?}");
        }
        assert!(contrast(t.on_primary, t.primary) >= 4.5);
        assert!(contrast(t.on_primary, t.accent) >= 4.5);
        assert!(contrast(crate::ui::theme::ACTIVE_TRACK, t.panel) >= 4.5);
        assert!(contrast(crate::ui::theme::ACTIVE_TRACK, t.background) >= 4.5);
        assert!(contrast(crate::ui::theme::FOCUS_LINE, t.panel) >= 4.5);
    }

    #[test]
    fn old_custom_theme_keeps_its_derived_colors() {
        let old = r##"{"panels":"#2D2B2E","controls":"#444247","voice_accent":"#7DB235","instrument_accent":"#489CE5","grid_light":"#272729","grid_dark":"#1F1F21","piano_light":"#93919B","piano_dark":"#1F1F21","text":"#C9C7CC","grid_lines":"#69666C","chrome":"#1B1B1D"}"##;
        let palette: Palette = serde_json::from_str(old).unwrap();
        let tokens = Tokens::resolve(palette);
        assert_eq!(tokens.panel, rgb([45, 43, 46]));
        assert_eq!(tokens.background, rgb([27, 27, 29]));
        assert_eq!(tokens.primary, rgb([125, 178, 53]));
        assert_eq!(tokens.note_color, rgb([125, 178, 53]));
        assert_eq!(tokens.surface, tokens.panel.lerp_to_gamma(tokens.text, 0.10));
    }
}

mod hex {
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(value: &[u8; 3], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&format!("#{:02X}{:02X}{:02X}", value[0], value[1], value[2]))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<[u8; 3], D::Error> {
        let text = String::deserialize(deserializer)?;
        let digits = text
            .strip_prefix('#')
            .filter(|digits| digits.len() == 6 && digits.is_ascii())
            .ok_or_else(|| D::Error::custom(format!("invalid color {text:?}, expected #RRGGBB")))?;
        let channel = |index: usize| {
            u8::from_str_radix(&digits[index..index + 2], 16)
                .map_err(|_| D::Error::custom(format!("invalid color {text:?}")))
        };
        Ok([channel(0)?, channel(2)?, channel(4)?])
    }
}
