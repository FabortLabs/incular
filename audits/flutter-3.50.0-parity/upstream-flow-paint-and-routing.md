# Flow paint, repaint and overlapping input

Pinned Flutter 3.50.0 `ab2912035e`; unchanged Incular production `c647cb85`.

All six exact Flutter registrations passed. The original repeated
hit test (:64) starts at the same overlap and records [0,1,2,1]
on both. A change to the existing Flutter repaint Listenable
moves the overlapping click to child 0. Incular's equivalent
delegate state changes without invalidating its layout; the next
click still targets child 1. Replacing that actual delegate moves
the hit to child 0. Partial: Rust has no public Flow repaint
Listenable, so the test uses its existing retained delegate data
and proves the explicit replacement control.

Duplicate child painting reports the same offending index (:117)
via a Rust panic and typed error, not Dart's FlutterError string.
Requested alpha .2 appears in submitted Rust paint commands
(:142), not a comparison to Flutter's private nested layer types.
The zero-area Placeholder frame (:210) measures zero on both.
Default/custom clip properties on Flow and Flow.unwrapped
(:160, :185) passed only on Flutter and are not represented by a
public Rust clip setter or unwrapped constructor.

A separate pinned test changes requested paint order in the same
overlapping two-child layout. Flutter hits [1] and then [0] for
[0,1] and [1,0]. Rust hits [1] both times. This is deterministic
selection of the last child by index rather than the delegate's
last paint call, distinct from the repaint subscription gap.
See `flutter350_flow_upstream_parity` and
`flow_delegate_paint_order_test.dart`.

### Delegate order controls paint and hits

The pinned two-child authored comparison now matches. With overlapping
children, delegate calls [0,1] produce that draw order and hit [1];
calls [1,0] produce reversed draw order and hit [0]. Native geometry
and semantics keep their retained child identities, but the composed
and hit-tested order is the one actually painted; omitted children are
not attached to the paint itinerary. The original repaint-provider
registration (:64) is still open at this checkpoint.

### Repaint without build or layout

Pinned :64 now matches using the same unbounded AnimationController
as a repaint Listenable. The first hit trace is [0,1,2,1]; setting
the live controller to 50 changes the same overlap from child 1 to
child 0. The retained tree does not rebuild or remeasure any child.

An authored bounded controller on the pinned reference and native
runtime also reports paints at [0,0,0.3] with unchanged layout
counts and the moved hit target. The initial zero-value tick does
repaint in Flutter. Native render subscriptions wake the runtime,
detach on replacement, and tick the same Flow render without adding
a ticker widget around its child tree. Delegate painting and the
last paint order are now committed in paint, not during layout.

### Wrapped and unwrapped clip coverage

Pinned :160 and :185 pair with the default HardEdge setting and same
retained Flow render across Clip.none, HardEdge, AntiAlias and
AntiAliasWithSaveLayer. Native tests also read the actual viewport
draw clip and the isolated save layer, use overflowing translated
content, and confirm these updates do not remeasure the delegate.
The regular constructor adds child repaint boundaries; unwrapped
leaves them out. The existing Flow and repaint tests still pass.

### Flow paint errors and retained opacity

The unchanged :117 and :142 originals both passed again. An invalid
infallible native Flow paint request now fails the whole paint
transaction without panicking. The draw records from the failing
delegate are not published. In the mounted two-child regression one
structured framework error identifies the actual delegate and child
zero, the prior compatible scene remains unchanged, and a later valid
delegate paints successfully in the corrected order. Flutter throws
inside the delegate and reports the failure through the pipeline;
Incular reports after the delegate returns, so this is a paired
difference, not a claim about user side effects after the failed call.

The opacity scene still emits exactly one .2 operation and retains
alpha 51/255. Inspection of its live composition tree shows the
delegate's translation above the opacity layer; Flutter reports an
OpacityLayer above its TransformLayer. This is a paired layer-order
difference, even though the opacity value agrees. No renderer change
or pixel-equivalence claim is involved. All 12 focused native tests
passed.

### Same-frame reveal after zero opacity

The authored pinned `flow_opacity_boundary_capture_test.dart` and
required-backend wgpu trace compare five whole 800 × 600 frames on the
same mounted delegate. An omitted child takes no taps; a submitted
child at zero opacity remains tappable, with no opacity effect in the
published frame. Both reveals draw an exact 20 × 20 green patch in the
same frame, without another layout or build. Previously the first
restore left the patch red because the delegate tried to update a layer
that had just been retired at zero. The paint-time update now uses the
owned layer lifecycle, and an omitted dirty slot no longer triggers a
false invariant failure. This is authored coverage; the original
layer-order difference above remains.

### Accessibility coordinates after painting

The authored pinned `flow_paint_semantics_position_test.dart` uses
DPR 1 and a 20 × 20 semantic child. Flutter publishes its first
paint position (10, 20). After a repaint-only move it keeps the old
semantic bounds until an explicit semantics invalidation, then
publishes (50, 20) with the same ID.

Incular previously published (0, 0) even on the initial frame,
because the delegate had not committed its paint transform yet.
The runtime now drains semantics dirtied by paint before returning
the frame. The mounted mobile projection sees (10, 20) initially
and (50, 20) on the move itself, with the same ID, no additional
layout and no update on an unchanged frame. The immediate
republication is deliberate; the reference's stale intermediate
position is not claimed as a match. This is authored coverage.

## Dry and intrinsic size without materializing or painting a child

The authored pinned `flow_dry_layout_test.dart` verifies a Flow with
preferred size 50 × 40, a dry cap of 32 × 25 and a 50 px maximum
intrinsic width at a 25 px cross extent. None of the three queries
lays out or paints a child; only the later real layout visits it.

Incular's optional `FlowDelegate::get_dry_size` now supplies these
measurements. Cold measurement uses the retained descriptor's policy
without running its builder or creating paint slots. The normal
layout and paint callbacks still run independently. Declining the
optional measurement leaves pure queries unavailable, as for the
other custom layout delegates. This authored case adds no original
registration credit.
The authored pinned case and all 31 focused native checks passed.
