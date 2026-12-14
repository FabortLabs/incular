// One 8×8 tile per group. Word zero selects nonzero (-1) or parity (1).
// Then each tile has an absolute edge range and eight left-side windings.
@group(0) @binding(0) var<storage, read> bins: array<i32>;
@group(0) @binding(1) var coverage: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn raster(@builtin(workgroup_id) tile: vec3<u32>,
          @builtin(local_invocation_id) lane: vec3<u32>,
          @builtin(num_workgroups) grid: vec3<u32>) {
    let pixel = tile.xy * 8u + lane.xy;
    if any(pixel >= textureDimensions(coverage)) {
        return;
    }
    let base = 1u + (tile.y * grid.x + tile.x) * 10u;
    var winding = bins[base + 2u + lane.y];
    let end = bins[base + 1u];
    for (var i = bins[base]; i < end; i++) {
        let edge = u32(bins[i]);
        // x : 3 bits; y-start : 3 bits; y-end (exclusive) : 4 bits; direction : 1 bit.
        if lane.x >= (edge & 7u) && lane.y >= ((edge >> 3u) & 7u)
            && lane.y < ((edge >> 6u) & 15u) {
            winding += select(1, -1, (edge & 1024u) != 0u);
        }
    }
    let alpha = select(0., 1., (winding & bins[0]) != 0);
    textureStore(coverage, pixel, vec4<f32>(0., 0., 0., alpha));
}
