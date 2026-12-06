# Box hit-test coordinate paths

Pinned `rendering/box_test.dart:856,882,966,1037,1108` passed by exact
name. The Rust paths verify shared entry order and transforms through a
borrowed box view, point projection for null, identity and translated
inputs, inverse paint mapping versus forward raw mapping, and the
delegate's handled result. A singular paint transform does not invoke
a delegate. The out-of-band API requires exactly one transformation
by type, accepts singular raw transforms, and rejects a singular paint
transform in debug. Its transform does not leak into sibling entries.

The mounted pointer path uses the same paint-to-local inverse helper.
The targeted retained tap and rotated/scaled drag tests also passed,
including local deltas, global slop thresholds and sibling recognizer
arbitration. Rust stores a two-dimensional affine transform; the tested
matrices all operate on that plane.

### Proxy follower hit gating and semantic translation

Pinned rendering/proxy_box_test.dart :631/:641/:652/:664 and the mounted
native fixture compare all four leader-present/absent and
show-when-unlinked combinations at the local origin. Before the fix,
the hidden orphan accepted a real press/release and invoked its child.
The ordinary hit path checked visibility after taking the follower's
transform branch, and the combined pointer walk explicitly fell back
to that ordinary path for a hidden follower. Both now stop at the same
visibility decision before transforming. The standalone linked-layer
control rejects any hit target, not just the follower wrapper.

Pinned :619 checks that the translation setter marks semantics after
initial layout and each real value change. The native retained probe
changes (0.5,0.5) to (0.4,0.4) and (0.3,0.3) on a 200×200 box. The
same semantic node keeps its size and moves from (100,100) to (80,80)
and (60,60), with 10⁻⁵ px tolerance for stored f32 fractions. This
compares the effect of invalidation, not a private mark-call counter.

The focused runtime proxy (2), linked transform (7), and widget
linked-layer (20) suites passed. No live window or OS input was needed.

### Follower unlinking and stationary pointer geometry

The authored mounted Flutter and Incular probes keep a follower mounted
while removing and replacing its leader. A press admitted before unlink
still completes on its captured route. New taps at either the former
leader or the layout slot miss the hidden follower. Relinking moves hits
to the new leader, not the old location; a visible orphan then responds
only at its normal layout placement.

For a stationary mouse, moving the leader (80,60) and back gives
enter→exit→enter. The follower's focus-node offset also moves from
(55,70) to (135,130) and back. Incular formerly kept the mouse hover
until a later input event. The frame now invalidates hover for
compositor-only geometry and publishes current links before hover,
focus, or semantic readers, with one shared pre-paint publication per
geometry stamp. The native probe disables semantic collection and
verifies the result both with and without a focus attachment. The move
uses no layout or repaint. These authored cases do not add upstream
registration sites.

### Retained proxy layer identity on repaint

Pinned rendering/proxy_box_test.dart :437/:451/:460/:471/:482/:493/:504/:516
and the native retained scenes exercise shader mask, backdrop filter,
rectangle, rounded rectangle, oval, path, physical model and physical
shape. Each starts at a tight 10×10 size and forces another paint, then
reads the real effect layer identifier and its resolved paint output.
All eight retain the same layer ID, visit paint again without layout,
and keep the corresponding display list unchanged. Native oval clips
use an analytic oval layer instead of Flutter's internal path layer.
This comparison establishes layer lifetime, not pixel equivalence.

Pinned :529 and the native test now both use the original 0.1-radian
X-axis matrix over a repaint boundary under tight 10×10 constraints.
The native compositor keeps the actual transform layer ID and its
projected Y scale across a real repaint without layout. This tests
layer reuse, not perspective or retained depth. Both pinned originals
and 20 focused native proxy and FittedBox tests passed.

### Layer-link handoff and duplicate leaders

The two pinned `rendering/object_test.dart:386,428` originals pass.
A checked native frame accepts a link moving between two retained
leaders in either order. The target at (70, 0) and the target at (70, 30)
retain their render IDs; the link tracks exactly one after each frame.
Leaving both attached on the same link produces a typed debug-frame
error; resolving the conflict restores normal display on the next frame.
Low-level unchecked composition and release keep the established first
drawable leader fallback, and separate Incular views retain their
isolated link scopes.

A singular ancestor also previously let the unlinked follower fallback
announce a zero-area semantic child. Paint and hits already culled it;
semantic collection now uses its accumulated world transform and agrees.
All 29 focused link, boundary, and disposal tests passed.

### Input and paint use different perspective clipping rules

The pinned authored `projective_pointer_divisor_test.dart` switches a
mounted 20×30 listener between equivalent positive and negative planar
projections. In both cases local (16,10) projects to view (18,20), and a
real touch there arrives at the same local coordinate. A touch on the
inverse horizon, at (26,20), does not reach the listener. Before the fix
Incular projected the coordinates correctly but dropped the negative
case in hit testing. It now accepts either finite nonzero divisor without
changing camera clipping for raster output. The native test checks that
no rectangle is submitted for the negative case and that changing signs
retains the listener. The pinned probe and all 42 focused native transform
and linked-layer checks passed. This does not add an original registration.
