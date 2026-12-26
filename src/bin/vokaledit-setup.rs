//! VokalEdit Windows installer and uninstaller.
//!
//! The release asset `vokaledit-setup.exe` is this binary with a ZIP payload
//! appended after a 16-byte footer (`VKSETUP1` + little-endian payload length).
//! The payload contains the same files as `VokalEdit-win-x64.zip`. No external
//! installer tool is used.

#![cfg_attr(windows, windows_subsystem = "windows")]

use std::{
    ffi::OsString,
    fs,
    io::{Cursor, Write},
    path::{Component, Path, PathBuf},
    process::Command,
};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const FOOTER_MAGIC: &[u8; 8] = b"VKSETUP1";
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\VokalEdit";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct SetupArgs {
    silent: bool,
    dir: Option<PathBuf>,
    uninstall: bool,
    purge: bool,
}

fn parse_args<I: IntoIterator<Item = OsString>>(args: I) -> SetupArgs {
    let mut parsed = SetupArgs::default();
    for arg in args {
        let text = arg.to_string_lossy();
        if text.eq_ignore_ascii_case("/S") || text == "--silent" {
            parsed.silent = true;
        } else if text == "--uninstall" || text.eq_ignore_ascii_case("/uninstall") {
            parsed.uninstall = true;
        } else if text.eq_ignore_ascii_case("/purge") || text == "--purge" {
            parsed.purge = true;
        } else if let Some(path) = text
            .strip_prefix("/D=")
            .or_else(|| text.strip_prefix("/d="))
        {
            if !path.is_empty() {
                parsed.dir = Some(PathBuf::from(path));
            }
        }
    }
    parsed
}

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

fn extract_zip_bytes(payload: &[u8], target: &Path) -> Result<(), String> {
    let mut archive =
        zip::ZipArchive::new(Cursor::new(payload)).map_err(|e| format!("Invalid installer payload: {e}"))?;
    fs::create_dir_all(target).map_err(|e| e.to_string())?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|e| e.to_string())?;
        let Some(name) = entry.enclosed_name() else {
            continue;
        };
        let Some(dest) = safe_entry_path(target, &name) else {
            continue;
        };
        if entry.is_dir() {
            fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
        } else {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let mut out = fs::File::create(&dest).map_err(|e| e.to_string())?;
            std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
            out.flush().map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn default_install_dir() -> Result<PathBuf, String> {
    std::env::var_os("LOCALAPPDATA")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .map(|root| root.join("VokalEdit"))
        .ok_or_else(|| "LOCALAPPDATA is not set.".into())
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

fn run_quiet(program: &str, args: &[OsString]) -> Result<String, String> {
    let mut command = Command::new(program);
    command.args(args);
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
    run_quiet(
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

fn prompt_options(default_dir: &Path) -> Option<(PathBuf, bool, bool)> {
    #[cfg(windows)]
    {
        let script = format!(
            r#"Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
$form = New-Object System.Windows.Forms.Form
$form.Text = 'VokalEdit Setup'
$form.Width = 520
$form.Height = 240
$form.StartPosition = 'CenterScreen'
$form.FormBorderStyle = 'FixedDialog'
$form.MaximizeBox = $false
$form.MinimizeBox = $false
$label = New-Object System.Windows.Forms.Label
$label.Text = 'Install folder:'
$label.Left = 16; $label.Top = 18; $label.Width = 120
$box = New-Object System.Windows.Forms.TextBox
$box.Left = 16; $box.Top = 42; $box.Width = 390; $box.Text = {}
$browse = New-Object System.Windows.Forms.Button
$browse.Text = 'Browse...'
$browse.Left = 412; $browse.Top = 40; $browse.Width = 78
$browse.Add_Click({{ $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.SelectedPath = $box.Text; if ($d.ShowDialog() -eq 'OK') {{ $box.Text = $d.SelectedPath }} }})
$desktop = New-Object System.Windows.Forms.CheckBox
$desktop.Text = 'Create a desktop shortcut'
$desktop.Left = 16; $desktop.Top = 80; $desktop.Width = 300
$launch = New-Object System.Windows.Forms.CheckBox
$launch.Text = 'Launch VokalEdit after installation'
$launch.Left = 16; $launch.Top = 108; $launch.Width = 300; $launch.Checked = $true
$ok = New-Object System.Windows.Forms.Button
$ok.Text = 'Install'; $ok.Left = 310; $ok.Top = 154; $ok.Width = 86; $ok.DialogResult = 'OK'
$cancel = New-Object System.Windows.Forms.Button
$cancel.Text = 'Cancel'; $cancel.Left = 404; $cancel.Top = 154; $cancel.Width = 86; $cancel.DialogResult = 'Cancel'
$form.Controls.AddRange(@($label,$box,$browse,$desktop,$launch,$ok,$cancel))
$form.AcceptButton = $ok; $form.CancelButton = $cancel
if ($form.ShowDialog() -eq 'OK' -and $box.Text.Trim() -ne '') {{ Write-Output ("TEXT|" + $box.Text.Trim() + "|" + $desktop.Checked + "|" + $launch.Checked) }}
"#,
            quote(&default_dir.to_string_lossy())
        );
        let output = powershell(&script).ok()?;
        let line = output.lines().find_map(|line| line.strip_prefix("TEXT|"))?;
        let mut parts = line.split('|');
        let dir = parts.next()?.trim().to_owned();
        let desktop = parts.next()? == "True";
        let launch = parts.next()? == "True";
        Some((PathBuf::from(dir), desktop, launch))
    }
    #[cfg(not(windows))]
    {
        let _ = default_dir;
        None
    }
}

fn message_box(text: &str, yes_no: bool) -> bool {
    #[cfg(windows)]
    {
        let buttons = if yes_no { "YesNo" } else { "OK" };
        let icon = if yes_no { "Question" } else { "Information" };
        let script = format!(
            "Add-Type -AssemblyName System.Windows.Forms; $r=[System.Windows.Forms.MessageBox]::Show({}, 'VokalEdit', '{}', '{}'); if ($r -eq 'Yes') {{ Write-Output 'YES' }}",
            quote(text),
            buttons,
            icon
        );
        powershell(&script)
            .map(|out| out.lines().any(|line| line == "YES"))
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        let _ = (text, yes_no);
        false
    }
}

fn create_shortcut(link: &Path, target: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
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
    #[cfg(not(windows))]
    {
        let _ = (link, target);
        Err("Windows only".into())
    }
}

fn write_registry(target: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        let exe = target.join("vokaledit.exe");
        let uninstaller = target.join("vokaledit-uninstall.exe");
        let values = [
            ("DisplayName", "VokalEdit".to_owned()),
            ("DisplayVersion", VERSION.to_owned()),
            ("Publisher", "QuityRolled".to_owned()),
            ("InstallLocation", target.display().to_string()),
            ("DisplayIcon", format!("{},0", exe.display())),
            (
                "UninstallString",
                format!("\"{}\" --uninstall", uninstaller.display()),
            ),
            ("NoModify", "1".to_owned()),
            ("NoRepair", "1".to_owned()),
            ("EstimatedSize", "21000".to_owned()),
        ];
        for (name, value) in values {
            run_quiet(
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
    #[cfg(not(windows))]
    {
        let _ = target;
        Err("Windows only".into())
    }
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

fn install(payload: &[u8], target: &Path, desktop: bool, launch: bool, silent: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        extract_zip_bytes(payload, target)?;
        let app_exe = target.join("vokaledit.exe");
        if !app_exe.is_file() {
            return Err("The installer payload does not contain vokaledit.exe.".into());
        }
        let self_exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let uninstaller = target.join("vokaledit-uninstall.exe");
        if self_exe != uninstaller {
            fs::copy(&self_exe, &uninstaller).map_err(|e| format!("copy uninstaller: {e}"))?;
        }
        let (start_link, desktop_link) = shortcut_paths();
        if let Some(parent) = start_link.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        create_shortcut(&start_link, &target.join("vokaledit.exe"))?;
        if desktop {
            if let Some(parent) = desktop_link.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            create_shortcut(&desktop_link, &target.join("vokaledit.exe"))?;
        }
        write_registry(target)?;
        if launch && !silent {
            let mut command = Command::new(&app_exe);
            command.current_dir(target);
            command.spawn().map_err(|e| format!("launch VokalEdit: {e}"))?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (payload, target, desktop, launch, silent);
        Err("vokaledit-setup.exe runs on Windows only.".into())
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

fn uninstall(purge: bool, silent: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        if !silent && !message_box("Uninstall VokalEdit?", true) {
            return Ok(());
        }
        let self_exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let target = self_exe
            .parent()
            .ok_or("Cannot locate the install folder.")?
            .to_path_buf();
        let (start_link, desktop_link) = shortcut_paths();
        let _ = remove_path(&start_link);
        let _ = remove_path(&desktop_link);
        let _ = run_quiet(
            "reg.exe",
            &["delete".into(), UNINSTALL_KEY.into(), "/f".into()],
        );
        if purge && !silent && !message_box("Also delete VokalEdit settings, caches and logs? Your voice banks and project files are not deleted.", true) {
            // Keep user data.
        } else if purge {
            for variable in ["APPDATA", "LOCALAPPDATA"] {
                if let Some(root) = std::env::var_os(variable).map(PathBuf::from) {
                    if let Ok(entries) = fs::read_dir(&root) {
                        for entry in entries.flatten() {
                            let name = entry.file_name();
                            if name.to_string_lossy().starts_with("RynthV") {
                                let _ = fs::remove_dir_all(entry.path());
                            }
                        }
                    }
                }
            }
        }
        if let Ok(entries) = fs::read_dir(&target) {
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
    #[cfg(not(windows))]
    {
        let _ = (purge, silent);
        Err("vokaledit-setup.exe runs on Windows only.".into())
    }
}

fn run() -> Result<(), String> {
    let args = parse_args(std::env::args_os().skip(1));
    if args.uninstall {
        return uninstall(args.purge, args.silent);
    }
    let default_dir = default_install_dir()?;
    let (target, desktop, launch) = if args.silent {
        (args.dir.unwrap_or(default_dir), false, false)
    } else if let Some(dir) = args.dir {
        let options = prompt_options(&dir).unwrap_or((dir, false, true));
        options
    } else {
        let Some(options) = prompt_options(&default_dir) else {
            return Ok(());
        };
        options
    };
    if target.as_os_str().is_empty() {
        return Err("Install folder is empty.".into());
    }
    let payload = embedded_payload()?;
    install(&payload, &target, desktop, launch, args.silent)?;
    if !args.silent {
        message_box(
            &format!("VokalEdit {VERSION} installed to {}", target.display()),
            false,
        );
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        let silent = parse_args(std::env::args_os().skip(1)).silent;
        if !silent {
            message_box(&error, false);
        }
        eprintln!("vokaledit-setup: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_payload(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut cursor);
            let options: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default();
            for (name, data) in files {
                writer.start_file(*name, options).unwrap();
                writer.write_all(data).unwrap();
            }
            writer.finish().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn parses_silent_target_and_uninstall_arguments() {
        let parsed = parse_args(
            ["/S", "/D=C:\\Users\\Test\\VokalEdit"].into_iter().map(OsString::from),
        );
        assert!(parsed.silent);
        assert_eq!(parsed.dir, Some(PathBuf::from(r"C:\Users\Test\VokalEdit")));
        assert!(!parsed.uninstall);
        let parsed = parse_args(
            ["--uninstall", "/purge", "/s"].into_iter().map(OsString::from),
        );
        assert!(parsed.uninstall);
        assert!(parsed.purge);
        assert!(parsed.silent);
    }

    #[test]
    fn reads_embedded_payload_footer_and_extracts_safely() {
        let payload = zip_payload(&[("vokaledit.exe", b"exe"), ("std-resources/a.txt", b"data"), ("../escape.txt", b"bad")]);
        let mut exe = b"MZ fake setup".to_vec();
        exe.extend_from_slice(&payload);
        exe.extend_from_slice(FOOTER_MAGIC);
        exe.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        let extracted = payload_from_bytes(&exe).unwrap();
        assert_eq!(extracted, payload.as_slice());

        let dir = tempfile::tempdir().unwrap();
        extract_zip_bytes(extracted, dir.path()).unwrap();
        assert_eq!(fs::read(dir.path().join("vokaledit.exe")).unwrap(), b"exe");
        assert_eq!(fs::read(dir.path().join("std-resources/a.txt")).unwrap(), b"data");
        assert!(!dir.path().join("../escape.txt").exists());
        assert!(payload_from_bytes(b"no footer").is_err());
    }
}
