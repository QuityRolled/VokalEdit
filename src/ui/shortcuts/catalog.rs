use super::Binding;
use eframe::egui::Key;

pub(crate) struct Shortcut {
    pub id: &'static str,
    pub category: &'static str,
    pub label: &'static str,
    pub default: Binding,
}

macro_rules! shortcut {
    ($id:literal, $category:literal, $label:literal, $key:ident, $command:literal, $shift:literal, $alt:literal) => {
        Shortcut {
            id: $id,
            category: $category,
            label: $label,
            default: Binding::new(Key::$key, $command, $shift, $alt),
        }
    };
}

pub(crate) const ALL: &[Shortcut] = &[
    shortcut!("new", "File", "New", N, true, false, false),
    shortcut!("open", "File", "Open...", O, true, false, false),
    shortcut!("save", "File", "Save", S, true, false, false),
    shortcut!("save-as", "File", "Save As...", S, true, true, false),
    shortcut!("import", "File", "Import...", I, true, true, false),
    shortcut!("undo", "Edit", "Undo", Z, true, false, false),
    shortcut!("redo", "Edit", "Redo", Y, true, false, false),
    shortcut!(
        "redo-alternate",
        "Edit",
        "Redo (Alternate)",
        Z,
        true,
        true,
        false
    ),
    shortcut!("select-all", "Edit", "Select All", A, true, false, false),
    shortcut!("duplicate", "Edit", "Duplicate", D, true, false, false),
    shortcut!("delete", "Edit", "Delete", Delete, false, false, false),
    shortcut!("lyrics", "Edit", "Insert Lyrics", L, true, false, false),
    shortcut!("mute", "Edit", "Mute / Unmute", M, true, false, false),
    shortcut!(
        "lyrics-left",
        "Edit",
        "Shift Lyrics to the Left",
        ArrowLeft,
        true,
        true,
        false
    ),
    shortcut!(
        "lyrics-right",
        "Edit",
        "Shift Lyrics to the Right",
        ArrowRight,
        true,
        true,
        false
    ),
    shortcut!("snap", "Edit", "Snap to Grid", G, true, false, false),
    shortcut!("transpose", "Edit", "Transpose...", T, true, false, false),
    shortcut!(
        "octave-up",
        "Edit",
        "Raise Octave",
        ArrowUp,
        true,
        false,
        false
    ),
    shortcut!(
        "octave-down",
        "Edit",
        "Lower Octave",
        ArrowDown,
        true,
        false,
        false
    ),
    shortcut!(
        "pitch-up",
        "Edit",
        "Move Up / Raise Pitch",
        ArrowUp,
        false,
        false,
        false
    ),
    shortcut!(
        "pitch-down",
        "Edit",
        "Move Down / Lower Pitch",
        ArrowDown,
        false,
        false,
        false
    ),
    shortcut!(
        "simplify",
        "Parameters",
        "Simplify Parameters",
        S,
        false,
        false,
        true
    ),
    shortcut!(
        "anchors",
        "Parameters",
        "Create Anchor Points",
        A,
        false,
        false,
        true
    ),
    shortcut!(
        "retake",
        "Retakes",
        "Generate a New Take",
        T,
        false,
        false,
        true
    ),
    shortcut!(
        "prune-retakes",
        "Retakes",
        "Crop to Active Takes",
        T,
        false,
        true,
        true
    ),
    shortcut!(
        "play",
        "Transport",
        "Play / Pause",
        Space,
        false,
        false,
        false
    ),
    shortcut!("stop", "Transport", "Stop", Space, true, false, false),
    shortcut!("record", "Transport", "Record MIDI", R, false, false, false),
    shortcut!(
        "end",
        "Transport",
        "Seek to the End",
        End,
        true,
        false,
        false
    ),
    shortcut!("loop", "Transport", "Loop Playback", L, false, false, true),
    shortcut!("metronome", "Transport", "Metronome", M, false, false, true),
    shortcut!(
        "left",
        "Navigation",
        "Move Left / Move Playhead Backward",
        ArrowLeft,
        false,
        false,
        false
    ),
    shortcut!(
        "right",
        "Navigation",
        "Move Right / Move Playhead Forward",
        ArrowRight,
        false,
        false,
        false
    ),
    shortcut!(
        "note-panel",
        "Tools",
        "Note Properties Panel",
        B,
        true,
        false,
        false
    ),
    shortcut!(
        "select-tool",
        "Tools",
        "Selection Tool",
        Num1,
        false,
        false,
        true
    ),
    shortcut!(
        "draw-tool",
        "Tools",
        "Pencil Tool",
        Num2,
        false,
        false,
        true
    ),
    shortcut!(
        "anchor-tool",
        "Tools",
        "Pitch Anchor Tool",
        Num3,
        false,
        false,
        true
    ),
    shortcut!(
        "pitch-tool",
        "Tools",
        "Pitch Drawing Tool",
        Num4,
        false,
        false,
        true
    ),
];
