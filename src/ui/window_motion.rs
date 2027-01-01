//! Detects live window move/resize and switches the app to a cheap frame.
//!
//! While the OS moves or resizes the window, the full editor layout (piano
//! roll, waveforms, analysis layers, text shaping) is skipped. A lightweight
//! skeleton follows the window geometry instead. When the gesture ends, the
//! next frame is a normal full redraw and the skeleton is dropped.
//!
//! The state machine only uses egui's viewport geometry, pointer state, and
//! optional hints from the custom Windows title bar / resize handles, so it
//! works on both Windows and Linux (Wayland and X11).

use eframe::egui::{Context, Id, Vec2};
use std::time::{Duration, Instant};

/// Geometry must be unchanged for this long before the gesture is considered over.
pub const SETTLE: Duration = Duration::from_millis(140);
/// Two geometry changes further apart than this are treated as separate jumps
/// (for example a maximize or a finished OS drag), not a live gesture.
const CHANGE_WINDOW: Duration = Duration::from_millis(120);
/// Safety cap for an explicit gesture whose pointer release was never delivered.
const MAX_GESTURE: Duration = Duration::from_secs(30);

const GESTURE_ID: &str = "vokaledit-window-motion-gesture";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MotionKind {
    #[default]
    Move,
    Resize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub width: u32,
    pub height: u32,
    pub position: Option<(i32, i32)>,
}

impl Geometry {
    /// Current window geometry in physical pixels.
    pub fn measure(ctx: &Context, ui_size: Vec2) -> Self {
        let (pixels_per_point, origin) = ctx.input(|input| {
            let viewport = input.viewport();
            let origin = viewport
                .outer_rect
                .map(|rect| rect.min)
                .or_else(|| viewport.inner_rect.map(|rect| rect.min));
            (input.pixels_per_point().max(0.1), origin)
        });
        let width = (ui_size.x * pixels_per_point).round().max(1.0) as u32;
        let height = (ui_size.y * pixels_per_point).round().max(1.0) as u32;
        let position = origin.map(|origin| {
            (
                (origin.x * pixels_per_point).round() as i32,
                (origin.y * pixels_per_point).round() as i32,
            )
        });
        Self {
            width,
            height,
            position,
        }
    }
}

/// Records that the custom title bar or a resize handle started a gesture.
pub fn note_gesture(ctx: &Context, kind: MotionKind) {
    ctx.data_mut(|data| data.insert_temp(Id::new(GESTURE_ID), kind));
}

pub fn take_gesture(ctx: &Context) -> Option<MotionKind> {
    ctx.data_mut(|data| data.remove_temp::<MotionKind>(Id::new(GESTURE_ID)))
}

#[derive(Clone, Copy)]
struct Active {
    kind: MotionKind,
    last_change: Instant,
    /// Started from our own title bar or resize handle; stays active while the
    /// pointer is still held even if the platform sends no geometry events.
    explicit: bool,
    started: Instant,
}

#[derive(Clone, Copy)]
struct Candidate {
    kind: MotionKind,
    geometry: Geometry,
    at: Instant,
}

#[derive(Default)]
pub struct WindowMotion {
    last: Option<Geometry>,
    active: Option<Active>,
    candidate: Option<Candidate>,
}

impl WindowMotion {
    pub fn is_active(&self) -> bool {
        self.active.is_some()
    }

    pub fn kind(&self) -> Option<MotionKind> {
        self.active.map(|active| active.kind)
    }

    /// Observes one frame. Returns `true` when this frame must use the cheap
    /// skeleton path. On the frame the gesture ends it returns `false`, so the
    /// same frame performs the single full redraw.
    pub fn observe(
        &mut self,
        now: Instant,
        geometry: Geometry,
        pointer_down: bool,
        gesture: Option<MotionKind>,
    ) -> bool {
        let previous = self.last.replace(geometry);
        let size_changed = previous.is_some_and(|old| {
            old.width != geometry.width || old.height != geometry.height
        });
        let moved = match (previous, geometry.position) {
            (Some(old), Some(position)) => old.position.is_some_and(|old| old != position),
            _ => false,
        };
        let changed = if size_changed {
            Some(MotionKind::Resize)
        } else if moved {
            Some(MotionKind::Move)
        } else {
            None
        };

        if let Some(active) = self.active.as_mut() {
            if let Some(kind) = changed {
                if kind == MotionKind::Resize {
                    active.kind = MotionKind::Resize;
                }
                active.last_change = now;
            }
            let elapsed = now.saturating_duration_since(active.last_change);
            let still_held = active.explicit && pointer_down
                && now.saturating_duration_since(active.started) < MAX_GESTURE;
            let released = active.explicit && !pointer_down;
            let settled = changed.is_none() && elapsed >= SETTLE && !still_held;
            if released || settled || now.saturating_duration_since(active.started) >= MAX_GESTURE {
                self.active = None;
                self.candidate = None;
                return false;
            }
            return true;
        }

        if let Some(kind) = gesture.filter(|_| pointer_down) {
            self.active = Some(Active {
                kind,
                last_change: now,
                explicit: true,
                started: now,
            });
            self.candidate = None;
            return true;
        }

        let Some(kind) = changed else {
            self.candidate = None;
            return false;
        };

        // A single geometry jump (maximize, restore, final position after an
        // OS-driven drag, layout size change) gets one normal full frame. A
        // live gesture sends several geometry changes in quick succession; the
        // second one switches to the cheap skeleton.
        let continue_candidate = self.candidate.is_some_and(|candidate| {
            candidate.kind == kind
                && candidate.geometry != geometry
                && now.saturating_duration_since(candidate.at) <= CHANGE_WINDOW
        });
        if continue_candidate {
            self.active = Some(Active {
                kind,
                last_change: now,
                explicit: false,
                started: now,
            });
            self.candidate = None;
            true
        } else {
            self.candidate = Some(Candidate {
                kind,
                geometry,
                at: now,
            });
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn geometry(width: u32, height: u32, x: i32, y: i32) -> Geometry {
        Geometry {
            width,
            height,
            position: Some((x, y)),
        }
    }

    #[test]
    fn first_frame_and_stable_frames_are_full() {
        let mut motion = WindowMotion::default();
        let start = Instant::now();
        let g = geometry(1000, 700, 100, 100);
        assert!(!motion.observe(start, g, false, None));
        assert!(!motion.observe(start + Duration::from_secs(1), g, false, None));
    }

    #[test]
    fn continuous_resize_uses_cheap_frames_then_redraws_once() {
        let mut motion = WindowMotion::default();
        let start = Instant::now();
        assert!(!motion.observe(start, geometry(1000, 700, 100, 100), false, None));
        // First changed size is rendered normally; the live gesture starts on
        // the second change.
        assert!(!motion.observe(
            start + Duration::from_millis(16),
            geometry(1020, 700, 100, 100),
            false,
            None
        ));
        assert!(motion.observe(
            start + Duration::from_millis(32),
            geometry(1040, 720, 100, 100),
            false,
            None
        ));
        assert!(motion.observe(
            start + Duration::from_millis(48),
            geometry(1060, 740, 100, 100),
            false,
            None
        ));
        // Stable geometry: cheap until the settle delay, then one full frame.
        let last_change = start + Duration::from_millis(48);
        assert!(motion.observe(last_change + Duration::from_millis(60), geometry(1060, 740, 100, 100), false, None));
        assert!(!motion.observe(last_change + SETTLE, geometry(1060, 740, 100, 100), false, None));
    }

    #[test]
    fn single_jump_from_maximize_or_finished_drag_stays_full() {
        let mut motion = WindowMotion::default();
        let start = Instant::now();
        assert!(!motion.observe(start, geometry(1000, 700, 100, 100), false, None));
        assert!(!motion.observe(
            start + Duration::from_millis(16),
            geometry(1920, 1040, 0, 0),
            false,
            None
        ));
        // No second change: still a full frame, no skeleton stuck on screen.
        assert!(!motion.observe(
            start + Duration::from_millis(200),
            geometry(1920, 1040, 0, 0),
            false,
            None
        ));
    }

    #[test]
    fn continuous_move_uses_cheap_frames_and_ends_on_settle() {
        let mut motion = WindowMotion::default();
        let start = Instant::now();
        assert!(!motion.observe(start, geometry(1000, 700, 100, 100), false, None));
        assert!(!motion.observe(
            start + Duration::from_millis(8),
            geometry(1000, 700, 110, 100),
            false,
            None
        ));
        assert!(motion.observe(
            start + Duration::from_millis(16),
            geometry(1000, 700, 125, 100),
            false,
            None
        ));
        assert_eq!(motion.kind(), Some(MotionKind::Move));
        let last = start + Duration::from_millis(16);
        assert!(motion.observe(last + Duration::from_millis(50), geometry(1000, 700, 125, 100), false, None));
        assert!(!motion.observe(last + SETTLE, geometry(1000, 700, 125, 100), false, None));
        assert!(!motion.is_active());
    }

    #[test]
    fn explicit_gesture_is_cheap_while_pointer_is_down_and_ends_on_release() {
        let mut motion = WindowMotion::default();
        let start = Instant::now();
        let g = geometry(1000, 700, 100, 100);
        assert!(!motion.observe(start, g, false, None));
        assert!(motion.observe(start + Duration::from_millis(16), g, true, Some(MotionKind::Move)));
        // No geometry events (for example Wayland compositor move): stays cheap
        // past the settle delay while the pointer is still held.
        assert!(motion.observe(start + Duration::from_millis(500), g, true, None));
        assert!(!motion.observe(start + Duration::from_millis(516), g, false, None));
        assert!(!motion.is_active());
    }
}
