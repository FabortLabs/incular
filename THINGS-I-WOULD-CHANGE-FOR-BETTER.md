# Things I would change for the better

Open notes from the performance passes of 2026-12-08 and 2026-12-09. Each
entry says what I saw, why it matters, and what I would do. Finished items
were removed; they are in the CHANGELOG and git history. The "Tried and
dropped" section records measured dead ends so nobody repeats them.

Profiling recipes: perf2 (`.tmp/perf2`, `NOSEM=1 MINBYTES=0 TOP=n
./target/release/perf2.exe <scenario> mem|prof`) and `python scripts/bench.py
ab` for paired A/B runs (local noise is ±10% between single runs).

## Semantics

- **A scroll step with semantics on still costs ~1.8 ms** (~200 µs with
  it off). Every node stores absolute bounds, so a scroll recomputes
  world-space bounds for every visible node. Storing them relative to the
  parent, as Flutter does, would make a scroll touch one transform.
- `retained_semantic_edges` and `semantics_hidden` still scan every sibling
  of a dirty child. Sibling reading order is already reused for groups of
  16 or more.

## Measurement and tooling

- **CI benchmarks** can flag identical code slower on hosted runners even
  with the confirming second pass. You said CI is only for runnability, so
  I left it.
- **Formatting slipped into CI once.** A pre-commit hook running
  `scripts/check-format.py` on the packages touched by the staged files
  would catch it locally; nothing runs it automatically.

## Renderer

- **Shader precompiling covers Direct3D and Metal.** D3D11 (FXC bytecode),
  DX12 (DXIL) and Metal (`.metallib`) compile at build time; `static-dxc`
  stays for DX12 builds made without DXC. Other backends, as measured on
  2026-12-09:
  - *Vulkan:* not worth it. wgpu's own path takes ~15 ms per pipeline on
    worker threads (Radeon 610M), of which naga's SPIR-V translation is
    ~10 ms. Passing build-time SPIR-V through instead made about half the
    pipelines take ~1 s each, on every run, even with SPIR-V written
    exactly as wgpu-hal writes it for the device. The cold cost is the
    driver's ISA compile, which the driver caches; a persisted
    `wgpu::PipelineCache` (what Impeller does on Android) is the lever
    worth measuring on Android.
  - *Metal:* built (`metallib.rs`) but not yet run on a Mac: the MSL and
    the macOS and iOS builds were checked from Windows only. Before
    relying on it, build on a Mac with Xcode, run the
    `incular_wgpu::precompiled_shaders` test and the pixel tests, and time
    first frames against a build without Xcode (which compiles at runtime).
  - *GL, WebGL and WebGPU:* nothing to precompile. Drivers and browsers
    only take source (GLSL/WGSL), and wgpu-core ignores GLSL passthrough.
    Impeller's GLES backend ships GLSL for the same reason.
- **A small-image atlas is riskier than it looks.** Every sampling path in
  `image_sampling.wgsl` clamps to the *whole texture*. Packed images must
  clamp to their sub-rect or filtering bleeds the neighbour in. Worth doing
  for avatar grids, but it needs a dedicated pixel-parity pass.
- **Reordering pads** (`RECT_FRINGE` … in `render_plan.rs`) are hand-picked.
  They could be derived from the shaders' actual AA widths and tested by
  readback.
- **A lowered window frame still allocates ~88 times** (`frame_allocations`
  bench; 107 with vector icons). About 70 are inside wgpu: every
  `queue.write_buffer` creates a staging buffer, plus encoder and tracker
  growth. A persistent `wgpu::util::StagingBelt` plus recycling the
  previous frame's batch vectors would get it near zero.

## Text

- **Typing in a long `TextArea` still relays out every line below the
  caret** (2.6 ms per keystroke in a 5,000-line document). Glyph runs below
  an unchanged-height edit are shared, but each `TextLine` stores
  *absolute* byte offsets and `y`, so lines are copied just to shift them.
  Making `cluster`/span offsets relative to `line.start` and glyph `y`
  relative to `line.top` would share those lines whole. It touches ~55
  caret/selection call sites, so it needs its own pass.
- **Typing still copies the document 3 times per keystroke:**
  `replace_selection` builds the new text (inherent), the IME snapshot
  copies it once, and the undo history keeps its own copy. An `Arc<str>`
  inside `TextEditingValue` would remove the last two.
- `DocumentEditor` typing (the same 5,000 lines) costs 0.86 ms, mostly
  layout. Worth a profile of its own.
- `TextEngine::font_handle` hashes whole font files with SipHash for
  `FontId`. Once per font, so speed doesn't matter, but the id must stay
  stable; leave it unless ids move to a content hash.

## Widgets and layout

- **A same-size relayout always repaints.** `layout_render_inner` adds
  `DirtyFlags::PAINT` after every layout, so a window resize re-records
  every button (4 ms for 2,000). Flutter does the same, but kinds whose
  paint is a pure function of (kind, size) could skip it. Needs a per-kind
  allowlist and pixel tests.
- **`RenderNode` is up to 576 bytes.** In the resize profile
  `Arena::get_mut` is 16% self time, mostly cache misses. Splitting hot
  layout fields (size, offset, constraints, dirty, children) from cold ones
  (semantics, hit index, sliver layers) would help every full relayout.
- **Root rebuild of 2,000 buttons costs ~36 ms**, mostly reconciling
  closures that never compare equal and freeing the old widget trees.
  Flutter pays the same; `const`-style widget sharing is what avoids it.
- **Rebuild allocations** (12.1k per frame for 25 Material rows) are
  widget construction plus `SubscriptionObserver` registrations per
  dependency per rebuild. See the dropped observer-list attempt below.
- **Revisions are raw `Rc<Cell<u64>>` counters** bumped in ~200 places. A
  `Revision` newtype with one `bump` would make wrapping and comparison
  consistent.
- **`BoxDecoration` is 616 bytes, 344 of them the `image` field.** Boxing
  it would shrink every decorated widget; it is a public field, so it is
  breaking.
- **`validate_layout_builder_child` walks the whole built subtree** on
  every layout-builder rebuild. Flutter only checks `built == widget`, in
  debug builds. Matching it changes which mistakes are reported, so it
  needs your decision.

## Steady-state allocations still left

- **`RenderObjectPayload::replace_kind` allocates a new `Rc<RenderKind>`**
  per changed kind, because `update_existing_inner` compares against the
  old kind after the update. Moving those comparisons first would let the
  slot be reused.
- **Sliver layouts return fresh `Vec<SliverChildLayout>` lists** every
  layout (~10 KB each per scroll step). Reusing them means changing the
  sliver layout protocol to fill a caller's buffer.
- **A flex of three or more children allocates `ChildOffsets::Many`**;
  storing offsets in the node's existing child storage would remove it.
- **Newly mounted layers allocate their child list** (5 per sliver scroll
  step). Inline storage for one or two children would remove most.

## Repository hygiene

- `.claude/worktrees/parity-continued` is a full old checkout inside the
  repository directory; grep and IDE indexing find its copies first.
  Deleting it needs your OK.

## Tried and dropped

- **Faster hashing in `translate_layout` and an incremental paragraph count
  in `layout_paragraphs`:** no difference beyond noise in the
  `document_300_*` benches. A long paragraph's cost is reshaping the whole
  paragraph per keystroke, as in Flutter; only line-level incremental
  shaping would change it.
- **A small-vector observer list per `DependencySource`:** no change,
  because environment sources are recreated on each rebuild, so there is
  no capacity to keep. Keeping them alive across one rebuild would help;
  patch in `.tmp/observers-attempt.patch`.
- **Trading buffers in `arrange_sliver_layer_scopes`:** no change in the
  sliver scenario.
- **Adaptive frame latency:** latency 1 already overlaps CPU and GPU, and
  the native D3D11 surface now queues one frame.
- **Parallel glyph rasterization:** rasterizing is 1% of a frame where
  every glyph misses the atlas, and `RasterFont` holds its `hinters` mutex
  while drawing a hinted outline, so it would serialize anyway.
