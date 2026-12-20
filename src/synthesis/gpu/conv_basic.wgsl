// Basic 1D convolution: one output element per thread.
// Kept as a comparison profile for the Neural Engine Tuner.

struct ConvParams {
    out_frames: u32,
    out_channels: u32,
    in_channels: u32,
    kernel: u32,
    stride: u32,
    dilation: u32,
    in_frames: u32,
    block_length: u32,
    mode: u32,
    has_bias: u32,
    start_frame: u32,
    tiles_x: u32,
};

@group(0) @binding(0) var<uniform> params: ConvParams;
@group(0) @binding(1) var<storage, read> weights: array<f32>;
@group(0) @binding(2) var<storage, read> input: array<f32>;
@group(0) @binding(3) var<storage, read> bias: array<f32>;
@group(0) @binding(4) var<storage, read_write> output: array<f32>;

@compute @workgroup_size(8, 8)
fn main(
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) num: vec3<u32>,
) {
    let tile = group.x + num.x * (group.y + num.y * group.z);
    let tiles_x = max(params.tiles_x, 1u);
    let group_x = tile % tiles_x;
    let group_y = tile / tiles_x;
    let frame = group_x * 8u + local.x;
    let oc = group_y * 8u + local.y;
    if (frame >= params.out_frames || oc >= params.out_channels) {
        return;
    }
    let out_block = oc / 8u;
    let lane = oc % 8u;
    let base = out_block * params.block_length + lane;
    let tap_stride = params.in_channels * 8u;
    var sum: f32 = 0.0;

    if (params.mode == 0u) {
        for (var tap: u32 = 0u; tap < params.kernel; tap = tap + 1u) {
            let src_frame = frame * params.stride + tap * params.dilation;
            if (src_frame >= params.in_frames) {
                continue;
            }
            let w_tap = base + tap * tap_stride;
            let x_base = src_frame * params.in_channels;
            for (var ic: u32 = 0u; ic < params.in_channels; ic = ic + 1u) {
                sum = sum + input[x_base + ic] * weights[w_tap + ic * 8u];
            }
        }
    } else {
        let abs_out = params.start_frame + frame;
        for (var tap: u32 = 0u; tap < params.kernel; tap = tap + 1u) {
            let delta = tap * params.dilation;
            if (abs_out < delta) {
                continue;
            }
            let numerator = abs_out - delta;
            if (numerator % params.stride != 0u) {
                continue;
            }
            let src = numerator / params.stride;
            if (src >= params.in_frames) {
                continue;
            }
            let w_tap = base + tap * tap_stride;
            let x_base = src * params.in_channels;
            for (var ic: u32 = 0u; ic < params.in_channels; ic = ic + 1u) {
                sum = sum + input[x_base + ic] * weights[w_tap + ic * 8u];
            }
        }
    }

    if (params.has_bias != 0u) {
        sum = sum + bias[oc];
    }
    output[frame * params.out_channels + oc] = sum;
}
