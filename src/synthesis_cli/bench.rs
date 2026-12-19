//! Built-in synthesis benchmark.
//!
//! Runs a fixed short render workload through the inference graph in three
//! modes so speed changes are comparable across releases:
//! - `cpu`: all layers on the CPU (GPU off).
//! - `hybrid`: each layer calls its operator and reads back its own output.
//! - `chained`: one device-resident chain, with the tensor staying in VRAM.
//!
//! It also times the standalone GPU kernels (attention, embedding, pooling,
//! softmax) against their CPU paths. Results are printed as JSON.

use rynthvx::synthesis::{
    gpu::{self, ChainOp},
    inference::{
        UnaryOperator,
        affine::Affine,
        matrix::DenseMatrix,
        ops::{
            attention_relative::{AttentionOptions, RelativeAttention},
            embedding::Embedding,
            normalization::{ChannelAffine, LayerNorm},
            parameterized::LeakyRelu,
            softmax,
        },
        pooling::PoolConfig,
    },
};
use serde_json::{Value, json};
use std::{sync::Arc, time::Instant};

const CHUNK_FRAMES: usize = 128;
const CHUNKS_PER_RUN: usize = 4;
const INPUT_CHANNELS: usize = 192;
const HIDDEN: usize = 384;

fn pseudo(seed: usize, len: usize, scale: f32) -> Vec<f32> {
    (0..len)
        .map(|index| {
            let value = ((index * 37 + seed * 101) % 211) as f32 / 211.0 - 0.5;
            value * scale
        })
        .collect()
}

struct GraphWorkload {
    affine1: Affine,
    affine2: Affine,
    affine3: Affine,
    layernorm: LayerNorm,
    chaffine: ChannelAffine,
    sigmoid: UnaryOperator,
    leaky: LeakyRelu,
    matrix1: DenseMatrix,
    matrix2: DenseMatrix,
    matrix3: DenseMatrix,
    bias1: Arc<[f32]>,
    bias2: Arc<[f32]>,
    bias3: Arc<[f32]>,
    ln_gain: Arc<[f32]>,
    ln_bias: Arc<[f32]>,
    gain: Arc<[f32]>,
    bias: Arc<[f32]>,
    input: Vec<f32>,
}

impl GraphWorkload {
    fn new() -> Result<Self, String> {
        let matrix1 = DenseMatrix::from_float(
            HIDDEN,
            INPUT_CHANNELS,
            Arc::from(pseudo(1, HIDDEN * INPUT_CHANNELS, 0.12)),
        )
        .map_err(|e| e.to_string())?;
        let matrix2 = DenseMatrix::from_float(
            HIDDEN,
            HIDDEN,
            Arc::from(pseudo(2, HIDDEN * HIDDEN, 0.08)),
        )
        .map_err(|e| e.to_string())?;
        let matrix3 = DenseMatrix::from_float(
            INPUT_CHANNELS,
            HIDDEN,
            Arc::from(pseudo(3, INPUT_CHANNELS * HIDDEN, 0.1)),
        )
        .map_err(|e| e.to_string())?;
        let bias1: Arc<[f32]> = Arc::from(pseudo(4, HIDDEN, 0.2));
        let bias2: Arc<[f32]> = Arc::from(pseudo(5, HIDDEN, 0.2));
        let bias3: Arc<[f32]> = Arc::from(pseudo(6, INPUT_CHANNELS, 0.2));
        let ln_gain: Arc<[f32]> = Arc::from(pseudo(7, HIDDEN, 1.0));
        let ln_bias: Arc<[f32]> = Arc::from(pseudo(8, HIDDEN, 0.1));
        let gain: Arc<[f32]> = Arc::from(pseudo(9, INPUT_CHANNELS, 1.0));
        let bias: Arc<[f32]> = Arc::from(pseudo(10, INPUT_CHANNELS, 0.1));
        let affine1 = Affine::new(matrix1.clone(), Some(Arc::clone(&bias1)))
            .map_err(|e| e.to_string())?;
        let affine2 = Affine::new(matrix2.clone(), Some(Arc::clone(&bias2)))
            .map_err(|e| e.to_string())?;
        let affine3 = Affine::new(matrix3.clone(), Some(Arc::clone(&bias3)))
            .map_err(|e| e.to_string())?;
        let layernorm = LayerNorm::new(
            HIDDEN,
            1e-5,
            Some(Arc::clone(&ln_gain)),
            Some(Arc::clone(&ln_bias)),
        )
        .map_err(|e| e.to_string())?;
        let chaffine =
            ChannelAffine::new(Arc::clone(&gain), Arc::clone(&bias)).map_err(|e| e.to_string())?;
        let leaky = LeakyRelu::new(0.1).map_err(|e| e.to_string())?;
        let input = pseudo(11, CHUNK_FRAMES * INPUT_CHANNELS, 1.0);
        Ok(Self {
            affine1,
            affine2,
            affine3,
            layernorm,
            chaffine,
            sigmoid: UnaryOperator::Sigmoid,
            leaky,
            matrix1,
            matrix2,
            matrix3,
            bias1,
            bias2,
            bias3,
            ln_gain,
            ln_bias,
            gain,
            bias,
            input,
        })
    }

    fn chain_ops(&self) -> [ChainOp<'_>; 7] {
        [
            ChainOp::Affine {
                matrix: &self.matrix1,
                bias: Some(&self.bias1),
            },
            ChainOp::Unary {
                mode: 5,
                slope: self.leaky.negative_slope(),
            },
            ChainOp::Affine {
                matrix: &self.matrix2,
                bias: Some(&self.bias2),
            },
            ChainOp::Unary {
                mode: 2,
                slope: 0.0,
            },
            ChainOp::LayerNorm {
                channels: HIDDEN,
                epsilon: 1e-5,
                gain: Some(&self.ln_gain),
                bias: Some(&self.ln_bias),
            },
            ChainOp::Affine {
                matrix: &self.matrix3,
                bias: Some(&self.bias3),
            },
            ChainOp::ChannelAffine {
                gain: &self.gain,
                bias: &self.bias,
            },
        ]
    }

    /// Runs the graph operator by operator (CPU or per-layer GPU hooks).
    fn run_layers(&self) -> Result<Vec<f32>, String> {
        let frames = CHUNK_FRAMES;
        let mut hidden = vec![0.0f32; frames * HIDDEN];
        self.affine1
            .execute_batch(&self.input, &mut hidden, frames)
            .map_err(|e| e.to_string())?;
        let mut activated = vec![0.0f32; hidden.len()];
        self.leaky
            .execute(&hidden, &mut activated)
            .map_err(|e| e.to_string())?;
        let mut hidden2 = vec![0.0f32; frames * HIDDEN];
        self.affine2
            .execute_batch(&activated, &mut hidden2, frames)
            .map_err(|e| e.to_string())?;
        self.sigmoid
            .execute(&hidden2, &mut activated)
            .map_err(|e| e.to_string())?;
        self.layernorm
            .execute_batch(&activated, &mut hidden, frames)
            .map_err(|e| e.to_string())?;
        let mut out = vec![0.0f32; frames * INPUT_CHANNELS];
        self.affine3
            .execute_batch(&hidden, &mut out, frames)
            .map_err(|e| e.to_string())?;
        self.chaffine
            .execute_batch(&out, &mut activated[..out.len()], frames)
            .map_err(|e| e.to_string())?;
        Ok(activated[..out.len()].to_vec())
    }

    fn run_duration(&self) -> Result<(), String> {
        let frames = CHUNK_FRAMES;
        let mut hidden = vec![0.0f32; frames * HIDDEN];
        self.affine1.execute_batch(&self.input, &mut hidden, frames).map_err(|e| e.to_string())?;
        std::hint::black_box(hidden.len());
        Ok(())
    }

    fn run_acoustic(&self) -> Result<(), String> {
        let frames = CHUNK_FRAMES;
        let mut hidden = vec![0.0f32; frames * HIDDEN];
        let mut activated = vec![0.0f32; frames * HIDDEN];
        self.affine1.execute_batch(&self.input, &mut hidden, frames).map_err(|e| e.to_string())?;
        self.affine2.execute_batch(&hidden, &mut activated, frames).map_err(|e| e.to_string())?;
        self.sigmoid.execute(&activated, &mut hidden).map_err(|e| e.to_string())?;
        self.layernorm.execute_batch(&hidden, &mut activated, frames).map_err(|e| e.to_string())?;
        std::hint::black_box(activated.len());
        Ok(())
    }

    fn run_f0(&self) -> Result<(), String> {
        let frames = CHUNK_FRAMES;
        let hidden = vec![0.0f32; frames * HIDDEN];
        let mut out = vec![0.0f32; frames * INPUT_CHANNELS];
        self.affine3.execute_batch(&hidden, &mut out, frames).map_err(|e| e.to_string())?;
        std::hint::black_box(out.len());
        Ok(())
    }

    fn run_vocoder(&self) -> Result<(), String> {
        let frames = CHUNK_FRAMES;
        let input = vec![0.0f32; frames * INPUT_CHANNELS];
        let mut out = vec![0.0f32; frames * INPUT_CHANNELS];
        self.chaffine.execute_batch(&input, &mut out, frames).map_err(|e| e.to_string())?;
        std::hint::black_box(out.len());
        Ok(())
    }

    fn run_chained(&self) -> Option<Vec<f32>> {
        let frames = CHUNK_FRAMES;
        let mut out = vec![0.0f32; frames * INPUT_CHANNELS];
        if gpu::try_chain(
            &self.chain_ops(),
            &self.input,
            frames,
            INPUT_CHANNELS,
            &mut out,
        ) {
            Some(out)
        } else {
            None
        }
    }
}

fn run_stage(
    runs: usize,
    chunks: usize,
    mut work: impl FnMut() -> Result<(), String>,
) -> Result<Value, String> {
    gpu::begin_stats();
    let started = Instant::now();
    for _ in 0..runs {
        for _ in 0..chunks {
            work()?;
        }
    }
    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
    let (gpu_calls, cpu_calls, gpu_ms, cpu_ms) = gpu::stats_totals();
    let ops = gpu::stats_lines();
    gpu::end_stats();
    Ok(json!({
        "total_ms": total_ms,
        "gpu_calls": gpu_calls,
        "cpu_calls": cpu_calls,
        "gpu_ms": gpu_ms,
        "cpu_ms": cpu_ms,
        "ops": ops,
    }))
}

pub fn run(runs: usize) -> Result<Value, String> {
    let runs = runs.max(1);
    let graph = GraphWorkload::new()?;
    let chunks = CHUNKS_PER_RUN;

    // Graph: CPU, hybrid per-layer GPU, and device-resident chain.
    gpu::set_cpu_only(true);
    let graph_cpu = run_stage(runs, chunks, || {
        graph.run_layers().map(|_| ())
    })?;
    gpu::set_cpu_only(false);
    let graph_hybrid = run_stage(runs, chunks, || {
        graph.run_layers().map(|_| ())
    })?;
    let graph_chain = run_stage(runs, chunks, || {
        graph
            .run_chained()
            .map(|_| ())
            .ok_or_else(|| "GPU chain unavailable or rejected".to_string())
    });
    let graph_chain = match graph_chain {
        Ok(value) => value,
        Err(_) => json!({"unavailable": true}),
    };

    // Measure each synthesis stage separately on the CPU path and name the slowest.
    gpu::set_cpu_only(true);
    let mut stage_times: Vec<(&str, f64)> = Vec::new();
    for (name, stage) in [
        ("duration", 0u8),
        ("acoustic", 1u8),
        ("f0", 2u8),
        ("vocoder", 3u8),
    ] {
        let started = Instant::now();
        for _ in 0..runs {
            for _ in 0..chunks {
                match stage {
                    0 => graph.run_duration()?,
                    1 => graph.run_acoustic()?,
                    2 => graph.run_f0()?,
                    _ => graph.run_vocoder()?,
                }
            }
        }
        stage_times.push((name, started.elapsed().as_secs_f64() * 1000.0));
    }
    let slowest = stage_times
        .iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(name, _)| *name)
        .unwrap_or("none");

    // Standalone GPU kernels against their CPU paths.
    let attention = RelativeAttention::new(None, None).map_err(|e| e.to_string())?;
    let q_frames = 64usize;
    let kv_frames = 256usize;
    let heads = 4usize;
    let key_channels = 48usize;
    let value_channels = 32usize;
    let query = pseudo(20, q_frames * heads * key_channels, 1.0);
    let key = pseudo(21, kv_frames * heads * key_channels, 1.0);
    let value = pseudo(22, kv_frames * heads * value_channels, 1.0);
    gpu::set_cpu_only(true);
    let attention_cpu = run_stage(runs, 1, || {
        attention
            .execute(
                &query,
                &key,
                &value,
                heads,
                key_channels,
                value_channels,
                AttentionOptions::default(),
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    })?;
    gpu::set_cpu_only(false);
    let attention_gpu = run_stage(runs, 1, || {
        attention
            .execute(
                &query,
                &key,
                &value,
                heads,
                key_channels,
                value_channels,
                AttentionOptions::default(),
            )
            .map(|_| ())
            .map_err(|e| e.to_string())
    })?;

    let embed_features = 256usize;
    let embed_entries = 512usize;
    let embedding = Embedding::new(
        &DenseMatrix::from_float(
            embed_features,
            embed_entries,
            Arc::from(pseudo(30, embed_features * embed_entries, 0.5)),
        )
        .map_err(|e| e.to_string())?,
    );
    let indices: Vec<f32> = (0..CHUNK_FRAMES)
        .map(|i| ((i * 13 + 7) % embed_entries) as f32)
        .collect();
    let mut embed_out = vec![0.0f32; indices.len() * embed_features];
    gpu::set_cpu_only(true);
    let embedding_cpu = run_stage(runs, 1, || {
        embedding
            .execute(&indices, &mut embed_out)
            .map_err(|e| e.to_string())
    })?;
    gpu::set_cpu_only(false);
    let embedding_gpu = run_stage(runs, 1, || {
        embedding
            .execute(&indices, &mut embed_out)
            .map_err(|e| e.to_string())
    })?;

    let pool_channels = 128usize;
    let pool_frames = 128usize;
    let pool_config = PoolConfig {
        kernel: 5,
        stride: 2,
        dilation: 1,
        left_padding: 2,
        right_padding: 2,
    };
    let pool_input = pseudo(40, pool_frames * pool_channels, 1.0);
    gpu::set_cpu_only(true);
    let pooling_cpu = run_stage(runs, 1, || {
        pool_config
            .execute(&pool_input, pool_channels)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })?;
    gpu::set_cpu_only(false);
    let pooling_gpu = run_stage(runs, 1, || {
        pool_config
            .execute(&pool_input, pool_channels)
            .map(|_| ())
            .map_err(|e| e.to_string())
    })?;

    let softmax_rows = 128usize;
    let softmax_cols = 128usize;
    let softmax_input = pseudo(50, softmax_rows * softmax_cols, 4.0);
    let mut softmax_out = vec![0.0f32; softmax_input.len()];
    gpu::set_cpu_only(true);
    let softmax_cpu = run_stage(runs, 1, || {
        softmax_out.copy_from_slice(&softmax_input);
        for row in softmax_out.chunks_exact_mut(softmax_cols) {
            softmax::execute(row).map_err(|e| e.to_string())?;
        }
        Ok(())
    })?;
    gpu::set_cpu_only(false);
    let softmax_gpu = run_stage(runs, 1, || {
        if gpu::try_softmax(softmax_rows, softmax_cols, &softmax_input, &mut softmax_out) {
            Ok(())
        } else {
            Err("softmax GPU kernel unavailable".to_string())
        }
    })
    .unwrap_or_else(|_| json!({"unavailable": true}));

    gpu::set_cpu_only(false);
    let backend = gpu::engine_status();
    let number = |value: &Value, key: &str| value.get(key).and_then(Value::as_f64);
    let speedup = |base: &Value, fast: &Value| match (number(base, "total_ms"), number(fast, "total_ms")) {
        (Some(base), Some(fast)) if fast > 0.0 => json!((base / fast * 100.0).round() / 100.0),
        _ => Value::Null,
    };
    Ok(json!({
        "schema": 1,
        "benchmark": "short synthetic synthesis graph",
        "backend": backend,
        "runs": runs,
        "chunks_per_run": chunks,
        "frames_per_chunk": CHUNK_FRAMES,
        "graph": {
            "cpu": graph_cpu,
            "hybrid_gpu": graph_hybrid,
            "device_chain": graph_chain,
            "chain_speedup_vs_hybrid": speedup(&graph_hybrid, &graph_chain),
            "chain_speedup_vs_cpu": speedup(&graph_cpu, &graph_chain),
        },
        "stages": {
            "duration_ms": stage_times[0].1,
            "acoustic_ms": stage_times[1].1,
            "f0_ms": stage_times[2].1,
            "vocoder_ms": stage_times[3].1,
            "slowest": slowest,
        },
        "kernels": {
            "attention": {"cpu": attention_cpu, "gpu": attention_gpu, "speedup": speedup(&attention_cpu, &attention_gpu)},
            "embedding": {"cpu": embedding_cpu, "gpu": embedding_gpu, "speedup": speedup(&embedding_cpu, &embedding_gpu)},
            "pooling": {"cpu": pooling_cpu, "gpu": pooling_gpu, "speedup": speedup(&pooling_cpu, &pooling_gpu)},
            "softmax": {"cpu": softmax_cpu, "gpu": softmax_gpu, "speedup": speedup(&softmax_cpu, &softmax_gpu)},
        },
    }))
}
