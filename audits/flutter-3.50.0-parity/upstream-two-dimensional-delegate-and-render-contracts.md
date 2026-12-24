# Two-dimensional delegate rebuilds and render extension contracts

The nine selected originals from `widgets/two_dimensional_viewport_test.dart`
passed unchanged in 49 expansions.

| Line | Native result |
| --- | --- |
| 186 | A throwing mounted cell reports one framework error and paints a fallback without aborting the frame. See the follow-up below. |
| 212 | The direct lazy rebuild hook returns true even for itself. Republishing the identical retained descriptor still reuses cells; publishing a different builder actually invokes it. |
| 567 | The eager rebuild hook returns false for the same immutable row list and true for a different list. A new descriptor over the shared rows keeps the mounted cell and its builder count; replacing the rows with an empty list removes the cell. |
| 1047 | Paired mismatch. The mounted axes independently expose their positions, policies, restoration IDs, increment handling, accessibility opt-out and now the decoration clips. The native grid uses one retained viewport with two position scopes instead of Flutter's keyed nested Scrollable widgets. |
| 1583 | Paired mismatch. Default native data leaves vicinity, offsets and visibility unassigned rather than using a signed invalid sentinel. Assigning offsets produces the same diagnostic line as Flutter. Mounted snapshots take real paint/layout offsets and visibility from each child; a cache-only cell stays not visible even with clipping disabled. |
| 2254 | Match under the [error-shape decision](upstream-error-shape.md). Flutter allows the signed invalid sentinel and asserts at the render builder boundary. Incular rejects a negative coordinate on either axis through checked ChildVicinity conversion, before any delegate callback. A huge nonnegative bounded index yields no child and a valid cell invokes the builder exactly once. There is no native subclass hook that bypasses this guard. |
| 2286 | Reference only. Native owns both metric publications; there is no custom layout subclass callback with discretion to omit them. |
| 2339 | Reference only. Native computes each layout offset internally; user code does not supply the per-child offset in a custom sequence callback. |
| 2363 | Reference only. The native layout drives its mounted children under measured constraints; there is no equivalent public hook that can return a child without giving it layout. |

Focused native evidence is in `flutter350_two_dimensional_delegate_rebuild`,
`flutter350_two_dimensional_delegate_bounds`,
`flutter350_two_dimensional_viewport_resize`,
`flutter350_two_dimensional_paint_clip`, and `scroll_scrollbar_2d`.
The scope, retained parent geometry and wheel tests support
the comparisons. Recorded does not mean matched: the separate
reference-only cases remain open differences.

## Mounted cell builder failure

All six unchanged platform variants of :186 passed. The native one-cell
viewport now reports exactly one “Builder error!” and paints an ErrorWidget.
Before this fix the callback panic escaped layout and no framework error
was reported. The authored native control with three cells confirms that
a failed cell, a missing cell and a healthy cell are distinct: the fallback
occupies its original slot, a null cell stays absent, and the last healthy
cell still renders at x=40. A quiet layout does not report again. A new
delegate retries and replaces the fallback while retaining both axis leases.

Only the mounted application builder is contained. A genuinely escaping
panic, tested by a throwing framework error reporter, still preserves the
lent attachment pair and open scroll activities on retry. The generic
renderer-neutral layout does not construct widgets. All 58 selected native
builder, decoration, layout and scroll-owner checks passed.

The exact parent-data original, seven focused native cases and the
default-feature-free facade build passed for the typed snapshot.

The updated axis and signed-input probes passed all seven selected pinned
expansions and all ten focused native guard and bounds tests.

## Two-dimensional scroll accessibility

The mounted Flutter reference publishes a vertical scroll node around a
separate horizontal node with distinct metrics and actions. Horizontal
`scrollLeft` moves to (400, 0); vertical `scrollUp` moves to (400, 480).
Absolute targets [20, 100] on the horizontal node and [150, 30] on the
vertical node read only the corresponding coordinate. The shared
`excludeFromSemantics` setting hides both axes' actions, not cell descriptions.
The authored fixture is `two_dimensional_axis_semantics_test.dart`.

Incular previously published neither position as a scroll node. The mounted
view now exposes both controller-backed positions; the inner horizontal
node owns the cell subtree. Absolute, directional and logical scroll
actions resolve the addressed position. Native checks cover geometry,
retained IDs through ordinary motion, suppression and stale IDs after opting
out, restoring the saved positions, and the non-interactive bare viewport.
A Dart debug assertion after a direct controller move while semantics are
excluded on the same mounted scroller was not reproduced as a native
requirement. The authored probe does not change the upstream coverage count.

The pinned Flutter probe and 32 focused Rust grid, contact, reveal and
ordinary scroll/sliver accessibility tests passed. Docs lint and type
checks could not start because Biome and TypeScript are not installed
in the cloud checkout.

## Neutral two-axis edge decorations

All six unchanged variants of :1047 passed again. The authored
`two_dimensional_edge_decorations_test.dart` mounts an Android-policy
grid in a smaller, centered viewport, distinct from the outer screen.
The neutral Flutter behavior builds a vertical and a horizontal glow
and passes the corresponding anti-aliased decoration clip to each.
A real contact pull at either leading edge emits one confirmation and
overscroll notifications only on the pulled axis. Neither offset moves.

The native viewport already produced contact overscroll with stationary
offsets, but had no indicator. The two retained positions now feed their
own neutral glow. With the same two-movement pull, the native fixture
sees one leading confirmation, one white painted glow at the expected
edge, stationary positions, and no glow when decorations are disabled.
Pinned Flutter and required WGPU Vulkan captures both change pixels only
on the requested edge of the real mounted grid. After release, each
raster returns to its own baseline byte for byte. Native also checks both
HardEdge and None viewport clipping; this is a spatial comparison, not
an exact cross-renderer alpha comparison.
Switching the inherited policy off and back on removes stale ink without
replacing either position or installing a viewport clip. The overlay
picture exists only while it paints. The default desktop path has no
indicators, decoration picture, or additional compositor registration.

This verifies the neutral glow, not independent stretch decoration
clips; the latter are compared below.
The authored probe adds no upstream registration. The focused native
scroll, edge behavior, viewport and retained memory tests passed (42).

```sh
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_overscroll_edge_routing -- \
  two_axis_grid_paints_the_requested_edge_only --exact --test-threads=1
```

## Explicit horizontal and vertical stretch clips

The authored Flutter fixture uses a design-neutral scroll behavior that
creates a stretch decorator for each axis. Its horizontal decorator
receives AntiAlias and its vertical decorator receives
AntiAliasWithSaveLayer. Both real positions stay pinned at zero
during a leading contact pull. Only the active axis has a nonzero
stretch and a clip. Resizing the MediaQuery to exactly match the grid
size leaves the stretch active but removes the decorator clip, as does
settling the pull.

The native fixture uses two explicit StretchingOverscrollIndicator
widgets around an otherwise unclipped mounted grid. For all four
axis/media combinations, the actual retained display list contains only
the active axis's wgpu stretch operation and the corresponding coverage
command when needed. Idle and settled frames have neither operation;
the test checks the offsets and retained tree as well.
This control covers explicitly composed decorators. The automatic
path and original disposition are addressed separately below.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe two_dimensional_stretch_clip_test.dart
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_overscroll_edge_routing -- \
  explicit_grid_stretches_clip_only_the_pulled_axis --exact --test-threads=1
```


## Automatic horizontal and vertical stretch clips

The same design-neutral Flutter probe and all six variants of original
:1047 passed again. In the native counterpart, the nearest scroll
behavior selects the stretch effect without adding explicit widgets.
Before the fix the measured grid returned no stretch operation or
decoration clip for a real horizontal pull. The grid now retains its
two independent edge states. The default HardEdge and custom AntiAlias
or AntiAliasWithSaveLayer clips apply only to active axes whose viewport
extent differs from the surrounding MediaQuery. Matching only the
width suppresses the horizontal clip, not the vertical one. The
viewport's own clip remains independent.

A diagonal Free drag nests the horizontal effect inside the vertical
effect. Disabling the policy while the drag is active removes both
stages; reenabling it returns no stale effect. The viewport and both
position attachments survive. Idle grids allocate no stretch stage,
and removing an active decorator leaves its retained cells in place.

Required WGPU Vulkan readback compares all 480,000 pixels for each
axis in both nonlinear shader and affine matrix modes against the
explicit native decorators. The pulls visibly change the striped
grid; after a held release, every pixel returns to baseline with
both offsets still at zero. The neighboring two-axis glow raster
passes unchanged. All 58 focused Rust behavior, viewport, and memory
checks and three WGPU tests passed. This is not a claim of byte
equality with Flutter's rasterizer. The original is a paired
mismatch for the nested Scrollable widget identities and how default
physics are represented, not for the per-axis decorator clip.


### Mixed per-controller glow and stretch

The authored pinned Flutter test uses a design-neutral scroll behavior
with different effects per axis and a real diagonal contact. On the
pinned viewport the horizontal glow is inside the vertical stretch,
but a vertical glow is outside the horizontal stretch. Both offsets
stay pinned while pulling.

The mounted native grid previously painted both types of glow outside
the stretch. An inherited per-controller policy now places horizontal
ink inside the active vertical effect and leaves vertical ink on top,
preserving the existing viewport clip and positions. Both reference
variants and all 32 focused native edge tests passed. Required Vulkan
WGPU comparisons of both mixed shader modes match their explicit
native decorators across every pixel of the 800 × 600 frame, then
return to baseline on release. The adjacent glow, shader-stretch, and
matrix-stretch raster tests also passed. The authored comparison
does not add an upstream registration.

## A held contact when both axis ranges disappear

The pinned `two_axis_pending_extent_membership_test.dart` starts a touch at
zero in a scrollable grid, reduces both maximum extents to zero, and restores
them before the first move. In locked and free modes the old touch stays at
(0, 0). A fresh touch with the same movement reaches (32, 0) in locked mode
and (32, 8) in free mode.

The native locked baseline incorrectly let the old touch move to (32, 0).
The viewport now checks touch eligibility after both positions publish their
extents. A locked route is retired if its owning position no longer accepts
drags. An already accepted shared pan cannot continue when neither position
accepts it; losing only one range does not disable the other axis. The native fixture
keeps all originally visible cells and both mounted position attachments.
These 60 focused native checks and the two pinned authored variants do not add
original Flutter registration credit. They verify the zero-offset case, not
Flutter's separate range maintenance at an already nonzero offset.

The mounted viewport variant begins at (160, 120), with both positions
in range. Collapsing both extents clamps both offsets to zero; regrowing
the extents does not restore the old offsets or reactivate the held
touch. The same mounted cell moves from (40, 80) to (200, 200), keeping
its identity and the same two scroll position attachments. A fresh
contact again reaches (32, 0) or (32, 8), respectively. The comparison
uses real mounted grids rather than a bare scrollable with synthetic
dimensions. No original registration is credited for this variant.
All five pinned viewport probes and eleven focused runtime checks passed.

A second mounted variation starts dragging before the resize. A 40 px
horizontal and 10 px vertical move changes (160, 120) to (200, 120) in
locked mode, or (200, 130) in free mode. Both engines clamp to (0, 0)
and retain the keyed cell and positions through collapse and regrowth.
Two fast moves from the retired touch do not restart scrolling, and
release produces neither a fling nor a tap. The next drag and tap
both work. These are authored controls, not upstream registration
credit.

### A pending pan competing with a child tap

The outcome differs when a tappable cell competes with the shared pan
at pointer down. The old touch has not yet won. After both axis ranges
collapse and return, the same touch still moves to (32, 8), then
(70, 20) in free mode. Incular previously stayed at (0, 0). A stationary
release over the same retained cell still taps exactly once. In locked
mode the old movement remains inactive because Flutter removes those
axis recognizers at zero extent; a stationary release still taps.

Pinned Flutter's `Scrollable._handleDragCancel` cancels the hold or drag,
but `RawGestureDetectorState._syncAll` reuses a recognizer when its type is
unchanged. Incular now preserves unresolved shared-pan contenders when
range changes rearm that same gesture type, while ending an accepted
hold or drag. Explicit policy and gesture-type changes still retire
incompatible routes. These mounted checks do not add upstream
registration credit.

Moving while both ranges are zero distinguishes pending motion from a
recognized drag. A 4 px move stays below touch slop. After regrowth, the
next 32 px horizontal and 8 px vertical move produces (36, 8), including
the original 4 px, then (74, 20). A 40 px move instead resolves the
gesture while both ranges are empty; after regrowth, the old touch
neither scrolls, flings, nor taps. A new drag and a new tap still work
in both cases. All 13 pinned probes and 11 focused native tests passed.
