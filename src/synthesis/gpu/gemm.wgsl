// Dense affine layer on the GPU: Y[frame, row] = sum_k X[frame, k] * W[row, k] + bias[row]
// Weights and input are row-major f32 arrays; one invocation computes one output element.

struct Params {
    frames: u32,
    rows: u32,
    cols: u32,
    has_bias: u32,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> weights: array<f32>;
@group(0) @binding(2) var<storage, read> input: array<f32>;
@group(0) @binding(3) var<storage, read> bias: array<f32>;
@group(0) @binding(4) var<storage, read_write> output: array<f32>;

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let frame = id.x;
    let row = id.y;
    if (frame >= params.frames || row >= params.rows) {
        return;
    }
    let cols = params.cols;
    let w_base = row * cols;
    let x_base = frame * cols;
    var sum: f32 = 0.0;
    for (var k: u32 = 0u; k < cols; k = k + 1u) {
        sum = sum + input[x_base + k] * weights[w_base + k];
    }
    if (params.has_bias != 0u) {
        sum = sum + bias[row];
    }
    output[frame * params.rows + row] = sum;
}
