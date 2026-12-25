use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GraphicsBackend {
    #[default]
    Auto,
    DirectX12,
    Vulkan,
}

impl GraphicsBackend {
    pub const ALL: [Self; 3] = [Self::Auto, Self::DirectX12, Self::Vulkan];

    pub fn platform_default() -> Self {
        if cfg!(windows) {
            Self::DirectX12
        } else {
            Self::Auto
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => crate::i18n::t("Automatic"),
            Self::DirectX12 => "DirectX 12",
            Self::Vulkan => "Vulkan",
        }
    }

    pub fn supported(self) -> bool {
        match self {
            Self::Auto => true,
            Self::DirectX12 => cfg!(windows),
            Self::Vulkan => cfg!(any(windows, target_os = "linux", target_os = "android")),
        }
    }

    pub fn backends(self) -> wgpu::Backends {
        match self {
            Self::DirectX12 if cfg!(windows) => wgpu::Backends::DX12,
            Self::Vulkan if cfg!(any(windows, target_os = "linux", target_os = "android")) => wgpu::Backends::VULKAN,
            _ if cfg!(windows) => wgpu::Backends::DX12 | wgpu::Backends::VULKAN,
            _ if cfg!(target_os = "android") => wgpu::Backends::GL,
            _ if cfg!(target_os = "linux") => wgpu::Backends::VULKAN | wgpu::Backends::GL,
            _ => wgpu::Backends::METAL,
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "dx12" | "directx-12" => Some(Self::DirectX12),
            "vulkan" => Some(Self::Vulkan),
            _ => None,
        }
    }
}

pub struct GraphicsInfo {
    pub preference_at_start: GraphicsBackend,
    pub device_at_start: crate::ui::settings::ComputeDevice,
    pub device_notice: Option<String>,
    pub current_device: Option<crate::ui::settings::AdapterChoice>,
}

impl GraphicsInfo {
    pub fn new(
        preference: GraphicsBackend,
        device_at_start: crate::ui::settings::ComputeDevice,
        current_adapter: Option<wgpu::AdapterInfo>,
    ) -> Self {
        let current_device = current_adapter
            .as_ref()
            .map(crate::ui::settings::AdapterChoice::from_info);
        let device_notice = super::device::startup_notice(&device_at_start, current_device.as_ref());
        Self {
            preference_at_start: preference,
            device_at_start,
            device_notice,
            current_device,
        }
    }

    /// Short line for About: adapter name, backend and device type in use now.
    pub fn renderer_line(&self) -> String {
        self.current_device
            .as_ref()
            .map(crate::ui::settings::AdapterChoice::label)
            .unwrap_or_else(|| crate::i18n::t("Unavailable").to_string())
    }
}

pub(super) fn show(app: &mut crate::app::App, ui: &mut eframe::egui::Ui) {
    super::widgets::section(ui, crate::i18n::t("UI Graphics Backend"));
    super::widgets::row(ui, crate::i18n::t("UI Graphics Backend"), |ui| {
        crate::ui::theme::dropdown("graphics-backend")
            .width(ui.available_width())
            .selected_text(app.preferences.graphics_backend.label())
            .show_ui(ui, |ui| {
                for backend in GraphicsBackend::ALL
                    .into_iter()
                    .filter(|backend| backend.supported())
                {
                    ui.selectable_value(
                        &mut app.preferences.graphics_backend,
                        backend,
                        backend.label(),
                    );
                }
            });
    });
    if super::search::last_visible(ui) && app.preferences.graphics_backend != app.graphics.preference_at_start {
        super::widgets::commentary(
            ui,
            crate::i18n::t("Restart VokalEdit to apply the graphics backend change."),
        );
    }
    super::device::show(app, ui);
}
