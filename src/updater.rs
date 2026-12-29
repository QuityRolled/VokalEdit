//! Silent updater for VokalEdit.
//!
//! The editor checks the latest GitHub release in a background thread, downloads
//! the platform archive into a temporary folder, verifies its SHA256 against the
//! release `SHA256SUMS` asset, and starts a hidden `--apply-update` helper. The
//! helper waits for the editor to exit, replaces only the application files with
//! backup and rollback, and relaunches the editor. User data is never touched.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex, OnceLock,
};

const RELEASES_URL: &str = "https://api.github.com/repos/QuityRolled/VokalEdit/releases/latest";
const USER_AGENT: &str = "VokalEdit-Updater";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
    Other,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(windows) {
            Self::Windows
        } else if cfg!(target_os = "linux") {
            Self::Linux
        } else {
            Self::Other
        }
    }

    pub fn asset_name(self) -> Option<&'static str> {
        match self {
            Self::Windows => Some("VokalEdit-win-x64.zip"),
            Self::Linux => Some("VokalEdit-linux-x64.tar.gz"),
            Self::Other => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Checking,
    UpToDate { latest: String, manual: bool },
    Available {
        version: String,
        writable: bool,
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
    Ready { version: String },
    Error(String),
}

impl Phase {
    pub fn version(&self) -> Option<&str> {
        match self {
            Self::UpToDate { latest, .. } => Some(latest),
            Self::Available { version, .. }
            | Self::Downloading { version, .. }
            | Self::Ready { version } => Some(version),
            _ => None,
        }
    }
}

/// The share of the download completed, or None when the total size is unknown.
pub fn progress_percent(downloaded: u64, total: u64) -> Option<u32> {
    (total > 0).then(|| ((downloaded.min(total) as f64 / total as f64) * 100.0).round() as u32)
}

#[derive(Debug, PartialEq)]
pub enum ReleaseDecision {
    UpToDate { latest: String },
    Available {
        version: String,
        asset_name: String,
        asset_url: String,
        asset_size: u64,
        sums_url: String,
        notes: String,
    },
    MissingAsset,
    MissingChecksums,
}

#[derive(Debug)]
pub struct Downloaded {
    pub archive: PathBuf,
}

#[derive(Debug)]
pub enum CheckOutcome {
    UpToDate { latest: String },
    Available {
        version: String,
        writable: bool,
        downloaded: Option<Downloaded>,
        asset_name: String,
        asset_url: String,
        asset_size: u64,
        sums_url: String,
        notes: String,
    },
    Skipped,
}

pub trait HttpClient: Send + Sync {
    fn get(&self, url: &str) -> Result<Vec<u8>, String>;
    fn download(
        &self,
        url: &str,
        dest: &Path,
        expected_size: u64,
        progress: &mut dyn FnMut(u64, u64),
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String>;
}

pub struct CurlClient;

impl HttpClient for CurlClient {
    fn get(&self, url: &str) -> Result<Vec<u8>, String> {
        let mut command = Command::new("curl");
        command
            .args([
                "-fsSL",
                "--max-time",
                "30",
                "-H",
                &format!("User-Agent: {USER_AGENT}"),
                "-H",
                "Accept: application/vnd.github+json",
                url,
            ])
            .stdin(Stdio::null());
        hide_window(&mut command);
        let output = command.output().map_err(|e| format!("curl: {e}"))?;
        if !output.status.success() {
            return Err(format!("HTTP request failed: {}", output.status));
        }
        Ok(output.stdout)
    }

    fn download(
        &self,
        url: &str,
        dest: &Path,
        expected_size: u64,
        progress: &mut dyn FnMut(u64, u64),
        cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        let mut command = Command::new("curl");
        command
            .args(["-fL", "--silent", "--show-error", "--max-time", "900", "-o"])
            .arg(dest)
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide_window(&mut command);
        let mut child = command.spawn().map_err(|e| format!("curl: {e}"))?;
        progress(0, expected_size);
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        return Err(format!("download failed: {status}"));
                    }
                    let size = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
                    progress(size, expected_size.max(size));
                    return Ok(());
                }
                Ok(None) => {
                    if cancel.load(Ordering::Relaxed) {
                        let _ = child.kill();
                        let _ = child.wait();
                        let _ = fs::remove_file(dest);
                        return Err("update download cancelled".into());
                    }
                    let size = fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
                    progress(size, expected_size.max(size));
                    thread::sleep(Duration::from_millis(150));
                }
                Err(error) => return Err(format!("download wait failed: {error}")),
            }
        }
    }
}

#[cfg(windows)]
fn hide_window(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide_window(_command: &mut Command) {}

pub fn parse_version(text: &str) -> Result<semver::Version, String> {
    let trimmed = text.trim();
    let trimmed = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    semver::Version::parse(trimmed).map_err(|e| format!("invalid version '{text}': {e}"))
}

pub fn is_newer(current: &str, latest: &str) -> Result<bool, String> {
    Ok(parse_version(latest)? > parse_version(current)?)
}

pub fn parse_sha256sums(text: &str, asset: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name == asset && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn release_decision(
    json: &[u8],
    current: &str,
    platform: Platform,
) -> Result<ReleaseDecision, String> {
    let release: Value = serde_json::from_slice(json).map_err(|e| format!("invalid release JSON: {e}"))?;
    if release.get("draft").and_then(Value::as_bool).unwrap_or(false)
        || release.get("prerelease").and_then(Value::as_bool).unwrap_or(false)
    {
        return Ok(ReleaseDecision::UpToDate {
            latest: parse_version(current)?.to_string(),
        });
    }
    let tag = release
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or("release has no tag_name")?;
    let latest = parse_version(tag)?;
    let current = parse_version(current)?;
    if latest <= current {
        return Ok(ReleaseDecision::UpToDate {
            latest: latest.to_string(),
        });
    }
    let Some(asset_name) = platform.asset_name() else {
        return Ok(ReleaseDecision::MissingAsset);
    };
    let assets = release
        .get("assets")
        .and_then(Value::as_array)
        .ok_or("release has no assets")?;
    let find = |name: &str| {
        assets.iter().find(|asset| {
            asset.get("name").and_then(Value::as_str) == Some(name)
        })
    };
    let Some(asset) = find(asset_name) else {
        return Ok(ReleaseDecision::MissingAsset);
    };
    let Some(sums) = find("SHA256SUMS") else {
        return Ok(ReleaseDecision::MissingChecksums);
    };
    let asset_url = asset
        .get("browser_download_url")
        .and_then(Value::as_str)
        .ok_or("asset has no download URL")?
        .to_owned();
    let sums_url = sums
        .get("browser_download_url")
        .and_then(Value::as_str)
        .ok_or("SHA256SUMS has no download URL")?
        .to_owned();
    let asset_size = asset.get("size").and_then(Value::as_u64).unwrap_or(0);
    let notes = release
        .get("body")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_owned();
    Ok(ReleaseDecision::Available {
        version: latest.to_string(),
        asset_name: asset_name.to_owned(),
        asset_url,
        asset_size,
        sums_url,
        notes,
    })
}

pub fn check_release(
    client: &dyn HttpClient,
    current: &str,
    platform: Platform,
) -> Result<ReleaseDecision, String> {
    let json = client.get(RELEASES_URL)?;
    release_decision(&json, current, platform)
}

pub fn check_target_writable(target: &Path) -> bool {
    if !target.is_dir() {
        return false;
    }
    let probe = target.join(format!(".vokaledit-write-test-{}", std::process::id()));
    let ok = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
        .and_then(|mut file| file.write_all(b"ok"))
        .is_ok();
    let _ = fs::remove_file(&probe);
    ok
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let read = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let digest = hasher.finalize();
    let mut text = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut text, "{byte:02x}");
    }
    Ok(text)
}

pub fn download_and_verify(
    client: &dyn HttpClient,
    asset_name: &str,
    asset_url: &str,
    asset_size: u64,
    sums_url: &str,
    work_root: &Path,
    progress: &mut dyn FnMut(u64, u64),
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<PathBuf, String> {
    let sums = client.get(sums_url)?;
    let sums_text = String::from_utf8_lossy(&sums);
    let expected = parse_sha256sums(&sums_text, asset_name)
        .ok_or_else(|| format!("SHA256SUMS has no entry for {asset_name}"))?;
    fs::create_dir_all(work_root).map_err(|e| e.to_string())?;
    let dest = work_root.join(asset_name);
    if let Err(error) = client.download(asset_url, &dest, asset_size, progress, cancel) {
        let _ = fs::remove_file(&dest);
        return Err(error);
    }
    let actual = sha256_file(&dest)?;
    if actual != expected {
        let _ = fs::remove_file(&dest);
        return Err(format!("SHA256 mismatch for {asset_name}"));
    }
    Ok(dest)
}

pub fn perform_update_check(
    client: &dyn HttpClient,
    current: &str,
    platform: Platform,
    work_root: &Path,
    allow_download: bool,
    target: &Path,
    progress: &mut dyn FnMut(u64, u64),
) -> Result<CheckOutcome, String> {
    let decision = check_release(client, current, platform)?;
    match decision {
        ReleaseDecision::UpToDate { latest } => Ok(CheckOutcome::UpToDate { latest }),
        ReleaseDecision::MissingAsset | ReleaseDecision::MissingChecksums => Ok(CheckOutcome::Skipped),
        ReleaseDecision::Available {
            version,
            asset_name,
            asset_url,
            asset_size,
            sums_url,
            notes,
        } => {
            let writable = check_target_writable(target);
            if !allow_download || !writable {
                return Ok(CheckOutcome::Available {
                    version,
                    writable,
                    downloaded: None,
                    asset_name,
                    asset_url,
                    asset_size,
                    sums_url,
                    notes,
                });
            }
            let cancel = std::sync::atomic::AtomicBool::new(false);
            let archive = download_and_verify(
                client,
                &asset_name,
                &asset_url,
                asset_size,
                &sums_url,
                work_root,
                progress,
                &cancel,
            )?;
            Ok(CheckOutcome::Available {
                version,
                writable: true,
                downloaded: Some(Downloaded { archive }),
                asset_name,
                asset_url,
                asset_size,
                sums_url,
                notes,
            })
        }
    }
}

mod apply;
mod state;
#[cfg(test)]
mod tests;

pub use apply::{parse_apply_update_args, run_apply_update, ApplyUpdateArgs};
pub use state::{auto_update_enabled, cancel_download, current, dismiss, request_check, request_manual_check, set_auto_update, start_auto_check, start_download};
