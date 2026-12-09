# Things I would change for the better

Notes collected while doing the overnight performance pass (started
2026-12-08). Each entry says what I saw, why it matters, and what I would do.
Entries marked **Fixed** were addressed in this pass; the rest are for you to
decide.

## Top priority: semantics rebuilds whole sibling lists

- **With semantics on, one hovered row costs 434 µs and a scroll step
  1.8 ms; with it off, ~80 µs and ~200 µs.** Profiled with perf2 (`hover`
  and `scroll` scenarios, 2,000 rows, without `NOSEM`). Semantics is on
  whenever an accessibility client is attached, so this is what screen
  reader users get.
- Where it goes: `apply_semantics` → `sort_sibling_groups` /
  `sort_by_reading_order` re-sort all 2,000 siblings on every update
  (`Transform::then` and `content_transform` per comparison), and
  `retained_semantic_edges` / `semantics_hidden` scan every sibling. One
  dirty child makes its parent reassemble its whole child list.
- Flutter only visits dirty semantics owners and keeps the sibling order it
  already computed unless geometry or the child list changed.
- What I would do: keep each parent's sorted child order and its edge set
  between frames. Re-sort only when a child was added, removed or moved
  (the layout pass already knows), and patch one child's node in place
  otherwise. Needs its own careful pass with the semantics parity tests;
  I did not start it overnight because a half-done version would change
  reading order.
- **Partly fixed (2026-12-09): the sibling sort.** Groups of 16 or more
  siblings now keep their reading order between passes, reused while the
  child list, reading direction, semantic geometry and sort keys stand
  still. A hover with semantics on: 503 → 270 µs. Still open: a scroll
  step recomputes world-space bounds for every visible node (~1.8 ms),
  because each node stores absolute bounds; storing them relative to the
  parent, as Flutter does, would make a scroll touch one transform.
  `retained_semantic_edges` and `semantics_hidden` still scan every
  sibling of a dirty child.

## Measurement and tooling

- **Fixed (07a9d2ba2): `encode_us` and `submit_us` were the same number** (`renderer/frame.rs`:
  `let encode_us = submit_us;`, both measured from `encode_started`). DevTools
  adds prepare + encode + submit into the frame's CPU total, so renderer time
  is counted twice and the Performance view over-reports it. In the
  playground both read 9.09 ms on one frame. Encode should end where the
  command buffer is finished and submit should cover submit + present.
- **Fixed (200aaf016): DevTools "Other" phase was 87–89% of CPU time.** It
  was exactly the renderer's prepare/encode/submit plus runtime messages,
  now the "Render" and "Messages" phases. `cpu_total` never included event
  wait or vsync, so "Other" now reads zero on real targets. Old note: in
  `devtools_playground`
  (19 ms of 22 ms). Part of it is the double count above; the rest is not
  attributed to anything. A frame whose largest phase is "Other" tells the
  user nothing. I would split it into named phases (event wait, present,
  vsync wait, devtools transport) before trusting the jank badge.
- **Fixed (2026-12-09): `scripts/bench.py ab` does the paired runs.** **Local benchmark noise is ±10% between consecutive runs** on this laptop
  (same code: 8.33 → 7.83 → 9.17 → 9.94 → 8.14 ms). Single A/B runs prove
  nothing below ~10%. `scripts/bench.py` could grow an `ab` command that
  alternates two builds several times and reports the paired difference.
  I did it by hand with `--measurement-time 15` and alternating runs.
- **CI benchmarks** flag identical code 35% slower on hosted runners. You
  said CI is only for runnability; the workflow still fails on timing
  regressions, so it will keep going red on noise. I left it as you asked.

## Renderer

- **Fixed: instanced paths were one batch per instance.** `DrawBatch::Path`
  held one instance and the encoder merged adjacent equal batches at draw
  time, so every icon was its own `Vec` entry and the lookback had to cap
  its scan at 64 batches. A joining path now appends to the batch's `more`
  instances (like `StencilPath` already did); the 64-batch cap and the
  run-counting in `joined_batch` are gone.
- **A small-image atlas (old #14) is riskier than it looks.** Every image
  sampling path in `image_sampling.wgsl` (cubic, bilinear mip, nearest)
  clamps to the *whole texture* (`textureDimensions`). Packing images into a
  shared page means all of them must clamp to the sub-rect instead, or
  filtering bleeds the neighbour in. Worth doing for avatar grids, but it
  touches every sampling mode, so it needs a dedicated pixel-parity pass;
  I didn't do it overnight.
- **Adaptive frame latency (old #19) is not worth building.** The earlier
  measurement (`.tmp/perf/PARALLEL-PIPELINE-ROPE.md`) already showed it:
  latency 1 still overlaps CPU and GPU with two swapchain images, and the
  D3D11 shim ignores the setting. Worth knowing though: the D3D11 swapchain
  never calls `SetMaximumFrameLatency`, so DXGI's default of 3 queued
  frames applies — possible extra input lag nobody has measured.
  **Fixed (efd87df71):** the native D3D11 surface now sets it; measured
  queued frames 3 → 1 at unchanged frame rates.
- **Fixed (2026-12-09): draw-call attribution stopped at the kind.** The
  renderer records which picture started each batch while DevTools is
  attached, and the Draw calls panel lists the widgets that started the
  most draws. Old note: Batches do not remember which
  picture or layer produced them, so DevTools cannot say *which widget*
  breaks batching. Carrying a `PictureId`/`LayerId` per batch (or per
  batch break) would let the Draw calls panel point at the culprit.
- **Fixed (931e6e3f4): `RenderStats::draw_calls` missed offscreen work;**
  it is now the breakdown's total. It counts the window
  pass and presentation; draws into offscreen groups only reach
  `GpuCounters::draw_calls`. The new breakdown uses the counter delta, so
  the two totals can differ. One definition would be clearer.
- **Reordering pads are explained inconsistently.** The comments for the
  rectangle/glyph (2 px), rounded/glyph (3 px) and path/glyph (4 px) pads
  each describe the fringes differently. I unified them into per-kind
  fringes (`RECT_FRINGE` …) in `render_plan.rs`; the values could be derived
  from the shaders' actual AA widths and tested by readback instead.

- **Parallel glyph rasterization (old #18) is not worth building.** The new
  `cold_text` bench lays a 40-line page out at a new size every frame, so
  every glyph misses the atlas (80 new masks per frame). Rasterizing is
  **1%** of that 1.6 ms frame. Also, `RasterFont` holds its `hinters`
  mutex while drawing a hinted outline, so parallel rasterization of one
  font would serialize on hinting anyway. If glyph raster ever shows up,
  move the outline draw out of that lock first.
- **A lowered window frame still allocates ~90 times** (new
  `frame_allocations` bench: 92 for a 100-row list, 109 with vector icons).
  About 70 are inside wgpu: every `queue.write_buffer` creates a staging
  buffer (3 per frame here), plus command encoder and tracker growth. The
  ~17 of our own are the frame's batch `Vec`, per-batch instance vectors
  and glyph coverage, and the three lowering stacks (`transforms`, `clips`,
  `clip_masks` in `lower_commands_into`). At 50–100 ns each this is 1–2 µs
  of a 6 ms frame, so I didn't refactor it, but the engineering standard
  says steady-state frames must not allocate. A persistent
  `wgpu::util::StagingBelt` (needed anyway for the single-encoder work,
  old #28) plus recycling the previous frame's batch vectors would get it
  near zero. Site list: `.tmp/alloc-sites-list.txt`.

## Text

- **Typing in a long `TextArea` relays out everything below the caret.**
  The perf2 harness (`.tmp/perf2`, `typing` scenario: 5,000 lines, caret in
  the middle) took 3.1 ms and 10,148 allocations (12 MB) per keystroke,
  95% in `TextEngine::layout_document`. Lines above the edit were already
  carried; lines below were rebuilt because every `TextLine` stores
  *absolute* byte offsets (`start`, `end`, glyph `cluster`, cluster
  spans) and absolute `y`. This pass shares the glyph runs below the edit
  when their height is unchanged (runs carry no byte offsets) and swaps
  SipHash for the fast hasher: 2.5 ms and 5,222 allocations. The rest is
  copying glyph and cluster arrays just to add the byte shift. **What I
  would do:** make line contents relative to the line (`cluster` and span
  offsets relative to `line.start`, glyph `y` relative to `line.top`), so a
  line below an edit is shared whole and only its `start`/`top` change.
  It touches ~55 caret/selection call sites (`.cluster`, `.clusters`), so
  it needs its own careful pass. Flutter relays out the whole paragraph
  per keystroke, so we are already ahead; this would make it O(edited
  paragraph).
- `DocumentEditor` typing (the same 5,000 lines) costs 0.86 ms; most of it
  is also layout. Worth a profile of its own.

## Hashing

- **Fixed: the shared "Fx" `FastHasher` collided on short strings.** It
  rotated each word's high bits into the low bits the next word XORs, so
  strings differing in their last bytes collided: 112 full 64-bit
  collisions among 3,000 `"label N"` keys, and `"ab"` hashed like
  `"ab\0"`. It only hashed integer ids so far, which is why nothing broke,
  but the first string key (the text layout pool) broke three pool tests
  at once. It is now foldhash (hashbrown's own default) with a fixed seed.
- **Fixed: three copies of that hasher** (`incular-core`, `incular-wgpu`,
  `incular-widgets`) are now one public `incular_core::fast_hash`.
- `TextEngine::font_handle` still hashes whole font files with SipHash for
  `FontId`. It runs once per font, so it doesn't matter for speed, but the
  id must stay stable; leave it unless ids move to a content hash.

## Repository hygiene

- **Fixed: `cargo` warned on every build** about unused workspace
  dependencies (`ab_glyph`, `naga`, `sysinfo`, `incular-devtools-ui`) and
  `package.homepage` repeating `package.repository` in 36 manifests
  (4baf068c7). **The cfg-gated rest is fixed too (7b4630bda):** the iOS
  dependency moved to its target section, and the feature-gated ones say
  why with `use <crate> as _`. Old note: `unused dependency` warnings for
  `incular-mobile` (iOS), `incular-devtools`/`incular-wgpu` in
  `incular-tests` and `windows` in `incular-wgpu` (d3d11). They are
  cfg-gated, so cargo cannot see the use from Windows; a
  `[lints.cargo] unused_dependencies` allow with a comment per crate, or
  moving them under target-specific sections, would silence them honestly.
- `.claude/worktrees/parity-continued` is a full old checkout inside the
  repository directory. Grep and IDE indexing hit it (my first search for
  `FrameRecordEvent` found its copies first).
- **Fixed (2026-12-09):** the 374 CRLF working copies are LF again. Every
  committed blob was already LF, so there was nothing to renormalize or
  commit; Windows tools that write CRLF (Python's `write_text`, some
  editors) will bring it back file by file. Old note:
  Many working-copy files have CRLF line endings although `.gitattributes`
  says `eol=lf`; every `git add` prints a warning per file. A one-time
  `git add --renormalize .` would end it.

## Widgets and hit testing

- **Fixed: hovering a column of 2,000 buttons hit-tested every button.**
  The long-Flex hit index (`tree/hit_index.rs`) put every child it could
  not bound in its "always visit" list, and a `LayoutBuilder` was one of
  them. Every component's root is a builder (`Builder`, stateful
  controls), so in a real app *every* row was always visited and the
  index did nothing. The index now looks through a one-child builder to
  the box it builds, and invalidation walks up through builder parents.
  perf2 `hover`: 540 → 107 µs per step (input 219 → 3.5 µs); `scroll`:
  861 → 269 µs. Lesson: the index was tested with plain boxes only; the
  new tests use components. Tests of fast paths should use the widgets
  apps actually build.
- **`refresh_stateful_layout_builders` scans every stateful builder each
  layout** (2,000 in the perf2 screen) to compare revision counters, about
  6% of a scroll frame. Revisions are raw `Rc<Cell<u64>>` bumped in ~100
  places across 87 files, so the tree can't be told which ones changed. A
  `Revision` newtype whose `bump()` also queues the element (or bumps a
  thread-local epoch the scan can skip on) would make it O(changed). It is
  a wide mechanical refactor; I left it.
- **A same-size relayout always repaints.** `layout_render_inner` inserts
  `DirtyFlags::PAINT` after every layout. On a window resize every button
  re-records its picture (4 ms for 2,000 buttons) only for
  `update_picture_if_changed` to find most identical. Flutter also
  repaints after layout, so this is parity, not a bug, but "internals may
  differ if faster" applies: kinds whose paint is a pure function of
  (kind, size) could skip it. Text and custom painters depend on more
  than size, so it needs a per-kind allowlist and pixel tests.
- **`RenderNode` is up to 576 bytes** (asserted in `render_object/mod.rs`).
  In the resize profile `Arena::get_mut` alone is 16% self time, almost
  all cache misses on nodes. Splitting the hot layout fields (size,
  offset, constraints, dirty, children) from the cold ones (semantics,
  hit index, sliver layers) would help every full relayout.
- **Root rebuild of 2,000 buttons costs ~36 ms** (perf2 `root-rebuild`),
  mostly reconciling closures that never compare equal plus freeing the
  old widget trees (heap free/size ~15%). Flutter pays the same rebuild;
  widget `const`-style sharing is what avoids it there.
- **Formatting slipped into CI once tonight** (`Unformatted packages:
  incular-wgpu, incular-widgets`). I moved an import with a script and ran
  `cargo fmt` only on the crates I was focused on. A pre-commit hook that
  runs `cargo fmt --check` on the packages touched by the staged files
  would catch this locally; `scripts/check-format.py` exists but nothing
  runs it automatically.

## Steady-state allocations

The engineering standard says layout and paint must not allocate in the
steady state. perf2's `mem` mode (`.tmp/perf2`, `perf2 <scenario> mem`,
`MINBYTES=0`) lists what still does, per frame:

- **Fixed: a repainted picture copied its display list into fresh
  allocations** (three per changed picture: the `Arc<DisplayList>`, the
  command `Arc<Vec>` and its buffer). `update_picture_if_changed` now
  copies into the retained recording's own buffer when nothing else holds
  it. Material resize: 2,014 → 934 allocations per frame.
- **Fixed: `render_world_transform` allocated its ancestor path** for every
  focusable node on every layout (250 per material resize frame). It now
  uses a 64-entry stack buffer and composes in the same order, so the
  result is bit-identical.
- **Fixed: every Flex allocated three vectors per layout** (child
  metadata, measured sizes, placed layouts). Retained flexes now borrow a
  pooled `FlexScratch` from the tree and call the new public
  `incular_layout::layout_flex_into`. Material resize: 934 → 306
  allocations per frame. A flex of three or more children still allocates
  its `ChildOffsets::Many` vector; storing offsets in the render node's
  existing child storage would remove that too.
- **Fixed (2026-12-09), was still allocating on every layout, even a hover:**
  `resolve_transient_placements` (`tree/retained.rs:637-651`) collects all
  transient portals into a fresh `Vec`, a `HashSet` of the same and an
  `active` `HashSet` (12.6 KB, 3 allocations per frame on the material
  screen, which is all of that scenario's remaining allocations). These
  could be scratch fields on `WidgetTree`, and the whole pass could be
  skipped when no portal and no anchor moved. It also uses std SipHash
  `HashSet`s; `FastHashSet` fits.
- **Fixed (2026-12-09):** `text_field_decorations` allocated per text field
  per layout (it now shares one empty list), and `ChildHitIndex::build`
  allocated two buffers per rebuild (an invalidated index now lends its
  buffers to the next one).
- **Rebuild allocations** (material rebuild: 13.7k per frame for 25 rows)
  are dominated by widget construction (`Widget::semantics`,
  `Container::build_widget`, `Widget::from_node`), and by reactive
  bookkeeping: `TrackingGuard::enter` boxed its collector in an `Rc` for
  every build (1,256 per frame), and `SubscriptionObserver` registrations
  allocate per dependency per rebuild.
- **Tried and dropped: faster hashing inside `translate_layout` and an
  incremental paragraph count in `layout_paragraphs`.** The profile of
  typing into one ever-growing paragraph showed SipHash in
  `LineClusters::insert` (3%) and a whole-text newline count (4%), but an
  A/B of `text_layout`'s `document_300_*` benches showed no difference
  beyond noise, so I reverted both rather than add code without a
  measured win. The real cost of a long paragraph is that every keystroke
  reshapes and re-translates the *whole paragraph* (Parley shaping plus
  `translate_layout`, ~80% of the frame); Flutter does the same. Only
  line-level incremental shaping would change that.
- **Fixed: entering a build scope allocated.** `TrackingGuard::enter`
  boxed every collector in an `Rc<dyn Fn>`; a build context entered one
  per element build. Collectors are now an enum (ignore / build context /
  callback), and `TrackingGuard::untracked()` replaces `enter(|_| {})`.
  Material rebuild: 13,727 → 12,120 allocations per frame; root rebuild of
  2,000 buttons: 180,843 → 158,836.
- **Tried and dropped: a small-vector observer list per
  `DependencySource`.** The idea was that a rebuild drops and re-registers
  the same edges, so a `Vec` that keeps its capacity would stop the
  `BTreeMap` node allocation per registration (218 per material rebuild).
  It changed nothing: the environment sources themselves are recreated
  on each rebuild (`TrackerInner::environment_source` makes a new
  `DependencySource` when the old one lost its last consumer), so there
  is no capacity to keep. Keeping environment sources alive across one
  rebuild (drop them after the frame instead of with the last
  registration) is what would remove those allocations; it touches the
  pruning logic in `context.rs`, so I left it. The patch is in
  `.tmp/observers-attempt.patch`.

## Second batch (2026-12-09)

Ten more fixes, each measured with perf2 (`NOSEM=1 ... mem` unless noted)
or the `frame_allocations` bench:

1. **Transient placement buffers reused.** `resolve_transient_placements`
   keeps its work lists on the tree and sorts with `sort_unstable`.
2. **No allocation for a text field without decorations.**
3. **Stateful layout builders: only those whose revision moved are
   checked.** The tree mirrors each builder's revision cell; idle frames
   went from 17.5 to 2.5 µs.
4. **Pictures repaint in place between empty and recorded.** Material
   hover: 3 → 0 allocations per frame.
5. **Semantic reading order reused for large sibling groups** (see the top
   section). Hover with semantics: 503 → 270 µs.
6. **Renderer lowering stacks pooled, and a text batch's first coverage
   line kept inline.** `frame_allocations`: 93 → 88 per list frame,
   111 → 107 with vector icons.
7. **Layout child-list copies pooled.** A node with three or more children
   no longer copies its child list into a fresh `Vec` on every layout.
8. **Dynamic-child reconciliation working sets pooled.** A sliver scroll
   step: 276 → 267 allocations, 69.6 → 65.3 KB.
9. **Child reconciliation lists pooled.** Every update of an element with
   children copied its old list, collected its new widgets and built a
   reconciled list, dropped when nothing changed. The old list and the
   result now come from a pool, and the new widgets sit on the stack when
   there are at most two. Scroll: 312 → 183 allocations per step; hover:
   156 → 85.
10. **Child hit index buffers reused.** Material resize: 51 → 49
    allocations, 23.8 → 15.8 KB per frame.

Found and not fixed:

- **`RenderObjectPayload::replace_kind` allocates a new `Rc<RenderKind>`
  per changed render kind.** It cannot reuse the old one because
  `update_existing_inner` holds the old kind for comparisons after the
  update. Reworking those comparisons to happen before the update would
  let the slot be reused.
- **Sliver layouts return fresh `Vec<SliverChildLayout>` lists** every
  layout (`scrolling/layout.rs:552` and `:5460`, ~10 KB each per scroll
  step). Reusing them means changing the sliver layout protocol to fill a
  caller's buffer.
- **`validate_layout_builder_child` walks the whole built subtree** on
  every layout-builder rebuild, with a heap stack. Flutter only checks
  `built == widget`, and only in debug builds. Matching that would remove
  the walk, but it would also change which mistakes are reported, so it
  needs a decision.
- **`sync_render_children` collects child layers into a fresh `Vec`** that
  the compositor drops when the children did not change (5 per sliver
  scroll step). Comparing against the compositor before collecting, or
  having it return the spare vector, would remove that.
- **Mostly fixed (2026-12-09): typing copied a 290 KB document 5 times per
  keystroke, now 3.** The controller shares its value with listeners, and
  the IME state is an `Arc<str>`. Left: `replace_selection` builds the new
  text, the IME snapshot copies it once, and the undo history keeps its own
  copy; an `Arc<str>` in `TextEditingValue` would remove the last two.
  Old note: **Typing clones the whole text twice per keystroke** (`notify_value` in
  `editing.rs` and the undo `record` in `undo.rs`). An `Arc<str>` for the
  text would make both reference bumps.
- **`BoxDecoration` is 616 bytes, 344 of them the `image` field.** Boxing
  the image would shrink every decorated widget; it is a public field, so
  that is a breaking change.
- **Revisions are raw `u64` counters** bumped in about 200 places. A
  `Revision` newtype with one `bump` method would make wrapping and
  comparison consistent.
