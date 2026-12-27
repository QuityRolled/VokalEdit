use super::*;

pub(super) fn verify_sha256(path: &Path, expected: &str) -> Result<(), String> {
    let actual = crate::updater::sha256_file(path)
        .map_err(|error| format!("Cannot read downloaded GAME model: {error}"))?;
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(format!(
            "GAME model checksum mismatch: expected {expected}, got {actual}"
        ))
    }
}

fn find_model_folder(root: &Path) -> Option<PathBuf> {
    if REQUIRED_FILES.iter().all(|file| root.join(file).is_file()) {
        return Some(root.to_path_buf());
    }
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        if entry.file_type().ok()?.is_dir()
            && let Some(found) = find_model_folder(&entry.path())
        {
            return Some(found);
        }
    }
    None
}

#[cfg(not(target_os = "android"))]
fn extract_zip(archive_path: &Path, destination: &Path) -> Result<(), String> {
    let file = std::fs::File::open(archive_path)
        .map_err(|error| format!("Cannot open GAME model zip: {error}"))?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|error| format!("GAME model zip is broken: {error}"))?;
    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|error| format!("GAME model zip is broken: {error}"))?;
        let Some(name) = entry.enclosed_name() else {
            return Err("GAME model zip contains an unsafe path".into());
        };
        let out_path = destination.join(name);
        if entry.is_dir() {
            std::fs::create_dir_all(&out_path).map_err(|error| error.to_string())?;
        } else {
            if let Some(parent) = out_path.parent() {
                std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            let mut out = std::fs::File::create(&out_path).map_err(|error| error.to_string())?;
            std::io::copy(&mut entry, &mut out)
                .map_err(|error| format!("GAME model zip extraction failed: {error}"))?;
        }
    }
    Ok(())
}

/// Installs a previously downloaded GAME zip into the shared models folder.
/// Returns an error before touching the final folder when the zip is invalid.
#[cfg(not(target_os = "android"))]
fn install_archive(archive_path: &Path, variant: GameModelVariant) -> Result<PathBuf, String> {
    let archive = variant.asset();
    verify_sha256(archive_path, archive.sha256)?;
    let staging_root = crate::synthesis::install::folders::root()?
        .join(".staging")
        .join(format!("game-{}", uuid::Uuid::new_v4().simple()));
    let extracted = staging_root.join("extract");
    let result = (|| {
        extract_zip(archive_path, &extracted)?;
        let source = find_model_folder(&extracted)
            .ok_or_else(|| "GAME model zip does not contain config.json and the ONNX files".to_string())?;
        let target = model_dir(variant)?;
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let backup = target.with_extension("old");
        if target.exists() {
            let _ = std::fs::remove_dir_all(&backup);
            std::fs::rename(&target, &backup).map_err(|error| error.to_string())?;
        }
        match std::fs::rename(&source, &target) {
            Ok(()) => {
                let _ = std::fs::remove_dir_all(&backup);
                Ok(target.clone())
            }
            Err(error) => {
                if backup.exists() {
                    let _ = std::fs::rename(&backup, &target);
                }
                Err(format!("Cannot install GAME model: {error}"))
            }
        }
    })();
    let _ = std::fs::remove_dir_all(&staging_root);
    result
}

#[cfg(target_os = "android")]
fn install_archive(_archive_path: &Path, _variant: GameModelVariant) -> Result<PathBuf, String> {
    Err("GAME model download is not available on Android".into())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DownloadStage {
    Downloading = 0,
    Verifying = 1,
    Extracting = 2,
    Done = 3,
    Failed = 4,
    Cancelled = 5,
}

impl DownloadStage {
    pub fn label(self) -> &'static str {
        match self {
            Self::Downloading => "Downloading GAME model...",
            Self::Verifying => "Verifying GAME model...",
            Self::Extracting => "Extracting GAME model...",
            Self::Done => "GAME model installed",
            Self::Failed => "GAME model download failed",
            Self::Cancelled => "GAME model download cancelled",
        }
    }
}

/// Handle to a background model download. Progress lives in atomics so the UI
/// can poll it without locking the worker thread.
pub struct DownloadJob {
    pub variant: GameModelVariant,
    pub total: u64,
    pub received: Arc<AtomicU64>,
    pub stage: Arc<AtomicU8>,
    pub cancel: Arc<AtomicBool>,
    receiver: mpsc::Receiver<Result<PathBuf, String>>,
}

impl DownloadJob {
    pub fn stage(&self) -> DownloadStage {
        match self.stage.load(Ordering::Relaxed) {
            1 => DownloadStage::Verifying,
            2 => DownloadStage::Extracting,
            3 => DownloadStage::Done,
            4 => DownloadStage::Failed,
            5 => DownloadStage::Cancelled,
            _ => DownloadStage::Downloading,
        }
    }

    pub fn received(&self) -> u64 {
        self.received.load(Ordering::Relaxed)
    }

    pub fn try_finish(&self) -> Option<Result<PathBuf, String>> {
        match self.receiver.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("GAME model download stopped unexpectedly".into())),
        }
    }
}

struct StagingGuard(PathBuf);
impl Drop for StagingGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn download_with_cancel(
    url: &str,
    destination: &Path,
    cancel: &AtomicBool,
    received: &AtomicU64,
) -> Result<(), String> {
    use std::process::{Command, Stdio};
    let mut command = Command::new("curl");
    command
        .args(["-fL", "--silent", "--show-error", "--retry", "1", "--connect-timeout", "30", "-o"])
        .arg(destination)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("GAME model download failed: cannot start curl: {error}"))?;
    loop {
        if cancel.load(Ordering::Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("GAME model download cancelled".into());
        }
        if let Ok(metadata) = std::fs::metadata(destination) {
            received.store(metadata.len(), Ordering::Relaxed);
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                if status.success() {
                    if let Ok(metadata) = std::fs::metadata(destination) {
                        received.store(metadata.len(), Ordering::Relaxed);
                    }
                    return Ok(());
                }
                let output = child.wait_with_output().map_err(|error| error.to_string())?;
                let message = String::from_utf8_lossy(&output.stderr).trim().to_string();
                return Err(if message.is_empty() {
                    format!("GAME model download failed: HTTP transfer failed ({status})")
                } else {
                    format!("GAME model download failed: {message}")
                });
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(error) => return Err(format!("GAME model download failed: {error}")),
        }
    }
}

/// Starts downloading and installing a GAME model in the background. The zip
/// is downloaded into a private staging folder, checksum-verified, extracted,
/// validated, and only then moved into the shared models folder.
pub fn start_download(
    variant: GameModelVariant,
    ctx: &eframe::egui::Context,
) -> Result<DownloadJob, String> {
    if model_installed(variant) {
        return Err("GAME model is already installed".into());
    }
    let root = crate::synthesis::install::folders::root()?;
    let staging = root
        .join(".staging")
        .join(format!("game-download-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&staging).map_err(|error| error.to_string())?;
    let archive = variant.asset();
    let received = Arc::new(AtomicU64::new(0));
    let stage = Arc::new(AtomicU8::new(DownloadStage::Downloading as u8));
    let cancel = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let worker_received = Arc::clone(&received);
    let worker_stage = Arc::clone(&stage);
    let worker_cancel = Arc::clone(&cancel);
    let wake = ctx.clone();
    std::thread::spawn(move || {
        let guard = StagingGuard(staging.clone());
        let part = staging.join("model.zip.part");
        let result: Result<PathBuf, String> = (|| {
            download_with_cancel(archive.url, &part, &worker_cancel, &worker_received)?;
            if worker_cancel.load(Ordering::Relaxed) {
                return Err("GAME model download cancelled".into());
            }
            worker_stage.store(DownloadStage::Verifying as u8, Ordering::Relaxed);
            wake.request_repaint();
            let path = install_archive(&part, variant)?;
            worker_stage.store(DownloadStage::Done as u8, Ordering::Relaxed);
            Ok(path)
        })();
        if let Err(error) = &result {
            let cancelled = worker_cancel.load(Ordering::Relaxed) || error.contains("cancelled");
            worker_stage.store(
                if cancelled { DownloadStage::Cancelled as u8 } else { DownloadStage::Failed as u8 },
                Ordering::Relaxed,
            );
        }
        let _ = tx.send(result);
        drop(guard);
        wake.request_repaint();
    });
    Ok(DownloadJob {
        variant,
        total: archive.size,
        received,
        stage,
        cancel,
        receiver: rx,
    })
}
