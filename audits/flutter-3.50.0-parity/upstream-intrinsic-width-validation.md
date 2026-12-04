# IntrinsicWidth step validation and zero-area view

The two pinned widget registrations in `intrinsic_width_test.dart`
passed and now have complete behavioral comparisons in Incular.
Omitted and explicitly zero steps both lay out a fixed 100×50
child as 100×50. Debug builds reject negative width and height
steps through either Rust constructor style, matching Flutter's
widget assertions. Previously the Rust setters passed them into
layout without reporting the invalid input.

The zero-area case injects zero physical host metrics into
Runtime, checks those metrics, and completes the frame with the
placeholder and its intrinsic width wrapper at zero size. It is
a simulated host boundary in both test harnesses, not a native
window resize test. These registrations do not verify positive
step propagation to the child or a complete intrinsic query API.

## Positive steps and parent bounds

An authored pinned Flutter probe and its retained Rust equivalent
now check both boxes, not just the wrapper. The 103×47 input and
steps of (10,8) produce a 110×48 wrapper **and** a 110×48 child.
Changing to a width step of 7 and omitting the height step yields
105×47. Under a 100×46 maximum the child itself must fit the cap,
and already-tight bounds of 97×43 are passed through unchanged.
Both boxes retain the same origin in every case.

Before the repair, Incular rounded only the wrapper and left the
child at 103×47, even when it no longer fit. IntrinsicWidth now
passes final tightened bounds to the actual child and forwards its
real baseline without shifting it. The retained measure uses
separate axis probes when necessary and bypasses them for a tight
axis. This comparison verifies live layout; separate dry queries
are checked below.

## Non-mutating layout of intrinsic proxies

The authored pinned Flutter probe `intrinsic_proxy_dry_layout_test.dart`
queries the actual render proxies before layout and again with different
constraints after layout. A 47 px step in both directions gives
`IntrinsicWidth` a size of 141 × 235 under loose bounds and 96 × 143
under a cap. `IntrinsicHeight` keeps the child's preferred 55 px width
and uses the maximum intrinsic height: 55 × 200 and 55 × 143. With tight
constraints both give 41 × 72. An empty proxy returns the parent's
minimum 9 × 12.

The native dry query previously returned no size for either proxy. It
now computes the same tightened child constraints using the child's
intrinsic queries, then requests that child's dry size. The native
regression verifies that the query does not replace the already-laid-out
proxy or child bounds. A later real layout under the cap agrees with
the dry size. Unsupported child measurements still return no result.
This does not change wet layout.
These authored cases do not add original registration credit.

## Dry baseline forwards the proposed child bounds

The authored `intrinsic_proxy_dry_baseline_test.dart` bottom-aligns
pinned 32 px FlutterTest text in both wrappers. The mounted 64 px
box places the glyph 32 px from the top. A dry request for the
50 px box reports an alphabetic baseline at 42 px, while the actual
baseline stays at 56 px. Only a later real layout moves the text
to 18 px from the top and its baseline to 42 px.

The native dry baseline previously did not reach the child. It now
shares the exact child-constraint calculation used by dry sizing
and forwards the baseline policy without an extra layout pass.
This is an authored comparison and adds no original registration.

## Padding and Align compose with dry measurements

The authored pinned dry-layout probe also measures a 20 × 9 child
in bottom-right Align with factors 1.5 and 2, inside asymmetric
padding. It gets 40 × 34 in roomy bounds, 31 × 27 when capped,
25 × 31 when tight, and 4 × 8 when the padding itself exceeds the
available box. Each later real layout agrees, and dry queries leave
the preceding layout intact.

The native size API now shares the existing read-only measurement
for Align and Padding instead of returning no result. The baseline
composition above also returns its dry size at the proposed cap.
All three authored Flutter cases and 59 focused native tests passed.
No original registration was added.
