// Whole GRU sequence in one workgroup (hidden size <= 256).
// One thread owns one hidden channel; all frames run in this dispatch with no
// CPU round trip. Layout matches the engine's six affine layers packed into one
// weight buffer: [w_ir | w_iu | w_ic | w_hr | w_hu | w_hc]
//   w_ir/w_iu/w_ic: row-major [hidden][in_channels]
//   w_hr/w_hu/w_hc: row-major [hidden][hidden]
// Biases are packed as [b_r | b_u | b_c_in | b_c_h], each of length hidden.
// The recurrent hidden state lives in workgroup shared memory between frames
// so both DX12 and Vulkan synchronize it with a workgroup barrier.

struct GruParams {
    in_channels: u32,
    hidden: u32,
    frames: u32,
    zero: u32,
};

@group(0) @binding(0) var<uniform> params: GruParams;
@group(0) @binding(1) var<storage, read> weights: array<f32>;
@group(0) @binding(2) var<storage, read> biases: array<f32>;
@group(0) @binding(3) var<storage, read> input: array<f32>;
@group(0) @binding(4) var<storage, read_write> hidden_buf: array<f32>;
@group(0) @binding(5) var<storage, read_write> output: array<f32>;

var<workgroup> hidden_shared: array<f32, 256>;

fn sigmoid(x: f32) -> f32 {
    return 1.0 / (1.0 + exp(-x));
}

@compute @workgroup_size(256)
fn main(@builtin(local_invocation_id) local: vec3<u32>) {
    let j = local.x;
    let hidden = params.hidden;
    let in_channels = params.in_channels;
    let valid_gate = j < hidden;
    let in_size = hidden * in_channels;
    let h_size = hidden * hidden;
    let off_ir = 0u;
    let off_iu = in_size;
    let off_ic = 2u * in_size;
    let off_hr = 3u * in_size;
    let off_hu = off_hr + h_size;
    let off_hc = off_hu + h_size;
    let b_reset = biases[j];
    let b_update = biases[hidden + j];
    let b_candidate_in = biases[2u * hidden + j];
    let b_candidate_h = biases[3u * hidden + j];
    if (valid_gate) {
        hidden_shared[j] = hidden_buf[j];
    }
    workgroupBarrier();
    for (var f: u32 = 0u; f < params.frames; f = f + 1u) {
        var new_value: f32 = 0.0;
        if (valid_gate) {
            var r: f32 = 0.0;
            var u: f32 = 0.0;
            var c_in: f32 = 0.0;
            var c_h: f32 = 0.0;
            if (params.zero != 0u) {
                r = sigmoid(b_reset);
                u = sigmoid(b_update);
                c_in = b_candidate_in;
                c_h = b_candidate_h;
            } else {
                let row_in = j * in_channels;
                let x_base = f * in_channels;
                for (var ic: u32 = 0u; ic < in_channels; ic = ic + 1u) {
                    let x = input[x_base + ic];
                    let w = row_in + ic;
                    r = r + weights[off_ir + w] * x;
                    u = u + weights[off_iu + w] * x;
                    c_in = c_in + weights[off_ic + w] * x;
                }
                let row_h = j * hidden;
                for (var k: u32 = 0u; k < hidden; k = k + 1u) {
                    let h = hidden_shared[k];
                    let w = row_h + k;
                    r = r + weights[off_hr + w] * h;
                    u = u + weights[off_hu + w] * h;
                    c_h = c_h + weights[off_hc + w] * h;
                }
                r = sigmoid(r + b_reset);
                u = sigmoid(u + b_update);
                c_h = c_h + b_candidate_h;
                c_in = c_in + b_candidate_in;
            }
            let candidate = tanh(c_h * r + c_in);
            let old = hidden_shared[j];
            new_value = old * u + candidate * (1.0 - u);
        }
        workgroupBarrier();
        if (valid_gate) {
            hidden_shared[j] = new_value;
            hidden_buf[j] = new_value;
            output[f * hidden + j] = new_value;
        }
        workgroupBarrier();
    }
}
