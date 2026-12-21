# Incular performance work for Opus 5.5

Work in `FabortLabs/incular`. These source references were reviewed at `24ba9d88f`. Start each independent change from the latest `origin/master`. All paths start at the repository root. Use `rg -n` on the symbol if the lines move.

## Assignment

Read the current source first. Pick one high-value item at a time, measure the baseline, implement the smallest sound change, verify it, benchmark again, then commit that optimization separately. Continue down the list. Treat these as leads from code review. The ranking reflects likely frequency, scaling and risk. None of the proposed gains below has been measured. Drop a candidate if the workload does not actually hit it, the change just moves the cost elsewhere, or a normal small case regresses materially.

**Start with 01, 02 and 03.** They address work done with no menus, a mostly static texture cache and a mostly static widget tree. For a GPU-focused pass start with 04, 05, 12 and 25. For an editing pass start with 06, 07, 32 and 33. Run each item independently even when two share a test scene.

### Open one PR per optimization as soon as it is ready for CI

**Open PR 1 before starting optimization 2. Open PR 2 before starting optimization 3.** Keep working while earlier checks run. Never hold several finished changes to open their PRs together. Five optimizations should enter the runner queue at five different points during the work.

1. Fetch origin. Create a fresh `codex/perf-<short-name>` branch from `origin/master` for each independent optimization. Use a separate worktree if local checks still need the previous checkout. Keep unrelated changes out of the diff. If an item depends on an unmerged change, pick another independent item while it waits.
2. Measure before and after, add regression coverage, run focused tests and check the diff. Commit the validated optimization separately. Skip rejected attempts.
3. **Immediately push the branch and open a draft PR against `master`.** Use the GitHub integration or the commands below. Include the workload, measurements, correctness risks, checks already run and checks still pending. A feature branch push alone does not start this repository's main Build workflow. Opening the PR triggers it. Code changes also trigger the applicable Benchmarks and Screenshots workflows.
4. Record the URL and head SHA. Check once that the expected workflows were registered, queued or started. If checks have not appeared yet, recheck while working on the next item. Investigate missing triggers or conflicts. Do not wait for a runner or for CI to finish before continuing.
5. Continue the required local validation for that exact change. Keep heavy local checks out of benchmark timing windows. Revisit open PRs between optimizations, fix failures on the original branch and verify checks for the latest SHA. Avoid cosmetic pushes that restart queued jobs. Mark each PR ready for review once its validation passes.

Example for the first candidate, using a PR description saved outside the tracked diff. Run the branch commands before implementing the change and the remaining commands immediately after committing it.

```powershell
git fetch origin
git switch -c codex/perf-platform-menu-index origin/master
# Implement, benchmark, test, commit and write .tmp/platform-menu-index.md.
git push -u origin HEAD
gh pr create --draft --base master --head codex/perf-platform-menu-index --title "perf(widgets): index mounted platform menus" --body-file .tmp/platform-menu-index.md
gh pr view --json number,url,headRefOid,statusCheckRollup
```

### Ground rules

- Follow the checkout's AGENTS.md, including test registration, error policy, API documentation and architecture boundaries. Use targeted reads. Preserve the user's work. Leave the existing silent power profile alone. Discard comparisons interrupted by a power change. Avoid builds, test runs and other CPU/GPU work during timing.
- Add focused public-surface benchmarks where the existing set misses the work. Put identical bench code, manifests and dependency versions on both sides. Use the workspace runner, for example `python scripts/bench.py run --filter incular-widgets/rich_text_paint --label before --out .tmp/case`, then run with `--label after` and compare with `python scripts/bench.py compare .tmp/case/before.json .tmp/case/after.json`. Alternate order for timing claims. Keep raw reports and scratch programs in `.tmp/`.
- Measure small, representative and stress scenes. Include an unchanged control and a high-churn control for any new cache. Count allocations, peak live bytes, retained capacity after idle or pressure, and CPU time separately. For frame work also count wakes, CPU encoding time, uploads, GPU time where supported, submissions and presents. A faster CPU submission alone does not establish a GPU gain.
- Use the existing Flutter fixtures and pixel readbacks for fidelity-sensitive work. Exercise CPU fallback and applicable GPU backends. Preserve byte rounding, draw order, clip boundaries, slot timing, focus order, stale-handle safety and callback reentrancy. Do not hide a failure by loosening assertions or skipping tests.
- On Windows use `python scripts/check-format.py`. Run targeted Nextest tests through incular-tests and owner private tests. Follow the workspace checks, Clippy, rustdoc, full-suite and browser smoke rules from AGENTS.md. Give each accepted commit a benchmark summary and an imperative subject such as `perf(widgets): index mounted platform menus`. Keep maintenance separate.
- The following work is already in the checkout. MotionValue samples a spring once per tick (9ba68b5a0), line decorations window their candidate spans (9f79e7a5c), and selection coalesces ordered intervals as it walks the clusters (a12593462). The dependency audit fix was 24ba9d88f. Avoid duplicating these or earlier slot-only instance reuse, cached animation deadlines, listener snapshots and overlay anchor scratch work.

## First ten investigations

### 01 · Stop scanning the widget tree for platform menus on every event-loop turn

**Trace** — `crates/incular-desktop/src/lib.rs:738–745,2656–2660` → `crates/incular-runtime/src/application.rs:690` → `crates/incular-runtime/src/frame.rs:1098` → `crates/incular-widgets/src/tree/retained.rs:412–425`. Even the empty result performs an element arena walk, inspecting environment overrides. The desktop also calls connect again for each result.

**Try** — Maintain the set of mounted auto-connect markers at mount, update, removal and reparent. A zero-count fast path alone is a useful first experiment. Keep the existing binding order. Track delegate or connection changes separately if skipping connect calls.

**Prove it** — Drive 10,000 pointer-only event turns over 100, 10k and 100k elements with zero, one and several menus. Count inspected elements and connects. Replace the native delegate, move and remove menus, switch active windows and check shortcut delivery.

### 02 · Charge texture synchronization to used textures

**Trace** — `crates/incular-wgpu/src/resources.rs:725–733,803–817` and `crates/incular-wgpu/src/renderer/resources.rs:909–924`. The local cache builds a fresh used vector by walking the map, then checks generations with another walk. Images and gradients both use this machinery.

**Try** — Record an ID on the first use transition in a frame, including insertion. Drain a retained list in the renderer's internal sync path. Revalidate IDs so eviction, replacement and clear do not touch a new resource accidentally. Keep the public returning API if still needed. Keep bypassed textures out of shared touches.

**Prove it** — Warm 10k textures, reuse 0, 5, 100 or all per frame. Record entries visited, allocations, shared-lock hold time, touch count and reuploads. Compare two windows sharing a device and an admission that evicts an earlier draw in the same frame. Split generation pruning into item 11.

### 03 · Keep compositor visit order across frames

**Trace** — `crates/incular-widgets/src/tree/interaction.rs:5739–5769`, `sample_compositor_layers`. The scratch Vec is already reused. Every sample still gathers shared render kinds and layer handles and sorts by render ID.

**Try** — Cache the sorted generational IDs until membership or render identity changes. Refresh handle snapshots where callback semantics require it. Avoid stale kinds on in-place element updates. Do not assume every tracked node is actively animating.

**Prove it** — Compare 1, 100 and 10k compositor nodes with one or all changing. Count visited nodes, handle clones and sorts. Include rebuilds, arena ID reuse, reordered siblings, muted subtrees, explicit controller writes and callbacks that dirty another node.

### 04 · Let unchanged scenes containing retained images skip presentation when provably safe

**Trace** — `crates/incular-wgpu/src/renderer/frame.rs:859–876` excludes any list with layer images. `crates/incular-wgpu/src/renderer/layer_images.rs:54–87` expands pictures to resolve those images, keyed by identity and format. The outer list revision alone cannot predict the pixels.

**Try** — First establish whether every nested content change can be observed cheaply. If so, retain a dependency stamp with the last successful presentation. Keep the conservative path when any nested source cannot be tracked. Capture, surface invalidation, format changes and live animation must still draw.

**Prove it** — Repeat an identical scene with 1 and 100 retained layer images. Mutate only a nested source, drop and recreate one, resize, change scale, force a screenshot and simulate surface recovery. Measure actual submissions and readback equality. Reject a solution that traverses the entire scene on every hit.

### 05 · Reuse cubic easing across vertices sharing a slot

**Trace** — `crates/incular-wgpu/src/slot_table.wgsl:28–75`. The animated cubic path bisects for up to 24 iterations in slot_motion. Many vertices can reference a single slot.

**Try** — Benchmark resolving the expensive cases once per active slot per frame in a compute pass on capable backends. Compare a CPU-resolved upload for small tables. Preserve the current shader for cheap and sparse cases. Include synchronization and the cost of updating the table. Preserve the existing autonomous frame clock.

**Prove it** — Cross 1, 32 and 1,024 slots with 1, 64 and 1,024 quads per slot. Test linear, cubic, delayed zero-duration and affine motions, table overflow pages, precision at progress endpoints and exact pixel parity. Check shader generation and fallback variants.

### 06 · Avoid rebuilding the entire paragraph slot array after one edit

**Trace** — `crates/incular-text/src/engine/document.rs:314–345`. Carried paragraphs reuse shaping, yet the prefix is copied and suffix slots get new offsets, line numbers, y coordinates and layout clones.

**Try** — Prototype shared blocks with relative byte, height and line offsets, plus searchable block totals. Keep the short-document path. Measure metadata and retained old layouts as well as shaping.

**Prove it** — Edit the first, middle and final lines of a 100k-paragraph document. Include insertions and removals of newlines, changes in wrapping, bidi and an outstanding previous layout. Compare every sampled offset, caret, line and selection box with a fresh layout.

### 07 · Make first-caret storage proportional to the touched area

**Trace** — `crates/incular-text/src/engine.rs:661–681` allocates per-line OnceLocks on first demand. `crates/incular-text/src/engine/document.rs:191–207` does so for the entire document and translates stops into document coordinates.

**Try** — Lazy pages or paragraph-local stop caches can preserve stable borrowed slices. Also test reserving two stops per cluster for the single-line builder. Preserve thread safety, full-cache interaction and fixed-width realignment invalidation.

**Prove it** — Place one caret in 100k lines, visit 20 nearby lines, then traverse all lines. Measure first access, warm hit latency, bytes and allocations. Check empty lines, wrapped bidi boundaries, equal-x affinity and shifted suffix paragraphs.

### 08 · Sample scroll physics once per driver tick

**Trace** — `crates/incular-widgets/src/tree/interaction.rs:3382–3384`, `crates/incular-scroll/src/ballistic.rs:108–134,165–179,358–389,745–805`, `crates/incular-scroll/src/physics.rs:959–966`. Separate x, dx and completion queries can repeat phase selection, exponential and trigonometric work. This is separate from MotionValue.

**Try** — Introduce a combined internal result for concrete fling models. Start with spring and bouncing phases. Map position and velocity exactly as today, test completion at f64 precision and preserve the distinct snap rules. Leave arbitrary custom simulation call sequences intact.

**Prove it** — Compare individual samples and complete scroll frames over varying counts of drivers. Include friction-to-spring handoff at the boundary, overscroll, tiny velocities, nested drivers and listener jumps. Compare event sequence and final offsets as well as time.

### 09 · Take popup ordering out of pointer hit testing

**Trace** — `crates/incular-widgets/src/tree/painting.rs:4049–4078`. Measured overlays allocate a combined child list and filter every popup once per visible child. A separate independent-popup case copies all other children.

**Try** — Build the owner-to-popup order once when measured placement or child order changes, or provide a borrowed reverse iterator. For the excluded child use an iterator or two slices. Preserve visual order, sibling order, hidden children and modal barriers.

**Prove it** — Sweep a pointer across 1,000 entries with 0, 1 and 200 popups. Count visited children and allocations per event, compare full hit paths, then reorder, detach and reposition popups with a stationary pointer.

### 10 · Avoid a whole flatten for stable leader and follower links

**Trace** — `crates/incular-rendering/src/compositor.rs:3239–3243,3266–3282,3305–3312`. Both the published-list return and span reuse exclude scenes with these links because state is external.

**Try** — Give observed link state an explicit revision or invalidation signal. First target unchanged scenes. Enable partial reuse only after proving publication order and dependency coverage. Preserve composition callbacks even when returning the old list.

**Prove it** — Keep 1–100 anchored followers in a 10k-layer scene, then move one leader, detach and relink it, put the follower earlier in paint order and modify external state with no layer edits. Compare paint, hit transforms and semantic bounds.


## WGPU, shaders and retained rendering

Items 11–22 cover CPU preparation and resource lifetime. Items 23–26 need GPU measurements. Items 27–30 concern the renderer-independent compositor.

| # | Source and observed work | Experiment and verification |
|---|---|---|
| 11 | `crates/incular-wgpu/src/resources.rs:743–773,812–816` builds stale IDs, removes entries into a second vector, then collects just the IDs. `crates/incular-wgpu/src/renderer/resources.rs:913–923,941–962` often only needs an empty check or count. | Add an internal count-only prune with a single traversal. Skip it only with a proven generation-change signal, including replacement without eviction. Check bypass entries, texture-table invalidation, GPU lifetime and lock hold time with 0%, 1% and 100% churn. |
| 12 | `crates/incular-wgpu/src/renderer/tile_raster.rs:109–161` builds (tile, edge) pairs, sorts them and then emits the bin stream. | Test count, prefix sum and scatter into the final edge area using tile headers as scratch. Check small paths as a control. Preserve left-of-scissor winding contributions, even-odd and nonzero rules, tile limits and all fallbacks. Compare upload bytes, CPU time and raster output. |
| 13 | `crates/incular-wgpu/src/renderer/backdrop_cache.rs:99–177,265–293` computes a footprint for the earlier batch prefix for each backdrop and separately checks for earlier groups. | Start by tracking whether a prefix contains a source group. For many filters test a spatial index or cached picture summaries to skip irrelevant batches. Do not reuse a digest across different sample regions without proof. Compare visited batches, scrolling behind frosted panels, shared capture points and overlapping filters. |
| 14 | `crates/incular-wgpu/src/renderer/backdrop_cache.rs:198–218,659` builds a per-call page-generation HashMap from glyph batches and resolves pages under the shared lock. | Try an inline one-page case and a bounded sparse fallback. Preserve absent pages, empty lock avoidance and a coherent generation snapshot. Test one repeated atlas page, sparse page IDs, eviction and atlas replacement in cached effects. |
| 15 | `crates/incular-wgpu/src/renderer/backdrop_cache.rs:791–816` repeatedly zips input footprints and builds a HashSet when two or more draws differ. | Collect changed pairs and damage in one pass, checking small reorder sets inline before spilling. Measure 0, 1, 2 and 500 differences. Permutations, duplicate stamps, removals, old bounds and a previous unsuccessful filter must retain conservative damage behavior. |
| 16 | `crates/incular-wgpu/src/renderer/clip_stacks.rs:103–124,230–249` materializes instance bytes in per-mask Vecs before cache admission. | Compare borrowed mask descriptors with existing keys, owning bytes only on retention. Alternatively pack a single byte buffer plus offsets. Track key allocations and peak bytes for recurring deep masks and one-shot masks. Preserve exact instance bytes, path identity, scissor and target dimensions. |
| 17 | `crates/incular-wgpu/src/renderer/stencil_merge.rs:195–214` collects a temporary instances Vec then copies its tail for both increment and decrement. | Extract the first instance directly and build the tail once. Test moving one tail and cloning the other, then consider shared backing only if the batch type stays small. Compare allocations and encoded order for 2, 50 and 1,000 sibling clips. |
| 18 | `crates/incular-wgpu/src/renderer/upload_belt.rs:124–149` scans active runs for direct-write overlaps and reverse-searches for the latest run for a destination. | Measure fragmented and interleaved writes first. Try a bounded last-run index per buffer above a run-count threshold. Preserve overlapping writes, padding zeroes, flush ordering and buffer replacement. Compare lookup steps, queue calls and small contiguous writes. |
| 19 | `crates/incular-wgpu/src/render_passes.rs:99–174` reverse-searches a free target Vec for matching dimensions and removes from the middle. | Profile mixed small effects with many target sizes. Compare size/format buckets plus age ordering against the existing tiny-pool path. Keep most-recent-match reuse, oldest eviction, pressure limits and the two-surface budget. Count creations as well as CPU time. |
| 20 | `crates/incular-wgpu/src/renderer/effects.rs:1959–1981,2008–2012,2110–2113` constructs a three-box impulse via successive Vecs. The ordinary paired blur kernel already has a cache at 1754–1796. | Focus on the exact discrete paths. Test bounded precomputed integer impulses by window, or reusable fixed scratch. Compare cache hit rate, retained bytes, per-frame allocations and byte-identical even/odd-window results during animated sigma changes. |
| 21 | `crates/incular-wgpu/src/renderer/picture_cache.rs:72–110` recomputes bytes by visiting every retained batch after periodic sweeps and trims. | Test storing a per-picture charge when admitted and subtracting during eviction. Account for updates and capacity changes. Measure p99 sweep frames and extra bytes per picture, validating against a full recount after replacement and idle trim. |
| 22 | `crates/incular-wgpu/src/renderer/frame.rs:837–876` retires previous canvas groups and scans retained layer image liveness before deciding whether a frame is unchanged. | Instrument cleanup separately. Test scheduling nonurgent weak-entry cleanup on a bounded cadence or explicit ownership changes. Preserve reclamation for idle and zero-sized surfaces and occurrence-scoped canvas entries. Measure idle CPU and time until resources are actually released. |
| 23 | `crates/incular-wgpu/src/renderer/indirect_glyphs.wgsl:29–55` compacts survivors with atomic masks and copies 12 scalar words per kept glyph. | Check generated shader code first. Test three aligned vec4 transfers and, separately, sharing prefix counts between lanes. Sweep 0%, 10%, 90%, 100% visibility and partial blocks. Verify stable glyph order and zeroing a formerly nonempty indirect command. |
| 24 | `crates/incular-wgpu/src/image_single.wgsl:3–19` calls the horizontal Mitchell weight function inside the four-row tap loop. | Check whether the backend already hoists it. Try four horizontal and four vertical weights per fragment, retaining the same accumulation order and premultiplied sampling. Test transparent edges, clamped borders, indexed and fixed bindings, GPU time and register pressure. Drop if compiled output is identical. |
| 25 | `crates/incular-wgpu/src/shaders/blur_shader.wgsl:103–123`, specifically the exact coverage path, reloads overlapping byte taps for neighboring output pixels. | Test a compute tile with a halo on capable adapters, retaining the existing small-radius path. Preserve integer arithmetic, rounding, boundary zeroes and separable pass order. Include resource transitions and pass overhead. Compare exact RGBA bytes and GPU time at several radii. |
| 26 | `crates/incular-wgpu/src/renderer/image_mips.rs:76–115` creates a bind group and render pass per mip level on first use of a raw image. | Profile first-use bursts of 50–500 images separately from warm hits. If costly, test producing several lower levels in a compute dispatch. Handle odd sizes, format support, alpha conversion and per-level rounding. Verify warm frames stay free of mip generation. |
| 27 | `crates/incular-rendering/src/compositor/slots.rs:485–524` scans optional animation and affine arrays for nonempty values and checks full table equality on dirty publication. | Maintain live counts first. Then profile comparing only touched slots against the published state, with a full fallback for structural edits. Measure 1-of-10k moves, canceled edits, held Arc readers, all-slot changes and spare-table reuse. A canceled change must keep the revision. |
| 28 | `crates/incular-rendering/src/compositor.rs:3286–3301` scans opacity sources and checks live children on full flatten, collecting and sorting retirees. | Queue possible retirements at opacity transitions, child removal, layer deletion and debug bypass changes. Compare thousands of stable sources plus one unrelated repaint. Preserve deterministic retirement order and release on transitions back to fully opaque. |
| 29 | `crates/incular-rendering/src/display_list.rs:1326–1338` allocates and sorts raised partition entries whenever slots exist. | Check if the controlled subsequence is already ordered. Stream in place in that case. Test 0, 1 and many raised overlays, interleaved uncontrolled entries, tied order and transforms. Check the expanded command stream and allocations. |
| 30 | `crates/incular-rendering/src/compositor.rs:3261–3265` has a published-picture patch for a single repaint before full flatten. | Investigate a bounded list of nonoverlapping, independently patchable picture replacements. Validate all spans before mutating. Fall back atomically for structural changes, nested changes or reader conflicts. Compare 1, 2, 8 and 100 changing labels in 10k static siblings, including outstanding published readers. |


## Text, scrolling, animation and input

| # | Source and observed work | Experiment and verification |
|---|---|---|
| 31 | `crates/incular-text/src/geometry.rs:340–341` sums every slot's line count to construct the iterator. `crates/incular-text/src/engine/document.rs:141–167` already has total counts and first-line offsets. | Pass the known count for full iteration. For a slice derive its count from the next paragraph or document end. Measure iterator construction plus take(1) on 100k paragraphs. Verify ExactSizeIterator, empty windows and trailing empty lines. |
| 32 | `crates/incular-text/src/engine.rs:700–742` generates two stops per cluster and stable-sorts the line by x. | Detect ordered emission while adding stops. Skip the sort only when total_cmp order holds. Test 20, 2k and 20k clusters, bidi junctions, coincident edges, negative spacing, ligatures and empty lines. Check identical order and allocation counts against the existing adaptive sort. |
| 33 | `crates/incular-text/src/engine.rs:106–145,3111–3125` returns an owned Vec even for one interval. `crates/incular-widgets/src/tree/painting/behavior/content.rs:1050` consumes spans immediately. | Provide an internal visitor or reusable output buffer for hot consumers. Keep the owned API for callers that retain results. Avoid crossing a public crate boundary without review. Target one allocation per decorated line left by a12593462. Preserve the unordered fallback, empty-line caret, join controls and disjoint bidi ranges. |
| 34 | `crates/incular-text/src/engine.rs:3059–3125` searches relevant styles per glyph run, then projects each background range by scanning line clusters. | For many styled backgrounds on one line, test a single visual cluster walk or searchable logical ranges for demonstrably monotone runs. Compare 1, 100 and 1,000 background spans. Validate overlap paint order, height distribution, font changes, joiners and bidi. |
| 35 | `crates/incular-widgets/src/tree/painting/behavior/content.rs:781–795,840–849,962–981` binary-searches style ranges per glyph for colored, outlined and editable runs. | Cache the current logical interval and paint. Fall back to partition_point on a miss, including backward bidi movement and gaps. Compare long runs of one color, syntax highlighting, alternating colors and mixed direction. Check fallback foreground, clears and subparagraph byte bases. |
| 36 | `crates/incular-widgets/src/tree/painting/behavior/content.rs:933–952` creates a new GlyphRun plus copied glyph slice for partial color segments. | Prototype shared glyph storage plus a range, or cache immutable segmentation for repeat paints. Check effects on PaintCommand size and unrelated uniform labels. Measure allocations per recolor and retained bytes after editing. Verify font lifetime, glyph cluster indices and clear blending. |
| 37 | `crates/incular-widgets/src/tree/painting/behavior/content.rs:973–983` clones a placed editable run before segmentation. | Delay applying the translated origin until a final segment is emitted. Reuse an original Arc for a whole run at zero origin if equivalent. Test multi-line edits, horizontal scrolling and mixed colors. Compare positions and counts for 10k glyphs. |
| 38 | `crates/incular-widgets/src/tree/painting/behavior/content.rs:1054–1064` scans glyphs to choose font metrics for each decorated range. | Track per-run covered byte bounds or a validated cursor for a line. Require an exact containment check where a range has holes. Compare 1,000 links on one line using several fonts. Match underline position, leading whitespace and fallback when no glyph starts in a range. |
| 39 | `crates/incular-scroll/src/extent_index.rs:1040–1066,1129–1163` handles nonuniform chunks by flattening, draining or moving, then allocating and rebuilding chunks. Uniform and sparse paths already have specialized work. | Construct genuinely nonuniform chunks with interior inserts and verify which branch runs. Modify only touched chunks or rotate across boundaries. Measure edits near the front and tail of 100k rows, peak bytes and tree rebuilds. Compare against a simple vector oracle with alternating estimates. |
| 40 | `crates/incular-widgets/src/tree/interaction.rs:3542–3549,3590–3616` scans attachments for handed-over ballistics and pending driven animations and collects controllers. | Test a pending-controller registry or generation gate populated on transition to pending. Cover canceled work, reattachment, shared controllers and nested transfer. Compare idle frames with 1,000 mounted scrollables and one active handoff. Preserve activity order and notification brackets. |
| 41 | `crates/incular-widgets/src/tree/painting.rs:4188–4202` reuses scratch yet rebuilds and sorts render IDs whenever scroll_view_renders is requested. | Cache render-arena order across pointer moves until membership or identity changes. Verify nested queries, removed handles, scrollbar hover padding and ordering with overlapping scrollbars. Track sorts per event and retained bytes. |
| 42 | `crates/incular-widgets/src/tree/interaction.rs:5393–5466` scans compositor nodes for activity, then gathers and sorts ticker visits. | Separate ticker candidates from other compositor kinds and maintain visit order with item 03 if it wins. Compare many static transforms and one ticker, all muted, auto-start and repeat. Keep overscroll and grid indicators observable. Measure reads, Rc churn and starts per frame. |
| 43 | `crates/incular-widgets/src/tree/interaction.rs:5553–5572` collects and sorts active sliver viewports before layout. Its comment records a second tick at the same timestamp during composition. | Reuse a visitor buffer first. Then test sharing a tick result keyed by delegate identity, revision and sample time. Check delegate replacement during layout, callbacks, paused clocks and exact dirty flags. Count delegate invocations and layout passes. |
| 44 | `crates/incular-animation/src/controller.rs:247–281,1296–1327,1415–1422` invokes x and is_done separately and asks for velocity again on demand. | Test an opt-in fused sample for framework simulations, reusing the SpringSimulation helper where applicable. Avoid eager velocity work on cheap runs. Preserve arbitrary custom simulations, repeating direction, status listener ordering, endpoint clamping and last_elapsed. Compare controllers with and without velocity readers. |
| 45 | `crates/incular-widgets/src/tree/focus_reading_order.rs:148–167` uses a Vec of ancestor paths then repeatedly removes a picked member. The monodirectional case already has a separate fast path. | Target mixed-direction groups. Try a deque or stable index list and share identical direction paths. Compare 10k controls in nested LTR and RTL scopes, ties, overlapping rows and fallback direction. Validate the complete tab sequence against the current implementation. |
| 46 | `crates/incular-gestures/src/focus.rs:1780–1814` sorts eligible candidates before restricting them to a shared scroll owner when present. | Filter preferred ownership before sorting on finite inputs or derive an equivalent stable ranking. Verify up/left reversal, nonfinite fallback, ties and history. Measure repeated arrow-key focus on a grid with several scroll containers. |
| 47 | `crates/incular-gestures/src/arena.rs:143–186,199–208,225–234` materializes owned disposition snapshots. | Identify internal callers that inspect one disposition or immediately iterate. Try a borrowed read or small inline snapshot there while preserving the public Vec and callback isolation. Compare taps and simultaneous drags with 1, 2 and 16 participants, duplicate acceptance, rejection and cancellation. |
| 48 | `crates/incular-runtime/src/frame.rs:4908–4927` tests membership by walking the next focus chain while collecting blurred selection regions on the previous chain. | Resolve the shared ancestor boundary once if both paths are stable. Compare deep focus changes with nested selectable regions. Preserve browser selection ownership, lifecycle-specific clearing, menu dismissal and callback ordering. |


## Event loop, runtime, images and semantics

| # | Source and observed work | Experiment and verification |
|---|---|---|
| 49 | `crates/incular-desktop/src/lib.rs:748–770,2656–2662` enumerates monitors into a new Vec and asks for the primary monitor on each about_to_wait with a known window system. The change check follows enumeration. | First reuse monitor scratch. Then measure event-driven invalidation or bounded refresh only on platforms where hot-plug, work-area, scale and primary changes remain observable. Check stationary windows and auxiliary placement. Count native calls during pointer moves and idle wakes. |
| 50 | `crates/incular-desktop/src/lib.rs:1337–1359,2691–2711,2733–2766` checks minimized state in several paths and can issue redraws for both retry and demand. | Measure calls per turn. Reuse one runnable snapshot until an operation changes it, and coalesce duplicate requests if the host is doing redundant work. Preserve first hidden render, zero size, reveal deadlines, retry backoff, input command delivery and wake deadlines. Test 1 and 32 windows. |
| 51 | `crates/incular-runtime/src/tasks.rs:853–887` drains messages into a fresh Vec sized to the turn budget. | Give the consumer reusable bounded work storage. Return it after callbacks and ensure nested turns get separate storage. Test empty, single dispatch, saturated queues and completions racing with wake clearing. Verify budget fairness, no lost wakes and no callbacks after disposal. |
| 52 | `crates/incular-runtime/src/application.rs:3641,3754,3855–3867` and `crates/incular-runtime/src/frame.rs:1471,1616,1625` drain queues into newly collected vectors. | Trace actual command traffic before choosing a queue. Try an internal drain-into API with caller scratch for the busiest one. Check reentrant dispatch, commands queued during callbacks, cancellation, FIFO and no-work turns. Measure IME typing and bursty window commands separately. |
| 53 | `crates/incular-runtime/src/reactive.rs:347–392` snapshots other roots, rebuilds a dependency list and subscribes every other root again when a shared memo recomputes. | Diff dependency identity and order for unchanged sets. Reuse stable subscriptions only when root, source and callback semantics match. Measure a memo shared by 2 and 16 roots with stable dependencies versus branch flips. Test disposal, nested updates and stale subscriptions. |
| 54 | `crates/incular-runtime/src/ui_cache.rs:70–128` skips ordinary nondue frames but builds owners, registry borrows, trees and claims vectors on a sample. It also takes and repopulates the text reuse map. | Measure the sampled frame separately. Reuse plain-data scratch and alternate maps or retain entries by live generation. Keep RefCell guards scoped to the call. Test multiple registries, a borrowed registry, memory pressure, window reuse and maximum per-frame latency. |
| 55 | `crates/incular-runtime/src/frame.rs:8287–8301` collects all live action IDs before pruning the handler map when handlers_stale is set. | Measure how often a small rebuild trips this guard. Incrementally count registered action IDs at mount, replacement and unmount if full scans dominate. Test shared IDs, reparenting, rapid replacement and large tree removal. Confirm stale callbacks and captured resources are released. |
| 56 | `crates/incular-image/src/playback.rs:103–113,332–346` caches frame observers but collects a fresh callback vector on every live progress event. | Reuse a separate immutable chunk-listener snapshot with invalidation on subscription changes. Measure 1, 8 and 100 listeners with repeated progress. Test add/remove during callback, nested delivery, disposal, no progress replay and no frame-clock wake. |
| 57 | `crates/incular-image/src/stream.rs:801–824` takes the pending binding map, upgrades weak references into a Vec, then delivers once. | Compare an inline small snapshot with the common one-listener case. Preserve the precise time at which all weak references are upgraded, delivery after a callback panics, and borrow release before destructors. Measure single-image and many-listener completion bursts. |
| 58 | `crates/incular-image/src/resize.rs:369–397,403–426` builds horizontal interpolation samples separately per operation. Streaming decode also allocates two row buffers. | For repeated thumbnail sizes test a bounded reusable plan keyed by source and target width and reusable per-decoder row storage. Measure both same-size and random-size feeds. Preserve interpolation rounding, transparent pixels and decoding the unsampled tail for truncation errors. |
| 59 | `crates/incular-semantics/src/lib.rs:774–794` unions controls identifiers with repeated linear membership checks and clones the accumulated strings on growth. | Keep tiny sets simple. Try a temporary membership index and one final ordered allocation when merging many children. Test hundreds of duplicate and unique relations, stable order and shared Arc readers. Measure construction time and copied bytes. |
| 60 | `crates/incular-semantics/src/lib.rs:1309–1322` filters all roots for every detached node. | For large batches test pruning roots once at a safe boundary or tracking root membership. Verify that removal is visible when required. Preserve the 256-entry removal history, focus cleanup, revision accounting and generational reuse. Compare one root and thousands of roots under viewport churn. |

## How to report back

For each accepted change give the PR URL, head SHA, exact workload, before and after values, tradeoffs, local checks and latest CI status. Identify queued, running and failed checks separately. Separate measured results from open leads. For rejected attempts record why and remove the attempted change. Do not assume an optimization is needed just because it appears in this list.
