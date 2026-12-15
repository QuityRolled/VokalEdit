use serde::{Deserialize, Serialize};

pub const DEFAULT_WINDOW_SIZE: [f32; 2] = [1360.0, 860.0];
pub const MIN_WINDOW_SIZE: [f32; 2] = [820.0, 560.0];

/// Saved main-window geometry, stored in preferences.json.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowPreference {
    pub inner_size: Option<[f32; 2]>,
    pub position: Option<[f32; 2]>,
    pub maximized: bool,
    pub monitor_size: Option<[f32; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedWindow {
    pub inner_size: [f32; 2],
    pub position: Option<[f32; 2]>,
    pub maximized: bool,
}

fn positive(value: f32) -> Option<f32> {
    (value.is_finite() && value > 0.0).then_some(value)
}

/// Clamps the saved window size and position to the saved monitor area so the window
/// cannot open off-screen, and replaces invalid values with the defaults.
pub fn resolve_window(pref: &WindowPreference) -> ResolvedWindow {
    let monitor = pref.monitor_size.and_then(|[w, h]| Some([positive(w)?.max(320.0), positive(h)?.max(240.0)]));
    let mut size = DEFAULT_WINDOW_SIZE;
    if let Some([w, h]) = pref.inner_size
        && let (Some(w), Some(h)) = (positive(w), positive(h))
    {
        size = [w, h];
    }
    size[0] = size[0].max(MIN_WINDOW_SIZE[0]);
    size[1] = size[1].max(MIN_WINDOW_SIZE[1]);
    if let Some(monitor) = monitor {
        size[0] = if monitor[0] > MIN_WINDOW_SIZE[0] { size[0].min(monitor[0]) } else { MIN_WINDOW_SIZE[0] };
        size[1] = if monitor[1] > MIN_WINDOW_SIZE[1] { size[1].min(monitor[1]) } else { MIN_WINDOW_SIZE[1] };
    }
    let position = pref.position.and_then(|[x, y]| {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let (x, y) = match monitor {
            Some(monitor) => (
                if monitor[0] > size[0] { x.clamp(0.0, monitor[0] - size[0]) } else { 0.0 },
                if monitor[1] > size[1] { y.clamp(0.0, monitor[1] - size[1]) } else { 0.0 },
            ),
            None => (x.max(0.0), y.max(0.0)),
        };
        Some([x, y])
    });
    ResolvedWindow {
        inner_size: size,
        position,
        maximized: pref.maximized,
    }
}

/// Applies the saved window size, position and maximized state to a viewport builder.
pub fn window_viewport(
    builder: eframe::egui::ViewportBuilder,
    pref: &WindowPreference,
) -> eframe::egui::ViewportBuilder {
    let resolved = resolve_window(pref);
    let mut builder = builder
        .with_inner_size(resolved.inner_size)
        .with_min_inner_size(MIN_WINDOW_SIZE);
    if let Some([x, y]) = resolved.position {
        builder = builder.with_position([x, y]);
    }
    if resolved.maximized {
        builder = builder.with_maximized(true);
    }
    builder
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_without_saved_state() {
        let resolved = resolve_window(&WindowPreference::default());
        assert_eq!(resolved.inner_size, DEFAULT_WINDOW_SIZE);
        assert_eq!(resolved.position, None);
        assert!(!resolved.maximized);
    }

    #[test]
    fn off_screen_position_is_clamped_into_monitor() {
        let pref = WindowPreference {
            inner_size: Some([1200.0, 800.0]),
            position: Some([5000.0, 4000.0]),
            maximized: false,
            monitor_size: Some([1920.0, 1080.0]),
        };
        let resolved = resolve_window(&pref);
        assert_eq!(resolved.position, Some([720.0, 280.0]));
        assert_eq!(resolved.inner_size, [1200.0, 800.0]);
    }

    #[test]
    fn negative_position_is_clamped_to_visible_area() {
        let pref = WindowPreference {
            inner_size: Some([1000.0, 700.0]),
            position: Some([-300.0, -200.0]),
            maximized: false,
            monitor_size: Some([1920.0, 1080.0]),
        };
        assert_eq!(resolve_window(&pref).position, Some([0.0, 0.0]));
    }

    #[test]
    fn oversized_window_is_clamped_to_monitor() {
        let pref = WindowPreference {
            inner_size: Some([4000.0, 3000.0]),
            position: Some([100.0, 100.0]),
            maximized: false,
            monitor_size: Some([1920.0, 1080.0]),
        };
        let resolved = resolve_window(&pref);
        assert_eq!(resolved.inner_size, [1920.0, 1080.0]);
        assert_eq!(resolved.position, Some([0.0, 0.0]));
    }

    #[test]
    fn tiny_or_invalid_size_falls_back_to_minimum() {
        let pref = WindowPreference {
            inner_size: Some([f32::NAN, 10.0]),
            position: Some([f32::INFINITY, 50.0]),
            maximized: true,
            monitor_size: None,
        };
        let resolved = resolve_window(&pref);
        assert_eq!(resolved.inner_size, DEFAULT_WINDOW_SIZE);
        assert_eq!(resolved.position, None);
        assert!(resolved.maximized);
        let small = WindowPreference { inner_size: Some([200.0, 100.0]), ..Default::default() };
        assert_eq!(resolve_window(&small).inner_size, MIN_WINDOW_SIZE);
    }
}
