use serde::{Deserialize, Serialize};

/// One graphics adapter as shown to the user in Settings.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AdapterChoice {
    pub name: String,
    pub backend: String,
    pub device_type: String,
}

impl AdapterChoice {
    pub fn from_info(info: &wgpu::AdapterInfo) -> Self {
        Self {
            name: info.name.clone(),
            backend: format!("{:?}", info.backend),
            device_type: format!("{:?}", info.device_type),
        }
    }

    pub fn is_cpu(&self) -> bool {
        self.device_type == "Cpu"
    }

    /// True for software rasterizers (llvmpipe, WARP, SwiftShader, lavapipe).
    pub fn is_software(&self) -> bool {
        if self.is_cpu() {
            return true;
        }
        let name = self.name.to_ascii_lowercase();
        [
            "llvmpipe",
            "softpipe",
            "lavapipe",
            "swiftshader",
            "software",
            "microsoft basic render",
            "gdi generic",
        ]
        .iter()
        .any(|marker| name.contains(marker))
    }

    /// True for real hardware adapters only.
    pub fn is_hardware(&self) -> bool {
        !self.is_software()
    }

    pub fn label(&self) -> String {
        format!(
            "{} · {} · {}",
            self.name,
            backend_label(&self.backend),
            device_type_label(&self.device_type)
        )
    }
}

pub fn backend_label(backend: &str) -> &str {
    match backend {
        "Dx12" => "DirectX 12",
        "Vulkan" => "Vulkan",
        "Gl" => "OpenGL",
        "Metal" => "Metal",
        other => other,
    }
}

pub fn device_type_label(device_type: &str) -> &'static str {
    match device_type {
        "DiscreteGpu" => crate::i18n::t("Discrete GPU"),
        "IntegratedGpu" => crate::i18n::t("Integrated GPU"),
        "VirtualGpu" => crate::i18n::t("Virtual GPU"),
        "Cpu" => crate::i18n::t("CPU"),
        _ => crate::i18n::t("Other"),
    }
}

/// Compute device picked by the user. Stored in preferences and applied on the next start.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ComputeDevice {
    #[default]
    Automatic,
    CpuOnly,
    Adapter(AdapterChoice),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceSelection {
    /// Let wgpu pick the default adapter.
    Automatic,
    /// Use this adapter index in the enumerated list.
    Index(usize),
    /// The requested adapter was not found; use index and tell the user.
    Fallback { index: usize, note: String },
}

fn adapter_rank(adapter: &AdapterChoice) -> u8 {
    match adapter.device_type.as_str() {
        "DiscreteGpu" => 4,
        "VirtualGpu" => 3,
        "IntegratedGpu" => 2,
        "Cpu" => 1,
        _ => 0,
    }
}

/// Best default adapter: the highest device type, keeping enumeration order on ties.
pub fn preferred_fallback(adapters: &[AdapterChoice]) -> Option<usize> {
    adapters
        .iter()
        .enumerate()
        .max_by_key(|(index, adapter)| (adapter_rank(adapter), std::cmp::Reverse(*index)))
        .map(|(index, _)| index)
}

/// Pure selection logic, independent of wgpu so it can be unit tested without a GPU.
pub fn resolve_device_selection(choice: &ComputeDevice, adapters: &[AdapterChoice]) -> DeviceSelection {
    if adapters.is_empty() {
        return DeviceSelection::Automatic;
    }
    match choice {
        ComputeDevice::Automatic => DeviceSelection::Automatic,
        ComputeDevice::CpuOnly => {
            if let Some(index) = adapters.iter().position(AdapterChoice::is_cpu) {
                DeviceSelection::Index(index)
            } else {
                let index = preferred_fallback(adapters).unwrap_or(0);
                DeviceSelection::Fallback {
                    index,
                    note: format!(
                        "The CPU renderer is not available in this session. Using {} instead.",
                        adapters[index].label()
                    ),
                }
            }
        }
        ComputeDevice::Adapter(saved) => {
            if let Some(index) = adapters.iter().position(|adapter| adapter == saved) {
                DeviceSelection::Index(index)
            } else {
                let index = preferred_fallback(adapters).unwrap_or(0);
                DeviceSelection::Fallback {
                    index,
                    note: format!(
                        "Saved renderer \"{}\" was not found. Using {} instead.",
                        saved.name,
                        adapters[index].label()
                    ),
                }
            }
        }
    }
}

/// Quiet inline note shown when the saved choice does not match what is running now.
pub fn startup_notice(requested: &ComputeDevice, actual: Option<&AdapterChoice>) -> Option<String> {
    let actual = actual?;
    match requested {
        ComputeDevice::Automatic => None,
        ComputeDevice::CpuOnly if actual.is_cpu() => None,
        ComputeDevice::CpuOnly => Some(format!(
            "The CPU renderer is not available in this session. Using {} instead.",
            actual.label()
        )),
        ComputeDevice::Adapter(saved) if saved == actual => None,
        ComputeDevice::Adapter(saved) => Some(format!(
            "Saved renderer \"{}\" was not found. Using {} instead.",
            saved.name,
            actual.label()
        )),
    }
}

/// Adapter selector for eframe/wgpu. Falls back to the best available adapter when the saved one is gone.
pub fn adapter_selector(
    choice: ComputeDevice,
) -> eframe::egui_wgpu::NativeAdapterSelectorMethod {
    std::sync::Arc::new(move |adapters: &[wgpu::Adapter], surface: Option<&wgpu::Surface<'_>>| {
        if adapters.is_empty() {
            return Err("No graphics adapters were found".to_string());
        }
        let choices: Vec<AdapterChoice> = adapters.iter().map(|a| AdapterChoice::from_info(&a.get_info())).collect();
        let index = match resolve_device_selection(&choice, &choices) {
            DeviceSelection::Index(index) | DeviceSelection::Fallback { index, .. } => index,
            DeviceSelection::Automatic => preferred_fallback(&choices).unwrap_or(0),
        };
        let chosen = &adapters[index.min(adapters.len() - 1)];
        if surface.is_none_or(|s| chosen.is_surface_supported(s)) {
            return Ok(chosen.clone());
        }
        if let Some(alt) = adapters
            .iter()
            .find(|adapter| surface.is_some_and(|s| adapter.is_surface_supported(s)))
        {
            return Ok(alt.clone());
        }
        Ok(chosen.clone())
    })
}

/// Merges the UI renderer adapters with the synthesis engine adapters without
/// duplicates. Entries stay distinct by backend/device type, so a GPU exposed on
/// both DirectX 12 and Vulkan appears as two clear, selectable choices.
pub fn merge_adapters(ui: Vec<AdapterChoice>, synthesis: Vec<AdapterChoice>) -> Vec<AdapterChoice> {
    let mut merged = Vec::new();
    for adapter in ui.into_iter().chain(synthesis) {
        if !merged.contains(&adapter) {
            merged.push(adapter);
        }
    }
    merged
}

/// Adapters that wgpu enumerated for the running window plus the synthesis
/// engine's hardware adapters (including Vulkan), for the Settings list.
pub fn available_adapters(gpu: Option<&eframe::egui_wgpu::RenderState>) -> Vec<AdapterChoice> {
    let ui: Vec<AdapterChoice> = gpu
        .map(|state| {
            state
                .available_adapters
                .iter()
                .map(|adapter| AdapterChoice::from_info(&adapter.get_info()))
                .collect()
        })
        .unwrap_or_default();
    merge_adapters(ui, crate::synthesis::gpu::adapter_choices())
}

/// The adapter that Automatic (or any resolved choice) uses from `adapters`.
pub fn resolved_adapter(choice: &ComputeDevice, adapters: &[AdapterChoice]) -> Option<AdapterChoice> {
    if adapters.is_empty() {
        return None;
    }
    match resolve_device_selection(choice, adapters) {
        DeviceSelection::Automatic => {
            preferred_fallback(adapters).and_then(|index| adapters.get(index).cloned())
        }
        DeviceSelection::Index(index) | DeviceSelection::Fallback { index, .. } => {
            adapters.get(index).cloned()
        }
    }
}

/// Clears a saved fixed adapter that is not in the current list. Returns the
/// removed choice so the caller can show a notice.
pub fn sanitize_selection(
    choice: &mut ComputeDevice,
    adapters: &[AdapterChoice],
) -> Option<AdapterChoice> {
    if adapters.is_empty() {
        return None;
    }
    let ComputeDevice::Adapter(saved) = choice else {
        return None;
    };
    if adapters.contains(saved) {
        return None;
    }
    let removed = saved.clone();
    *choice = ComputeDevice::Automatic;
    Some(removed)
}

/// Speed / quality preset. The synthesis engine has no quality knob, so this only
/// scales the UI-side live preview scope (max notes and quarters re-rendered while editing).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RenderSpeed {
    Fast,
    #[default]
    Balanced,
    HighQuality,
}

impl RenderSpeed {
    pub const ALL: [Self; 3] = [Self::Fast, Self::Balanced, Self::HighQuality];

    pub fn label(self) -> &'static str {
        match self {
            Self::Fast => crate::i18n::t("Fast"),
            Self::Balanced => crate::i18n::t("Balanced"),
            Self::HighQuality => crate::i18n::t("High quality"),
        }
    }

    /// Upper bounds for live preview notes and quarters.
    pub fn preview_limits(self) -> (usize, usize) {
        match self {
            Self::Fast => (4, 4),
            Self::Balanced => (8, 8),
            Self::HighQuality => (16, 16),
        }
    }
}

pub(super) fn show(app: &mut crate::app::App, ui: &mut eframe::egui::Ui) {
    let adapters = available_adapters(app.gpu.as_ref());
    let removed = sanitize_selection(&mut app.preferences.compute_device, &adapters);
    let automatic_text = resolved_adapter(&ComputeDevice::Automatic, &adapters)
        .map(|adapter| adapter.label())
        .unwrap_or_else(|| crate::i18n::t("Unavailable").to_string());
    super::widgets::section(ui, crate::i18n::t("Renderer / Device"));
    super::widgets::row_with_hint(
        ui,
        crate::i18n::t("Compute Device"),
        Some(crate::i18n::t(
            "Choose the GPU or CPU used for the interface and live previews. Voice synthesis uses the same device for its dense (affine) layers and falls back to the CPU when no GPU adapter is available.",
        )),
        |ui| {
            let selected_text = match &app.preferences.compute_device {
                ComputeDevice::Automatic => format!(
                    "{} · {}",
                    crate::i18n::t("Automatic"),
                    automatic_text
                ),
                ComputeDevice::CpuOnly => crate::i18n::t("CPU only").to_string(),
                ComputeDevice::Adapter(choice) => choice.label(),
            };
            let response = crate::ui::theme::dropdown("compute-device")
                .width(ui.available_width())
                .truncate()
                .selected_text(selected_text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut app.preferences.compute_device,
                        ComputeDevice::Automatic,
                        format!("{} · {}", crate::i18n::t("Automatic"), automatic_text),
                    );
                    ui.selectable_value(
                        &mut app.preferences.compute_device,
                        ComputeDevice::CpuOnly,
                        crate::i18n::t("CPU only"),
                    );
                    for adapter in &adapters {
                        let choice = ComputeDevice::Adapter(adapter.clone());
                        ui.selectable_value(&mut app.preferences.compute_device, choice, adapter.label());
                    }
                })
                .response;
            Some(response)
        },
    );
    let current = app
        .graphics
        .current_device
        .as_ref()
        .map(AdapterChoice::label)
        .unwrap_or_else(|| crate::i18n::t("Unavailable").to_string());
    super::widgets::commentary(ui, &crate::lformat!("In use now: {}", current));
    super::widgets::commentary(
        ui,
        &crate::lformat!("Synthesis engine: {}", crate::synthesis::gpu::engine_status()),
    );
    if app.preferences.compute_device != app.graphics.device_at_start {
        super::widgets::commentary(ui, crate::i18n::t("Restart VokalEdit to apply the renderer change."));
    }
    if let Some(note) = &app.graphics.device_notice {
        super::widgets::commentary(ui, note);
    }
    if let Some(removed) = removed {
        super::widgets::commentary(
            ui,
            &crate::lformat!(
                "Saved renderer \"{}\" was not found and was reset to Automatic.",
                removed.label()
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(name: &str, backend: &str, device_type: &str) -> AdapterChoice {
        AdapterChoice {
            name: name.to_string(),
            backend: backend.to_string(),
            device_type: device_type.to_string(),
        }
    }

    #[test]
    fn specific_adapter_is_found_by_name_backend_and_type() {
        let adapters = [
            adapter("GPU A", "Vulkan", "DiscreteGpu"),
            adapter("GPU B", "Dx12", "IntegratedGpu"),
        ];
        let choice = ComputeDevice::Adapter(adapter("GPU B", "Dx12", "IntegratedGpu"));
        assert_eq!(resolve_device_selection(&choice, &adapters), DeviceSelection::Index(1));
    }

    #[test]
    fn missing_adapter_falls_back_to_best_adapter_with_note() {
        let adapters = [
            adapter("CPU thing", "Vulkan", "Cpu"),
            adapter("Good GPU", "Vulkan", "DiscreteGpu"),
            adapter("Other GPU", "Vulkan", "DiscreteGpu"),
        ];
        let choice = ComputeDevice::Adapter(adapter("Gone GPU", "Vulkan", "DiscreteGpu"));
        match resolve_device_selection(&choice, &adapters) {
            DeviceSelection::Fallback { index, note } => {
                assert_eq!(index, 1);
                assert!(note.contains("Gone GPU"));
                assert!(note.contains("Good GPU"));
            }
            other => panic!("expected fallback, got {other:?}"),
        }
    }

    #[test]
    fn cpu_only_picks_cpu_adapter_or_falls_back() {
        let with_cpu = [adapter("GPU", "Vulkan", "DiscreteGpu"), adapter("WARP", "Dx12", "Cpu")];
        assert_eq!(resolve_device_selection(&ComputeDevice::CpuOnly, &with_cpu), DeviceSelection::Index(1));
        let without_cpu = [adapter("GPU", "Vulkan", "DiscreteGpu")];
        match resolve_device_selection(&ComputeDevice::CpuOnly, &without_cpu) {
            DeviceSelection::Fallback { index, note } => {
                assert_eq!(index, 0);
                assert!(note.contains("CPU renderer"));
            }
            other => panic!("expected fallback, got {other:?}"),
        }
    }

    #[test]
    fn automatic_stays_automatic_and_empty_list_is_safe() {
        let adapters = [adapter("GPU", "Vulkan", "DiscreteGpu")];
        assert_eq!(resolve_device_selection(&ComputeDevice::Automatic, &adapters), DeviceSelection::Automatic);
        assert_eq!(resolve_device_selection(&ComputeDevice::CpuOnly, &[]), DeviceSelection::Automatic);
    }

    #[test]
    fn startup_notice_matches_request_and_actual() {
        let gpu = adapter("GPU", "Vulkan", "DiscreteGpu");
        let cpu = adapter("llvmpipe", "Vulkan", "Cpu");
        assert_eq!(startup_notice(&ComputeDevice::Automatic, Some(&gpu)), None);
        assert_eq!(startup_notice(&ComputeDevice::Adapter(gpu.clone()), Some(&gpu)), None);
        assert_eq!(startup_notice(&ComputeDevice::CpuOnly, Some(&cpu)), None);
        assert!(startup_notice(&ComputeDevice::CpuOnly, Some(&gpu)).unwrap().contains("CPU renderer"));
        assert!(startup_notice(&ComputeDevice::Adapter(cpu), Some(&gpu)).unwrap().contains("not found"));
        assert_eq!(startup_notice(&ComputeDevice::CpuOnly, None), None);
    }

    #[test]
    fn software_adapters_are_not_hardware() {
        assert!(adapter("llvmpipe (LLVM 19.1.0, 256 bits)", "Vulkan", "Cpu").is_software());
        assert!(adapter("Microsoft Basic Render Driver", "Dx12", "Cpu").is_software());
        assert!(adapter("SwiftShader Device", "Vulkan", "Cpu").is_software());
        assert!(!adapter("NVIDIA GeForce RTX 3060", "Vulkan", "DiscreteGpu").is_software());
        assert!(adapter("NVIDIA GeForce RTX 3060", "Vulkan", "DiscreteGpu").is_hardware());
    }

    #[test]
    fn render_speed_limits_are_ordered() {
        let fast = RenderSpeed::Fast.preview_limits();
        let balanced = RenderSpeed::Balanced.preview_limits();
        let high = RenderSpeed::HighQuality.preview_limits();
        assert!(fast.0 < balanced.0 && balanced.0 < high.0);
        assert!(fast.1 < balanced.1 && balanced.1 < high.1);
    }
    #[test]
    fn vulkan_and_dx12_entries_for_the_same_gpu_stay_distinct() {
        let ui = vec![
            adapter("NVIDIA GeForce RTX 4070", "Dx12", "DiscreteGpu"),
            adapter("Microsoft Basic Render Driver", "Dx12", "Cpu"),
        ];
        let synthesis = vec![
            adapter("NVIDIA GeForce RTX 4070", "Vulkan", "DiscreteGpu"),
            adapter("AMD Radeon RX 7800 XT", "Vulkan", "DiscreteGpu"),
        ];
        let merged = merge_adapters(ui, synthesis);
        assert_eq!(merged.len(), 4);
        assert_eq!(merged[0].backend, "Dx12");
        assert_eq!(merged[2].backend, "Vulkan");
        assert_eq!(merged[2].name, "NVIDIA GeForce RTX 4070");

        let vulkan = ComputeDevice::Adapter(adapter("NVIDIA GeForce RTX 4070", "Vulkan", "DiscreteGpu"));
        assert_eq!(resolve_device_selection(&vulkan, &merged), DeviceSelection::Index(2));
        assert_eq!(resolved_adapter(&vulkan, &merged).unwrap().backend, "Vulkan");
    }

    #[test]
    fn automatic_shows_the_adapter_it_uses_from_mixed_list() {
        let adapters = [
            adapter("CPU renderer", "Vulkan", "Cpu"),
            adapter("Integrated GPU", "Dx12", "IntegratedGpu"),
            adapter("Discrete GPU", "Vulkan", "DiscreteGpu"),
        ];
        let automatic = resolved_adapter(&ComputeDevice::Automatic, &adapters).unwrap();
        assert_eq!(automatic.name, "Discrete GPU");
        assert_eq!(automatic.backend, "Vulkan");
        assert!(automatic.label().contains("Vulkan"));
    }

    #[test]
    fn stale_fixed_selection_is_cleared_but_present_one_is_kept() {
        let adapters = [
            adapter("CPU renderer", "Vulkan", "Cpu"),
            adapter("GPU", "Vulkan", "DiscreteGpu"),
            adapter("WARP", "Dx12", "Cpu"),
        ];
        let mut stale = ComputeDevice::Adapter(adapter("Removed GPU", "Vulkan", "DiscreteGpu"));
        let removed = sanitize_selection(&mut stale, &adapters).unwrap();
        assert_eq!(removed.name, "Removed GPU");
        assert_eq!(stale, ComputeDevice::Automatic);

        let mut valid = ComputeDevice::Adapter(adapter("GPU", "Vulkan", "DiscreteGpu"));
        assert_eq!(sanitize_selection(&mut valid, &adapters), None);
        assert_eq!(valid, ComputeDevice::Adapter(adapter("GPU", "Vulkan", "DiscreteGpu")));

        let mut cpu = ComputeDevice::CpuOnly;
        assert_eq!(sanitize_selection(&mut cpu, &adapters), None);
        assert_eq!(cpu, ComputeDevice::CpuOnly);
    }

}
