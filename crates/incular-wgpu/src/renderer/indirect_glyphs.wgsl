// One block of 128 snapped glyphs. Every block owns its command and its
// output range: workgroups can finish in any order without reordering ink.
struct Block {
    word: u32,
    count: u32,
    slot: u32,
    reserved: u32,
    clip: vec4<f32>,
}
@group(0) @binding(0) var<storage, read> glyphs: array<u32>;
@group(0) @binding(1) var<storage, read> blocks: array<Block>;
@group(0) @binding(2) var<storage, read_write> visible: array<u32>;
@group(0) @binding(3) var<storage, read_write> commands: array<vec4<u32>>;
@group(0) @binding(4) var<uniform> slots: array<vec4<f32>, 1024>;
var<workgroup> mask: array<atomic<u32>, 4>;

// Mirror vs_snapped including baseline re-rounding. Only static translations
// reach this kernel. Keep uncertain values and an extra pixel at the edges.
fn reaches(word: u32, block: Block) -> bool {
    let rect = bitcast<vec4<f32>>(vec4(glyphs[word], glyphs[word+1u], glyphs[word+2u], glyphs[word+3u]));
    let baseline = bitcast<f32>(glyphs[word+5u]);
    let motion = slots[4u * block.slot];
    let offset = vec2(motion.x, floor(baseline + motion.y + 0.5) - floor(baseline + 0.5));
    let lo = rect.xy + offset;
    let hi = (rect.xy + rect.zw) + offset;
    return motion.w != 0. || !(any(hi < block.clip.xy - vec2(1.)) || any(lo > block.clip.zw + vec2(1.)));
}

@compute @workgroup_size(128)
fn compact(@builtin(workgroup_id) group: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let block = blocks[group.x];
    let word = block.word + lane * 12u;
    let keep = lane < block.count && reaches(word, block);
    let bank = lane / 32u;
    let bit = 1u << (lane % 32u);
    if keep {
        atomicOr(&mask[bank], bit);
    }
    workgroupBarrier();

    // Count set bits strictly before this lane. No global allocator, no
    // racing appends, and a zero count overwrites a formerly visible block.
    var rank = countOneBits(atomicLoad(&mask[bank]) & (bit - 1u));
    for (var i = 0u; i < bank; i++) {
        rank += countOneBits(atomicLoad(&mask[i]));
    }
    let first = group.x * 128u;
    if keep {
        for (var i = 0u; i < 12u; i++) {
            visible[(first + rank) * 12u + i] = glyphs[word + i];
        }
    }
    if lane == 127u {
        commands[group.x] = vec4(6u, rank + u32(keep), 0u, first);
    }
}
