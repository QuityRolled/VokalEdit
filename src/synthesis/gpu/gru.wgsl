// GRU recurrence stage. The input projections (three gates over all frames)
// run first as a parallel GEMM on the GPU, which gives the gates buffer
// [frames][3 * hidden] (reset, update, candidate input). This shader then runs
// the sequential hidden recurrence in one workgroup and keeps the hidden state
// in shared memory between frames.
//
// Packed weights layout: [w_ir | w_iu | w_ic | w_hr | w_hu | w_hc]
//   w_ir/w_iu/w_ic: row-major [hidden][in_channels]
//   w_hr/w_hu/w_hc: row-major [hidden][hidden]
// Packed biases layout: [b_r | b_u | b_c_in | b_c_h], each length hidden.
// The gates buffer already includes b_r, b_u and b_c_in.

struct GruParams {
    in_channels: u32,
    hidden: u32,
    frames: u32,
    zero: u32,
};

@group(0) @binding(0) var<uniform> params: GruParams;
@group(0) @binding(1) var<storage, read> weights: array<f32>;
@group(0) @binding(2) var<storage, read> biases: array<f32>;
@group(0) @binding(3) var<storage, read> gates: array<f32>;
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
    let valid_gate = j < hidden;
    let in_size = hidden * params.in_channels;
    let h_size = hidden * hidden;
    let off_hr = 3u * in_size;
    let off_hu = off_hr + h_size;
    let off_hc = off_hu + h_size;
    let gate_stride = 3u * hidden;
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
            var r: f32 = b_reset;
            var u: f32 = b_update;
            var c_in: f32 = b_candidate_in;
            var c_h: f32 = b_candidate_h;
            if (params.zero == 0u) {
                let gate_base = f * gate_stride;
                r = gates[gate_base + j];
                u = gates[gate_base + hidden + j];
                c_in = gates[gate_base + 2u * hidden + j];
                let row_h = j * hidden;
                for (var k: u32 = 0u; k < hidden; k = k + 1u) {
                    let h = hidden_shared[k];
                    let w = row_h + k;
                    r = r + weights[off_hr + w] * h;
                    u = u + weights[off_hu + w] * h;
                    c_h = c_h + weights[off_hc + w] * h;
                }
            }
            r = sigmoid(r);
            u = sigmoid(u);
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
