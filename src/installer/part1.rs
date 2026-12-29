use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use std::{
    ffi::OsString,
    fs,
    io::{Cursor, Read, Write},
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
    },
    time::{Duration, Instant},
};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const FOOTER_MAGIC: &[u8; 8] = b"VKSETUP1";
const CANCEL_MARKER: &str = "__vokaledit_cancelled__";
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\VokalEdit";

// Design tokens from the approved installer design.
const BG: Color32 = Color32::from_rgb(0x0e, 0x13, 0x20);
const SURFACE: Color32 = Color32::from_rgb(0x17, 0x1e, 0x30);
const SURFACE2: Color32 = Color32::from_rgb(0x1e, 0x27, 0x40);
const TEXT: Color32 = Color32::from_rgb(0xf2, 0xf5, 0xff);
const MUTED: Color32 = Color32::from_rgb(0x98, 0xa4, 0xc2);
const BORDER: Color32 = Color32::from_rgb(0x2a, 0x34, 0x50);
const PRIMARY: Color32 = Color32::from_rgb(0xff, 0x7a, 0xb6);
const ACCENT: Color32 = Color32::from_rgb(0xff, 0x9f, 0x5a);
const ON_PRIMARY: Color32 = Color32::from_rgb(0x1a, 0x20, 0x33);
const TRACK: Color32 = Color32::from_rgb(0x23, 0x2c, 0x45);

const LOGO_PNG: &[u8] = include_bytes!("../../assets/branding/vokaledit-icon.png");
const BANNER_PNG: &[u8] = include_bytes!("../../assets/branding/vokaledit-banner.png");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Tr,
    En,
}

impl Lang {
    pub fn from_locale(locale: &str) -> Self {
        let lower = locale.trim().to_ascii_lowercase();
        if lower.starts_with("tr") || lower.starts_with("az") {
            Self::Tr
        } else {
            Self::En
        }
    }

    pub fn detect() -> Self {
        for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(value) = std::env::var(key)
                && !value.trim().is_empty()
            {
                return Self::from_locale(&value);
            }
        }
        #[cfg(windows)]
        {
            if let Ok(output) = hidden_output(
                "powershell",
                &[
                    "-NoProfile".into(),
                    "-NonInteractive".into(),
                    "-Command".into(),
                    "(Get-UICulture).TwoLetterISOLanguageName".into(),
                ],
            ) {
                return Self::from_locale(output.trim());
            }
        }
        Self::En
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformKind {
    Windows,
    Linux,
}

impl PlatformKind {
    fn default_dir(self) -> Result<PathBuf, String> {
        match self {
            Self::Windows => std::env::var_os("LOCALAPPDATA")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .map(|root| root.join("VokalEdit"))
                .ok_or_else(|| "LOCALAPPDATA is not set.".into()),
            Self::Linux => home_dir()
                .map(|home| home.join(".local").join("share").join("VokalEdit"))
                .ok_or_else(|| "HOME is not set.".into()),
        }
    }

    fn app_binary(self) -> &'static str {
        if self == Self::Windows {
            "vokaledit.exe"
        } else {
            "vokaledit"
        }
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupArgs {
    pub silent: bool,
    pub dir: Option<PathBuf>,
    pub uninstall: bool,
    pub purge: bool,
    pub lang: Option<Lang>,
}

pub fn parse_args<I: IntoIterator<Item = OsString>>(args: I) -> SetupArgs {
    let mut args = args.into_iter().peekable();
    let mut parsed = SetupArgs::default();
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        let lower = text.to_ascii_lowercase();
        if lower == "/s" || text == "--silent" || text == "-s" {
            parsed.silent = true;
        } else if lower == "--uninstall" || lower == "/uninstall" {
            parsed.uninstall = true;
        } else if lower == "--purge" || lower == "/purge" {
            parsed.purge = true;
        } else if let Some(path) = text
            .strip_prefix("/D=")
            .or_else(|| text.strip_prefix("/d="))
            .or_else(|| text.strip_prefix("--dir="))
            .or_else(|| text.strip_prefix("--directory="))
        {
            if !path.is_empty() {
                parsed.dir = Some(PathBuf::from(expand_home(path)));
            }
        } else if text == "--dir" || text == "--directory" {
            if let Some(path) = args.next() {
                let path = path.to_string_lossy();
                if !path.is_empty() {
                    parsed.dir = Some(PathBuf::from(expand_home(&path)));
                }
            }
        } else if let Some(value) = text.strip_prefix("--lang=") {
            parsed.lang = Some(if value.eq_ignore_ascii_case("tr")
                || value.eq_ignore_ascii_case("tr-tr")
            {
                Lang::Tr
            } else {
                Lang::En
            });
        }
    }
    parsed
}

fn expand_home(path: &str) -> String {
    if path == "~" {
        return home_dir().map(|p| p.display().to_string()).unwrap_or_else(|| path.into());
    }
    if let Some(rest) = path.strip_prefix("~/")
        && let Some(home) = home_dir()
    {
        return home.join(rest).display().to_string();
    }
    path.into()
}

/// Pure decision for the uninstall screen and silent flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UninstallPlan {
    pub remove_app: bool,
    pub purge_user_data: bool,
}

pub fn uninstall_plan(checkbox_purge: bool, arg_purge: bool, silent: bool) -> UninstallPlan {
    UninstallPlan {
        remove_app: true,
        // Silent uninstall honours /purge without a prompt. Interactive mode
        // uses the checkbox (the argument pre-checks it in the UI).
        purge_user_data: if silent { arg_purge } else { checkbox_purge || arg_purge },
    }
}

pub fn is_uninstall_invocation(args: &SetupArgs, exe: &Path) -> bool {
    args.uninstall
        || exe
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.to_ascii_lowercase().contains("uninstall"))
}

// ---------------------------------------------------------------------------
// Translation table: every visible installer string lives here in both
// languages. No screen contains a one-language hard-coded sentence.
// ---------------------------------------------------------------------------

static STRINGS: &[(&str, &str, &str)] = &[
    ("title.setup", "VokalEdit Kurulum", "VokalEdit Setup"),
    ("title.updates", "VokalEdit Güncellemeleri", "VokalEdit updates"),
    ("title.uninstall", "VokalEdit Kaldırma", "VokalEdit uninstall"),
    ("brand.subtitle", "Vokal sentez proje düzenleyici", "Vocal synth project editor"),
    ("version", "Sürüm", "Version"),
    ("welcome.heading", "VokalEdit'e Hoş Geldiniz", "Welcome to VokalEdit"),
    ("welcome.body", "Kurulum bir dakikadan kısa sürer. Uygulama yalnızca sizin kullanıcınız için kurulur; yönetici izni istemez.", "Setup takes less than a minute. VokalEdit installs for your user account only and never asks for administrator rights."),
    ("welcome.bundle", "Uygulama ve ses kaynakları birlikte gelir; internet gerekmez", "App and resources come bundled, no internet needed"),
    ("welcome.location", "Kurulum yeri", "Installs to"),
    ("welcome.safe", "Ayarlarınız, projeleriniz ve ses bankalarınız kurulumdan etkilenmez", "Your settings, projects and voicebanks are left untouched"),
    ("footer.welcome", "Yönetici izni gerekmez · internet gerekmez", "No admin rights · no internet needed"),
    ("cancel", "İptal", "Cancel"),
    ("next", "İleri", "Next"),
    ("back", "Geri", "Back"),
    ("folder.heading", "Kurulum klasörü", "Install folder"),
    ("folder.body", "VokalEdit bu klasöre kurulacak. Başka bir yer isterseniz değiştirebilirsiniz.", "VokalEdit will be installed in this folder. You can pick another one if you like."),
    ("folder.destination", "Hedef klasör", "Destination folder"),
    ("browse", "Gözat…", "Browse…"),
    ("folder.space", "Gereken alan", "Required space"),
    ("folder.free", "Boş alan", "Free space"),
    ("folder.desktop", "Masaüstü kısayolu oluştur", "Create a desktop shortcut"),
    ("folder.menu.windows", "Başlat menüsüne ekle (önerilen)", "Add to the Start menu (recommended)"),
    ("folder.menu.linux", "Uygulama menüsüne ekle (önerilen)", "Add to the application menu (recommended)"),
    ("folder.launch", "Kurulum bitince VokalEdit'i aç", "Launch VokalEdit after setup"),
    ("folder.silent.windows", "Sessiz kurulum: vokaledit-setup.exe /S /D=Klasör", "Silent setup: vokaledit-setup.exe /S /D=Folder"),
    ("folder.silent.linux", "Sessiz kurulum: vokaledit-setup-linux-x64 --silent --dir=Klasör", "Silent setup: vokaledit-setup-linux-x64 --silent --dir=Folder"),
    ("install", "Kur", "Install"),
    ("installing.heading", "Kuruluyor…", "Installing…"),
    ("installing.step.files", "Uygulama dosyaları kopyalanıyor", "Copying application files"),
    ("installing.step.resources", "Ses kaynakları kopyalanıyor", "Copying std-resources"),
    ("installing.step.shortcuts", "Kısayollar ve menü girdisi yazılıyor", "Writing shortcuts and menu entry"),
    ("installing.row.files", "Dosyalar çıkarıldı", "Files extracted"),
    ("installing.row.resources", "Ses kaynakları", "std-resources copied"),
    ("installing.row.shortcuts", "Kısayollar ve kayıt/menü girdisi", "Shortcuts and registry/menu entry"),
    ("installing.footer", "Bu pencereyi kapatmayın; kurulum sürüyor", "Do not close this window, setup is still running"),
    ("installing.confirm", "Kurulum iptal edilsin mi? Kopyalanan dosyalar geri alınır.", "Cancel setup? Partially copied files will be rolled back."),
    ("installing.confirm.keep", "Kuruluma dön", "Keep installing"),
    ("installing.confirm.cancel", "İptal et", "Cancel setup"),
    ("installing.cancelled", "Kurulum iptal edildi.", "Setup was cancelled."),
    ("installing.error", "Kurulum tamamlanamadı", "Setup could not finish"),
    ("finished.heading", "Kurulum tamamlandı", "Setup complete"),
    ("finished.body", "VokalEdit hazır. Ses bankalarını ve paylaşılan modelleri ilk açılışta indirebilir ya da kendi klasörünüzü gösterebilirsiniz.", "VokalEdit is ready. You can download voicebanks and shared models on first launch, or point it at your own folder."),
    ("finished.launch", "VokalEdit'i Şimdi Aç", "Launch VokalEdit now"),
    ("finished.folder", "Kurulum klasörü", "Install folder"),
    ("finish", "Bitir", "Finish"),
    ("update.downloading", "İndiriliyor", "Downloading"),
    ("update.ready", "Kurmaya hazır", "Ready to install"),
    ("update.later", "Daha sonra", "Later"),
    ("update.restart", "Yeniden başlat ve güncelle", "Restart and update"),
    ("update.summary", "Yeni sürüm indirildi. Kurmak için yeniden başlatın.", "The new version is downloaded. Restart to install it."),
    ("update.failed", "Güncelleme bilgisi alınamadı.", "Update information is not available."),
    ("uninstall.heading", "VokalEdit kaldırılsın mı?", "Uninstall VokalEdit?"),
    ("uninstall.body", "Uygulama dosyaları, kısayollar ve kayıt girdisi silinir. Ses bankaların, modellerin, projelerin ve ayarların korunur.", "App files, shortcuts and the registry entry are removed. Your voicebanks, models, projects and settings stay."),
    ("uninstall.info.windows", "%APPDATA%\\VokalEdit klasörlerinize dokunulmaz", "%APPDATA%\\VokalEdit folders are left untouched"),
    ("uninstall.info.linux", "~/.config/VokalEdit* klasörlerinize dokunulmaz", "~/.config/VokalEdit* folders are left untouched"),
    ("uninstall.purge", "Uygulama verilerini de kaldır (/purge)", "Also remove app data (/purge)"),
    ("uninstall.footer", "Kaldırmadan sonra açık projeler kapanır", "Open projects close after uninstall"),
    ("uninstall", "Kaldır", "Uninstall"),
    ("uninstall.done.heading", "VokalEdit kaldırıldı", "VokalEdit was uninstalled"),
    ("uninstall.done.body", "Uygulama dosyaları ve kısayollar silindi. Kullanıcı verileri korundu.", "App files and shortcuts were removed. Your user data was kept."),
    ("uninstall.done.purged", "Uygulama dosyaları, kısayollar ve uygulama verileri silindi.", "App files, shortcuts and app data were removed."),
    ("close", "Kapat", "Close"),
    ("uninstall.failed", "Kaldırma tamamlanamadı", "Uninstall could not finish"),
    ("minimize", "Küçült", "Minimize"),
    ("close.window", "Kapat", "Close"),
];

pub fn t(lang: Lang, key: &str) -> &'static str {
    STRINGS
        .iter()
        .find(|entry| entry.0 == key)
        .map(|entry| if lang == Lang::Tr { entry.1 } else { entry.2 })
        .unwrap_or_else(|| Box::leak(key.to_owned().into_boxed_str()))
}

pub fn all_keys() -> impl Iterator<Item = &'static str> {
    STRINGS.iter().map(|entry| entry.0)
}

// ---------------------------------------------------------------------------
// Pure formatting helpers (tested without a display).
// ---------------------------------------------------------------------------

fn trim_decimal(text: String, lang: Lang) -> String {
    let text = if lang == Lang::Tr {
        text.replace('.', ",")
    } else {
        text
    };
    if let Some((whole, fraction)) = text.split_once(',')
        && fraction.chars().all(|c| c == '0')
    {
        return whole.to_owned();
    }
    if let Some((whole, fraction)) = text.split_once('.')
        && fraction.chars().all(|c| c == '0')
    {
        return whole.to_owned();
    }
    text
}

pub fn format_size(bytes: u64, lang: Lang) -> String {
    const KB: f64 = 1_000.0;
    const MB: f64 = 1_000_000.0;
    const GB: f64 = 1_000_000_000.0;
    let value = bytes as f64;
    if value >= GB {
        let amount = value / GB;
        let text = if (amount - amount.round()).abs() < 0.05 {
            format!("{amount:.0}")
        } else {
            format!("{amount:.1}")
        };
        format!("{} GB", trim_decimal(text, lang))
    } else if value >= MB {
        let amount = value / MB;
        let text = if (amount - amount.round()).abs() < 0.05 {
            format!("{amount:.0}")
        } else {
            format!("{amount:.1}")
        };
        format!("{} MB", trim_decimal(text, lang))
    } else if value >= KB {
        let amount = value / KB;
        let text = if (amount - amount.round()).abs() < 0.5 {
            format!("{amount:.0}")
        } else {
            format!("{amount:.1}")
        };
        format!("{} KB", trim_decimal(text, lang))
    } else {
        format!("{bytes} B")
    }
}

pub fn format_space_line(required: u64, free: u64, lang: Lang) -> String {
    format!(
        "{} {} · {} {}",
        t(lang, "folder.space"),
        format_size(required, lang),
        t(lang, "folder.free"),
        format_size(free, lang)
    )
}

pub fn estimated_seconds(done: u64, total: u64, elapsed: Duration) -> Option<u64> {
    if done == 0 || total == 0 || elapsed.as_secs_f64() <= 0.0 || done >= total {
        return None;
    }
    let rate = done as f64 / elapsed.as_secs_f64();
    if !rate.is_finite() || rate <= 0.0 {
        return None;
    }
    Some(((total - done) as f64 / rate).ceil().max(1.0) as u64)
}

pub fn format_duration(seconds: u64, lang: Lang) -> String {
    if seconds >= 60 {
        let minutes = seconds / 60;
        let rest = seconds % 60;
        if lang == Lang::Tr {
            format!("{minutes} dk {rest} sn")
        } else {
            format!("{minutes} min {rest} s")
        }
    } else if lang == Lang::Tr {
        format!("{seconds} sn")
    } else {
        format!("{seconds} s")
    }
}

pub fn percent(done: u64, total: u64) -> u32 {
    if total == 0 {
        0
    } else {
        ((done.min(total) as f64 / total as f64) * 100.0).round() as u32
    }
}

/// Left percentage and right byte/time detail for the installing screen.
pub fn format_progress_detail(
    done: u64,
    total: u64,
    elapsed: Duration,
    lang: Lang,
) -> String {
    let bytes = format!("{} / {}", format_size(done, lang), format_size(total, lang));
    match estimated_seconds(done, total, elapsed) {
        Some(seconds) => {
            if lang == Lang::Tr {
                format!("{bytes} · kalan {}", format_duration(seconds, lang))
            } else {
                format!("{bytes} · {} left", format_duration(seconds, lang))
            }
        }
        None => bytes,
    }
}

pub fn format_update_detail(downloaded: u64, total: u64, lang: Lang) -> String {
    format!(
        "{} / {}",
        format_size(downloaded, lang),
        format_size(total, lang)
    )
}

pub fn version_label(lang: Lang) -> String {
    format!("{} {VERSION}", t(lang, "version"))
}

pub fn location_line(lang: Lang, path: &Path) -> String {
    format!("{}: {}", t(lang, "welcome.location"), path.display())
}

pub fn footer_folder_line(lang: Lang, path: &Path) -> String {
    format!("{}: {}", t(lang, "finished.folder"), path.display())
}

// ---------------------------------------------------------------------------
// Payload helpers and platform backends.
// ---------------------------------------------------------------------------
