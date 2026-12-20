// Elementwise, gather, normalization, pooling and attention kernels for the
// VokalEdit synthesis engine. Each pipeline binds its own small param struct
// on binding 0, read-only inputs after it, and the output on the last binding.
// All kernels use the frame-major layout that the engine's CPU operators use.
// Long workloads use a flattened 1D/2D/3D grid so every dispatch dimension
// stays within the adapter's max_compute_workgroups_per_dimension.

fn linear_invocation(group: vec3<u32>, num: vec3<u32>, local_x: u32) -> u32 {
    let workgroup = group.x + num.x * (group.y + num.y * group.z);
    return workgroup * 64u + local_x;
}

// ---------------------------------------------------------------------------
// Elementwise activations: mode 0 identity, 1 relu, 2 sigmoid, 3 silu,
// 4 tanh, 5 leaky relu (with slope in the uniform).
// ---------------------------------------------------------------------------
struct UnaryParams {
    mode: u32,
    length: u32,
    slope: f32,
    pad: u32,
}
@group(0) @binding(0) var<uniform> unary_params: UnaryParams;
@group(0) @binding(1) var<storage, read> unary_input: array<f32>;
@group(0) @binding(2) var<storage, read_write> unary_output: array<f32>;

@compute @workgroup_size(64)
fn unary_main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) num: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
) {
    let index = linear_invocation(group, num, local.x);
    if (index >= unary_params.length) {
        return;
    }
    let x = unary_input[index];
    var y: f32;
    switch unary_params.mode {
        case 0u: {
            y = x;
        }
        case 1u: {
            y = max(x, 0.0);
        }
        case 2u: {
            y = 1.0 / (1.0 + exp(-x));
        }
        case 3u: {
            y = x / (1.0 + exp(-x));
        }
        case 4u: {
            y = tanh(x);
        }
        default: {
            if (x > 0.0) {
                y = x;
            } else {
                y = unary_params.slope * x;
            }
        }
    }
    unary_output[index] = y;
}

// ---------------------------------------------------------------------------
// Fused elementwise chain: applies up to four unary activations in one pass.
// The uniform stores modes m0..m3 and slopes s0..s3. count limits the chain.
// ---------------------------------------------------------------------------
struct FusedUnaryParams {
    length: u32,
    count: u32,
    m0: u32,
    m1: u32,
    m2: u32,
    m3: u32,
    s0: f32,
    s1: f32,
    s2: f32,
    s3: f32,
}
@group(0) @binding(0) var<uniform> fused_params: FusedUnaryParams;
@group(0) @binding(1) var<storage, read> fused_input: array<f32>;
@group(0) @binding(2) var<storage, read_write> fused_output: array<f32>;

fn apply_unary(value: f32, mode: u32, slope: f32) -> f32 {
    switch mode {
        case 0u: { return value; }
        case 1u: { return max(value, 0.0); }
        case 2u: { return 1.0 / (1.0 + exp(-value)); }
        case 3u: { return value / (1.0 + exp(-value)); }
        case 4u: { return tanh(value); }
        default: {
            if (value > 0.0) { return value; }
            return slope * value;
        }
    }
}

@compute @workgroup_size(64)
fn fused_unary_main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) num: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
) {
    let index = linear_invocation(group, num, local.x);
    if (index >= fused_params.length) {
        return;
    }
    var value = fused_input[index];
    if (fused_params.count >= 1u) { value = apply_unary(value, fused_params.m0, fused_params.s0); }
    if (fused_params.count >= 2u) { value = apply_unary(value, fused_params.m1, fused_params.s1); }
    if (fused_params.count >= 3u) { value = apply_unary(value, fused_params.m2, fused_params.s2); }
    if (fused_params.count >= 4u) { value = apply_unary(value, fused_params.m3, fused_params.s3); }
    fused_output[index] = value;
}

// ---------------------------------------------------------------------------
// Embedding gather: every index selects one row of weights.
// ---------------------------------------------------------------------------
struct EmbeddingParams {
    count: u32,
    features: u32,
    entries: u32,
    pad: u32,
}
@group(0) @binding(0) var<uniform> emb_params: EmbeddingParams;
@group(0) @binding(1) var<storage, read> emb_weights: array<f32>;
@group(0) @binding(2) var<storage, read> emb_indices: array<f32>;
@group(0) @binding(3) var<storage, read_write> emb_output: array<f32>;

@compute @workgroup_size(64)
fn embedding_main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) num: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
) {
    let index = linear_invocation(group, num, local.x);
    let total = emb_params.count * emb_params.features;
    if (index >= total) {
        return;
    }
    let row = index / emb_params.features;
    let feature = index % emb_params.features;
    var entry = i32(round(emb_indices[row]));
    let last = i32(emb_params.entries) - 1;
    entry = clamp(entry, 0, last);
    emb_output[index] = emb_weights[u32(entry) * emb_params.features + feature];
}

// ---------------------------------------------------------------------------
// Normalization: mode 0 layer norm (biased variance, optional gain and bias),
// mode 1 RMS norm (optional gain). One invocation per frame.
// ---------------------------------------------------------------------------
struct NormParams {
    frames: u32,
    channels: u32,
    flags: u32,
    mode: u32,
    epsilon: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
}
@group(0) @binding(0) var<uniform> norm_params: NormParams;
@group(0) @binding(1) var<storage, read> norm_input: array<f32>;
@group(0) @binding(2) var<storage, read> norm_gain: array<f32>;
@group(0) @binding(3) var<storage, read> norm_bias: array<f32>;
@group(0) @binding(4) var<storage, read_write> norm_output: array<f32>;

@compute @workgroup_size(64)
fn norm_main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) num: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
) {
    let frame = linear_invocation(group, num, local.x);
    if (frame >= norm_params.frames) {
        return;
    }
    let channels = norm_params.channels;
    let start = frame * channels;
    var sum: f32 = 0.0;
    var squares: f32 = 0.0;
    for (var c: u32 = 0u; c < channels; c = c + 1u) {
        let value = norm_input[start + c];
        sum = sum + value;
        squares = squares + value * value;
    }
    let inv = 1.0 / f32(channels);
    let has_gain = (norm_params.flags & 1u) != 0u;
    let has_bias = (norm_params.flags & 2u) != 0u;
    if (norm_params.mode == 0u) {
        let mean = sum * inv;
        let deviation = sqrt(max(squares * inv + norm_params.epsilon - mean * mean, 0.0));
        let rstd = 1.0 / deviation;
        for (var c: u32 = 0u; c < channels; c = c + 1u) {
            var value = (norm_input[start + c] - mean) * rstd;
            if (has_gain) {
                value = value * norm_gain[c];
            }
            if (has_bias) {
                value = value + norm_bias[c];
            }
            norm_output[start + c] = value;
        }
    } else {
        let rstd = 1.0 / sqrt(squares * inv + norm_params.epsilon);
        for (var c: u32 = 0u; c < channels; c = c + 1u) {
            var value = norm_input[start + c] * rstd;
            if (has_gain) {
                value = value * norm_gain[c];
            }
            norm_output[start + c] = value;
        }
    }
}

// ---------------------------------------------------------------------------
// Per-channel affine: out = in * gain[channel] + bias[channel].
// ---------------------------------------------------------------------------
struct ChannelParams {
    frames: u32,
    channels: u32,
    pad0: u32,
    pad1: u32,
}
@group(0) @binding(0) var<uniform> ch_params: ChannelParams;
@group(0) @binding(1) var<storage, read> ch_input: array<f32>;
@group(0) @binding(2) var<storage, read> ch_gain: array<f32>;
@group(0) @binding(3) var<storage, read> ch_bias: array<f32>;
@group(0) @binding(4) var<storage, read_write> ch_output: array<f32>;

@compute @workgroup_size(64)
fn channel_affine_main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) num: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
) {
    let index = linear_invocation(group, num, local.x);
    if (index >= ch_params.frames * ch_params.channels) {
        return;
    }
    let channel = index % ch_params.channels;
    ch_output[index] = ch_input[index] * ch_gain[channel] + ch_bias[channel];
}

// ---------------------------------------------------------------------------
// Row-wise softmax.
// ---------------------------------------------------------------------------
struct SoftmaxParams {
    rows: u32,
    cols: u32,
    pad0: u32,
    pad1: u32,
}
@group(0) @binding(0) var<uniform> sm_params: SoftmaxParams;
@group(0) @binding(1) var<storage, read> sm_input: array<f32>;
@group(0) @binding(2) var<storage, read_write> sm_output: array<f32>;

@compute @workgroup_size(64)
fn softmax_main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) num: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
) {
    let row = linear_invocation(group, num, local.x);
    if (row >= sm_params.rows) {
        return;
    }
    let cols = sm_params.cols;
    let start = row * cols;
    var maximum = sm_input[start];
    for (var c: u32 = 1u; c < cols; c = c + 1u) {
        maximum = max(maximum, sm_input[start + c]);
    }
    var total: f32 = 0.0;
    for (var c: u32 = 0u; c < cols; c = c + 1u) {
        total = total + exp(sm_input[start + c] - maximum);
    }
    let normalizer = maximum + log(total);
    for (var c: u32 = 0u; c < cols; c = c + 1u) {
        sm_output[start + c] = exp(sm_input[start + c] - normalizer);
    }
}

// ---------------------------------------------------------------------------
// Multi-head attention without relative positions, masks or penalties.
// One invocation per (query frame, head). Scores are recomputed rather than
// stored, so the whole attention op needs no scratch buffer.
// ---------------------------------------------------------------------------
struct AttentionParams {
    q_frames: u32,
    kv_frames: u32,
    heads: u32,
    key_channels: u32,
    value_channels: u32,
    scale: f32,
    pad0: f32,
    pad1: f32,
}
@group(0) @binding(0) var<uniform> att_params: AttentionParams;
@group(0) @binding(1) var<storage, read> att_query: array<f32>;
@group(0) @binding(2) var<storage, read> att_key: array<f32>;
@group(0) @binding(3) var<storage, read> att_value: array<f32>;
@group(0) @binding(4) var<storage, read_write> att_output: array<f32>;

fn attention_score(index: u32, head: u32, key_index: u32) -> f32 {
    let key_channels = att_params.key_channels;
    let key_width = att_params.heads * key_channels;
    let q_start = index * key_width + head * key_channels;
    let k_start = key_index * key_width + head * key_channels;
    var dot: f32 = 0.0;
    for (var c: u32 = 0u; c < key_channels; c = c + 1u) {
        dot = dot + att_query[q_start + c] * att_key[k_start + c];
    }
    return dot * att_params.scale;
}

@compute @workgroup_size(64)
fn attention_main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) num: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
) {
    let index = linear_invocation(group, num, local.x);
    if (index >= att_params.q_frames * att_params.heads) {
        return;
    }
    let q_frame = index / att_params.heads;
    let head = index % att_params.heads;
    var maximum: f32 = -3.402823e38;
    for (var k: u32 = 0u; k < att_params.kv_frames; k = k + 1u) {
        maximum = max(maximum, attention_score(q_frame, head, k));
    }
    var total: f32 = 0.0;
    for (var k: u32 = 0u; k < att_params.kv_frames; k = k + 1u) {
        total = total + exp(attention_score(q_frame, head, k) - maximum);
    }
    let value_channels = att_params.value_channels;
    let value_width = att_params.heads * value_channels;
    let out_start = q_frame * value_width + head * value_channels;
    for (var c: u32 = 0u; c < value_channels; c = c + 1u) {
        att_output[out_start + c] = 0.0;
    }
    for (var k: u32 = 0u; k < att_params.kv_frames; k = k + 1u) {
        let weight = exp(attention_score(q_frame, head, k) - maximum) / total;
        let v_start = k * value_width + head * value_channels;
        for (var c: u32 = 0u; c < value_channels; c = c + 1u) {
            att_output[out_start + c] = att_output[out_start + c] + weight * att_value[v_start + c];
        }
    }
}

// ---------------------------------------------------------------------------
// Average temporal pooling over a padded pending buffer.
// ---------------------------------------------------------------------------
struct PoolParams {
    out_frames: u32,
    channels: u32,
    kernel: u32,
    stride: u32,
    dilation: u32,
    in_frames: u32,
    pad0: u32,
    pad1: u32,
};
@group(0) @binding(0) var<uniform> pool_params: PoolParams;
@group(0) @binding(1) var<storage, read> pool_input: array<f32>;
@group(0) @binding(2) var<storage, read_write> pool_output: array<f32>;

@compute @workgroup_size(64)
fn pool_main(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) num: vec3<u32>,
    @builtin(local_invocation_id) local: vec3<u32>,
) {
    let index = linear_invocation(group, num, local.x);
    if (index >= pool_params.out_frames * pool_params.channels) {
        return;
    }
    let frame = index / pool_params.channels;
    let channel = index % pool_params.channels;
    var sum: f32 = 0.0;
    for (var tap: u32 = 0u; tap < pool_params.kernel; tap = tap + 1u) {
        let src = frame * pool_params.stride + tap * pool_params.dilation;
        if (src < pool_params.in_frames) {
            sum = sum + pool_input[src * pool_params.channels + channel];
        }
    }
    pool_output[index] = sum / f32(pool_params.kernel);
}
