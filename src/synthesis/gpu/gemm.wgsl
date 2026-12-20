// Tiled dense affine layer on the GPU (tuned 32x32 tile, 8x8 workgroup):
// Y[frame, row] = sum_k X[frame, k] * W[row, k] + bias[row]
// Each thread computes a 4x4 register block. The workgroup stages a 32x32
// tile of X and a 32x32 tile of W in shared memory per K step, so every
// loaded value feeds 16 multiply-accumulates instead of 4.

const TILE: u32 = 32u;

struct Params {
    frames: u32,
    rows: u32,
    cols: u32,
    has_bias: u32,
    tiles_x: u32,
};

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> weights: array<f32>;
@group(0) @binding(2) var<storage, read> input: array<f32>;
@group(0) @binding(3) var<storage, read> bias: array<f32>;
@group(0) @binding(4) var<storage, read_write> output: array<f32>;

var<workgroup> tile_x: array<f32, 1024>;
var<workgroup> tile_w: array<f32, 1024>;

@compute @workgroup_size(8, 8)
fn main(
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) num: vec3<u32>,
) {
    let lx = local.x;
    let ly = local.y;
    let tid = ly * 8u + lx;
    let tile = group.x + num.x * (group.y + num.y * group.z);
    let tiles_x = max(params.tiles_x, 1u);
    let group_x = tile % tiles_x;
    let group_y = tile / tiles_x;
    let cols = params.cols;
    let frames = params.frames;
    let rows = params.rows;

    var acc: array<f32, 16> = array<f32, 16>(
        0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0,
        0.0, 0.0, 0.0, 0.0,
    );

    var k0: u32 = 0u;
    loop {
        if (k0 >= cols) {
            break;
        }
        for (var step: u32 = 0u; step < 16u; step = step + 1u) {
            let idx = tid + step * 64u;
            let row_in_tile = idx / TILE;
            let kk = idx % TILE;
            let k = k0 + kk;

            let frame = group_x * TILE + row_in_tile;
            var xv: f32 = 0.0;
            if (frame < frames && k < cols) {
                xv = input[frame * cols + k];
            }
            tile_x[row_in_tile * TILE + kk] = xv;

            let row = group_y * TILE + row_in_tile;
            var wv: f32 = 0.0;
            if (row < rows && k < cols) {
                wv = weights[row * cols + k];
            }
            tile_w[row_in_tile * TILE + kk] = wv;
        }
        workgroupBarrier();

        let x_base = lx * 4u;
        let w_base = ly * 4u;
        for (var kk: u32 = 0u; kk < TILE; kk = kk + 1u) {
            let x0 = tile_x[(x_base + 0u) * TILE + kk];
            let x1 = tile_x[(x_base + 1u) * TILE + kk];
            let x2 = tile_x[(x_base + 2u) * TILE + kk];
            let x3 = tile_x[(x_base + 3u) * TILE + kk];
            let w0 = tile_w[(w_base + 0u) * TILE + kk];
            let w1 = tile_w[(w_base + 1u) * TILE + kk];
            let w2 = tile_w[(w_base + 2u) * TILE + kk];
            let w3 = tile_w[(w_base + 3u) * TILE + kk];
            acc[0] = acc[0] + x0 * w0;
            acc[1] = acc[1] + x0 * w1;
            acc[2] = acc[2] + x0 * w2;
            acc[3] = acc[3] + x0 * w3;
            acc[4] = acc[4] + x1 * w0;
            acc[5] = acc[5] + x1 * w1;
            acc[6] = acc[6] + x1 * w2;
            acc[7] = acc[7] + x1 * w3;
            acc[8] = acc[8] + x2 * w0;
            acc[9] = acc[9] + x2 * w1;
            acc[10] = acc[10] + x2 * w2;
            acc[11] = acc[11] + x2 * w3;
            acc[12] = acc[12] + x3 * w0;
            acc[13] = acc[13] + x3 * w1;
            acc[14] = acc[14] + x3 * w2;
            acc[15] = acc[15] + x3 * w3;
        }
        workgroupBarrier();
        k0 = k0 + TILE;
    }

    let frame_base = group_x * TILE + lx * 4u;
    let row_base = group_y * TILE + ly * 4u;
    for (var j: u32 = 0u; j < 4u; j = j + 1u) {
        let row = row_base + j;
        if (row >= rows) {
            continue;
        }
        var b: f32 = 0.0;
        if (params.has_bias != 0u) {
            b = bias[row];
        }
        for (var i: u32 = 0u; i < 4u; i = i + 1u) {
            let frame = frame_base + i;
            if (frame < frames) {
                output[frame * rows + row] = acc[i * 4u + j] + b;
            }
        }
    }
}
