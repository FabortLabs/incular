# CustomPaint paint order and sizing

All eight originals in widgets/custom_paint_test.dart passed against pinned Flutter 3.50.0. The focused Rust runner passes all five tests.

- :43: real callbacks run in exactly background, child, foreground order.
- :124: six retained updates measure respectively 0×0, 800×600, 20×20, 800×100, 800×600, 0×0. The optional child overrides the preferred size and a preferred width of 2000 clamps to the available width.
- :198 and :206 match both IntrinsicWidth/IntrinsicHeight layout and, after the follow-up below, all four direct intrinsic queries.
- :214 pairs at the physical-view metrics boundary; see Empty CustomPaint at zero physical view size below.
- :166 and :193 pair; see Painter cache hints below.

Run Rust with cargo test --locked -p incular-widgets --test flutter350_custom_paint_parity -- --nocapture.

## Custom painter hit policy

Two authored pinned Flutter probes and two retained native tests use
actual touch taps. A background painter accepts hits by default even
with an empty display list, or can decline to let a sibling receive the
tap. A foreground painter defaults to leaving the child alone. Returning
true claims the point before the child; returning false leaves it to
the child. The delegate sees the local point. All 21 focused native
painter, semantics, and decorated-sliver tests passed.

## Independent paint and accessibility invalidation

The pinned authored probe and native regression hold semantic regions
while a replacement repaints, rebuild those regions on a size change
even when shouldRebuildSemantics returns false, and then change only
semantics while shouldRepaint returns false. The keyed region keeps its
node ID across all four states. The region-builder call trace matches
the three required sizes. The built regions are retained per mount
rather than shared by cloned descriptors.

The unchanged `widgets/custom_painter_test.dart:795` also pairs as an
intentional callback lookup difference. Two new delegates each receive
one should-rebuild comparison, but declining both leaves the first
actual region and semantic revision unchanged. Only one region build
runs. Flutter reads the builder getter four times on the original setup;
Incular reads it once per retained delegate (three across the three
objects), without revisiting the getter on subsequent frames.

## Pinned custom painter semantics structure

Four original `widgets/custom_painter_test.dart` scenes pair:
:27 has no semantic node when neither painter supplies regions;
:37 and :75 expose a single 1×1 region at (1,1) within the full
800×600 paint boundary, including its RTL metadata. :113 groups the
background region, actual text child, then foreground region. The
retained paint's grouping preserves that order rather than letting
a geometric reading-order pass move both small regions ahead of the
text. All 35 focused native tests passed, including neighboring
sliver reading-order regressions that are intentionally unchanged.

## Region metadata, enablement, and retained identities

Paired `custom_painter_test.dart` :293, :336, :381, :725, and the
dynamic registration at :828 (all eight list changes). The painter
regions preserve the table role and the invalid editable-field
annotation. The same mounted painter supports semantics off, on, off,
and on. Duplicate region keys raise a structured generated-child error
that names the duplicate key. Keyed nodes survive insertion, removal,
and movement; unkeyed lists match the expected reading order.

:765 also pairs as an intentional callback lookup difference. Reusing the
same painter at 20, 20 and 40 pixels builds its real region at 20 and 40
only. It preserves the keyed 1 × 1 RTL region at (1, 1) and never invokes
the replacement comparison. The native painter reads its builder once;
Flutter reads its getter four times during the initial setup.

Both unchanged originals and 28 focused native painting and accessibility
tests passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/custom_painter_test.dart \
  'CustomPainter rebuilds semantics upon resize' \
  'CustomPainter does not rebuild when shouldRebuildSemantics is false'
cargo test --locked --offline -j1 -p incular-widgets \
  --test custom_paint_semantics --test flutter350_custom_paint_parity \
  --test flutter350_custom_painter_repaint -- --test-threads=1
```

## Mounted painter repaint source

The authored Flutter case and native test change the actual painted
color from red to blue via a notification, without invoking the region
builder. A source replacement detaches the old source, leaves the
existing picture intact, and only the new source can repaint it green.
Native layout and rebuild counts stay unchanged; unmount releases the
last subscription. All 24 targeted native tests passed.

## Dispatching a painted region's accessibility actions

The pinned :425 registration pairs. The retained Runtime actually
dispatches all 23 actions advertised by a painted semantic region,
including the original selection base/extent, replacement text,
cursor-extension booleans, directional scrolling, and accessibility
focus notifications. The region requires no keyboard-focusable
editor. Its empty geometry boxes already pass ordinary touch to the
real child, so the accidental IgnorePointer action mask was removed.
The full 12-case native region target and this Runtime case passed.

## Painter property replacement

Paired :171. The same keyed 2×2 semantic region moves from (1,2)
to (5,6) while its label, value, both adjustment hints, descriptive
hint, text direction, checked and selected states, and eight actions
update. Explicit selected=false is no longer lost as an unspecified
flag. A desktop AccessKit control verifies absence → false → true →
absence on one unchanged native ID and confirms that the initial
false update emits a real patch. The web serialization follows the
existing role filter; browser execution was not verified in this
toolchain because its wasm standard library is not installed.

Thirteen focused painter tests and five desktop projection tests passed.

## Full painted-region metadata

The pinned :652 case pairs. The same generated region exposes
its strings and adjustment hints, URL, heading level, value lengths,
identifier, tooltip, direction, framework tag, specified role,
controlled-node identifiers, phone input type, and invalid state.
Both action hints survive without creating new pointer actions.
The painter-specific tag stays on the generated semantic node,
not its empty visual child. Value lengths are declarative Unicode
scalar counts, not an input limiter. No new native OS length
property is claimed.

All 39 focused native painter, adjacent semantic, and desktop
projection tests passed.

## Raw painted-region flags

The pinned :540 case pairs. Both raw flag combinations retain their
checked and toggled state, selection presence, independent focus
annotation, text/editing flags, and role and route flags on the same
portable nodes. Declaring accessibility focus does not move keyboard
focus. This comparison targets the portable semantics graph; desktop
AccessKit exposes one checked/toggled property rather than two.
All 15 focused native painter semantics tests passed.


## Direct intrinsics of childless painters

The two pinned childless originals now pair. All four dry queries
at an unbounded cross extent return 20 × 30 for a finite preferred
size and 0 × 0 for fill-to-constraints, Incular's counterpart to
Flutter's infinite preferred size. The native queries run before
layout and do not invoke the painter. The mounted intrinsic parent
checks still pass; this does not change children or paint order.

## Unbalanced recording isolation

The pinned :58 original passed. Its companion invokes a retained
CustomPaint with actual playback commands for all four imbalances:
one and two extra saves, and one and two extra restores. Each produces
one rendering error with the correct count and matching corrective
hint. The malformed list cannot alter the real child's drawing.
An authored foreground case exercises the real Canvas.finish panic:
the child still paints and the next frame can install a valid recording.
The 11 focused sizing, recording, hit, and repaint tests passed.

## Restored painter-region boundaries

Seven existing native cases reproduced a regression on the unchanged
baseline: a plain region label could merge into its surroundings instead
of having its own bounds and accessibility identity. Each generated
region is now an explicit node. The automatic painter boundary keeps
its children separate in background, child, foreground order, including
a child that supplies only ordinary text. The existing keyed diffing
and size-change cases again keep independent IDs and native bounds.

Five pinned Flutter originals (no regions, foreground, background,
combined order, and resizing) passed again. All 68 focused native
tests passed, including routing the 23 painter actions, overlay order,
ordinary implicit label merging, and sliver semantics. Previously
paired registrations were not counted again.

## Painter cache hints

The two pinned originals passed. A mounted CustomPaint records
the real 400 × 200 blue background and retains the complex/static
hints on that picture. Updating the same widget to a 200 × 100 red
foreground moves the hints to the actual foreground picture and
changes them to simple/will-change. The flags stay scoped to that
picture and do not move into the combined scene list. Setting either
flag without a painter is rejected with a typed error; both flags can
be false on a child-only widget.

The 17 focused widget tests and four retained layer tests passed.
These flags are advisory metadata, not a promise of WGPU raster
cache allocation or a performance improvement.

## Empty CustomPaint at zero physical view size

The pinned original changes TestFlutterView's physical size to zero
and completes a frame containing Center and a painterless CustomPaint.
The native Runtime counterpart likewise receives a physical metrics
event before its frame, rather than only substituting a tight child
constraint. The widget measures zero and emits no draw command,
clip, or error. The same element and render object survive recovery
to a 1600 × 1200 physical view at DPR 2 and return to zero. It stays
zero-sized, centered at (400, 300) logical pixels when the view has
area. This is view-metrics and frame evidence, not an OS window resize.
The original and all 10 focused native zero-area cases passed.

## Shared background and foreground semantics refresh

Two authored pinned cases test changing the actual callback output, not
merely the presence of a getter. Resizing a previously vetoed replacement
from 100×100 to 120×120 invokes the latest callback and retains the same
semantic node. At unchanged size, a foreground update that requests a
semantic rebuild refreshes the shared boundary: the latest background
also contributes, even though its own replacement asked not to rebuild.
A subsequent vetoed background with no builder leaves its previous
region present until the next foreground refresh.

Incular previously left the background label stale on a foreground
refresh. The two positioned regions now share a per-mount cache when
both painters are assigned and at least one supplies a builder. The
mounted test verifies both initial callbacks, no callbacks on a veto,
the two new labels and unchanged IDs after a shared refresh, and
retirement of only the background node once its absence is accepted.
The two painters record only their initial pictures. All 39 focused
native checks passed, including the no-repaint assertion. The single
painter path is unchanged. This comparison does not cover simultaneous
loss of both builders or change the partial status of the two originals'
Flutter-specific getter-count assertions.

## Accessibility boundary changes retain an active editor

The pinned authored editor fixture tests a background painter alone and
a background painter with a second foreground painter. The painter starts
without regions, adds a labeled region, removes it, then supplies a
different label. Flutter keeps the unkeyed editor element, render
object, bounds, focus, selection, and text-input connection throughout.
A real Backspace deletes the selected middle of “draft” to produce “dft”.

On the previous native build, adding the first region remounted the
active editor in both configurations. The native stack now owns its
conditional semantics annotation directly; private slot keys preserve
the unkeyed child when generated siblings appear or leave. The paired
owner stays mounted and discards inactive region data so the old label
cannot return when the boundary is enabled again. Both pinned probes and
all 53 focused native checks passed. This regression does
not change the upstream registration count.

## Do not build painter regions without an accessibility owner

The authored [pinned demand probe](reference-probes/test/custom_painter_semantics_demand_test.dart)
counts the callbacks returned by the background and foreground
painters, not calls to their getters. They do not run at 40 × 20
or after a disabled resize to 60 × 20. Activating semantics publishes
both real labels and rectangles at 60 × 20. Resizing to 80 × 20
while disabled is again silent. Reactivation builds at the latest
size; a last-handle release and reacquisition between frames also
build a fresh graph.

Incular previously built these regions in layout even when no
accessibility owner existed. The region builders now observe the
window's collection demand, so ordinary painters and unrelated
subtrees are not invalidated. An owner epoch invalidates stale
regions on a rapid release and reacquisition. The native callback
still materializes regions during layout; it has not moved into
Flutter's semantics assembly phase. The focused native probes
check one and two painters and the actual mobile projection.
The authored demand probe adds no registration credit.
The pinned authored probe, both unchanged upstream cases at :381 and
:765, and 75 focused native checks passed. The getter-call difference
at :765 is unchanged.

### A debugger mounted by a later layout builder

The authored [first-frame probe](reference-probes/test/late_painter_semantics_debugger_test.dart)
starts without accessibility demand, and lays out a custom painter
before a sibling whose layout builder mounts SemanticsDebugger.
Flutter builds the painter's region in the same frame. Incular
previously finished that frame with an owner but no painter region.
A changed painter-demand revision now flushes the newly dirty
layout dependency before the frame publishes semantics. An unchanged
revision takes the usual single layout path. This authored probe adds
no upstream registration credit.
The pinned authored probe and 59 focused native checks passed,
including debugger input and retained-work performance contracts.

### Checking a finished painter recording

Ordinary Canvas completion restores outstanding frames for safe
picture replay. That used to conceal mistaken saves and restores from
a mounted CustomPainter when its delegate handed back the already
balanced command list. The recording now retains the original
imbalance for the painter boundary, while replaying it as a separate
picture does not transfer that diagnostic to the caller.

The pinned real-canvas probe catches one or two unmatched saves and
an extra restore in a foreground delegate, retaining the focused
child and its render object through recovery. The native mounted
test additionally checks two extra restores, removal of the old
foreground without discarding the child, no repeated report in
idle frames, and the recovered foreground on the same child.
The existing :58 disposition is unchanged.

The unchanged :58 pinned original, the new pinned probe, and all
18 selected Rust painting, recording, and repaint checks passed.
