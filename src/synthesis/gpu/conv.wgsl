// 1D convolution over frames (mode 0) and transposed convolution gather (mode 1).
// Packed weight layout:
//   weights[(oc / 8) * block_length + tap * in_channels * 8 + ic * 8 + (oc % 8)]
// Each thread computes one frame for a full block of 8 output channels. Every
// input sample is loaded once and feeds 8 multiply-accumulates, which cuts
// global input traffic by 8x compared with one-output-per-thread kernels.
// mode 0: input holds padded pending frames; output frame j reads
//   input[(j * stride + tap * dilation) * in_channels + ic], skipping past in_frames.
// mode 1: output frame j is absolute frame start_frame + j, gathered from
//   input[src] where src * stride + tap * dilation = abs_frame.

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
    // local.x selects the 8-channel output block; local.y selects the frame.
    let tile = group.x + num.x * (group.y + num.y * group.z);
    let tiles_x = max(params.tiles_x, 1u);
    let group_x = tile % tiles_x;
    let group_y = tile / tiles_x;
    let out_block = group_x * 8u + local.x;
    let frame = group_y * 8u + local.y;
    let first_oc = out_block * 8u;
    if (frame >= params.out_frames || first_oc >= params.out_channels) {
        return;
    }
    let out_channels = params.out_channels;
    let in_channels = params.in_channels;
    let base = out_block * params.block_length;
    let tap_stride = in_channels * 8u;

    var acc: array<f32, 8> = array<f32, 8>(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0);

    if (params.mode == 0u) {
        for (var tap: u32 = 0u; tap < params.kernel; tap = tap + 1u) {
            let src_frame = frame * params.stride + tap * params.dilation;
            if (src_frame >= params.in_frames) {
                continue;
            }
            let w_tap = base + tap * tap_stride;
            let x_base = src_frame * in_channels;
            for (var ic: u32 = 0u; ic < in_channels; ic = ic + 1u) {
                let x = input[x_base + ic];
                let wb = w_tap + ic * 8u;
                for (var l: u32 = 0u; l < 8u; l = l + 1u) {
                    acc[l] = acc[l] + x * weights[wb + l];
                }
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
            let x_base = src * in_channels;
            for (var ic: u32 = 0u; ic < in_channels; ic = ic + 1u) {
                let x = input[x_base + ic];
                let wb = w_tap + ic * 8u;
                for (var l: u32 = 0u; l < 8u; l = l + 1u) {
                    acc[l] = acc[l] + x * weights[wb + l];
                }
            }
        }
    }

    for (var l: u32 = 0u; l < 8u; l = l + 1u) {
        let oc = first_oc + l;
        if (oc >= out_channels) {
            break;
        }
        var value = acc[l];
        if (params.has_bias != 0u) {
            value = value + bias[oc];
        }
        output[frame * out_channels + oc] = value;
    }
}
