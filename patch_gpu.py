import pathlib, sys

root = pathlib.Path(sys.argv[1])

def sub(path, old, new, count=1):
    p = root / path
    text = p.read_text(encoding="utf-8")
    assert text.count(old) >= 1, f"missing in {path}: {old[:60]!r}"
    p.write_text(text.replace(old, new, count), encoding="utf-8")

# 1. module registration
sub("src/synthesis/mod.rs", "pub mod inference;", "pub mod gpu;\npub mod inference;")

# 2. shared weights accessor
sub(
    "src/synthesis/inference/matrix.rs",
    "    pub fn quantization(&self) -> Option<Quantization> {\n        self.quantization\n    }",
    "    pub fn quantization(&self) -> Option<Quantization> {\n        self.quantization\n    }\n\n    pub(crate) fn values_shared(&self) -> Arc<[f32]> {\n        Arc::clone(&self.values)\n    }",
)

# 3. GPU hook in affine batch execution (validation already done above)
sub(
    "src/synthesis/inference/affine.rs",
    "        check_length(\"affine output\", outputs, output.len())?;\n        self.execute_frames(input, output, frames)",
    "        check_length(\"affine output\", outputs, output.len())?;\n        if crate::synthesis::gpu::try_affine(self.matrix(), self.bias(), input, output, frames)? {\n            return Ok(());\n        }\n        self.execute_frames(input, output, frames)",
)

# 4. re-export selection helpers for the engine backend
sub(
    "src/ui/settings/mod.rs",
    "pub use device::{AdapterChoice, ComputeDevice, RenderSpeed, adapter_selector};",
    "pub use device::{AdapterChoice, ComputeDevice, RenderSpeed, adapter_selector};\npub(crate) use device::{DeviceSelection, preferred_fallback, resolve_device_selection};",
)

# 5. compute device preference drives the engine
sub(
    "src/ui/settings/preferences.rs",
    "    pub fn apply(&self, ctx: &Context) {\n        crate::i18n::set_language(self.language);",
    "    pub fn apply(&self, ctx: &Context) {\n        crate::synthesis::gpu::configure(self.compute_device.clone());\n        crate::i18n::set_language(self.language);",
)

# 6. settings: tooltip + real engine status
sub(
    "src/ui/settings/device.rs",
    "\"Choose the GPU or CPU renderer used for the interface and live previews. Voice synthesis always runs on the CPU.\"",
    "\"Choose the GPU or CPU used for the interface and live previews. Voice synthesis uses the same device for its dense (affine) layers and falls back to the CPU when no GPU adapter is available.\"",
)
sub(
    "src/ui/settings/device.rs",
    "    super::widgets::commentary(ui, &crate::lformat!(\"In use now: {}\", current));",
    "    super::widgets::commentary(ui, &crate::lformat!(\"In use now: {}\", current));\n    super::widgets::commentary(\n        ui,\n        &crate::lformat!(\"Synthesis engine: {}\", crate::synthesis::gpu::engine_status()),\n    );",
)

# 7. about: engine backend row
sub(
    "src/ui/about.rs",
    "                (\"Renderer\", renderer.as_str()),",
    "                (\"Renderer\", renderer.as_str()),\n                (\"Engine\", engine.as_str()),",
)
sub(
    "src/ui/about.rs",
    "    let renderer = app.graphics.renderer_line();",
    "    let renderer = app.graphics.renderer_line();\n    let engine = crate::synthesis::gpu::engine_status();",
)
print("patched ok")
