//! Diagnostic log for the editor and audio analysis.
//!
//! Every line goes to stderr without buffering and to a log file
//! (`<config>/VokalEdit/logs/vokaledit.log`). This works in release builds too,
//! where the console is not visible.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 8 * 1024 * 1024;

struct Sink {
    file: Option<File>,
    path: Option<PathBuf>,
}

static SINK: OnceLock<Mutex<Sink>> = OnceLock::new();

fn sink() -> &'static Mutex<Sink> {
    SINK.get_or_init(|| Mutex::new(open_sink()))
}

fn log_directory() -> PathBuf {
    crate::platform::config_directory()
        .or_else(|_| crate::platform::settings_directory())
        .unwrap_or_else(|_| std::env::temp_dir().join("VokalEdit"))
        .join("logs")
}

fn open_sink() -> Sink {
    let directory = log_directory();
    if let Err(error) = std::fs::create_dir_all(&directory) {
        return Sink {
            file: None,
            path: Some(directory.join(format!("vokaledit-open-failed-{error}.log"))),
        };
    }
    let path = directory.join("vokaledit.log");
    if let Ok(metadata) = std::fs::metadata(&path)
        && metadata.len() > MAX_LOG_BYTES
    {
        let old = directory.join("vokaledit.old.log");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(&path, &old);
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok();
    Sink {
        file,
        path: Some(path),
    }
}

/// Returns the path of the active log file, if it could be opened.
pub fn log_path() -> Option<PathBuf> {
    sink().lock().ok().and_then(|sink| sink.path.clone())
}

/// Opens the log and writes a header with the executable and working folder.
pub fn init() {
    let path = log_path()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "unavailable".into());
    let exe = std::env::current_exe()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| "unknown".into());
    let cwd = std::env::current_dir()
        .map(|path| path.display().to_string())
        .unwrap_or_else(|_| "unknown".into());
    log(
        "app",
        &format!(
            "VokalEdit {} start | pid={} | exe={exe} | cwd={cwd} | log={path}",
            env!("CARGO_PKG_VERSION"),
            std::process::id()
        ),
    );
}

/// Writes one log line to stderr and to the log file, then flushes both.
pub fn log(tag: &str, message: &str) {
    let timestamp = timestamp();
    let mut text = String::new();
    for line in message.lines() {
        text.push('[');
        text.push_str(&timestamp);
        text.push_str("] [");
        text.push_str(tag);
        text.push_str("] ");
        text.push_str(line);
        text.push('\n');
    }
    if text.is_empty() {
        text = format!("[{timestamp}] [{tag}]\n");
    }
    {
        let mut stderr = std::io::stderr().lock();
        let _ = stderr.write_all(text.as_bytes());
        let _ = stderr.flush();
    }
    let mut sink = sink().lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(file) = sink.file.as_mut() {
        let _ = file.write_all(text.as_bytes());
        let _ = file.flush();
    }
}

fn timestamp() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let millis = now.subsec_millis();
    let secs = now.as_secs();
    let days = (secs / 86_400) as i64;
    let day_secs = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = day_secs / 3_600;
    let minute = (day_secs % 3_600) / 60;
    let second = day_secs % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Converts days since 1970-01-01 to a civil UTC date (Howard Hinnant's algorithm).
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (y + i64::from(m <= 2), m as u32, d as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_known_utc_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(civil_from_days(20_808), (2026, 12, 21));
    }
}
