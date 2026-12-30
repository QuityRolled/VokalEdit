//! Stage timing for the render and preview pipeline.
//!
//! Timing is recorded only when `VOKALEDIT_RENDER_PROFILE=1` is set, or while
//! a unit test captures a scope directly. Normal renders do not write logs.

use std::{
    cell::RefCell,
    sync::OnceLock,
    time::{Duration, Instant},
};

#[derive(Clone, Debug)]
pub struct StageRecord {
    pub stage: &'static str,
    pub millis: f64,
}

thread_local! {
    static CAPTURE: RefCell<Option<Vec<StageRecord>>> = const { RefCell::new(None) };
}

fn env_enabled(value: Option<&str>) -> bool {
    matches!(
        value.map(|text| text.trim().to_ascii_lowercase()).as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

pub fn enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        env_enabled(std::env::var("VOKALEDIT_RENDER_PROFILE").ok().as_deref())
    })
}

fn capturing() -> bool {
    CAPTURE.with(|slot| slot.borrow().is_some())
}

pub fn format_line(stage: &str, elapsed: Duration) -> String {
    let thread = std::thread::current();
    let name = thread.name().unwrap_or("unnamed");
    format!(
        "[VokalEdit][render-profile] thread={name} stage={stage} elapsed_ms={:.3}",
        elapsed.as_secs_f64() * 1000.0
    )
}

/// Logs an informational render-profile event only when profiling is enabled.
pub fn event(stage: &'static str, detail: &str) {
    if enabled() {
        let thread = std::thread::current();
        let name = thread.name().unwrap_or("unnamed");
        eprintln!("[VokalEdit][render-profile] thread={name} stage={stage} {detail}");
    }
}

/// Captures every profiling scope completed on this thread during `f`.
#[cfg(test)]
pub fn capture<T>(f: impl FnOnce() -> T) -> (T, Vec<StageRecord>) {
    let previous = CAPTURE.with(|slot| slot.replace(Some(Vec::new())));
    let result = f();
    let records = CAPTURE.with(|slot| slot.replace(previous).unwrap_or_default());
    (result, records)
}

pub struct Scope {
    stage: &'static str,
    started: Option<Instant>,
}

impl Drop for Scope {
    fn drop(&mut self) {
        let Some(started) = self.started else {
            return;
        };
        let elapsed = started.elapsed();
        CAPTURE.with(|slot| {
            if let Some(records) = slot.borrow_mut().as_mut() {
                records.push(StageRecord {
                    stage: self.stage,
                    millis: elapsed.as_secs_f64() * 1000.0,
                });
            }
        });
        if enabled() {
            eprintln!("{}", format_line(self.stage, elapsed));
        }
    }
}

#[must_use = "keep the guard alive for the measured stage"]
pub fn stage(name: &'static str) -> Scope {
    let active = enabled() || capturing();
    Scope {
        stage: name,
        started: active.then(Instant::now),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_flag_parser_accepts_documented_values_only() {
        for value in ["1", "true", "TRUE", " yes ", "on"] {
            assert!(env_enabled(Some(value)));
        }
        for value in [None, Some(""), Some("0"), Some("false"), Some("off"), Some("2")] {
            assert!(!env_enabled(value));
        }
    }

    #[test]
    fn capture_records_named_stages_and_positive_durations() {
        let ((), records) = capture(|| {
            let _outer = stage("render.job");
            std::thread::sleep(Duration::from_millis(2));
            let _inner = stage("model.load");
            std::thread::sleep(Duration::from_millis(1));
        });
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].stage, "model.load");
        assert_eq!(records[1].stage, "render.job");
        assert!(records[0].millis >= 0.5);
        assert!(records[1].millis >= records[0].millis);
    }

    #[test]
    fn formatted_line_names_thread_stage_and_milliseconds() {
        let line = format_line("vocoder", Duration::from_millis(12));
        assert!(line.contains("[VokalEdit][render-profile]"));
        assert!(line.contains("stage=vocoder"));
        assert!(line.contains("elapsed_ms=12.000"));
    }
}
