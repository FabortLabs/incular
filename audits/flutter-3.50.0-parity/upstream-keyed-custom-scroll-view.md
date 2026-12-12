# Keyed CustomScrollView center and anchor

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`.

The five original center/anchor registrations in `widgets/custom_scroll_view_test.dart` passed on the pinned Linux reference, including both registrations named `CustomScrollView.center`. The zero-area registration at line 169 was covered separately; see [zero-area scroll viewports](upstream-scroll-zero-area.md).

Incular's existing numeric center could lay out either side of an index, but callers could not name a direct sliver by key. Both `CustomScrollView` and `Viewport` can now resolve an explicit key on every update, independently of the keys of box descendants. The original numeric API is unchanged. The direct key must match exactly one sliver in debug builds, as in Flutter's Viewport constructor.

| Pinned registration | Native comparison |
| --- | --- |
| :10 center update 1 | Partial. A keyed outer layout builder retains the origin when its nested render sliver changes, and the previous box goes away. The native fixture rebuilds the scroll view's descriptor; it does not exercise Flutter's independent stateful element replacing its render sliver with the viewport configuration untouched. |
| :49 center update 2 | Replace and reorder direct slivers from `a,b,c` to `c,d,a`; the center changes from `b` to `d`. Both updates settle and the new zero-offset box and both neighbours are checked. |
| :78 center | At an 800×600 viewport, `a` and `b` are 800×100 at y=0 and y=100. |
| :106 center | `a` is 800×100 at y=-100 offstage and `b` is at y=0. |
| :137 anchor | With the center at `b` and anchor 1, `a` and `b` are 800×100 at y=500 and y=600, respectively. |

The retained native tests also move an unchanged center key to a different index, use the raw Viewport builder, and reject ambiguous or descendant-only center keys. Sliver keys here select the viewport center; this is not a claim that arbitrary sliver-local state or unkeyed descendants survive every move.

All 17 focused native tests passed across keyed centers, zero-area viewports, and legacy numeric-center anchor ranges.


## Reactive replacement behind the existing center key

The existing constraint-only nested sliver builder reused its original
result after its signal changed with identical layout constraints.
`SliverLayoutBuilder::reactive_sliver` opts into observing the current
callback's reads. A signal change requests layout and invalidates the
nested sliver; the viewport descriptor and outer center key are untouched.
While the callback's read set is unchanged, existing subscriptions are
reused. A signal no longer read by the replacement does not request a
frame. The constraint-only builder does not install subscriptions.

The unchanged `:10` test and authored probe cover a local state update
that drops the old 800×100 box, places the new one at (0,0), and keeps
the preceding sliver at y=-100. The viewport retains the same render
identity. The native counterpart uses a signal instead of Flutter's
StatefulBuilder setter, without scheduling an explicit widget update.
Thirty-four focused native tests passed. The authored probe adds no
registration credit of its own.

## An unknown leading edge before the center

The authored comparison places a nullable fixed-extent list before the
center of a 100 px viewport. The center box is 160 px tall. Initially
Flutter reports negative infinity before the scroll origin,
with a positive maximum of exactly 60 px. At offset −315 the last
40 px row starts at y=−5 and the now-known minimum is −320 px. The
positive maximum stays 60 px.

Incular used to report an internal seek estimate of roughly −171.8
billion px as the minimum. The leading and trailing runs now report
their unknown ends independently. The forward extent is published
directly so it isn't lost when the content total is rounded after
adding a much larger reverse estimate. A native attachment check
verifies that an independent forward-edge change emits one metrics
notification even when the floating-point content total doesn't
change. A scrollbar has no thumb while either edge is unknown, then
returns when the range is determined. This adds no original
registration to the ledger.

The pinned probe and 52 focused Rust checks passed.

### Screen-reader action at the resolved edge

The expanded probe dispatches an actual semantics ScrollToOffset
request with a negative y coordinate and an unrelated positive x.
Both frameworks keep the same scroll semantics node, move to −315
and then −320, and drop only the backward ScrollDown action at the
exact minimum. Both keep the forward and absolute-offset actions.

On the first frame that discovers the end, Flutter's scroll position
already reports −320 but the accessibility node still publishes
negative infinity. It publishes −320 on the following idle frame.
Incular already exposes the resolved extent on the discovery frame.
This intentional timing difference does not delay the screen reader's
new range. The pinned probe and ten focused native checks passed.

### Two unknown ends in a right-to-left viewport

Two nullable fixed-extent lists flank the center of a horizontal RTL
viewport. In a 100 px viewport the first forward tile starts at x=60.
At offset −315 the last backward tile starts at x=65, and at +85 the
last forward tile starts at x=−15. Each of those 40 px tiles receives
hits in its visible portion. Before the native fix, both tiles that
were visited with an unresolved range incorrectly started at x=0.

The reversed retained layout now uses a shared local mirror origin
when the content estimate is too large to represent consecutive
logical pixels. The paint, coordinate, hit-test, and cache conversions
share that origin without changing the seek estimate or simple box
scroll views. On revisiting the center, pinned Flutter may publish an
unknown bound again as the terminal tile leaves cache. Incular retains
a discovered end for the same delegate, and therefore does not rerun
that terminal builder query. This does not claim exact parity for
reopening estimated bounds.

The pinned probe and 32 focused Rust checks passed for geometry, hit
targets, anchor behavior, cache geometry, and obstruction reveal.

The paired paint run alternates opaque colors in each direction.
All 100,000 pixels across the five 100 × 200 frames agree with the
center-relative bands on the pinned tester and required Vulkan/wgpu.
The check sees the viewport edges and every band, with no tolerance
or unverified compositor substitution.
