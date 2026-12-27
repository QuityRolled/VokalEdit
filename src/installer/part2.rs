fn payload_from_bytes(bytes: &[u8]) -> Result<&[u8], String> {
    if bytes.len() < 16 || &bytes[bytes.len() - 16..bytes.len() - 8] != FOOTER_MAGIC {
        return Err("This installer has no embedded payload.".into());
    }
    let mut length_bytes = [0u8; 8];
    length_bytes.copy_from_slice(&bytes[bytes.len() - 8..]);
    let length = u64::from_le_bytes(length_bytes) as usize;
    let start = bytes
        .len()
        .checked_sub(16)
        .and_then(|end| end.checked_sub(length))
        .ok_or("Invalid embedded payload length.")?;
    Ok(&bytes[start..bytes.len() - 16])
}

fn embedded_payload() -> Result<Vec<u8>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let bytes = fs::read(exe).map_err(|e| e.to_string())?;
    Ok(payload_from_bytes(&bytes)?.to_vec())
}

fn safe_entry_path(root: &Path, name: &Path) -> Option<PathBuf> {
    let mut out = root.to_path_buf();
    let mut any = false;
    for component in name.components() {
        match component {
            Component::Normal(part) => {
                out.push(part);
                any = true;
            }
            Component::CurDir => {}
            _ => return None,
        }
    }
    any.then_some(out)
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

#[cfg(windows)]
fn hide(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn hide(_command: &mut Command) {}

fn hidden_output(program: &str, args: &[OsString]) -> Result<String, String> {
    let mut command = Command::new(program);
    command.args(args).stdin(std::process::Stdio::null());
    hide(&mut command);
    let output = command.output().map_err(|e| format!("{program}: {e}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(format!(
            "{program} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

#[cfg(windows)]
fn powershell(script: &str) -> Result<String, String> {
    hidden_output(
        "powershell",
        &[
            "-NoProfile".into(),
            "-NonInteractive".into(),
            "-ExecutionPolicy".into(),
            "Bypass".into(),
            "-Command".into(),
            script.into(),
        ],
    )
}

#[cfg(windows)]
fn create_shortcut(link: &Path, target: &Path) -> Result<(), String> {
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let working = target.parent().unwrap_or(target);
    let script = format!(
        "$ws = New-Object -ComObject WScript.Shell; $s = $ws.CreateShortcut({}); $s.TargetPath = {}; $s.WorkingDirectory = {}; $s.IconLocation = {} + ',0'; $s.Save()",
        quote(&link.to_string_lossy()),
        quote(&target.to_string_lossy()),
        quote(&working.to_string_lossy()),
        quote(&target.to_string_lossy())
    );
    powershell(&script).map(|_| ())
}

#[cfg(windows)]
fn shortcut_paths() -> (PathBuf, PathBuf) {
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_default();
    let profile = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    (
        appdata
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs")
            .join("VokalEdit.lnk"),
        profile.join("Desktop").join("VokalEdit.lnk"),
    )
}

#[cfg(windows)]
fn write_registry(target: &Path) -> Result<(), String> {
    let exe = target.join("vokaledit.exe");
    let uninstaller = target.join("vokaledit-uninstall.exe");
    let values = [
        ("DisplayName", "VokalEdit".to_owned()),
        ("DisplayVersion", VERSION.to_owned()),
        ("Publisher", "QuityRolled".to_owned()),
        ("InstallLocation", target.display().to_string()),
        ("DisplayIcon", format!("{},0", exe.display())),
        ("UninstallString", format!("\"{}\" --uninstall", uninstaller.display())),
        ("NoModify", "1".to_owned()),
        ("NoRepair", "1".to_owned()),
        ("EstimatedSize", "54000".to_owned()),
    ];
    for (name, value) in values {
        hidden_output(
            "reg.exe",
            &[
                "add".into(),
                UNINSTALL_KEY.into(),
                "/v".into(),
                name.into(),
                "/t".into(),
                "REG_SZ".into(),
                "/d".into(),
                value.into(),
                "/f".into(),
            ],
        )?;
    }
    Ok(())
}

fn payload_uncompressed_size(payload: &[u8]) -> u64 {
    zip::ZipArchive::new(Cursor::new(payload))
        .map(|mut archive| {
            (0..archive.len())
                .filter_map(|index| archive.by_index(index).ok().map(|entry| entry.size()))
                .sum()
        })
        .unwrap_or(0)
}

fn walk_files(
    root: &Path,
    directory: &Path,
    out: &mut Vec<(PathBuf, PathBuf, u64)>,
    skip: &[&str],
) {
    let Ok(entries) = fs::read_dir(directory) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(metadata) = fs::symlink_metadata(&path) else {
            continue;
        };
        if metadata.is_dir() {
            walk_files(root, &path, out, skip);
        } else if metadata.is_file() {
            let name = entry.file_name().to_string_lossy().to_string();
            if skip.iter().any(|item| *item == name) {
                continue;
            }
            let relative = path.strip_prefix(root).unwrap_or(&path).to_path_buf();
            out.push((path, relative, metadata.len()));
        }
    }
}

fn source_files(kind: PlatformKind, source_dir: &Path) -> Vec<(PathBuf, PathBuf, u64)> {
    let skip: &[&str] = if kind == PlatformKind::Windows {
        &[]
    } else {
        &[
            "vokaledit-setup-linux-x64",
            "vokaledit-setup-linux",
            "vokaledit-setup",
            "vokaledit-uninstall-linux-x64",
            "vokaledit-uninstall",
        ]
    };
    let mut files = Vec::new();
    walk_files(source_dir, source_dir, &mut files, skip);
    let _ = kind;
    files
}

fn copy_stream(
    reader: &mut dyn Read,
    out: &mut fs::File,
    total_done: &mut u64,
    total: u64,
    step: u8,
    progress: &mut dyn FnMut(u64, u64, u8),
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut buffer = [0u8; 64 * 1024];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(CANCEL_MARKER.into());
        }
        let read = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        out.write_all(&buffer[..read]).map_err(|e| e.to_string())?;
        *total_done = total_done.saturating_add(read as u64);
        progress((*total_done).min(total), total, step);
    }
    Ok(())
}

#[cfg(windows)]
fn install_windows(
    payload: &[u8],
    target: &Path,
    options: &InstallOptions,
    progress: &mut dyn FnMut(u64, u64, u8),
    cancel: &AtomicBool,
) -> Result<(), String> {
    let existed = target.exists();
    let self_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(Cursor::new(payload))
        .map_err(|e| format!("Invalid installer payload: {e}"))?;
    let mut total: u64 = (0..archive.len())
        .filter_map(|index| archive.by_index(index).ok().map(|entry| entry.size()))
        .sum();
    total = total.saturating_add(fs::metadata(&self_exe).map(|m| m.len()).unwrap_or(0) / 8);
    let mut done = 0_u64;
    let mut created_target = !existed;
    let result = (|| -> Result<(), String> {
        fs::create_dir_all(target).map_err(|e| e.to_string())?;
        created_target = true;
        progress(0, total, 0);
        for index in 0..archive.len() {
            if cancel.load(Ordering::Relaxed) {
                return Err(CANCEL_MARKER.into());
            }
            let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
            let Some(name) = entry.enclosed_name() else {
                continue;
            };
            let Some(dest) = safe_entry_path(target, &name) else {
                continue;
            };
            let is_resource = name
                .components()
                .next()
                .is_some_and(|part| part.as_os_str().to_string_lossy() == "std-resources");
            let step = if is_resource { 1 } else { 0 };
            if entry.is_dir() {
                fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            } else {
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let mut out = fs::File::create(&dest).map_err(|e| e.to_string())?;
                copy_stream(&mut entry, &mut out, &mut done, total, step, progress, cancel)?;
                out.flush().map_err(|e| e.to_string())?;
            }
        }
        let app_exe = target.join("vokaledit.exe");
        if !app_exe.is_file() {
            return Err("The installer payload does not contain vokaledit.exe.".into());
        }
        progress(done, total, 2);
        let uninstaller = target.join("vokaledit-uninstall.exe");
        if self_exe != uninstaller {
            fs::copy(&self_exe, &uninstaller).map_err(|e| format!("copy uninstaller: {e}"))?;
        }
        let (start_link, desktop_link) = shortcut_paths();
        if options.start_menu {
            create_shortcut(&start_link, &target.join("vokaledit.exe"))?;
        }
        if options.desktop_shortcut {
            create_shortcut(&desktop_link, &target.join("vokaledit.exe"))?;
        }
        write_registry(target)?;
        progress(total, total, 3);
        Ok(())
    })();
    if result.is_err() && created_target && !existed {
        let _ = fs::remove_dir_all(target);
    }
    result
}

#[cfg(unix)]
fn install_linux(
    source_dir: &Path,
    target: &Path,
    options: &InstallOptions,
    progress: &mut dyn FnMut(u64, u64, u8),
    cancel: &AtomicBool,
) -> Result<(), String> {
    if !source_dir.join("vokaledit").is_file() {
        return Err("vokaledit binary is missing next to the installer.".into());
    }
    let existed = target.exists();
    let self_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let files = source_files(PlatformKind::Linux, source_dir);
    let mut total: u64 = files.iter().map(|(_, _, size)| *size).sum();
    total = total.saturating_add(1);
    let mut done = 0_u64;
    let mut created_target = !existed;
    let home = home_dir().ok_or("HOME is not set.")?;
    let result = (|| -> Result<(), String> {
        fs::create_dir_all(target).map_err(|e| e.to_string())?;
        created_target = true;
        progress(0, total, 0);
        let mut resource_files = Vec::new();
        let mut app_files = Vec::new();
        for (source, relative, size) in &files {
            let is_resource = relative
                .components()
                .next()
                .is_some_and(|part| part.as_os_str().to_string_lossy() == "std-resources");
            if is_resource {
                resource_files.push((source, relative, size));
            } else {
                app_files.push((source, relative, size));
            }
        }
        for (step, group) in [(0_u8, app_files), (1_u8, resource_files)] {
            for (source, relative, _) in group {
                if cancel.load(Ordering::Relaxed) {
                    return Err(CANCEL_MARKER.into());
                }
                let dest = safe_entry_path(target, relative)
                    .ok_or_else(|| format!("Unsafe file name: {}", relative.display()))?;
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
                }
                let mut input = fs::File::open(source).map_err(|e| e.to_string())?;
                let mut out = fs::File::create(&dest).map_err(|e| e.to_string())?;
                copy_stream(&mut input, &mut out, &mut done, total, step, progress, cancel)?;
                out.flush().map_err(|e| e.to_string())?;
            }
        }
        use std::os::unix::fs::PermissionsExt;
        let app_exe = target.join("vokaledit");
        fs::set_permissions(&app_exe, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
        let uninstaller = target.join("vokaledit-uninstall-linux-x64");
        if self_exe != uninstaller {
            fs::copy(&self_exe, &uninstaller).map_err(|e| format!("copy uninstaller: {e}"))?;
        }
        fs::set_permissions(&uninstaller, fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
        done += 1;
        progress(done, total, 2);
        let bin_dir = home.join(".local").join("bin");
        fs::create_dir_all(&bin_dir).map_err(|e| e.to_string())?;
        let bin_link = bin_dir.join("vokaledit");
        if fs::symlink_metadata(&bin_link).is_ok() {
            let _ = fs::remove_file(&bin_link);
        }
        std::os::unix::fs::symlink(&app_exe, &bin_link).map_err(|e| e.to_string())?;
        let icon = target.join("vokaledit-icon.png");
        let icon_value = if icon.is_file() {
            icon.display().to_string()
        } else {
            "vokaledit".into()
        };
        let desktop_dir = home.join(".local").join("share").join("applications");
        fs::create_dir_all(&desktop_dir).map_err(|e| e.to_string())?;
        let desktop_entry = format!(
            "[Desktop Entry]\nType=Application\nName=VokalEdit\nComment=Vocal synth project editor\nExec=\"{}\" %f\nIcon={}\nCategories=AudioVideo;Audio;Music;\nTerminal=false\n",
            app_exe.display(),
            icon_value
        );
        if options.start_menu {
            fs::write(desktop_dir.join("vokaledit.desktop"), &desktop_entry)
                .map_err(|e| e.to_string())?;
            let uninstall_entry = format!(
                "[Desktop Entry]\nType=Application\nName=VokalEdit Uninstall\nName[tr]=VokalEdit Kaldır\nComment=Uninstall VokalEdit\nExec=\"{}\" --uninstall\nIcon={}\nCategories=Utility;\nTerminal=false\n",
                uninstaller.display(),
                icon_value
            );
            fs::write(desktop_dir.join("vokaledit-uninstall.desktop"), uninstall_entry)
                .map_err(|e| e.to_string())?;
        }
        if options.desktop_shortcut {
            let desktop = std::env::var_os("XDG_DESKTOP_DIR")
                .map(PathBuf::from)
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or_else(|| home.join("Desktop"));
            fs::create_dir_all(&desktop).map_err(|e| e.to_string())?;
            let shortcut = desktop.join("VokalEdit.desktop");
            fs::write(&shortcut, desktop_entry).map_err(|e| e.to_string())?;
            fs::set_permissions(&shortcut, fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
        progress(total, total, 3);
        Ok(())
    })();
    if result.is_err() && created_target && !existed {
        let _ = fs::remove_dir_all(target);
    }
    result
}

#[derive(Clone, Debug, Default)]
pub struct InstallOptions {
    pub desktop_shortcut: bool,
    pub start_menu: bool,
    pub launch: bool,
    pub silent: bool,
}

#[cfg(windows)]
fn default_payload_source(kind: PlatformKind) -> Result<(Vec<u8>, Option<PathBuf>), String> {
    let _ = kind;
    Ok((embedded_payload()?, None))
}

#[cfg(not(windows))]
fn default_payload_source(kind: PlatformKind) -> Result<(Vec<u8>, Option<PathBuf>), String> {
    let _ = kind;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let parent = exe
        .parent()
        .ok_or("Cannot locate the installer folder.")?
        .to_path_buf();
    Ok((Vec::new(), Some(parent)))
}

fn run_install(
    kind: PlatformKind,
    payload: &[u8],
    source_dir: Option<&Path>,
    target: &Path,
    options: &InstallOptions,
    progress: &mut dyn FnMut(u64, u64, u8),
    cancel: &AtomicBool,
) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = source_dir;
        let _ = kind;
        install_windows(payload, target, options, progress, cancel)
    }
    #[cfg(not(windows))]
    {
        if kind == PlatformKind::Windows {
            return Err("vokaledit-setup.exe runs on Windows only.".into());
        }
        let _ = payload;
        let source = source_dir.ok_or("Installer source folder is missing.")?;
        install_linux(source, target, options, progress, cancel)
    }
}

fn payload_size(kind: PlatformKind, payload: &[u8], source_dir: Option<&Path>) -> u64 {
    if kind == PlatformKind::Windows {
        payload_uncompressed_size(payload)
    } else {
        source_dir
            .map(|dir| source_files(kind, dir).iter().map(|(_, _, size)| *size).sum())
            .unwrap_or(0)
    }
}

// ---------------------------------------------------------------------------
// Platform uninstall.
// ---------------------------------------------------------------------------

fn remove_path(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => fs::remove_dir_all(path).map_err(|e| e.to_string()),
        Ok(_) => fs::remove_file(path).map_err(|e| e.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

#[cfg(windows)]
fn uninstall_windows(target: &Path, purge: bool) -> Result<(), String> {
    let self_exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (start_link, desktop_link) = shortcut_paths();
    let _ = remove_path(&start_link);
    let _ = remove_path(&desktop_link);
    let _ = hidden_output(
        "reg.exe",
        &["delete".into(), UNINSTALL_KEY.into(), "/f".into()],
    );
    if purge {
        for variable in ["APPDATA", "LOCALAPPDATA"] {
            if let Some(root) = std::env::var_os(variable).map(PathBuf::from)
                && let Ok(entries) = fs::read_dir(&root)
            {
                for entry in entries.flatten() {
                    if entry.file_name().to_string_lossy().starts_with("RynthV") {
                        let _ = fs::remove_dir_all(entry.path());
                    }
                }
            }
        }
    }
    if let Ok(entries) = fs::read_dir(target) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path != self_exe {
                let _ = remove_path(&path);
            }
        }
    }
    let script = format!(
        "ping 127.0.0.1 -n 2 >nul & del /f /q \"{}\" 2>nul & rmdir \"{}\" 2>nul",
        self_exe.display(),
        target.display()
    );
    let mut command = Command::new("cmd.exe");
    command
        .args(["/C", &script])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    hide(&mut command);
    let _ = command.spawn();
    Ok(())
}

#[cfg(unix)]
fn uninstall_linux(target: &Path, purge: bool) -> Result<(), String> {
    let home = home_dir().ok_or("HOME is not set.")?;
    let _ = remove_path(&home.join(".local").join("bin").join("vokaledit"));
    let desktop_dir = home.join(".local").join("share").join("applications");
    let _ = remove_path(&desktop_dir.join("vokaledit.desktop"));
    let _ = remove_path(&desktop_dir.join("vokaledit-uninstall.desktop"));
    let desktop = std::env::var_os("XDG_DESKTOP_DIR")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| home.join("Desktop"));
    let _ = remove_path(&desktop.join("VokalEdit.desktop"));
    if purge {
        let config = home.join(".config");
        if let Ok(entries) = fs::read_dir(&config) {
            for entry in entries.flatten() {
                if entry.file_name().to_string_lossy().starts_with("RynthV") {
                    let _ = fs::remove_dir_all(entry.path());
                }
            }
        }
    }
    // Linux allows unlinking a running executable; fall back to a detached
    // cleanup if a filesystem refuses.
    if let Err(_error) = fs::remove_dir_all(target) {
        let script = format!("sleep 1; rm -rf '{}'", target.display().to_string().replace('\'', "'\\''"));
        let _ = Command::new("sh")
            .args(["-c", &script])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn();
    }
    Ok(())
}

fn run_uninstall(kind: PlatformKind, target: &Path, purge: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let _ = kind;
        uninstall_windows(target, purge)
    }
    #[cfg(not(windows))]
    {
        if kind != PlatformKind::Linux {
            return Err("Windows uninstall runs on Windows only.".into());
        }
        uninstall_linux(target, purge)
    }
}

fn free_space_bytes(kind: PlatformKind, path: &Path) -> u64 {
    let probe = if path.exists() {
        path.to_path_buf()
    } else {
        path.parent().map(Path::to_path_buf).unwrap_or_else(|| path.to_path_buf())
    };
    #[cfg(windows)]
    {
        let _ = kind;
        let script = format!(
            "$p = {}; while ($p -and -not (Test-Path $p)) {{ $p = Split-Path $p -Parent }}; if ($p) {{ (New-Object System.IO.DriveInfo([System.IO.Path]::GetPathRoot($p))).AvailableFreeSpace }}",
            quote(&probe.to_string_lossy())
        );
        return powershell(&script)
            .ok()
            .and_then(|out| out.trim().parse::<u64>().ok())
            .unwrap_or(0);
    }
    #[cfg(not(windows))]
    {
        let _ = kind;
        let Ok(output) = Command::new("df")
            .args(["-Pk"])
            .arg(&probe)
            .output()
        else {
            return 0;
        };
        if !output.status.success() {
            return 0;
        }
        let text = String::from_utf8_lossy(&output.stdout);
        return text
            .lines()
            .nth(1)
            .and_then(|line| line.split_whitespace().nth(3))
            .and_then(|value| value.parse::<u64>().ok())
            .map(|kb| kb.saturating_mul(1024))
            .unwrap_or(0);
    }
}

fn silent_install(kind: PlatformKind, args: &SetupArgs) -> Result<(), String> {
    let target = args.dir.clone().unwrap_or(kind.default_dir()?);
    if target.as_os_str().is_empty() {
        return Err("Install folder is empty.".into());
    }
    #[cfg(windows)]
    let (payload, source) = default_payload_source(kind)?;
    #[cfg(not(windows))]
    let (payload, source) = default_payload_source(kind)?;
    let options = InstallOptions {
        desktop_shortcut: false,
        start_menu: true,
        launch: false,
        silent: true,
    };
    let mut noop = |_done: u64, _total: u64, _step: u8| {};
    run_install(
        kind,
        &payload,
        source.as_deref(),
        &target,
        &options,
        &mut noop,
        &AtomicBool::new(false),
    )
}

fn silent_uninstall(kind: PlatformKind, args: &SetupArgs) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let is_uninstaller = exe
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.to_ascii_lowercase().contains("uninstall"));
    let target = if is_uninstaller {
        exe.parent()
            .map(Path::to_path_buf)
            .unwrap_or(kind.default_dir()?)
    } else {
        // `vokaledit-setup... --uninstall --silent` targets the installed app,
        // not the folder the setup binary was unpacked into.
        kind.default_dir()?
    };
    let plan = uninstall_plan(args.purge, args.purge, true);
    run_uninstall(kind, &target, plan.purge_user_data)
}

pub fn run_platform(kind: PlatformKind) -> Result<(), String> {
    if kind == PlatformKind::Windows && !cfg!(windows) {
        return Err("vokaledit-setup.exe runs on Windows only.".into());
    }
    if kind == PlatformKind::Linux && !cfg!(target_os = "linux") {
        return Err("The Linux installer runs on Linux only.".into());
    }
    let args = parse_args(std::env::args_os().skip(1));
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let uninstall_mode = is_uninstall_invocation(&args, &exe);
    if args.silent {
        return if uninstall_mode {
            silent_uninstall(kind, &args)
        } else {
            silent_install(kind, &args)
        };
    }
    let lang = args.lang.unwrap_or_else(Lang::detect);
    let default_target = args.dir.clone().unwrap_or(kind.default_dir()?);
    let (payload, source) = if uninstall_mode {
        (Vec::new(), None)
    } else {
        match default_payload_source(kind) {
            Ok(value) => value,
            Err(error) => (Vec::new(), Some(PathBuf::from(error))),
        }
    };
    let payload_size = payload_size(kind, &payload, source.as_deref());
    let (width, height) = if uninstall_mode {
        (760.0, 440.0)
    } else {
        (760.0, 520.0)
    };
    let native_options = || {
        let mut options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_decorations(false)
                .with_transparent(true)
                .with_inner_size([width, height])
                .with_min_inner_size([width, height])
                .with_resizable(false)
                .with_icon(
                    eframe::icon_data::from_png_bytes(LOGO_PNG)
                        .expect("embedded installer icon must be valid PNG"),
                ),
            renderer: eframe::Renderer::Wgpu,
            ..Default::default()
        };
        #[cfg(target_os = "linux")]
        {
            options.viewport = options.viewport.with_app_id("vokaledit-setup");
        }
        options
    };
    let payload = Arc::new(payload);
    let source = source.map(Arc::new);
    let creator = |payload: Arc<Vec<u8>>, source: Option<Arc<PathBuf>>, target: PathBuf| {
        Box::new(move |cc: &eframe::CreationContext<'_>| {
            Ok(Box::new(InstallerApp::new(
                cc,
                kind,
                lang,
                uninstall_mode,
                args.purge,
                target,
                payload,
                source,
                payload_size,
            )) as Box<dyn eframe::App>)
        }) as eframe::AppCreator<'_>
    };
    let result = eframe::run_native(
        "VokalEdit Setup",
        native_options(),
        creator(payload.clone(), source.clone(), default_target.clone()),
    );
    #[cfg(target_os = "linux")]
    if result.is_err()
        && std::env::var_os("WAYLAND_DISPLAY").is_some()
        && std::env::var_os("DISPLAY").is_some()
    {
        // Wayland compositor refused the surface (for example a missing
        // Vulkan/EGL path): retry on X11, which Fedora KDE also provides.
        unsafe {
            std::env::remove_var("WAYLAND_DISPLAY");
        }
        return eframe::run_native(
            "VokalEdit Setup",
            native_options(),
            creator(payload, source, default_target),
        )
        .map_err(|e| e.to_string());
    }
    result.map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// egui wizard.
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Welcome,
    Folder,
    Installing,
    Finished,
    Uninstall,
    UninstallDone,
    Update,
}

enum InstallEvent {
    Progress { done: u64, total: u64, step: u8 },
    Done(Result<PathBuf, String>),
}

struct ProgressState {
    done: u64,
    total: u64,
    step: u8,
    started: Instant,
}

impl Default for ProgressState {
    fn default() -> Self {
        Self {
            done: 0,
            total: 0,
            step: 0,
            started: Instant::now(),
        }
    }
}
