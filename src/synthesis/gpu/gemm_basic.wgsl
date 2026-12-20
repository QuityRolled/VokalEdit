// Basic 16x16 tiled dense affine layer (one output per thread).
// Kept as a comparison profile for the Neural Engine Tuner.

const TILE: u32 = 16u;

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

var<workgroup> tile_x: array<f32, 256>;
var<workgroup> tile_w: array<f32, 256>;

@compute @workgroup_size(16, 16)
fn main(
    @builtin(local_invocation_id) local: vec3<u32>,
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(num_workgroups) num: vec3<u32>,
) {
    let lx = local.x;
    let ly = local.y;
    let tile = group.x + num.x * (group.y + num.y * group.z);
    let tiles_x = max(params.tiles_x, 1u);
    let group_x = tile % tiles_x;
    let group_y = tile / tiles_x;
    let frame = group_x * TILE + lx;
    let row = group_y * TILE + ly;
    let cols = params.cols;
    let frames = params.frames;
    let rows = params.rows;

    var sum: f32 = 0.0;
    var k0: u32 = 0u;
    loop {
        if (k0 >= cols) {
            break;
        }
        let k_x = k0 + ly;
        var xv: f32 = 0.0;
        if (frame < frames && k_x < cols) {
            xv = input[frame * cols + k_x];
        }
        tile_x[ly * TILE + lx] = xv;

        let k_w = k0 + lx;
        var wv: f32 = 0.0;
        if (row < rows && k_w < cols) {
            wv = weights[row * cols + k_w];
        }
        tile_w[lx * TILE + ly] = wv;

        workgroupBarrier();
        for (var kk: u32 = 0u; kk < TILE; kk = kk + 1u) {
            sum = sum + tile_x[kk * TILE + lx] * tile_w[kk * TILE + ly];
        }
        workgroupBarrier();
        k0 = k0 + TILE;
    }

    if (frame < frames && row < rows) {
        if (params.has_bias != 0u) {
            sum = sum + bias[row];
        }
        output[frame * rows + row] = sum;
    }
}
