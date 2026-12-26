use super::*;

pub(super) fn spawn_apply_update(work_root: &Path, target: &Path) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    fs::create_dir_all(work_root).map_err(|e| e.to_string())?;
    let helper_name = if cfg!(windows) {
        "vokaledit-updater.exe"
    } else {
        "vokaledit-updater"
    };
    let helper = work_root.join(helper_name);
    fs::copy(&exe, &helper).map_err(|e| format!("copy helper: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(&helper)
            .map_err(|e| e.to_string())?
            .permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&helper, permissions).map_err(|e| e.to_string())?;
    }
    let mut command = Command::new(&helper);
    command
        .arg("--apply-update")
        .arg(work_root)
        .arg(target)
        .arg(std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    hide_window(&mut command);
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("start update helper: {e}"))
}

#[derive(Clone, Debug, PartialEq)]
pub struct ApplyUpdateArgs {
    pub source: PathBuf,
    pub target: PathBuf,
    pub old_pid: u32,
    pub relaunch_args: Vec<OsString>,
}

pub fn parse_apply_update_args<I>(args: I) -> Result<Option<ApplyUpdateArgs>, String>
where
    I: IntoIterator<Item = OsString>,
{
    let mut args = args.into_iter();
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--apply-update")) {
        return Ok(None);
    }
    let source = args.next().ok_or("missing update folder")?;
    let target = args.next().ok_or("missing target folder")?;
    let pid = args
        .next()
        .ok_or("missing old process id")?
        .to_string_lossy()
        .parse::<u32>()
        .map_err(|_| "invalid old process id".to_string())?;
    Ok(Some(ApplyUpdateArgs {
        source: PathBuf::from(source),
        target: PathBuf::from(target),
        old_pid: pid,
        relaunch_args: args.collect(),
    }))
}

fn copy_file_with_retry(source: &Path, dest: &Path) -> Result<(), String> {
    let mut last = String::new();
    for attempt in 0..8 {
        match fs::copy(source, dest) {
            Ok(_) => return Ok(()),
            Err(error) => last = error.to_string(),
        }
        if attempt < 7 {
            thread::sleep(Duration::from_millis(250));
        }
    }
    Err(format!("copy {} failed: {last}", source.display()))
}

fn copy_entry(source: &Path, dest: &Path) -> Result<(), String> {
    let metadata = fs::symlink_metadata(source).map_err(|e| e.to_string())?;
    if metadata.is_dir() {
        fs::create_dir_all(dest).map_err(|e| e.to_string())?;
        for entry in fs::read_dir(source).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            copy_entry(&entry.path(), &dest.join(entry.file_name()))?;
        }
        Ok(())
    } else if metadata.is_file() {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        copy_file_with_retry(source, dest)
    } else {
        Ok(())
    }
}

fn remove_path(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path).map_err(|e| e.to_string()),
        Ok(_) => fs::remove_file(path).map_err(|e| e.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

/// Copy staged application files into `target`, moving old versions to
/// `backup` first. On any error the old files are restored.
pub fn apply_staged_directory(staging: &Path, target: &Path, backup: &Path) -> Result<(), String> {
    apply_staged_directory_impl(staging, target, backup, None)
}

pub(super) fn apply_staged_directory_impl(
    staging: &Path,
    target: &Path,
    backup: &Path,
    fail_after: Option<usize>,
) -> Result<(), String> {
    fs::create_dir_all(target).map_err(|e| e.to_string())?;
    fs::create_dir_all(backup).map_err(|e| e.to_string())?;
    let root = located_staged_root(staging);
    let mut entries = Vec::new();
    for entry in fs::read_dir(&root).map_err(|e| e.to_string())? {
        entries.push(entry.map_err(|e| e.to_string())?.file_name());
    }
    let mut backed_up: Vec<OsString> = Vec::new();
    let mut copied: Vec<OsString> = Vec::new();
    let result = (|| -> Result<(), String> {
        for name in &entries {
            let dest = target.join(name);
            if fs::symlink_metadata(&dest).is_ok() {
                let saved = backup.join(name);
                remove_path(&saved)?;
                fs::rename(&dest, &saved).map_err(|e| e.to_string())?;
                backed_up.push(name.clone());
            }
            copy_entry(&root.join(name), &dest)?;
            copied.push(name.clone());
            if fail_after == Some(copied.len()) {
                return Err("simulated copy failure".into());
            }
        }
        Ok(())
    })();
    if let Err(error) = result {
        for name in copied {
            let _ = remove_path(&target.join(name));
        }
        for name in backed_up {
            let _ = fs::rename(backup.join(&name), target.join(&name));
        }
        return Err(error);
    }
    let _ = fs::remove_dir_all(backup);
    Ok(())
}

fn located_staged_root(staging: &Path) -> PathBuf {
    let binary = if cfg!(windows) { "vokaledit.exe" } else { "vokaledit" };
    if staging.join(binary).is_file() {
        return staging.to_path_buf();
    }
    if let Ok(entries) = fs::read_dir(staging) {
        let dirs: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect();
        if dirs.len() == 1 && dirs[0].join(binary).is_file() {
            return dirs[0].clone();
        }
    }
    staging.to_path_buf()
}

fn extract_archive(archive: &Path, staging: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let file = fs::File::open(archive).map_err(|e| e.to_string())?;
        let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index).map_err(|e| e.to_string())?;
            let Some(name) = entry.enclosed_name() else {
                continue;
            };
            let dest = staging.join(name);
            if entry.is_dir() {
                fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            } else {
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let mut out = fs::File::create(&dest).map_err(|e| e.to_string())?;
                std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let status = Command::new("tar")
            .arg("-xzf")
            .arg(archive)
            .arg("-C")
            .arg(staging)
            .status()
            .map_err(|e| format!("tar: {e}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!("tar failed: {status}"))
        }
    }
}

fn is_process_alive(pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    #[cfg(target_os = "linux")]
    {
        Path::new(&format!("/proc/{pid}")).exists()
    }
    #[cfg(windows)]
    {
        let mut command = Command::new("tasklist");
        command
            .args(["/FI", &format!("PID eq {pid}"), "/NH"])
            .stdin(Stdio::null());
        hide_window(&mut command);
        command
            .output()
            .ok()
            .filter(|output| output.status.success())
            .is_some_and(|output| String::from_utf8_lossy(&output.stdout).contains(&pid.to_string()))
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        let _ = pid;
        false
    }
}

fn wait_for_process_exit(pid: u32) {
    while is_process_alive(pid) {
        thread::sleep(Duration::from_millis(250));
    }
}

fn remove_source_after_exit(source: &Path) {
    #[cfg(windows)]
    {
        let script = format!(
            "ping 127.0.0.1 -n 2 >nul & rmdir /s /q \"{}\"",
            source.display()
        );
        let mut command = Command::new("cmd");
        command
            .args(["/C", &script])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        hide_window(&mut command);
        let _ = command.spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = fs::remove_dir_all(source);
    }
}

fn relaunch(target: &Path, args: &[OsString]) -> Result<(), String> {
    let binary = target.join(if cfg!(windows) { "vokaledit.exe" } else { "vokaledit" });
    let mut command = Command::new(&binary);
    command
        .args(args)
        .current_dir(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("could not relaunch {}: {e}", binary.display()))
}

pub fn run_apply_update(args: &ApplyUpdateArgs) -> Result<(), String> {
    wait_for_process_exit(args.old_pid);
    let archive = find_archive(&args.source)?;
    let staging = args.source.join("staging");
    let backup = args.source.join("backup");
    let _ = remove_path(&staging);
    let _ = remove_path(&backup);
    fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
    extract_archive(&archive, &staging)?;
    apply_staged_directory(&staging, &args.target, &backup)?;
    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_file(&archive);
    relaunch(&args.target, &args.relaunch_args)?;
    remove_source_after_exit(&args.source);
    Ok(())
}

fn find_archive(source: &Path) -> Result<PathBuf, String> {
    let entries = fs::read_dir(source).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && !path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("vokaledit-updater"))
        {
            if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                if name.ends_with(".zip") || name.ends_with(".tar.gz") {
                    return Ok(path);
                }
            }
        }
    }
    Err("update archive is missing".into())
}

