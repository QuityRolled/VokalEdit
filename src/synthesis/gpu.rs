//! GPU compute backend for the synthesis engine.
//!
//! Runs the engine's heavy operators as wgpu compute shaders on the adapter
//! selected in Settings (or on `Automatic`, the best available adapter):
//! dense affine layers (tiled GEMM), 1D and transposed convolutions over frames
//! (including the packed tap layout and fused bias), and whole GRU sequences
//! (all gate math and the hidden state stay in one GPU dispatch).
//!
//! Every other operator still runs on the CPU, and the CPU path stays as the
//! fallback whenever a GPU dispatch is not possible. Set `VOKALEDIT_SYNTH_LOG=1`
//! to print a per-render GPU/CPU summary and stage timings to stderr.

use std::{
    collections::HashMap,
    future::Future,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicI8, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

use crate::ui::settings::{
    AdapterChoice, ComputeDevice, DeviceSelection, preferred_fallback, resolve_device_selection,
};

use super::inference::{affine::Affine, matrix::{DenseMatrix, MatrixError}};

/// Small layers are not worth a GPU round trip; they stay on the CPU.
const MIN_AFFINE_MACS: u64 = 128 * 1024;
const MIN_CONV_MACS: u64 = 32 * 1024;
const MIN_GRU_MACS: u64 = 32 * 1024;
/// Upper bound for cached weight uploads before the cache is dropped.
const MAX_WEIGHT_CACHE_BYTES: usize = 512 * 1024 * 1024;
/// Upper bound for pooled temporary buffers.
const MAX_POOL_BYTES: usize = 256 * 1024 * 1024;
const GEMM_WORKGROUP: u32 = 16;
const GEMM_TILE_FAST: u32 = 32;
const CONV_WORKGROUP: u32 = 8;
const CONV_TILE_FAST: u32 = 8;

/// Tuned GPU kernel profile. `true` uses the tiled 32x32 GEMM and the
/// 8-output-per-thread packed convolution; `false` keeps the basic kernels.
static GPU_TILED: AtomicBool = AtomicBool::new(true);
/// Temporary profile override while the Neural Engine Tuner benchmarks.
static GPU_PROFILE_OVERRIDE: AtomicI8 = AtomicI8::new(-1);

pub fn set_tile_profile(tiled: bool) {
    GPU_TILED.store(tiled, Ordering::Release);
}

pub fn set_profile_override(profile: Option<bool>) {
    GPU_PROFILE_OVERRIDE.store(match profile { Some(true) => 1, Some(false) => 0, None => -1 }, Ordering::Release);
}

fn fast_tiles() -> bool {
    match GPU_PROFILE_OVERRIDE.load(Ordering::Acquire) {
        1 => true,
        0 => false,
        _ => GPU_TILED.load(Ordering::Acquire),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DispatchPlan {
    grid: (u32, u32, u32),
    /// Logical tiles along the first shader axis, used to decode the flattened grid.
    tiles_x: u32,
}

fn ceil_sqrt(value: u64) -> u64 {
    if value <= 1 {
        return value;
    }
    let mut root = (value as f64).sqrt() as u64;
    while root.checked_mul(root).is_some_and(|square| square < value) {
        root += 1;
    }
    while root > 1 && (root - 1).checked_mul(root - 1).is_some_and(|square| square >= value) {
        root -= 1;
    }
    root
}

/// Fits `total` logical workgroups into a 1D, 2D or 3D grid whose dimensions
/// never exceed the adapter's `max_compute_workgroups_per_dimension`.
fn bounded_grid(total: u64, limit: u32) -> Option<(u32, u32, u32)> {
    if total == 0 {
        return None;
    }
    let limit = u64::from(limit.max(1));
    let square = limit.checked_mul(limit)?;
    let cube = square.checked_mul(limit)?;
    if total > cube {
        return None;
    }
    if total <= limit {
        return Some((total as u32, 1, 1));
    }
    if total <= square {
        let x = ceil_sqrt(total).min(limit);
        let y = total.div_ceil(x);
        if y <= limit {
            return Some((x as u32, y as u32, 1));
        }
    }
    let z = total.div_ceil(square);
    (z <= limit).then_some((limit as u32, limit as u32, z as u32))
}

fn gemm_dispatch_plan(frames: usize, rows: usize, fast: bool, limit: u32) -> Option<DispatchPlan> {
    let tile = u64::from(if fast { GEMM_TILE_FAST } else { GEMM_WORKGROUP });
    let tiles_x = (frames as u64).div_ceil(tile);
    let tiles_y = (rows as u64).div_ceil(tile);
    let total = tiles_x.checked_mul(tiles_y)?;
    Some(DispatchPlan {
        grid: bounded_grid(total, limit)?,
        tiles_x: u32::try_from(tiles_x).ok()?,
    })
}

fn conv_dispatch_plan(out_frames: usize, out_channels: usize, fast: bool, limit: u32) -> Option<DispatchPlan> {
    let frames = out_frames as u64;
    let channels = out_channels as u64;
    let (tiles_x, tiles_y) = if fast {
        let blocks = channels.div_ceil(8);
        (blocks.div_ceil(u64::from(CONV_TILE_FAST)), frames.div_ceil(u64::from(CONV_TILE_FAST)))
    } else {
        (frames.div_ceil(u64::from(CONV_WORKGROUP)), channels.div_ceil(u64::from(CONV_WORKGROUP)))
    };
    let total = tiles_x.checked_mul(tiles_y)?;
    Some(DispatchPlan {
        grid: bounded_grid(total, limit)?,
        tiles_x: u32::try_from(tiles_x).ok()?,
    })
}
const MAX_GRU_HIDDEN: usize = 256;
/// Small elementwise / gather / norm layers stay on the CPU.
const MIN_ELEMENTWISE_ELEMS: usize = 4096;
const MIN_SOFTMAX_ELEMS: usize = 256;
const MIN_POOL_MACS: u64 = 8192;
const MIN_ATTENTION_MACS: u64 = 65_536;
/// A chained device-resident run is only worth one upload/readback when the
/// tensor is this large, or when several layers are fused together.
const CHAIN_MIN_ELEMS: usize = 1024;
const KERNEL_WORKGROUP: u32 = 64;

fn engine_backends() -> wgpu::Backends {
    if cfg!(windows) {
        wgpu::Backends::DX12 | wgpu::Backends::VULKAN
    } else if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN | wgpu::Backends::GL
    }
}

/// True when an affine layer is big enough to offload to the GPU.
pub fn should_offload(frames: usize, rows: usize, cols: usize) -> bool {
    let macs = (frames as u64)
        .saturating_mul(rows as u64)
        .saturating_mul(cols as u64);
    let min = MIN_AFFINE_MACS.saturating_mul(crate::synthesis::tuning::threshold_scale());
    frames > 0 && rows > 0 && cols > 0 && macs >= min
}

fn should_offload_conv(frames: usize, out_channels: usize, in_channels: usize, kernel: usize, min: u64) -> bool {
    let macs = (frames as u64)
        .saturating_mul(out_channels as u64)
        .saturating_mul(in_channels as u64)
        .saturating_mul(kernel as u64);
    let min = min.saturating_mul(crate::synthesis::tuning::threshold_scale());
    frames > 0 && out_channels > 0 && in_channels > 0 && kernel > 0 && macs >= min
}

pub fn should_offload_transposed(
    frames: usize,
    out_channels: usize,
    in_channels: usize,
    kernel: usize,
) -> bool {
    should_offload_conv(frames, out_channels, in_channels, kernel, MIN_CONV_MACS)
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

fn u32_bytes(values: &[u32]) -> Vec<u8> {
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

struct CachedGru {
    _source: [Arc<[f32]>; 6],
    weights: wgpu::Buffer,
    biases: wgpu::Buffer,
}

/// One validated compute pipeline and its bind-group layout. A pipeline whose
/// shader the device rejected is stored as `None` so the CPU path runs.
#[derive(Clone)]
struct Kernel {
    pipeline: wgpu::ComputePipeline,
    layout: wgpu::BindGroupLayout,
}

fn make_kernel(
    device: &wgpu::Device,
    label: &str,
    source: &'static str,
    entry: &str,
    entries: &[wgpu::BindGroupLayoutEntry],
) -> Option<Kernel> {
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let (pipeline, layout) = make_pipeline(device, label, source, entry, entries);
    let error = block_on(scope.pop());
    if error.is_none() {
        Some(Kernel { pipeline, layout })
    } else {
        None
    }
}

fn buffer_entry(binding: u32, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    buffer_entry(binding, wgpu::BufferBindingType::Uniform)
}

fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    buffer_entry(binding, wgpu::BufferBindingType::Storage { read_only })
}

fn make_pipeline(
    device: &wgpu::Device,
    label: &str,
    source: &'static str,
    entry: &str,
    entries: &[wgpu::BindGroupLayoutEntry],
) -> (wgpu::ComputePipeline, wgpu::BindGroupLayout) {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(source)),
    });
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some(label),
        entries,
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(&layout)],
        immediate_size: 0,
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        module: &shader,
        entry_point: Some(entry),
        compilation_options: Default::default(),
        cache: None,
    });
    (pipeline, layout)
}

/// Buffers are created once per (usage, size) pair and reused across layers.
const STORAGE_DST: wgpu::BufferUsages =
    wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_DST);
const STORAGE_SRC: wgpu::BufferUsages =
    wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_SRC);
const UNIFORM_DST: wgpu::BufferUsages =
    wgpu::BufferUsages::UNIFORM.union(wgpu::BufferUsages::COPY_DST);
const READBACK: wgpu::BufferUsages =
    wgpu::BufferUsages::MAP_READ.union(wgpu::BufferUsages::COPY_DST);

struct EngineGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    gemm_pipeline: wgpu::ComputePipeline,
    gemm_layout: wgpu::BindGroupLayout,
    gemm_pipeline_basic: wgpu::ComputePipeline,
    gemm_layout_basic: wgpu::BindGroupLayout,
    conv_pipeline: wgpu::ComputePipeline,
    conv_layout: wgpu::BindGroupLayout,
    conv_pipeline_basic: wgpu::ComputePipeline,
    conv_layout_basic: wgpu::BindGroupLayout,
    gru_pipeline: wgpu::ComputePipeline,
    gru_layout: wgpu::BindGroupLayout,
    gru_cache: HashMap<[usize; 6], CachedGru>,
    unary: Option<Kernel>,
    fused_unary: Option<Kernel>,
    embedding: Option<Kernel>,
    norm: Option<Kernel>,
    channel_affine: Option<Kernel>,
    softmax: Option<Kernel>,
    attention: Option<Kernel>,
    pool_kernel: Option<Kernel>,
    label: String,
    weights: HashMap<(u8, usize, usize), CachedWeights>,
    weight_bytes: usize,
    pool: HashMap<(u32, u64), Vec<wgpu::Buffer>>,
    pool_bytes: usize,
    /// Effective per-dimension workgroup limit, read from the selected adapter at runtime.
    max_workgroups: u32,
}

impl EngineGpu {
    fn create(selection: &ComputeDevice) -> Result<Self, String> {
        let adapters = hardware_adapters();
        if adapters.is_empty() {
            return Err("no hardware graphics adapter was found (software adapters are not used)".into());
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
        let adapter_limits = adapter.limits();
        if adapter_limits.max_compute_invocations_per_workgroup < 256
            || adapter_limits.max_compute_workgroup_size_x < 256
            || adapter_limits.max_compute_workgroup_size_y < 16
            || adapter_limits.max_compute_workgroup_size_z < 1
        {
            return Err(format!(
                "adapter compute limits are too small for the engine shaders (max invocations {}, max workgroup {}x{}x{})",
                adapter_limits.max_compute_invocations_per_workgroup,
                adapter_limits.max_compute_workgroup_size_x,
                adapter_limits.max_compute_workgroup_size_y,
                adapter_limits.max_compute_workgroup_size_z
            ));
        }
        let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("VokalEdit engine"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default().using_resolution(adapter.limits()),
            ..Default::default()
        }))
        .map_err(|error| format!("cannot open the GPU device: {error}"))?;
        let max_workgroups = adapter
            .limits()
            .max_compute_workgroups_per_dimension
            .min(device.limits().max_compute_workgroups_per_dimension)
            .max(1);

        let (gemm_pipeline, gemm_layout) = make_pipeline(
            &device,
            "vokaledit engine gemm",
            include_str!("gpu/gemm.wgsl"),
            "main",
            &[
                uniform_entry(0),
                storage_entry(1, true),
                storage_entry(2, true),
                storage_entry(3, true),
                storage_entry(4, false),
            ],
        );
        let (gemm_pipeline_basic, gemm_layout_basic) = make_pipeline(
            &device,
            "vokaledit engine gemm basic",
            include_str!("gpu/gemm_basic.wgsl"),
            "main",
            &[
                uniform_entry(0),
                storage_entry(1, true),
                storage_entry(2, true),
                storage_entry(3, true),
                storage_entry(4, false),
            ],
        );
        let (conv_pipeline, conv_layout) = make_pipeline(
            &device,
            "vokaledit engine conv packed",
            include_str!("gpu/conv.wgsl"),
            "main",
            &[
                uniform_entry(0),
                storage_entry(1, true),
                storage_entry(2, true),
                storage_entry(3, true),
                storage_entry(4, false),
            ],
        );
        let (conv_pipeline_basic, conv_layout_basic) = make_pipeline(
            &device,
            "vokaledit engine conv basic",
            include_str!("gpu/conv_basic.wgsl"),
            "main",
            &[
                uniform_entry(0),
                storage_entry(1, true),
                storage_entry(2, true),
                storage_entry(3, true),
                storage_entry(4, false),
            ],
        );
        let gru_entries = [
            uniform_entry(0),
            storage_entry(1, true),
            storage_entry(2, true),
            storage_entry(3, true),
            storage_entry(4, false),
            storage_entry(5, false),
        ];
        let (gru_pipeline, gru_layout) = make_pipeline(
            &device,
            "vokaledit engine gru",
            include_str!("gpu/gru.wgsl"),
            "main",
            &gru_entries,
        );
        let ops_source = include_str!("gpu/ops.wgsl");
        let unary = make_kernel(
            &device,
            "vokaledit engine unary",
            ops_source,
            "unary_main",
            &[uniform_entry(0), storage_entry(1, true), storage_entry(2, false)],
        );
        let fused_unary = make_kernel(
            &device,
            "vokaledit engine fused unary",
            ops_source,
            "fused_unary_main",
            &[uniform_entry(0), storage_entry(1, true), storage_entry(2, false)],
        );
        let embedding = make_kernel(
            &device,
            "vokaledit engine embedding",
            ops_source,
            "embedding_main",
            &[
                uniform_entry(0),
                storage_entry(1, true),
                storage_entry(2, true),
                storage_entry(3, false),
            ],
        );
        let norm = make_kernel(
            &device,
            "vokaledit engine norm",
            ops_source,
            "norm_main",
            &[
                uniform_entry(0),
                storage_entry(1, true),
                storage_entry(2, true),
                storage_entry(3, true),
                storage_entry(4, false),
            ],
        );
        let channel_affine = make_kernel(
            &device,
            "vokaledit engine channel affine",
            ops_source,
            "channel_affine_main",
            &[
                uniform_entry(0),
                storage_entry(1, true),
                storage_entry(2, true),
                storage_entry(3, true),
                storage_entry(4, false),
            ],
        );
        let softmax = make_kernel(
            &device,
            "vokaledit engine softmax",
            ops_source,
            "softmax_main",
            &[uniform_entry(0), storage_entry(1, true), storage_entry(2, false)],
        );
        let attention = make_kernel(
            &device,
            "vokaledit engine attention",
            ops_source,
            "attention_main",
            &[
                uniform_entry(0),
                storage_entry(1, true),
                storage_entry(2, true),
                storage_entry(3, true),
                storage_entry(4, false),
            ],
        );
        let pool_kernel = make_kernel(
            &device,
            "vokaledit engine pool",
            ops_source,
            "pool_main",
            &[uniform_entry(0), storage_entry(1, true), storage_entry(2, false)],
        );
        let label = choices[index].label();
        Ok(Self {
            device,
            queue,
            gemm_pipeline,
            gemm_layout,
            gemm_pipeline_basic,
            gemm_layout_basic,
            conv_pipeline,
            conv_layout,
            conv_pipeline_basic,
            conv_layout_basic,
            gru_pipeline,
            gru_layout,
            gru_cache: HashMap::new(),
            unary,
            fused_unary,
            embedding,
            norm,
            channel_affine,
            softmax,
            attention,
            pool_kernel,
            label,
            weights: HashMap::new(),
            weight_bytes: 0,
            pool: HashMap::new(),
            pool_bytes: 0,
            max_workgroups,
        })
    }

    fn dispatch_grid(&self, total_workgroups: u64) -> Result<(u32, u32, u32), String> {
        bounded_grid(total_workgroups, self.max_workgroups).ok_or_else(|| {
            format!(
                "GPU dispatch needs {total_workgroups} workgroups; adapter limit is {} per dimension",
                self.max_workgroups
            )
        })
    }

    fn linear_grid(&self, items: usize) -> Result<(u32, u32, u32), String> {
        let workgroups = (items as u64).div_ceil(u64::from(KERNEL_WORKGROUP));
        self.dispatch_grid(workgroups)
    }

    fn gemm_plan(&self, frames: usize, rows: usize, fast: bool) -> Result<DispatchPlan, String> {
        gemm_dispatch_plan(frames, rows, fast, self.max_workgroups).ok_or_else(|| {
            format!(
                "GEMM shape ({frames}x{rows}) exceeds GPU dispatch limits ({} workgroups per dimension)",
                self.max_workgroups
            )
        })
    }

    fn conv_plan(&self, out_frames: usize, out_channels: usize, fast: bool) -> Result<DispatchPlan, String> {
        conv_dispatch_plan(out_frames, out_channels, fast, self.max_workgroups).ok_or_else(|| {
            format!(
                "convolution shape ({out_frames}x{out_channels}) exceeds GPU dispatch limits ({} workgroups per dimension)",
                self.max_workgroups
            )
        })
    }

    fn label(&self) -> &str {
        &self.label
    }

    fn max_buffer_bytes(&self) -> usize {
        usize::try_from(self.device.limits().max_storage_buffer_binding_size).unwrap_or(0)
    }

    fn fits_bytes(&self, bytes: usize) -> bool {
        let max = self.max_buffer_bytes();
        max > 0 && bytes <= max
    }

    fn acquire(&mut self, label: &str, usage: wgpu::BufferUsages, size: u64) -> wgpu::Buffer {
        let size = size.max(4);
        let key = (usage.bits(), size);
        if let Some(buffer) = self.pool.get_mut(&key).and_then(Vec::pop) {
            return buffer;
        }
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        })
    }

    fn release(&mut self, usage: wgpu::BufferUsages, buffer: wgpu::Buffer) {
        let size = buffer.size();
        if self.pool_bytes + size as usize > MAX_POOL_BYTES {
            return;
        }
        self.pool_bytes += size as usize;
        self.pool.entry((usage.bits(), size)).or_default().push(buffer);
    }

    fn weight_buffer(&mut self, kind: u8, values: Arc<[f32]>) -> Result<wgpu::Buffer, String> {
        let key = (kind, Arc::as_ptr(&values) as *const f32 as usize, values.len());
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
            usage: STORAGE_DST,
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

    fn matrix_buffer(&mut self, matrix: &DenseMatrix) -> Result<wgpu::Buffer, String> {
        let values = matrix.values_shared();
        self.weight_buffer(0, values)
    }

    fn map_read(&self, staging: &wgpu::Buffer, output: &mut [f32]) -> Result<(), String> {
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
            for (index, chunk) in data.chunks_exact(4).take(output.len()).enumerate() {
                output[index] = f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            }
        }
        staging.unmap();
        Ok(())
    }

    /// Maps one staging buffer that holds two consecutive readbacks. Used to
    /// fetch a GRU's hidden state and sequence output with one device poll.
    fn map_read_pair(
        &self,
        staging: &wgpu::Buffer,
        first: &mut [f32],
        second: &mut [f32],
    ) -> Result<(), String> {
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
            for (index, chunk) in data.chunks_exact(4).take(first.len()).enumerate() {
                first[index] = f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            }
            let offset = first.len() * 4;
            for (index, chunk) in data[offset..].chunks_exact(4).take(second.len()).enumerate() {
                second[index] = f32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            }
        }
        staging.unmap();
        Ok(())
    }

    fn upload_bias(&mut self, bias: Option<&[f32]>) -> wgpu::Buffer {
        let len = bias.map_or(1, |values| values.len().max(1));
        let buffer = self.acquire("engine bias", STORAGE_DST, (len * 4) as u64);
        if let Some(values) = bias {
            self.queue.write_buffer(&buffer, 0, &f32_bytes(values));
        } else {
            let zeros = vec![0u8; len * 4];
            self.queue.write_buffer(&buffer, 0, &zeros);
        }
        buffer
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
        let weights = self.matrix_buffer(matrix)?;
        let fast = fast_tiles();
        let plan = self.gemm_plan(frames, matrix.rows(), fast)?;

        let params = self.acquire("engine params", UNIFORM_DST, 32);
        let params_bytes = u32_bytes(&[
            frames_u32,
            rows,
            cols,
            u32::from(bias.is_some()),
            plan.tiles_x,
            0,
            0,
            0,
        ]);
        self.queue.write_buffer(&params, 0, &params_bytes);
        let input_buffer = self.acquire("engine input", STORAGE_DST, (input.len() * 4) as u64);
        self.queue.write_buffer(&input_buffer, 0, &f32_bytes(input));
        let bias_buffer = self.upload_bias(bias);
        let out_bytes = (outputs * 4) as u64;
        let output_buffer = self.acquire("engine output", STORAGE_SRC, out_bytes);
        let staging = self.acquire("engine readback", READBACK, out_bytes);

        let gemm_layout = if fast { &self.gemm_layout } else { &self.gemm_layout_basic };
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("engine gemm bindings"),
            layout: gemm_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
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
            pass.set_pipeline(if fast { &self.gemm_pipeline } else { &self.gemm_pipeline_basic });
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(plan.grid.0, plan.grid.1, plan.grid.2);
        }
        encoder.copy_buffer_to_buffer(&output_buffer, 0, &staging, 0, out_bytes);
        self.queue.submit(Some(encoder.finish()));
        let result = self.map_read(&staging, output);
        self.release(UNIFORM_DST, params);
        self.release(STORAGE_DST, input_buffer);
        self.release(STORAGE_DST, bias_buffer);
        self.release(STORAGE_SRC, output_buffer);
        self.release(READBACK, staging);
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn convolution(
        &mut self,
        weights_values: Arc<[f32]>,
        block_length: usize,
        in_channels: usize,
        out_channels: usize,
        kernel: usize,
        stride: usize,
        dilation: usize,
        bias: Option<&[f32]>,
        input: &[f32],
        in_frames: usize,
        start_frame: usize,
        out_frames: usize,
        output: &mut [f32],
        mode: u32,
    ) -> Result<(), String> {
        let weights = self.weight_buffer(1, weights_values)?;
        let fast = fast_tiles();
        let plan = self.conv_plan(out_frames, out_channels, fast)?;
        let params = self.acquire("engine conv params", UNIFORM_DST, 48);
        let params_bytes = u32_bytes(&[
            out_frames as u32,
            out_channels as u32,
            in_channels as u32,
            kernel as u32,
            stride as u32,
            dilation as u32,
            in_frames as u32,
            block_length as u32,
            mode,
            u32::from(bias.is_some()),
            start_frame as u32,
            plan.tiles_x,
        ]);
        self.queue.write_buffer(&params, 0, &params_bytes);
        let input_buffer = self.acquire("engine conv input", STORAGE_DST, (input.len() * 4) as u64);
        self.queue.write_buffer(&input_buffer, 0, &f32_bytes(input));
        let bias_buffer = self.upload_bias(bias);
        let out_bytes = (out_frames * out_channels * 4) as u64;
        let output_buffer = self.acquire("engine conv output", STORAGE_SRC, out_bytes);
        let staging = self.acquire("engine conv readback", READBACK, out_bytes);

        let conv_layout = if fast { &self.conv_layout } else { &self.conv_layout_basic };
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("engine conv bindings"),
            layout: conv_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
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
                label: Some("engine conv encoder"),
            });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("engine conv pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(if fast { &self.conv_pipeline } else { &self.conv_pipeline_basic });
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(plan.grid.0, plan.grid.1, plan.grid.2);
        }
        encoder.copy_buffer_to_buffer(&output_buffer, 0, &staging, 0, out_bytes);
        self.queue.submit(Some(encoder.finish()));
        let result = self.map_read(&staging, output);
        self.release(UNIFORM_DST, params);
        self.release(STORAGE_DST, input_buffer);
        self.release(STORAGE_DST, bias_buffer);
        self.release(STORAGE_SRC, output_buffer);
        self.release(READBACK, staging);
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn gru(
        &mut self,
        layers: &[Affine; 6],
        input: &[f32],
        frames: usize,
        in_channels: usize,
        hidden: usize,
        zero: bool,
        hidden_state: &mut [f32],
        output: &mut [f32],
    ) -> Result<(), String> {
        let source: [Arc<[f32]>; 6] = std::array::from_fn(|i| layers[i].matrix().values_shared());
        let key: [usize; 6] = std::array::from_fn(|i| Arc::as_ptr(&source[i]) as *const f32 as usize);
        if !self.gru_cache.contains_key(&key) {
            let mut packed: Vec<f32> = Vec::new();
            for values in &source {
                packed.extend_from_slice(values);
            }
            let mut biases: Vec<f32> = Vec::new();
            for index in [0usize, 1, 2, 5] {
                biases.extend_from_slice(
                    layers[index]
                        .bias()
                        .ok_or_else(|| "GRU gate bias is missing".to_string())?,
                );
            }
            let weight_bytes = packed.len() * 4;
            let bias_bytes = biases.len() * 4;
            if self.weight_bytes + weight_bytes + bias_bytes > MAX_WEIGHT_CACHE_BYTES {
                self.weights.clear();
                self.gru_cache.clear();
                self.weight_bytes = 0;
            }
            let weights = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("engine gru weights"),
                size: (weight_bytes.max(4)) as u64,
                usage: STORAGE_DST,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&weights, 0, &f32_bytes(&packed));
            let bias_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("engine gru biases"),
                size: (bias_bytes.max(4)) as u64,
                usage: STORAGE_DST,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&bias_buffer, 0, &f32_bytes(&biases));
            self.weight_bytes += weight_bytes + bias_bytes;
            self.gru_cache.insert(
                key,
                CachedGru { _source: source, weights, biases: bias_buffer },
            );
        }
        let (weights, biases_buffer) = {
            let cached = self.gru_cache.get(&key).ok_or_else(|| "GRU cache entry missing".to_string())?;
            (cached.weights.clone(), cached.biases.clone())
        };
        let fast = fast_tiles();
        let params = self.acquire("engine gru params", UNIFORM_DST, 16);
        self.queue.write_buffer(
            &params,
            0,
            &u32_bytes(&[
                in_channels as u32,
                hidden as u32,
                frames as u32,
                u32::from(zero),
            ]),
        );
        let gates_elements = frames.saturating_mul(hidden).saturating_mul(3);
        let gates_buffer = self.acquire(
            "engine gru gates",
            STORAGE_SRC,
            (gates_elements.max(1) * 4) as u64,
        );
        let mut input_buffer: Option<wgpu::Buffer> = None;
        let mut gemm_params: Option<wgpu::Buffer> = None;
        if !zero {
            let input_buffer_handle = self.acquire(
                "engine gru input",
                STORAGE_DST,
                (input.len().max(1) * 4) as u64,
            );
            if !input.is_empty() {
                self.queue.write_buffer(&input_buffer_handle, 0, &f32_bytes(input));
            }
            let gate_plan = self.gemm_plan(frames, 3 * hidden, fast)?;
            let gate_params = self.acquire("engine gru input params", UNIFORM_DST, 32);
            self.queue.write_buffer(
                &gate_params,
                0,
                &u32_bytes(&[
                    frames as u32,
                    (3 * hidden) as u32,
                    in_channels as u32,
                    1,
                    gate_plan.tiles_x,
                    0,
                    0,
                    0,
                ]),
            );
            let layout = if fast { &self.gemm_layout } else { &self.gemm_layout_basic };
            let bindings = [
                wgpu::BindGroupEntry { binding: 0, resource: gate_params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: weights.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: input_buffer_handle.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: biases_buffer.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: gates_buffer.as_entire_binding() },
            ];
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("engine gru input bindings"),
                layout,
                entries: &bindings,
            });
            let mut encoder = self
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("engine gru input encoder") });
            {
                let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("engine gru input pass"),
                    timestamp_writes: None,
                });
                pass.set_pipeline(if fast { &self.gemm_pipeline } else { &self.gemm_pipeline_basic });
                pass.set_bind_group(0, &bind_group, &[]);
                pass.dispatch_workgroups(gate_plan.grid.0, gate_plan.grid.1, gate_plan.grid.2);
            }
            self.queue.submit(Some(encoder.finish()));
            input_buffer = Some(input_buffer_handle);
            gemm_params = Some(gate_params);
        }
        let hidden_buffer =
            self.acquire("engine gru hidden", STORAGE_DST | wgpu::BufferUsages::COPY_SRC, (hidden * 4) as u64);
        if !hidden_state.is_empty() {
            self.queue.write_buffer(&hidden_buffer, 0, &f32_bytes(hidden_state));
        }
        let out_bytes = (frames * hidden * 4) as u64;
        let hidden_bytes = (hidden * 4) as u64;
        let output_buffer = self.acquire("engine gru output", STORAGE_SRC, out_bytes);
        let staging = self.acquire("engine gru readback", READBACK, hidden_bytes + out_bytes);
        let entries = [
            wgpu::BindGroupEntry { binding: 0, resource: params.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: weights.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 2, resource: biases_buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 3, resource: gates_buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 4, resource: hidden_buffer.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 5, resource: output_buffer.as_entire_binding() },
        ];
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("engine gru bindings"),
            layout: &self.gru_layout,
            entries: &entries,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("engine gru encoder") });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("engine gru pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.gru_pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&hidden_buffer, 0, &staging, 0, hidden_bytes);
        encoder.copy_buffer_to_buffer(&output_buffer, 0, &staging, hidden_bytes, out_bytes);
        self.queue.submit(Some(encoder.finish()));
        let result = self.map_read_pair(&staging, hidden_state, output);
        self.release(UNIFORM_DST, params);
        if let Some(buffer) = gemm_params {
            self.release(UNIFORM_DST, buffer);
        }
        if let Some(buffer) = input_buffer {
            self.release(STORAGE_DST, buffer);
        }
        self.release(STORAGE_SRC, gates_buffer);
        self.release(STORAGE_DST | wgpu::BufferUsages::COPY_SRC, hidden_buffer);
        self.release(STORAGE_SRC, output_buffer);
        self.release(READBACK, staging);
        result
    }

    fn upload_storage(&mut self, label: &'static str, values: &[f32]) -> wgpu::Buffer {
        let buffer = self
            .acquire(label, STORAGE_DST, (values.len().max(1) * 4) as u64);
        if !values.is_empty() {
            self.queue.write_buffer(&buffer, 0, &f32_bytes(values));
        }
        buffer
    }

    /// Encodes one compute dispatch into an open encoder. The bindings are the
    /// params buffer, read-only inputs, and the read-write output, in order.
    fn encode_kernel(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        label: &'static str,
        kernel: &Kernel,
        bindings: &[wgpu::Buffer],
        workgroups: (u32, u32, u32),
    ) -> Result<(), String> {
        if workgroups.0 == 0
            || workgroups.1 == 0
            || workgroups.2 == 0
            || workgroups.0 > self.max_workgroups
            || workgroups.1 > self.max_workgroups
            || workgroups.2 > self.max_workgroups
        {
            return Err(format!(
                "GPU dispatch grid {:?} exceeds adapter limit {} per dimension",
                workgroups, self.max_workgroups
            ));
        }
        let entries: Vec<wgpu::BindGroupEntry> = bindings
            .iter()
            .enumerate()
            .map(|(index, buffer)| wgpu::BindGroupEntry {
                binding: index as u32,
                resource: buffer.as_entire_binding(),
            })
            .collect();
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &kernel.layout,
            entries: &entries,
        });
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(label),
            timestamp_writes: None,
        });
        pass.set_pipeline(&kernel.pipeline);
        pass.set_bind_group(0, &bind_group, &[]);
        pass.dispatch_workgroups(workgroups.0, workgroups.1, workgroups.2);
        Ok(())
    }

    /// Single-kernel submit with one readback. Used by operators that run on
    /// their own outside a device-resident chain.
    #[allow(clippy::too_many_arguments)]
    fn launch_kernel(
        &mut self,
        label: &'static str,
        kernel: &Kernel,
        params: &[u8],
        inputs: &[wgpu::Buffer],
        output_len: usize,
        workgroups: (u32, u32, u32),
        output: &mut [f32],
    ) -> Result<(), String> {
        let padded = (params.len().max(16)).div_ceil(16) * 16;
        let params_buffer = self.acquire("engine kernel params", UNIFORM_DST, padded as u64);
        self.queue.write_buffer(&params_buffer, 0, params);
        let out_bytes = (output_len.max(1) * 4) as u64;
        let output_buffer = self.acquire("engine kernel output", STORAGE_SRC, out_bytes);
        let staging = self.acquire("engine kernel readback", READBACK, out_bytes);
        let mut bindings = Vec::with_capacity(inputs.len() + 2);
        bindings.push(params_buffer.clone());
        bindings.extend(inputs.iter().cloned());
        bindings.push(output_buffer.clone());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("engine kernel encoder"),
            });
        self.encode_kernel(&mut encoder, label, kernel, &bindings, workgroups)?;
        encoder.copy_buffer_to_buffer(&output_buffer, 0, &staging, 0, out_bytes);
        self.queue.submit(Some(encoder.finish()));
        let result = self.map_read(&staging, output);
        self.release(UNIFORM_DST, params_buffer);
        self.release(STORAGE_SRC, output_buffer);
        self.release(READBACK, staging);
        result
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

/// Bench helper: forces the CPU path or restores automatic GPU selection.
pub fn set_cpu_only(cpu_only: bool) {
    configure(if cpu_only {
        ComputeDevice::CpuOnly
    } else {
        ComputeDevice::Automatic
    });
}

/// Bench helper: totals for the active statistics window.
pub fn stats_totals() -> (u64, u64, f64, f64) {
    let stats = stats_lock();
    let mut gpu_calls = 0u64;
    let mut cpu_calls = 0u64;
    let mut gpu_ms = 0.0f64;
    let mut cpu_ms = 0.0f64;
    for entry in stats.values() {
        gpu_calls += entry.gpu_calls;
        cpu_calls += entry.cpu_calls;
        gpu_ms += entry.gpu_time.as_secs_f64() * 1000.0;
        cpu_ms += entry.cpu_time.as_secs_f64() * 1000.0;
    }
    (gpu_calls, cpu_calls, gpu_ms, cpu_ms)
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

/// Stable identity of the selected compute device for model cache keys.
pub fn device_key() -> String {
    let guard = lock_cache();
    let selected = format!("{:?}", guard.selection);
    match &guard.engine {
        Some(engine) => format!("{selected}|{}", engine.label()),
        None => selected,
    }
}

/// Runs a closure with the engine GPU ready, or returns `None` when the CPU must run.
fn with_engine<T>(
    min_ok: bool,
    operation: impl FnOnce(&mut EngineGpu) -> Result<(T, bool), String>,
) -> Result<Option<T>, MatrixError> {
    let mut guard = lock_cache();
    if !min_ok {
        return Ok(None);
    }
    if matches!(guard.selection, ComputeDevice::CpuOnly) {
        return Ok(None);
    }
    if guard.engine.is_none() && guard.failure.is_none() {
        match EngineGpu::create(&guard.selection) {
            Ok(engine) => guard.engine = Some(engine),
            Err(reason) => guard.failure = Some(reason),
        }
    }
    let Some(engine) = guard.engine.as_mut() else {
        return Ok(None);
    };
    match operation(engine) {
        Ok((value, skipped)) => {
            if skipped {
                guard.last_skip = Some("layer did not fit the GPU limits".into());
            } else {
                guard.gpu_calls += 1;
                guard.last_skip = None;
            }
            Ok(Some(value))
        }
        Err(reason) => {
            guard.last_skip = Some(reason);
            Ok(None)
        }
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
    if matches!(lock_cache().selection, ComputeDevice::CpuOnly) {
        return Ok(false);
    }
    let started = stats_enabled().then(Instant::now);
    let outcome = with_engine(true, |engine| {
        if !engine.fits_bytes(
            rows.saturating_mul(cols)
                .saturating_mul(4)
                .max(frames.saturating_mul(cols).saturating_mul(4))
                .max(frames.saturating_mul(rows).saturating_mul(4)),
        ) {
            return Ok(((), true));
        }
        engine.affine(matrix, bias, input, output, frames)?;
        Ok(((), false))
    })?;
    if outcome.is_some() {
        if let Some(started) = started {
            record_gpu("affine", started.elapsed());
        }
        Ok(true)
    } else {
        Ok(false)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn try_convolution(
    weights: Arc<[f32]>,
    block_length: usize,
    in_channels: usize,
    out_channels: usize,
    kernel: usize,
    stride: usize,
    dilation: usize,
    bias: Option<&[f32]>,
    pending: &[f32],
    in_frames: usize,
    out_frames: usize,
    output: &mut [f32],
) -> Result<bool, MatrixError> {
    if !should_offload_conv(out_frames, out_channels, in_channels, kernel, MIN_CONV_MACS) {
        return Ok(false);
    }
    if in_channels == 0
        || out_channels == 0
        || pending.len() != in_frames * in_channels
        || output.len() != out_frames * out_channels
    {
        return Ok(false);
    }
    if matches!(lock_cache().selection, ComputeDevice::CpuOnly) {
        return Ok(false);
    }
    let started = stats_enabled().then(Instant::now);
    let outcome = with_engine(true, |engine| {
        let bytes = weights
            .len()
            .saturating_mul(4)
            .max(pending.len().saturating_mul(4))
            .max(output.len().saturating_mul(4));
        if !engine.fits_bytes(bytes) {
            return Ok(((), true));
        }
        engine.convolution(
            weights,
            block_length,
            in_channels,
            out_channels,
            kernel,
            stride,
            dilation,
            bias,
            pending,
            in_frames,
            0,
            out_frames,
            output,
            0,
        )?;
        Ok(((), false))
    })?;
    if outcome.is_some() {
        if let Some(started) = started {
            record_gpu("conv", started.elapsed());
        }
        Ok(true)
    } else {
        Ok(false)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn try_transposed_convolution(
    weights: Arc<[f32]>,
    block_length: usize,
    in_channels: usize,
    out_channels: usize,
    kernel: usize,
    stride: usize,
    dilation: usize,
    bias: Option<&[f32]>,
    history: &[f32],
    input_frames: usize,
    start_frame: usize,
    out_frames: usize,
    output: &mut [f32],
) -> Result<bool, MatrixError> {
    if !should_offload_conv(out_frames, out_channels, in_channels, kernel, MIN_CONV_MACS) {
        return Ok(false);
    }
    if in_channels == 0
        || out_channels == 0
        || history.len() != input_frames * in_channels
        || output.len() != out_frames * out_channels
    {
        return Ok(false);
    }
    if matches!(lock_cache().selection, ComputeDevice::CpuOnly) {
        return Ok(false);
    }
    let started = stats_enabled().then(Instant::now);
    let outcome = with_engine(true, |engine| {
        let bytes = weights
            .len()
            .saturating_mul(4)
            .max(history.len().saturating_mul(4))
            .max(output.len().saturating_mul(4));
        if !engine.fits_bytes(bytes) {
            return Ok(((), true));
        }
        engine.convolution(
            weights,
            block_length,
            in_channels,
            out_channels,
            kernel,
            stride,
            dilation,
            bias,
            history,
            input_frames,
            start_frame,
            out_frames,
            output,
            1,
        )?;
        Ok(((), false))
    })?;
    if outcome.is_some() {
        if let Some(started) = started {
            record_gpu("tconv", started.elapsed());
        }
        Ok(true)
    } else {
        Ok(false)
    }
}

/// Runs a whole GRU sequence on the GPU in one dispatch. The six affine layers use the
/// engine's validated gate layout: input_reset (bias input+hidden), input_update
/// (bias input+hidden), input_candidate, hidden_reset, hidden_update, hidden_candidate.
pub fn try_gru(
    layers: &[super::inference::affine::Affine; 6],
    input: &[f32],
    output: &mut [f32],
    frames: usize,
    hidden_state: &mut [f32],
    zero: bool,
) -> Result<bool, MatrixError> {
    let in_channels = layers[0].input_channels();
    let hidden = layers[0].output_channels();
    if frames == 0 || hidden == 0 || hidden > MAX_GRU_HIDDEN || in_channels == 0 {
        return Ok(false);
    }
    if input.len() != frames * in_channels
        || output.len() != frames * hidden
        || hidden_state.len() != hidden
    {
        return Ok(false);
    }
    let macs = (frames as u64)
        .saturating_mul(hidden as u64)
        .saturating_mul((in_channels + hidden) as u64)
        .saturating_mul(4);
    if macs < MIN_GRU_MACS {
        return Ok(false);
    }
    if matches!(lock_cache().selection, ComputeDevice::CpuOnly) {
        return Ok(false);
    }
    let started = stats_enabled().then(Instant::now);
    let outcome = with_engine(true, |engine| {
        engine.gru(
            layers,
            input,
            frames,
            in_channels,
            hidden,
            zero,
            hidden_state,
            output,
        )?;
        Ok(((), false))
    })?;
    if outcome.is_some() {
        if let Some(started) = started {
            record_gpu("gru", started.elapsed());
        }
        Ok(true)
    } else {
        Ok(false)
    }
}

fn gpu_allowed() -> bool {
    !matches!(lock_cache().selection, ComputeDevice::CpuOnly)
}

/// Runs one elementwise activation kernel. Mode values match `ops.wgsl`:
/// 0 identity, 1 relu, 2 sigmoid, 3 silu, 4 tanh, 5 leaky relu.
pub fn try_unary(mode: u32, slope: f32, input: &[f32], output: &mut [f32]) -> bool {
    if input.len() != output.len()
        || input.len() < MIN_ELEMENTWISE_ELEMS
        || !gpu_allowed()
    {
        return false;
    }
    let started = stats_enabled().then(Instant::now);
    let length = input.len();
    let outcome = with_engine(true, |engine| {
        if !engine.fits_bytes(length.saturating_mul(4)) {
            return Ok(((), true));
        }
        let kernel = engine
            .unary
            .clone()
            .ok_or_else(|| "activation shader was rejected".to_string())?;
        let params = u32_bytes(&[mode, length as u32, slope.to_bits(), 0]);
        let input_buffer = engine.upload_storage("engine unary input", input);
        let result = engine.launch_kernel(
            "engine unary",
            &kernel,
            &params,
            &[input_buffer.clone()],
            length,
            engine.linear_grid(length)?,
            output,
        );
        engine.release(STORAGE_DST, input_buffer);
        result?;
        Ok(((), false))
    })
    .unwrap_or(None);
    if outcome.is_some() {
        if let Some(started) = started {
            record_gpu("unary", started.elapsed());
        }
        true
    } else {
        false
    }
}

pub fn try_embedding(
    features: usize,
    entries: usize,
    weights: &Arc<[f32]>,
    indices: &[f32],
    output: &mut [f32],
) -> bool {
    let Some(expected) = indices.len().checked_mul(features) else {
        return false;
    };
    if features == 0
        || entries == 0
        || expected != output.len()
        || expected < MIN_ELEMENTWISE_ELEMS
        || weights.len() != features.saturating_mul(entries)
        || !gpu_allowed()
    {
        return false;
    }
    let started = stats_enabled().then(Instant::now);
    let count = indices.len();
    let outcome = with_engine(true, |engine| {
        if !engine.fits_bytes(expected.saturating_mul(4)) {
            return Ok(((), true));
        }
        let kernel = engine
            .embedding
            .clone()
            .ok_or_else(|| "embedding shader was rejected".to_string())?;
        let params = u32_bytes(&[count as u32, features as u32, entries as u32, 0]);
        let weight_buffer = engine.weight_buffer(3, Arc::clone(weights))?;
        let index_buffer = engine.upload_storage("engine embedding indices", indices);
        let result = engine.launch_kernel(
            "engine embedding",
            &kernel,
            &params,
            &[weight_buffer, index_buffer.clone()],
            expected,
            engine.linear_grid(expected)?,
            output,
        );
        engine.release(STORAGE_DST, index_buffer);
        result?;
        Ok(((), false))
    })
    .unwrap_or(None);
    if outcome.is_some() {
        if let Some(started) = started {
            record_gpu("embedding", started.elapsed());
        }
        true
    } else {
        false
    }
}

/// Runs layer normalization (mode 0) or RMS normalization (mode 1) on the GPU.
#[allow(clippy::too_many_arguments)]
pub fn try_norm(
    mode: u32,
    channels: usize,
    epsilon: f32,
    gain: Option<&Arc<[f32]>>,
    bias: Option<&Arc<[f32]>>,
    input: &[f32],
    output: &mut [f32],
    frames: usize,
) -> bool {
    let Some(expected) = frames.checked_mul(channels) else {
        return false;
    };
    if channels == 0
        || expected == 0
        || input.len() != expected
        || output.len() != expected
        || expected < MIN_ELEMENTWISE_ELEMS
        || gain.is_some_and(|values| values.len() != channels)
        || bias.is_some_and(|values| values.len() != channels)
        || !epsilon.is_finite()
        || epsilon < 0.0
        || !gpu_allowed()
    {
        return false;
    }
    let started = stats_enabled().then(Instant::now);
    let outcome = with_engine(true, |engine| {
        if !engine.fits_bytes(expected.saturating_mul(4)) {
            return Ok(((), true));
        }
        let kernel = engine
            .norm
            .clone()
            .ok_or_else(|| "normalization shader was rejected".to_string())?;
        let flags = u32::from(gain.is_some()) | (u32::from(bias.is_some()) << 1);
        let params = u32_bytes(&[
            frames as u32,
            channels as u32,
            flags,
            mode,
            epsilon.to_bits(),
            0,
            0,
            0,
        ]);
        let gain_buffer = match gain {
            Some(values) => engine.weight_buffer(4, Arc::clone(values))?,
            None => engine.upload_bias(None),
        };
        let bias_buffer = match bias {
            Some(values) => engine.weight_buffer(5, Arc::clone(values))?,
            None => engine.upload_bias(None),
        };
        let input_buffer = engine.upload_storage("engine norm input", input);
        let result = engine.launch_kernel(
            "engine norm",
            &kernel,
            &params,
            &[input_buffer.clone(), gain_buffer.clone(), bias_buffer.clone()],
            expected,
            engine.linear_grid(frames)?,
            output,
        );
        engine.release(STORAGE_DST, input_buffer);
        if gain.is_none() {
            engine.release(STORAGE_DST, gain_buffer);
        }
        if bias.is_none() {
            engine.release(STORAGE_DST, bias_buffer);
        }
        result?;
        Ok(((), false))
    })
    .unwrap_or(None);
    if outcome.is_some() {
        if let Some(started) = started {
            record_gpu(if mode == 0 { "layer_norm" } else { "rms_norm" }, started.elapsed());
        }
        true
    } else {
        false
    }
}

pub fn try_channel_affine(
    gain: &Arc<[f32]>,
    bias: &Arc<[f32]>,
    input: &[f32],
    output: &mut [f32],
    frames: usize,
) -> bool {
    let channels = gain.len();
    let Some(expected) = frames.checked_mul(channels) else {
        return false;
    };
    if channels == 0
        || bias.len() != channels
        || expected == 0
        || input.len() != expected
        || output.len() != expected
        || expected < MIN_ELEMENTWISE_ELEMS
        || !gpu_allowed()
    {
        return false;
    }
    let started = stats_enabled().then(Instant::now);
    let outcome = with_engine(true, |engine| {
        if !engine.fits_bytes(expected.saturating_mul(4)) {
            return Ok(((), true));
        }
        let kernel = engine
            .channel_affine
            .clone()
            .ok_or_else(|| "channel affine shader was rejected".to_string())?;
        let params = u32_bytes(&[frames as u32, channels as u32, 0, 0]);
        let gain_buffer = engine.weight_buffer(6, Arc::clone(gain))?;
        let bias_buffer = engine.weight_buffer(7, Arc::clone(bias))?;
        let input_buffer = engine.upload_storage("engine channel affine input", input);
        let result = engine.launch_kernel(
            "engine channel affine",
            &kernel,
            &params,
            &[input_buffer.clone(), gain_buffer, bias_buffer],
            expected,
            engine.linear_grid(expected)?,
            output,
        );
        engine.release(STORAGE_DST, input_buffer);
        result?;
        Ok(((), false))
    })
    .unwrap_or(None);
    if outcome.is_some() {
        if let Some(started) = started {
            record_gpu("channel_affine", started.elapsed());
        }
        true
    } else {
        false
    }
}

pub fn try_softmax(rows: usize, cols: usize, input: &[f32], output: &mut [f32]) -> bool {
    let Some(expected) = rows.checked_mul(cols) else {
        return false;
    };
    if rows == 0
        || cols == 0
        || expected < MIN_SOFTMAX_ELEMS
        || input.len() != expected
        || output.len() != expected
        || !gpu_allowed()
    {
        return false;
    }
    let started = stats_enabled().then(Instant::now);
    let outcome = with_engine(true, |engine| {
        if !engine.fits_bytes(expected.saturating_mul(4)) {
            return Ok(((), true));
        }
        let kernel = engine
            .softmax
            .clone()
            .ok_or_else(|| "softmax shader was rejected".to_string())?;
        let params = u32_bytes(&[rows as u32, cols as u32, 0, 0]);
        let input_buffer = engine.upload_storage("engine softmax input", input);
        let result = engine.launch_kernel(
            "engine softmax",
            &kernel,
            &params,
            &[input_buffer.clone()],
            expected,
            engine.linear_grid(rows)?,
            output,
        );
        engine.release(STORAGE_DST, input_buffer);
        result?;
        Ok(((), false))
    })
    .unwrap_or(None);
    if outcome.is_some() {
        if let Some(started) = started {
            record_gpu("softmax", started.elapsed());
        }
        true
    } else {
        false
    }
}

/// Runs one head-grouped attention core (Q K^T softmax V) on the GPU and
/// returns the context, or `None` when the caller must use the CPU path.
#[allow(clippy::too_many_arguments)]
pub fn try_attention(
    query: &[f32],
    key: &[f32],
    value: &[f32],
    heads: usize,
    key_channels: usize,
    value_channels: usize,
    query_frames: usize,
    key_frames: usize,
) -> Option<Vec<f32>> {
    if heads == 0 || key_channels == 0 || value_channels == 0 || query_frames == 0 || key_frames == 0 {
        return None;
    }
    if !gpu_allowed() {
        return None;
    }
    let q_width = heads.checked_mul(key_channels)?;
    let v_width = heads.checked_mul(value_channels)?;
    if query.len() != query_frames.checked_mul(q_width)?
        || key.len() != key_frames.checked_mul(q_width)?
        || value.len() != key_frames.checked_mul(v_width)?
    {
        return None;
    }
    let macs = (query_frames as u64)
        .saturating_mul(key_frames as u64)
        .saturating_mul(heads as u64)
        .saturating_mul((key_channels + value_channels) as u64);
    if macs < MIN_ATTENTION_MACS {
        return None;
    }
    let out_len = query_frames.checked_mul(v_width)?;
    let mut output = vec![0.0f32; out_len];
    let started = stats_enabled().then(Instant::now);
    let outcome = with_engine(true, |engine| {
        if !engine.fits_bytes(
            out_len
                .max(query.len())
                .max(key.len())
                .max(value.len())
                .saturating_mul(4),
        ) {
            return Ok(((), true));
        }
        let kernel = engine
            .attention
            .clone()
            .ok_or_else(|| "attention shader was rejected".to_string())?;
        let scale = 1.0f32 / (key_channels as f32).sqrt();
        let params = u32_bytes(&[
            query_frames as u32,
            key_frames as u32,
            heads as u32,
            key_channels as u32,
            value_channels as u32,
            scale.to_bits(),
            0,
            0,
        ]);
        let query_buffer = engine.upload_storage("engine attention query", query);
        let key_buffer = engine.upload_storage("engine attention key", key);
        let value_buffer = engine.upload_storage("engine attention value", value);
        let attention_items = query_frames
            .checked_mul(heads)
            .ok_or_else(|| "attention shape overflow".to_string())?;
        let workgroups = engine.linear_grid(attention_items)?;
        let result = engine.launch_kernel(
            "engine attention",
            &kernel,
            &params,
            &[query_buffer.clone(), key_buffer.clone(), value_buffer.clone()],
            out_len,
            workgroups,
            &mut output,
        );
        engine.release(STORAGE_DST, query_buffer);
        engine.release(STORAGE_DST, key_buffer);
        engine.release(STORAGE_DST, value_buffer);
        result?;
        Ok(((), false))
    })
    .unwrap_or(None);
    if outcome.is_some() {
        if let Some(started) = started {
            record_gpu("attention", started.elapsed());
        }
        Some(output)
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
pub fn try_pooling(
    input: &[f32],
    in_frames: usize,
    out_frames: usize,
    channels: usize,
    kernel: usize,
    stride: usize,
    dilation: usize,
    output: &mut [f32],
) -> bool {
    let Some(expected) = out_frames.checked_mul(channels) else {
        return false;
    };
    if channels == 0
        || kernel == 0
        || out_frames == 0
        || input.len() != in_frames.saturating_mul(channels)
        || output.len() != expected
        || (out_frames as u64) * (channels as u64) * (kernel as u64) < MIN_POOL_MACS
        || !gpu_allowed()
    {
        return false;
    }
    let started = stats_enabled().then(Instant::now);
    let outcome = with_engine(true, |engine| {
        if !engine.fits_bytes(input.len().max(expected).saturating_mul(4)) {
            return Ok(((), true));
        }
        let kernel_handle = engine
            .pool_kernel
            .clone()
            .ok_or_else(|| "pooling shader was rejected".to_string())?;
        let params = u32_bytes(&[
            out_frames as u32,
            channels as u32,
            kernel as u32,
            stride as u32,
            dilation as u32,
            in_frames as u32,
            0,
            0,
        ]);
        let input_buffer = engine.upload_storage("engine pool input", input);
        let result = engine.launch_kernel(
            "engine pool",
            &kernel_handle,
            &params,
            &[input_buffer.clone()],
            expected,
            engine.linear_grid(expected)?,
            output,
        );
        engine.release(STORAGE_DST, input_buffer);
        result?;
        Ok(((), false))
    })
    .unwrap_or(None);
    if outcome.is_some() {
        if let Some(started) = started {
            record_gpu("pool", started.elapsed());
        }
        true
    } else {
        false
    }
}

/// One layer of a device-resident chain. The chain uploads the input once,
/// keeps every intermediate tensor in VRAM, and reads back only the result.
pub enum ChainOp<'a> {
    Affine {
        matrix: &'a DenseMatrix,
        bias: Option<&'a Arc<[f32]>>,
    },
    Unary {
        mode: u32,
        slope: f32,
    },
    Embedding {
        features: usize,
        entries: usize,
        weights: &'a Arc<[f32]>,
    },
    LayerNorm {
        channels: usize,
        epsilon: f32,
        gain: Option<&'a Arc<[f32]>>,
        bias: Option<&'a Arc<[f32]>>,
    },
    RmsNorm {
        channels: usize,
        epsilon: f32,
        gain: &'a Arc<[f32]>,
    },
    ChannelAffine {
        gain: &'a Arc<[f32]>,
        bias: &'a Arc<[f32]>,
    },
}

/// Resolves the output channel count of a chain, or `None` if any layer shape
/// is inconsistent and the caller must use the regular execution path.
pub fn chain_shape(ops: &[ChainOp<'_>], mut channels: usize) -> Option<usize> {
    if channels == 0 {
        return None;
    }
    for op in ops {
        channels = match op {
            ChainOp::Affine { matrix, .. } => {
                if matrix.columns() != channels || matrix.rows() == 0 {
                    return None;
                }
                matrix.rows()
            }
            ChainOp::Unary { .. } => channels,
            ChainOp::Embedding {
                features,
                entries,
                weights,
            } => {
                if channels != 1
                    || *features == 0
                    || *entries == 0
                    || weights.len() != features.checked_mul(*entries)?
                {
                    return None;
                }
                *features
            }
            ChainOp::LayerNorm {
                channels: width,
                epsilon,
                gain,
                bias,
            } => {
                if *width != channels
                    || !epsilon.is_finite()
                    || *epsilon < 0.0
                    || gain.is_some_and(|values| values.len() != channels)
                    || bias.is_some_and(|values| values.len() != channels)
                {
                    return None;
                }
                channels
            }
            ChainOp::RmsNorm {
                channels: width,
                epsilon,
                gain,
            } => {
                if *width != channels
                    || gain.len() != channels
                    || !epsilon.is_finite()
                    || *epsilon < 0.0
                {
                    return None;
                }
                channels
            }
            ChainOp::ChannelAffine { gain, bias } => {
                if gain.len() != channels || bias.len() != channels {
                    return None;
                }
                channels
            }
        };
    }
    Some(channels)
}

const GPU_TENSOR: wgpu::BufferUsages = wgpu::BufferUsages::STORAGE
    .union(wgpu::BufferUsages::COPY_DST)
    .union(wgpu::BufferUsages::COPY_SRC);

fn chain_tensor(
    engine: &mut EngineGpu,
    owned: &mut Vec<(wgpu::BufferUsages, wgpu::Buffer)>,
    elements: usize,
) -> Result<wgpu::Buffer, String> {
    let bytes = elements.max(1).saturating_mul(4);
    if !engine.fits_bytes(bytes) {
        return Err("chain tensor exceeds the GPU buffer limit".into());
    }
    let buffer = engine.acquire("engine chain tensor", GPU_TENSOR, bytes as u64);
    owned.push((GPU_TENSOR, buffer.clone()));
    Ok(buffer)
}

/// Executes a contiguous run of stateless layers with one upload, one submit
/// and one readback. Returns `true` when `output` was filled by the GPU.
pub fn try_chain(
    ops: &[ChainOp<'_>],
    input: &[f32],
    frames: usize,
    channels: usize,
    output: &mut [f32],
) -> bool {
    if ops.is_empty() || frames == 0 || channels == 0 || !gpu_allowed() {
        return false;
    }
    if frames.checked_mul(channels) != Some(input.len()) {
        return false;
    }
    let Some(out_channels) = chain_shape(ops, channels) else {
        return false;
    };
    if frames.checked_mul(out_channels) != Some(output.len()) {
        return false;
    }
    if frames.saturating_mul(channels.max(out_channels)) < CHAIN_MIN_ELEMS && ops.len() < 2 {
        return false;
    }
    let started = stats_enabled().then(Instant::now);
    let outcome = with_engine(true, |engine| {
        let mut owned: Vec<(wgpu::BufferUsages, wgpu::Buffer)> = Vec::new();
        let mut uniforms: Vec<wgpu::Buffer> = Vec::new();
        let mut dummies: Vec<(wgpu::BufferUsages, wgpu::Buffer)> = Vec::new();
        let result = (|| -> Result<(), String> {
            let mut encoder = engine
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("engine chain encoder"),
                });
            let mut current = chain_tensor(engine, &mut owned, input.len())?;
            engine.queue.write_buffer(&current, 0, &f32_bytes(input));
            let mut current_channels = channels;
            let mut op_index = 0usize;
            while op_index < ops.len() {
                let op = &ops[op_index];
                let elements = frames
                    .checked_mul(current_channels)
                    .ok_or_else(|| "chain shape overflow".to_string())?;
                match op {
                    ChainOp::Affine { matrix, bias } => {
                        let rows = matrix.rows();
                        let cols = matrix.columns();
                        if cols != current_channels {
                            return Err("chain affine shape mismatch".into());
                        }
                        let out_elements = frames
                            .checked_mul(rows)
                            .ok_or_else(|| "chain shape overflow".to_string())?;
                        let next = chain_tensor(engine, &mut owned, out_elements)?;
                        let weights = engine.matrix_buffer(matrix)?;
                        let bias_buffer = match bias {
                            Some(values) => engine.weight_buffer(8, Arc::clone(values))?,
                            None => {
                                let buffer = engine.upload_bias(None);
                                dummies.push((STORAGE_DST, buffer.clone()));
                                buffer
                            }
                        };
                        let fast = fast_tiles();
                        let plan = engine.gemm_plan(frames, rows, fast)?;
                        let params = engine.acquire("engine chain params", UNIFORM_DST, 32);
                        engine.queue.write_buffer(
                            &params,
                            0,
                            &u32_bytes(&[
                                frames as u32,
                                rows as u32,
                                cols as u32,
                                u32::from(bias.is_some()),
                                plan.tiles_x,
                                0,
                                0,
                                0,
                            ]),
                        );
                        uniforms.push(params.clone());
                        let kernel = Kernel {
                            pipeline: if fast { engine.gemm_pipeline.clone() } else { engine.gemm_pipeline_basic.clone() },
                            layout: if fast { engine.gemm_layout.clone() } else { engine.gemm_layout_basic.clone() },
                        };
                        engine.encode_kernel(
                            &mut encoder,
                            "engine chain gemm",
                            &kernel,
                            &[params, weights, current.clone(), bias_buffer, next.clone()],
                            plan.grid,
                        )?;
                        current = next;
                        current_channels = rows;
                    }
                    ChainOp::Unary { .. } => {
                        // Fuse a run of consecutive unary layers into one pass.
                        let mut modes = [0u32; 4];
                        let mut slopes = [0.0f32; 4];
                        let mut count = 0usize;
                        while count < 4
                            && let Some(ChainOp::Unary { mode, slope }) = ops.get(op_index + count)
                        {
                            modes[count] = *mode;
                            slopes[count] = *slope;
                            count += 1;
                        }
                        let next = chain_tensor(engine, &mut owned, elements)?;
                        let kernel = engine
                            .fused_unary
                            .clone()
                            .ok_or_else(|| "fused activation shader was rejected".to_string())?;
                        let params = engine.acquire("engine chain params", UNIFORM_DST, 48);
                        engine.queue.write_buffer(
                            &params,
                            0,
                            &u32_bytes(&[
                                elements as u32,
                                count as u32,
                                modes[0],
                                modes[1],
                                modes[2],
                                modes[3],
                                slopes[0].to_bits(),
                                slopes[1].to_bits(),
                                slopes[2].to_bits(),
                                slopes[3].to_bits(),
                                0,
                                0,
                            ]),
                        );
                        uniforms.push(params.clone());
                        engine.encode_kernel(
                            &mut encoder,
                            "engine chain fused unary",
                            &kernel,
                            &[params, current.clone(), next.clone()],
                            engine.linear_grid(elements)?,
                        )?;
                        current = next;
                        op_index += count;
                        continue;
                    }
                    ChainOp::Embedding {
                        features,
                        entries,
                        weights,
                    } => {
                        if current_channels != 1 {
                            return Err("chain embedding expects one channel".into());
                        }
                        let out_elements = frames
                            .checked_mul(*features)
                            .ok_or_else(|| "chain shape overflow".to_string())?;
                        let next = chain_tensor(engine, &mut owned, out_elements)?;
                        let kernel = engine
                            .embedding
                            .clone()
                            .ok_or_else(|| "embedding shader was rejected".to_string())?;
                        let weight_buffer = engine.weight_buffer(3, Arc::clone(weights))?;
                        let params = engine.acquire("engine chain params", UNIFORM_DST, 16);
                        engine.queue.write_buffer(
                            &params,
                            0,
                            &u32_bytes(&[
                                frames as u32,
                                *features as u32,
                                *entries as u32,
                                0,
                            ]),
                        );
                        uniforms.push(params.clone());
                        engine.encode_kernel(
                            &mut encoder,
                            "engine chain embedding",
                            &kernel,
                            &[params, weight_buffer, current.clone(), next.clone()],
                            engine.linear_grid(out_elements)?,
                        )?;
                        current = next;
                        current_channels = *features;
                    }
                    ChainOp::LayerNorm {
                        channels: width,
                        epsilon,
                        gain,
                        bias,
                    } => {
                        if *width != current_channels {
                            return Err("chain layer norm shape mismatch".into());
                        }
                        let next = chain_tensor(engine, &mut owned, elements)?;
                        let kernel = engine
                            .norm
                            .clone()
                            .ok_or_else(|| "normalization shader was rejected".to_string())?;
                        let gain_buffer = match gain {
                            Some(values) => engine.weight_buffer(4, Arc::clone(values))?,
                            None => {
                                let buffer = engine.upload_bias(None);
                                dummies.push((STORAGE_DST, buffer.clone()));
                                buffer
                            }
                        };
                        let bias_buffer = match bias {
                            Some(values) => engine.weight_buffer(5, Arc::clone(values))?,
                            None => {
                                let buffer = engine.upload_bias(None);
                                dummies.push((STORAGE_DST, buffer.clone()));
                                buffer
                            }
                        };
                        let flags = u32::from(gain.is_some()) | (u32::from(bias.is_some()) << 1);
                        let params = engine.acquire("engine chain params", UNIFORM_DST, 32);
                        engine.queue.write_buffer(
                            &params,
                            0,
                            &u32_bytes(&[
                                frames as u32,
                                current_channels as u32,
                                flags,
                                0,
                                epsilon.to_bits(),
                                0,
                                0,
                                0,
                            ]),
                        );
                        uniforms.push(params.clone());
                        engine.encode_kernel(
                            &mut encoder,
                            "engine chain layer norm",
                            &kernel,
                            &[params, current.clone(), gain_buffer, bias_buffer, next.clone()],
                            engine.linear_grid(frames)?,
                        )?;
                        current = next;
                    }
                    ChainOp::RmsNorm {
                        channels: width,
                        epsilon,
                        gain,
                    } => {
                        if *width != current_channels {
                            return Err("chain RMS norm shape mismatch".into());
                        }
                        let next = chain_tensor(engine, &mut owned, elements)?;
                        let kernel = engine
                            .norm
                            .clone()
                            .ok_or_else(|| "normalization shader was rejected".to_string())?;
                        let gain_buffer = engine.weight_buffer(4, Arc::clone(gain))?;
                        let bias_buffer = engine.upload_bias(None);
                        dummies.push((STORAGE_DST, bias_buffer.clone()));
                        let params = engine.acquire("engine chain params", UNIFORM_DST, 32);
                        engine.queue.write_buffer(
                            &params,
                            0,
                            &u32_bytes(&[
                                frames as u32,
                                current_channels as u32,
                                1,
                                1,
                                epsilon.to_bits(),
                                0,
                                0,
                                0,
                            ]),
                        );
                        uniforms.push(params.clone());
                        engine.encode_kernel(
                            &mut encoder,
                            "engine chain RMS norm",
                            &kernel,
                            &[params, current.clone(), gain_buffer, bias_buffer, next.clone()],
                            engine.linear_grid(frames)?,
                        )?;
                        current = next;
                    }
                    ChainOp::ChannelAffine { gain, bias } => {
                        if gain.len() != current_channels {
                            return Err("chain channel affine shape mismatch".into());
                        }
                        let next = chain_tensor(engine, &mut owned, elements)?;
                        let kernel = engine
                            .channel_affine
                            .clone()
                            .ok_or_else(|| "channel affine shader was rejected".to_string())?;
                        let gain_buffer = engine.weight_buffer(6, Arc::clone(gain))?;
                        let bias_buffer = engine.weight_buffer(7, Arc::clone(bias))?;
                        let params = engine.acquire("engine chain params", UNIFORM_DST, 16);
                        engine.queue.write_buffer(
                            &params,
                            0,
                            &u32_bytes(&[frames as u32, current_channels as u32, 0, 0]),
                        );
                        uniforms.push(params.clone());
                        engine.encode_kernel(
                            &mut encoder,
                            "engine chain channel affine",
                            &kernel,
                            &[params, current.clone(), gain_buffer, bias_buffer, next.clone()],
                            engine.linear_grid(elements)?,
                        )?;
                        current = next;
                    }
                }
                op_index += 1;
            }
            if current_channels != out_channels {
                return Err("chain output shape mismatch".into());
            }
            let out_bytes = (output.len().max(1) * 4) as u64;
            let staging = engine.acquire("engine chain readback", READBACK, out_bytes);
            encoder.copy_buffer_to_buffer(&current, 0, &staging, 0, out_bytes);
            engine.queue.submit(Some(encoder.finish()));
            let result = engine.map_read(&staging, output);
            engine.release(READBACK, staging);
            result
        })();
        for (usage, buffer) in owned {
            engine.release(usage, buffer);
        }
        for buffer in uniforms {
            engine.release(UNIFORM_DST, buffer);
        }
        for (usage, buffer) in dummies {
            engine.release(usage, buffer);
        }
        result?;
        Ok(((), false))
    })
    .unwrap_or(None);
    if outcome.is_some() {
        if let Some(started) = started {
            record_gpu("chain", started.elapsed());
        }
        true
    } else {
        false
    }
}

/// True when at least one operator has been computed on the GPU in this session.
pub fn gpu_active() -> bool {
    let guard = lock_cache();
    guard.engine.is_some() && guard.gpu_calls > 0
}

#[derive(Clone, Debug, Default)]
pub struct GpuCapabilities {
    pub adapter: String,
    pub backend: String,
    pub device_type: String,
    pub fp16_supported: bool,
    pub fp16_fast: bool,
    pub subgroup_size: u32,
    pub max_workgroup: u32,
    pub max_invocations: u32,
    pub path: String,
}

/// Enumerates real hardware adapters only; software rasterizers such as
/// llvmpipe, WARP and SwiftShader are never used for synthesis.
fn hardware_adapters() -> Vec<wgpu::Adapter> {
    let backends = engine_backends();
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    descriptor.backends = backends;
    let instance = wgpu::Instance::new(descriptor);
    block_on(instance.enumerate_adapters(backends))
        .into_iter()
        .filter(|adapter| AdapterChoice::from_info(&adapter.get_info()).is_hardware())
        .collect()
}

/// True when at least one real hardware adapter is available for synthesis.
pub fn hardware_adapter_available() -> bool {
    !hardware_adapters().is_empty()
}

/// Reports hardware capabilities of the adapter the engine will use and the
/// safe math path selected for it. The engine shaders use fp32 math; fp16 is
/// only marked fast when the device is a discrete Vulkan GPU, and the safe
/// fp32 path always matches the CPU reference.
pub fn capabilities() -> GpuCapabilities {
    let adapters = hardware_adapters();
    if adapters.is_empty() {
        return GpuCapabilities { path: "CPU only (no hardware graphics adapter)".into(), ..Default::default() };
    }
    let choices: Vec<AdapterChoice> = adapters.iter().map(|adapter| AdapterChoice::from_info(&adapter.get_info())).collect();
    let selection = lock_cache().selection.clone();
    let index = match resolve_device_selection(&selection, &choices) {
        DeviceSelection::Index(index) | DeviceSelection::Fallback { index, .. } => index,
        DeviceSelection::Automatic => preferred_fallback(&choices).unwrap_or(0),
    };
    let adapter = &adapters[index.min(adapters.len() - 1)];
    let info = adapter.get_info();
    let limits = adapter.limits();
    let fp16_supported = adapter.features().contains(wgpu::Features::SHADER_F16);
    let fp16_fast = fp16_supported
        && info.backend == wgpu::Backend::Vulkan
        && info.device_type == wgpu::DeviceType::DiscreteGpu;
    let path = if fp16_fast {
        "FP32 safe path (FP16 available; fp32 keeps exact CPU-equivalent results)".into()
    } else if fp16_supported {
        "FP32 safe path (FP16 supported but not selected as fast)".into()
    } else {
        "FP32 safe path (FP16 not supported)".into()
    };
    GpuCapabilities {
        adapter: format!("{} · {:?} · {}{}", info.name, info.backend, AdapterChoice::from_info(&info).label(), if fp16_supported { " · FP16" } else { "" }),
        backend: format!("{:?}", info.backend),
        device_type: format!("{:?}", info.device_type),
        fp16_supported,
        fp16_fast,
        subgroup_size: info.subgroup_max_size.max(info.subgroup_min_size).max(1),
        max_workgroup: limits.max_compute_workgroup_size_x.min(limits.max_compute_workgroup_size_y).min(limits.max_compute_workgroup_size_z),
        max_invocations: limits.max_compute_invocations_per_workgroup,
        path,
    }
}

/// Hardware adapters the synthesis engine can use, as Settings choices.
/// Enumerated once per session; Vulkan adapters stay separate from the UI's
/// DirectX 12 entries even when both describe the same physical GPU.
pub fn adapter_choices() -> Vec<AdapterChoice> {
    static CHOICES: OnceLock<Vec<AdapterChoice>> = OnceLock::new();
    CHOICES
        .get_or_init(|| {
            hardware_adapters()
                .iter()
                .map(|adapter| AdapterChoice::from_info(&adapter.get_info()))
                .collect()
        })
        .clone()
}

/// Labels of the hardware graphics adapters the engine can use, for the hardware info panel.
pub fn available_adapters() -> Vec<String> {
    let adapters = hardware_adapters();
    adapters
        .iter()
        .map(|adapter| {
            let info = adapter.get_info();
            format!("{} · {:?} · {}", info.name, info.backend, AdapterChoice::from_info(&info).label())
        })
        .collect()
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

/// Number of operator dispatches computed on the GPU in this session.
pub fn gpu_dispatch_count() -> u64 {
    lock_cache().gpu_calls
}

// ---------------------------------------------------------------------------
// Timing log (stderr only, opt-in with VOKALEDIT_SYNTH_LOG=1)
// ---------------------------------------------------------------------------

#[derive(Default)]
struct OpStat {
    gpu_calls: u64,
    cpu_calls: u64,
    gpu_time: Duration,
    cpu_time: Duration,
}

type OpStats = HashMap<&'static str, OpStat>;

fn stats_lock() -> std::sync::MutexGuard<'static, OpStats> {
    static STATS: OnceLock<Mutex<OpStats>> = OnceLock::new();
    STATS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// True when the engine timing log is enabled (`VOKALEDIT_SYNTH_LOG` is set).
pub fn log_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("VOKALEDIT_SYNTH_LOG").is_some())
}

/// Bench harness flag: collect op statistics even without the env var.
static FORCE_STATS: AtomicBool = AtomicBool::new(false);

pub fn stats_enabled() -> bool {
    log_enabled() || FORCE_STATS.load(Ordering::Relaxed)
}

/// Starts collecting op statistics for the built-in benchmark.
pub fn begin_stats() {
    FORCE_STATS.store(true, Ordering::Relaxed);
    stats_lock().clear();
}

pub fn end_stats() {
    FORCE_STATS.store(false, Ordering::Relaxed);
}

/// Returns one summary line per operator name: GPU calls/time and CPU calls/time.
pub fn stats_lines() -> Vec<String> {
    let stats = stats_lock();
    let mut keys: Vec<&'static str> = stats.keys().copied().collect();
    keys.sort_unstable();
    keys.into_iter()
        .map(|key| {
            let entry = &stats[key];
            format!(
                "{}: gpu={} ({:.2} ms) cpu={} ({:.2} ms)",
                key,
                entry.gpu_calls,
                entry.gpu_time.as_secs_f64() * 1000.0,
                entry.cpu_calls,
                entry.cpu_time.as_secs_f64() * 1000.0
            )
        })
        .collect()
}

pub fn record_gpu(op: &'static str, elapsed: Duration) {
    if !stats_enabled() {
        return;
    }
    let mut stats = stats_lock();
    let entry = stats.entry(op).or_default();
    entry.gpu_calls += 1;
    entry.gpu_time += elapsed;
}

pub fn record_cpu(op: &'static str, elapsed: Duration) {
    if !stats_enabled() {
        return;
    }
    let mut stats = stats_lock();
    let entry = stats.entry(op).or_default();
    entry.cpu_calls += 1;
    entry.cpu_time += elapsed;
}

/// Starts a new render timing session. Called at the start of one render.
pub fn begin_render() {
    if !stats_enabled() {
        return;
    }
    if !log_enabled() {
        // Bench runs own their own stats window; a render should not wipe it.
        return;
    }
    stats_lock().clear();
}

/// Prints the GPU/CPU op summary and stage timings for one render to stderr.
pub fn finish_render(
    duration_ms: f64,
    pitch_ms: f64,
    timbre_ms: f64,
    vocoder_ms: f64,
    visuals_ms: f64,
) {
    if !log_enabled() {
        return;
    }
    let stats = stats_lock();
    let mut gpu_calls = 0u64;
    let mut cpu_calls = 0u64;
    let mut gpu_time = Duration::ZERO;
    let mut cpu_time = Duration::ZERO;
    let mut ops: Vec<(&'static str, String)> = Vec::new();
    let mut keys: Vec<&'static str> = stats.keys().copied().collect();
    keys.sort_unstable();
    for key in keys {
        let entry = &stats[key];
        gpu_calls += entry.gpu_calls;
        cpu_calls += entry.cpu_calls;
        gpu_time += entry.gpu_time;
        cpu_time += entry.cpu_time;
        ops.push((
            key,
            format!(
                "gpu={} ({:.1} ms) cpu={} ({:.1} ms)",
                entry.gpu_calls,
                entry.gpu_time.as_secs_f64() * 1000.0,
                entry.cpu_calls,
                entry.cpu_time.as_secs_f64() * 1000.0
            ),
        ));
    }
    drop(stats);
    let total_ms = duration_ms + pitch_ms + timbre_ms + vocoder_ms + visuals_ms;
    let backend = engine_status();
    eprintln!(
        "[synth] backend: {backend} | ops: gpu={gpu_calls} ({:.1} ms) cpu={cpu_calls} ({:.1} ms)",
        gpu_time.as_secs_f64() * 1000.0,
        cpu_time.as_secs_f64() * 1000.0
    );
    for (key, text) in &ops {
        eprintln!("[synth]   {key}: {text}");
    }
    eprintln!(
        "[synth] stages ms: duration={duration_ms:.1} pitch={pitch_ms:.1} timbre={timbre_ms:.1} vocoder={vocoder_ms:.1} visuals={visuals_ms:.1} total={total_ms:.1}"
    );
}

#[cfg(test)]
mod tests;
