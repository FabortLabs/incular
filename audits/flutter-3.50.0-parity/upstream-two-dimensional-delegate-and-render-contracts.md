# Two-dimensional delegate rebuilds and render extension contracts

The nine selected originals from `widgets/two_dimensional_viewport_test.dart`
passed unchanged in 49 expansions.

| Line | Native result |
| --- | --- |
| 186 | A throwing mounted cell reports one framework error and paints a fallback without aborting the frame. See the follow-up below. |
| 212 | The direct lazy rebuild hook returns true even for itself. Republishing the identical retained descriptor still reuses cells; publishing a different builder actually invokes it. |
| 567 | The eager rebuild hook returns false for the same immutable row list and true for a different list. A new descriptor over the shared rows keeps the mounted cell and its builder count; replacing the rows with an empty list removes the cell. |
| 1047 | Partial. Both mounted positions are independently attached. Axis validation, default clip, wheel direction, restoration IDs, shared keyboard increment configuration, and independent physics overrides have live tests. The focused accessibility probe covers both scroll actions and the shared opt-out. Native does not construct Flutter's two nested Scrollable widgets or provide the same per-axis decoration clip. |
| 1583 | Paired mismatch. Default native data leaves vicinity, offsets and visibility unassigned rather than using a signed invalid sentinel. Assigning offsets produces the same diagnostic line as Flutter. Mounted snapshots take real paint/layout offsets and visibility from each child; a cache-only cell stays not visible even with clipping disabled. |
| 2254 | Paired mismatch. Flutter allows the signed invalid sentinel and asserts at the render builder boundary. Incular rejects a negative coordinate on either axis through checked ChildVicinity conversion, before any delegate callback. A huge nonnegative bounded index yields no child and a valid cell invokes the builder exactly once. There is no native subclass hook that bypasses this guard. |
| 2286 | Reference only. Native owns both metric publications; there is no custom layout subclass callback with discretion to omit them. |
| 2339 | Reference only. Native computes each layout offset internally; user code does not supply the per-child offset in a custom sequence callback. |
| 2363 | Reference only. The native layout drives its mounted children under measured constraints; there is no equivalent public hook that can return a child without giving it layout. |

Focused native evidence is in `flutter350_two_dimensional_delegate_rebuild`,
`flutter350_two_dimensional_delegate_bounds`,
`flutter350_two_dimensional_viewport_resize`,
`flutter350_two_dimensional_paint_clip`, and `scroll_scrollbar_2d`.
The scope, retained parent geometry and wheel tests support the partial
observations. Recorded does not mean matched: the separate partial and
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
clips. The original remains partial because native does not create
Flutter's nested Scrollable widgets or forward the per-axis stretch clip.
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
This covers explicitly composed decorators. It does not claim automatic
per-axis stretch decoration or close the combined original :1047.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe two_dimensional_stretch_clip_test.dart
cargo test --locked --offline -j1 -p incular-widgets \
  --test flutter350_overscroll_edge_routing -- \
  explicit_grid_stretches_clip_only_the_pulled_axis --exact --test-threads=1
```
