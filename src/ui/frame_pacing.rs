//! Display-refresh pacing for interactive redraws.
//!
//! Interactive animation, playback and window motion request their next frame
//! at the current monitor's refresh interval instead of a fixed 30/60 Hz timer.
//! Idle UI does not request continuous frames; it repaints on demand and on
//! low-rate background timers.

use eframe::egui::{self, Context};
use std::time::Duration;

const INTERVAL_ID: &str = "vokaledit-frame-interval";
const MIN_HZ: f32 = 24.0;
const MAX_HZ: f32 = 360.0;
const FALLBACK_HZ: f32 = 60.0;

/// Frame interval for a monitor refresh rate in millihertz.
pub fn interval_for_millihertz(millihertz: u32) -> Option<Duration> {
    if millihertz == 0 {
        return None;
    }
    let hz = (millihertz as f32 / 1000.0).clamp(MIN_HZ, MAX_HZ);
    Some(Duration::from_secs_f64(1.0 / hz as f64))
}

/// Fallback interval when the monitor does not report a refresh rate.
pub fn fallback_interval() -> Duration {
    Duration::from_secs_f64(1.0 / FALLBACK_HZ as f64)
}

/// Reads the active monitor refresh rate and stores the frame interval for
/// this context. Returns the interval in use.
pub fn install(ctx: &Context, frame: &eframe::Frame) -> Duration {
    let detected = frame
        .winit_window()
        .and_then(|window| window.current_monitor())
        .and_then(|monitor| monitor.refresh_rate_millihertz())
        .and_then(interval_for_millihertz);
    let interval = detected.unwrap_or_else(fallback_interval);
    ctx.data_mut(|data| data.insert_temp(egui::Id::new(INTERVAL_ID), interval));
    interval
}

/// The current frame interval, or the 60 Hz fallback when none is stored yet.
pub fn interval(ctx: &Context) -> Duration {
    ctx.data(|data| data.get_temp::<Duration>(egui::Id::new(INTERVAL_ID)))
        .unwrap_or_else(fallback_interval)
}

/// Requests one frame after the current monitor's refresh interval.
pub fn request_next_frame(ctx: &Context) {
    ctx.request_repaint_after(interval(ctx));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monitor_refresh_rate_sets_frame_interval() {
        let near = |actual: Option<Duration>, expected_micros: u128| {
            let micros = actual.expect("interval").as_micros();
            assert!(micros.abs_diff(expected_micros) <= 1, "{micros} vs {expected_micros}");
        };
        near(interval_for_millihertz(200_000), 5_000);
        near(interval_for_millihertz(60_000), 16_667);
        near(interval_for_millihertz(144_000), 6_944);
    }

    #[test]
    fn unknown_or_absurd_refresh_rates_fall_back_safely() {
        assert_eq!(interval_for_millihertz(0), None);
        let clamped_low = interval_for_millihertz(1_000).expect("clamped");
        assert_eq!(clamped_low, Duration::from_secs_f64(1.0 / 24.0));
        let clamped_high = interval_for_millihertz(10_000_000).expect("clamped");
        assert_eq!(clamped_high, Duration::from_secs_f64(1.0 / 360.0));
        assert_eq!(fallback_interval(), Duration::from_secs_f64(1.0 / 60.0));
    }
}
