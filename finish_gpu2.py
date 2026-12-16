import base64, lzma, pathlib, re, sys

root = pathlib.Path(sys.argv[1])
raw = "".join((root / f"g2.part{i:02d}").read_text() for i in range(5))
found = re.findall(r"FILES\['([^']+)'\] = '([^']+)'", raw)
assert len(found) == 5, found
for path, data in found:
    target = root / path
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_bytes(lzma.decompress(base64.b85decode(data)))

def sub(path, old, new):
    p = root / path
    text = p.read_text(encoding="utf-8")
    assert old in text, f"missing in {path}: {old[:60]!r}"
    p.write_text(text.replace(old, new, 1), encoding="utf-8")

sub(
    "src/synthesis/inference/convolution/packing.rs",
    "        let mut values = if integer_taps.is_some() {Vec::new()} else {vec![0.0; length]};",
    "        let mut values = vec![0.0; length];",
)
sub(
    "src/synthesis/inference/convolution/packing.rs",
    "    pub(super) fn blocks(&self) -> std::slice::ChunksExact<'_, f32> {\n        self.values.chunks_exact(self.block_length)\n    }",
    "    pub(super) fn blocks(&self) -> std::slice::ChunksExact<'_, f32> {\n        self.values.chunks_exact(self.block_length)\n    }\n\n    pub(super) fn packed_values(&self) -> Arc<[f32]> {\n        Arc::clone(&self.values)\n    }\n\n    pub(super) fn block_length(&self) -> usize {\n        self.block_length\n    }",
)
sub(
    "src/synthesis/inference/convolution.rs",
    "        let mut output = vec![0.0; length];\n        self.weights\n            .execute_pending(self.config, pending, &mut output, self.bias.as_deref())?;\n        Ok(output)",
    """        let mut output = vec![0.0; length];
        if frames != 0 {
            let in_frames = pending.len() / self.input_channels();
            if crate::synthesis::gpu::try_convolution(
                self.weights.packed_values(),
                self.weights.block_length(),
                self.input_channels(),
                output_channels,
                self.config.kernel,
                self.config.stride,
                self.config.dilation,
                self.bias.as_deref(),
                pending,
                in_frames,
                frames,
                &mut output,
            )? {
                return Ok(output);
            }
        }
        let started = crate::synthesis::gpu::log_enabled().then(std::time::Instant::now);
        self.weights
            .execute_pending(self.config, pending, &mut output, self.bias.as_deref())?;
        if let Some(started) = started {
            crate::synthesis::gpu::record_cpu("conv", started.elapsed());
        }
        Ok(output)""",
)
sub(
    "src/synthesis/inference/recurrent.rs",
    "        self.check_state(state)?;\n        let zero = crate::synthesis::execution::zero_gru_weights();\n        for (input, output) in input",
    """        self.check_state(state)?;
        let zero = crate::synthesis::execution::zero_gru_weights();
        if !self.legacy_numeric
            && crate::synthesis::gpu::try_gru(
                &self.layers,
                input,
                output,
                frames,
                &mut state.hidden,
                zero,
            )?
        {
            return Ok(());
        }
        let started = crate::synthesis::gpu::log_enabled().then(std::time::Instant::now);
        for (input, output) in input""",
)
sub(
    "src/synthesis/inference/recurrent.rs",
    """            self.step_validated(input, state, zero)?;
            output.copy_from_slice(&state.hidden);
        }
        Ok(())
    }""",
    """            self.step_validated(input, state, zero)?;
            output.copy_from_slice(&state.hidden);
        }
        if let Some(started) = started {
            crate::synthesis::gpu::record_cpu("gru", started.elapsed());
        }
        Ok(())
    }""",
)
sub(
    "src/synthesis/inference/affine.rs",
    """        if crate::synthesis::gpu::try_affine(self.matrix(), self.bias(), input, output, frames)? {
            return Ok(());
        }
        self.execute_frames(input, output, frames)""",
    """        if crate::synthesis::gpu::try_affine(self.matrix(), self.bias(), input, output, frames)? {
            return Ok(());
        }
        let started = crate::synthesis::gpu::log_enabled().then(std::time::Instant::now);
        let result = self.execute_frames(input, output, frames);
        if let Some(started) = started {
            crate::synthesis::gpu::record_cpu("affine", started.elapsed());
        }
        result""",
)
sub(
    "src/synthesis/engine/render.rs",
    """    host_pitch: Option<&mut super::pitch::HostPitchSampler<'_>>,
) -> Result<RenderResult> {
    let acoustic =""",
    """    host_pitch: Option<&mut super::pitch::HostPitchSampler<'_>>,
) -> Result<RenderResult> {
    crate::synthesis::gpu::begin_render();
    let acoustic =""",
)
sub(
    "src/synthesis/engine/render.rs",
    """    timings.visuals_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok(RenderResult {""",
    """    timings.visuals_ms = started.elapsed().as_secs_f64() * 1000.0;
    crate::synthesis::gpu::finish_render(
        timings.duration_ms,
        timings.pitch_ms,
        timings.timbre_ms,
        timings.vocoder_ms,
        timings.visuals_ms,
    );
    Ok(RenderResult {""",
)
sub(
    ".github/workflows/build.yml",
    "            build-essential pkg-config libasound2-dev libwayland-dev libxkbcommon-dev",
    "            build-essential pkg-config libasound2-dev libwayland-dev libxkbcommon-dev \\\n            libvulkan1 mesa-vulkan-drivers",
)
print("patched ok")
