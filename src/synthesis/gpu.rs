//! GPU compute backend for the synthesis engine.
//!
//! The engine's affine (dense linear) layers run as a wgpu compute shader on the
//! adapter selected in Settings (or on `Automatic`, the best available adapter).
//! Every other layer (convolutions, recurrent cells, pooling, activations, noise)
//! still runs on the CPU, and the CPU path stays as the fallback whenever a GPU
//! dispatch is not possible.

use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, Mutex, OnceLock, mpsc},
};

use crate::ui::settings::{
    AdapterChoice, ComputeDevice, DeviceSelection, preferred_fallback, resolve_device_selection,
};

use super::inference::matrix::{DenseMatrix, MatrixError};

/// Small layers are not worth a GPU round trip; they stay on the CPU.
const MIN_GPU_MACS: u64 = 128 * 1024;
/// Upper bound for cached weight uploads before the cache is dropped.
const MAX_WEIGHT_CACHE_BYTES: usize = 512 * 1024 * 1024;
const WORKGROUP: u32 = 8;

fn engine_backends() -> wgpu::Backends {
    if cfg!(windows) {
        wgpu::Backends::DX12 | wgpu::Backends::VULKAN
    } else if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN | wgpu::Backends::GL
    }
}

/// True when the layer is big enough to offload to the GPU.
pub fn should_offload(frames: usize, rows: usize, cols: usize) -> bool {
    let macs = (frames as u64)
        .saturating_mul(rows as u64)
        .saturating_mul(cols as u64);
    frames > 0 && rows > 0 && cols > 0 && macs >= MIN_GPU_MACS
}

fn block_on<F: Future>(future: F) -> F::Output {
    use std::task::{Context, Poll, Wake, Waker};
    struct ThreadWaker(std::thread::Thread);
    impl Wake for ThreadWaker {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(ThreadWaker(std::thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = std::pin::pin!(future);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::park(),
        }
    }
}

fn f32_bytes(values: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(values.len() * 4);
    for value in values {
        bytes.extend_from_slice(&value.to_ne_bytes());
    }
    bytes
}

struct CachedWeights {
    #[allow(dead_code)]
    values: Arc<[f32]>,
    buffer: wgpu::Buffer,
}

struct EngineGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
    label: String,
    weights: HashMap<(usize, usize), CachedWeights>,
    weight_bytes: usize,
}

impl EngineGpu {
    fn create(selection: &ComputeDevice) -> Result<Self, String> {
        let backends = engine_backends();
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        descriptor.backends = backends;
        let instance = wgpu::Instance::new(descriptor);
        let adapters = block_on(instance.enumerate_adapters(backends));
        if adapters.is_empty() {
            return Err("no graphics adapter was found".into());
        }
        let choices: Vec<AdapterChoice> = adapters
            .iter()
            .map(|adapter| AdapterChoice::from_info(&adapter.get_info()))
            .collect();
        let index = match resolve_device_selection(selection, &choices) {
            DeviceSelection::Index(index) | DeviceSelection::Fallback { index, .. } => index,
            DeviceSelection::Automatic => preferred_fallback(&choices).unwrap_or(0),
        };
        let index = index.min(adapters.len() - 1);
        let adapter = &adapters[index];
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("VokalEdit engine"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|error| format!("cannot open the GPU device: {error}"))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("vokaledit engine gemm"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "gpu/gemm.wgsl"
            ))),
        });
        let entry = |binding: u32, ty: wgpu::BufferBindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vokaledit engine gemm layout"),
            entries: &[
                entry(0, wgpu::BufferBindingType::Uniform),
                entry(1, wgpu::BufferBindingType::Storage { read_only: true }),
                entry(2, wgpu::BufferBindingType::Storage { read_only: true }),
                entry(3, wgpu::BufferBindingType::Storage { read_only: true }),
                entry(4, wgpu::BufferBindingType::Storage { read_only: false }),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vokaledit engine gemm pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("vokaledit engine gemm pipeline"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let label = choices[index].label();
        Ok(Self {
            device,
            queue,
            pipeline,
            layout,
            label,
            weights: HashMap::new(),
            weight_bytes: 0,
        })
    }

    fn label(&self) -> &str {
        &self.label
    }

    fn max_buffer_bytes(&self) -> usize {
        usize::try_from(self.device.limits().max_storage_buffer_binding_size).unwrap_or(0)
    }

    fn fits(&self, frames: usize, rows: usize, cols: usize, has_bias: bool) -> bool {
        let max = self.max_buffer_bytes();
        let weights = rows.saturating_mul(cols).saturating_mul(4);
        let input = frames.saturating_mul(cols).saturating_mul(4);
        let output = frames.saturating_mul(rows).saturating_mul(4);
        let bias = if has_bias { rows.saturating_mul(4) } else { 4 };
        max > 0 && weights <= max && input <= max && output <= max && bias <= max
    }

    fn weight_buffer(&mut self, matrix: &DenseMatrix) -> Result<wgpu::Buffer, String> {
        let values = matrix.values_shared();
        let key = (Arc::as_ptr(&values) as *const f32 as usize, values.len());
        if let Some(cached) = self.weights.get(&key) {
            return Ok(cached.buffer.clone());
        }
        let bytes = values.len().saturating_mul(4);
        if self.weight_bytes.saturating_add(bytes) > MAX_WEIGHT_CACHE_BYTES {
            self.weights.clear();
            self.weight_bytes = 0;
        }
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("engine weights"),
            size: bytes.max(4) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&buffer, 0, &f32_bytes(&values));
        self.weight_bytes += bytes;
        self.weights.insert(
            key,
            CachedWeights {
                values,
                buffer: buffer.clone(),
            },
        );
        Ok(buffer)
    }

    fn affine(
        &mut self,
        matrix: &DenseMatrix,
        bias: Option<&[f32]>,
        input: &[f32],
        output: &mut [f32],
        frames: usize,
    ) -> Result<(), String> {
        let rows = matrix.rows() as u32;
        let cols = matrix.columns() as u32;
        let frames_u32 = frames as u32;
        let outputs = frames * matrix.rows();
        let weights = self.weight_buffer(matrix)?;

        let storage = wgpu::BufferUsages::STORAGE;
        let upload = wgpu::BufferUsages::COPY_DST;
        let input_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("engine input"),
            size: (input.len() * 4).max(4) as u64,
            usage: storage | upload,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&input_buffer, 0, &f32_bytes(input));
        let bias_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("engine bias"),
            size: bias.map_or(4, |values| values.len() * 4).max(4) as u64,
            usage: storage | upload,
            mapped_at_creation: false,
        });
        if let Some(values) = bias {
            self.queue.write_buffer(&bias_buffer, 0, &f32_bytes(values));
        } else {
            self.queue.write_buffer(&bias_buffer, 0, &[0u8; 4]);
        }
        let mut params = [0u8; 16];
        params[0..4].copy_from_slice(&frames_u32.to_ne_bytes());
        params[4..8].copy_from_slice(&rows.to_ne_bytes());
        params[8..12].copy_from_slice(&cols.to_ne_bytes());
        params[12..16].copy_from_slice(&u32::from(bias.is_some()).to_ne_bytes());
        let params_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("engine params"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | upload,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&params_buffer, 0, &params);
        let out_bytes = outputs * 4;
        let output_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("engine output"),
            size: out_bytes.max(4) as u64,
            usage: storage | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("engine output readback"),
            size: out_bytes.max(4) as u64,
            usage: wgpu::BufferUsages::MAP_READ | upload,
            mapped_at_creation: false,
        });

        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("engine gemm bindings"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: weights.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: input_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: bias_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: output_buffer.as_entire_binding(),
                },
            ],
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("engine gemm encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("engine gemm pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(
                frames_u32.div_ceil(WORKGROUP),
                rows.div_ceil(WORKGROUP),
                1,
            );
        }
        encoder.copy_buffer_to_buffer(&output_buffer, 0, &staging, 0, out_bytes as u64);
        self.queue.submit(Some(encoder.finish()));

        let slice = staging.slice(..);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        receiver
            .recv()
            .map_err(|_| "GPU readback channel closed".to_string())?
            .map_err(|error| format!("GPU readback failed: {error}"))?;
        {
            let data = slice
                .get_mapped_range()
                .map_err(|error| format!("GPU buffer map failed: {error}"))?;
            for (index, chunk) in data.chunks_exact(4).take(outputs).enumerate() {
                output[index] = f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            }
        }
        staging.unmap();
        Ok(())
    }
}

struct EngineCache {
    selection: ComputeDevice,
    engine: Option<EngineGpu>,
    failure: Option<String>,
    gpu_calls: u64,
    last_skip: Option<String>,
}

impl Default for EngineCache {
    fn default() -> Self {
        Self {
            selection: ComputeDevice::Automatic,
            engine: None,
            failure: None,
            gpu_calls: 0,
            last_skip: None,
        }
    }
}

fn cache() -> &'static Mutex<EngineCache> {
    static CACHE: OnceLock<Mutex<EngineCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(EngineCache::default()))
}

fn lock_cache() -> std::sync::MutexGuard<'static, EngineCache> {
    cache().lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Sets the compute device used by the synthesis engine. Changing the choice drops the
/// current GPU device so the next render opens the newly selected adapter.
pub fn configure(choice: ComputeDevice) {
    let mut guard = lock_cache();
    if guard.selection != choice {
        guard.selection = choice;
        guard.engine = None;
        guard.failure = None;
        guard.gpu_calls = 0;
        guard.last_skip = None;
    }
}

/// Runs an affine layer on the GPU when possible. Returns `Ok(true)` when the result in
/// `output` was written by the GPU, `Ok(false)` when the caller should use the CPU path.
pub fn try_affine(
    matrix: &DenseMatrix,
    bias: Option<&[f32]>,
    input: &[f32],
    output: &mut [f32],
    frames: usize,
) -> Result<bool, MatrixError> {
    let rows = matrix.rows();
    let cols = matrix.columns();
    if !should_offload(frames, rows, cols) {
        return Ok(false);
    }
    if frames * cols != input.len() || frames * rows != output.len() {
        return Ok(false);
    }
    let mut guard = lock_cache();
    if matches!(guard.selection, ComputeDevice::CpuOnly) {
        return Ok(false);
    }
    if guard.engine.is_none() && guard.failure.is_none() {
        match EngineGpu::create(&guard.selection) {
            Ok(engine) => guard.engine = Some(engine),
            Err(reason) => guard.failure = Some(reason),
        }
    }
    let Some(engine) = guard.engine.as_mut() else {
        return Ok(false);
    };
    if !engine.fits(frames, rows, cols, bias.is_some()) {
        guard.last_skip = Some("layer is larger than the GPU buffer limit".into());
        return Ok(false);
    }
    match engine.affine(matrix, bias, input, output, frames) {
        Ok(()) => {
            guard.gpu_calls += 1;
            guard.last_skip = None;
            Ok(true)
        }
        Err(reason) => {
            guard.last_skip = Some(reason);
            Ok(false)
        }
    }
}

/// True when at least one affine layer has been computed on the GPU in this session.
pub fn gpu_active() -> bool {
    let guard = lock_cache();
    guard.engine.is_some() && guard.gpu_calls > 0
}

/// Human-readable engine backend state, read from the code path that actually runs.
pub fn engine_status() -> String {
    let guard = lock_cache();
    if let Some(engine) = &guard.engine {
        if guard.gpu_calls > 0 {
            format!("GPU compute · {}", engine.label())
        } else if let Some(skip) = &guard.last_skip {
            format!("CPU · GPU skipped ({skip})")
        } else {
            format!("GPU ready · {} (no GPU dispatch yet)", engine.label())
        }
    } else if let Some(reason) = &guard.failure {
        if matches!(guard.selection, ComputeDevice::CpuOnly) {
            "CPU · CPU only".into()
        } else {
            format!("CPU · GPU unavailable ({reason})")
        }
    } else if matches!(guard.selection, ComputeDevice::CpuOnly) {
        "CPU · CPU only".into()
    } else {
        "CPU · GPU starts on the first large layer".into()
    }
}

/// Number of affine layers computed on the GPU in this session.
pub fn gpu_dispatch_count() -> u64 {
    lock_cache().gpu_calls
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthesis::inference::affine::Affine;

    #[test]
    fn offload_threshold_skips_tiny_layers() {
        assert!(!should_offload(1, 192, 192));
        assert!(!should_offload(0, 1024, 1024));
        assert!(should_offload(32, 64, 128));
        assert!(should_offload(16, 768, 768));
    }

    #[test]
    fn gpu_affine_matches_cpu_reference() {
        let frames = 32usize;
        let rows = 64usize;
        let cols = 128usize;
        let weights: Vec<f32> = (0..rows * cols)
            .map(|index| {
                let x = ((index * 37 % 211) as f32 / 211.0) - 0.5;
                x * 0.25
            })
            .collect();
        let bias: Vec<f32> = (0..rows)
            .map(|index| ((index * 13 % 29) as f32 / 29.0) - 0.5)
            .collect();
        let input: Vec<f32> = (0..frames * cols)
            .map(|index| ((index * 53 % 199) as f32 / 199.0) - 0.5)
            .collect();
        let matrix = DenseMatrix::from_float(rows, cols, Arc::from(weights)).unwrap();
        let affine = Affine::new(matrix.clone(), Some(Arc::from(bias.clone()))).unwrap();
        let mut cpu = vec![0.0f32; frames * rows];
        affine.execute_batch(&input, &mut cpu, frames).unwrap();
        let mut gpu = vec![0.0f32; frames * rows];
        match try_affine(&matrix, Some(&bias), &input, &mut gpu, frames).unwrap() {
            true => {
                let max_diff = cpu
                    .iter()
                    .zip(&gpu)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0f32, f32::max);
                assert!(max_diff < 1e-4, "GPU result differs from CPU reference by {max_diff}");
                assert!(gpu_dispatch_count() > 0 || gpu_active());
            }
            false => {
                // No usable GPU adapter in this environment: the CPU fallback is expected.
                eprintln!("gpu_affine_matches_cpu_reference: no GPU adapter, skipped");
            }
        }
    }
}
