# Pinned Flutter scroll physics

Reference: `packages/flutter/test/widgets/scroll_physics_test.dart`.
Focused native targets: `incular-scroll --test flutter350_scroll_physics_boundaries`
and `--test physics_audit`.

## Boundary primitives

Five original registrations passed. Ordinary bouncing permits
selection-edge scrolling; page snapping prohibits it, including with
clamping bounds (:33). With a 100 px viewport and 20 px of existing
overscroll, easing by 10 px produces just 4.212 px of motion in either
direction (:179). Inside the extents, both directions pass through
unmodified (:198). The resistance function matches the three literal
samples each for normal and fast rates (:287).

A redundant clamping boundary call carries the original physics,
position metrics and proposed pixels in a typed Rust error (:302).
The direct boundary API also covers crossings of either edge, outward
movement already beyond either edge, and gradual inward recovery.
Bouncing does not reject boundary movement. This boundary query is
distinct from the existing bounded raw-delta convenience helper.

## Position reconfiguration

All five targeted Flutter references passed. Native viewport tests
run in `incular-widgets --test flutter350_scroll_physics_position`.
A fast 300 px fling with page physics collapses the 300 px nested
header, reaches the body, and settles both offsets within their
respective extents (:353). Equivalent resolved physics compare equal
without asking for a position update (:570).

For changed custom release physics (:439) and bounce deceleration
(:479), both implementations switch to the new physical behavior and
recreate the position. Rebuilding with the same policy keeps the
position; a different custom release hook (Flutter: a subclass whose
`shouldUpdate` reports its changed value) or a normal-to-fast rate
gives a new `ScrollController::position_id`, Flutter's new
`ScrollPosition`. Native tests sample the changed release simulation,
verify the retained 100 px offset, and check that fast deceleration
shortens travel. The new position absorbs the pixels, extents and
activity; the viewport's lease (`attachment_id`), which in-flight
gestures key on, carries over, as Flutter's absorbed drag does.

The :538 covariant-parent case replaces a wrapper's clamping parent
with an always-scrollable one under the same list and controller.
Flutter recreates the position without a TypeError. Native compares
the composed chains (`AlwaysScrollable -> Clamping` against
`AlwaysScrollable -> AlwaysScrollable`) and recreates the position
too. Before the replacement a real drag clamps at the end; afterwards
the offset and extent are preserved, the parent now inherits ambient
bounce, and the same held drag moves past that end.

## Composed policies and shorthand behavior

All eight remaining originals passed on pinned Flutter. The native
`flutter350_scroll_physics_composition` target exercises the same
policies through observable results rather than Dart subtype names.
The :593/:605/:633/:645/:657 shorthands cover acceptance with zero
extent, rejection of 10px past the trailing edge, normal/fast bouncing
friction (0.52/0.26), implicit reveal, and preservation of a 20px
overscroll when the end shrinks by 20px.

The added Flutter `scroll_physics_parent_boundary_test.dart` probe
tests an explicit clamping ancestor over ambient bounce for both
scrollability wrappers, including two nested wrappers. Native
previously let ambient bounce replace that clamp (boundary rejection
0px instead of 10px). The wrapper now keeps looking to ambient
behavior only when its parent is also transparent.

At :576 both platforms detect a parent that makes an empty position
scrollable, ignore an identical policy replacement, and detect adding
an otherwise redundant clamping parent beneath a bouncing child.
`ScrollPhysics::should_update` follows Flutter's `shouldUpdate`: it
compares the composed chain kind by kind, with the bouncing rate at
each place, rather than the resolved value. Parameters that are not a
different policy, such as the device pixel ratio, reconfigure the
retained position in place.

Native policies resolve to one flat value and also keep the ordered
chain they were composed from (`ScrollPhysics::chain`, printed by
`Display` as Flutter's `A -> B`). The [custom composition
follow-up](#custom-policy-order-and-flattened-ancestry) covers :43 and
the [five stock orders at :67](#stock-order-precedence).
The old value composer treated bare clamping as a fallback; the
[mixed precedence follow-up](#mixed-clamping-and-bouncing-precedence)
compares and repairs that behavior.

## Custom hooks through policy wrappers

The authored pinned and native comparisons verify that transparent
scrollability wrappers keep their parent's release factory and
deferred-loading recommendation. Samples of the inherited linear
release are 100, 110 and 140 px at 0, 0.25 and 1 s. A real touch
release with a fixed trajectory advances 50 px by 250 ms, and a local
or inherited factory which returns no simulation leaves the position
unchanged. Explicit clamping still owns its ballistic while inheriting
the loading decision. A local loading callback takes precedence.
The native listener reads the live metrics of the same mounted
position throughout updates; its attachment is retained.

Before the fix the wrapper discarded the parent factory and sampled
100.726616 px instead of 110 px at 250 ms. The fix preserves the two
hooks in the flattened policy, without adding a runtime subtype chain.
Thirty focused native tests passed; these authored checks do not add
an upstream registration.

The same probe mounts a single-child scroller with explicit clamping
inside a view whose bouncing policy recommends deferring expensive
content. The child's actual context reads that recommendation, while
the position still rejects all 10 px past the leading edge and creates
a clamping release. A live local callback changes the recommendation
to false without replacing the native attachment. Before this fix,
explicit clamping silently discarded the enclosing view's recommendation.
The context query also used the controller's last published physics,
which was still unset during the static child's first build. Both
context forms now resolve the owning view's current policy without
subscribing or waiting for a layout pass.

An additional authored page-policy probe verifies that custom parent
ballistics run only when a page release at or beyond an edge points
outward (including zero velocity beyond the edge). At 250 ms the
four parent samples are 5, −30, 395 and 430 px. In-range and
inward releases keep the page spring; a parent that returns no
simulation still settles immediately. Always/Never wrappers preserve
that routing. This compares resolved policies, not the integration
of custom ancestor physics into every PageView constructor.
One authored pinned probe and 36 focused native scroll tests passed.

A mounted follow-up probes the real PageView position at viewport
width 100 px and page fraction .75. With snapping, a release from
35 px goes to page 1 at 75 px; without snapping, the custom release
ends at 15 px. At the leading edge, both modes use the custom
trajectory and move 5 px in the first 250 ms. Supplying the same
policy explicitly or through the view's ScrollBehavior gives the
same result. Before the fix the mounted snapped view ran the custom
release unconditionally. A separate startup assertion now mounts
an actual PageView, rather than expecting a detached controller to
publish its page. The first layout shows page 3 at 2400 px in
both engines. Three authored pinned tests and 31 focused native
tests passed; these are separate from the upstream count.

The mounted callback also follows the raw `PageMetrics.page` from the
scroll notification, not the centered value read from `PageController`.
At viewport width 100 and fraction 2, jumps 90 → 110 → 90 keep
controller pages 0.20 → 0.30 → 0.20, but the callback emits pages 1 and 0.
The default fraction-1 control emits the same callback sequence
at 49 → 50 → 49. Previously the oversized case emitted nothing.
Position reads, storage, and snapping still use their own geometry.
This authored comparison does not add an upstream registration.

## Mixed clamping and bouncing precedence

The exact :67 original ran again, and the authored pinned probes separate
the parts of the effective policy. With clamping outside bouncing, the
outer policy rejects 10 px past the edge and chooses a clamping ballistic.
The bouncing ancestor supplies normal or fast out-of-range drag resistance,
100 px/s minimum fling velocity, the corresponding maximum and momentum,
the 3.5 px motion threshold, and the inherited spring. For example a 10 px
normal drag back from 20 px overscroll moves only 4.212 px; the same input
with fast physics moves 10 px. The reverse order leaves fast bouncing in
control of bounds as well as input and release.

Native `ScrollPhysics::apply_to` and the existing `parent` builder keep the
outer boundary/ballistic policy independent of inherited input. A real
controller easing inward moves from 120 to 115.788 px, rather than jumping
to 100; pushing outward rejects the filtered 3.328 px. The transparent
scrollability presets continue to inherit explicit boundaries and keep
their input gate. :67 is still partial because there is no ordered Dart
subtype graph; the concrete mixed-policy mismatch is repaired. The
arbitrary custom subtype case at :43 remains reference-only.

The mounted ListView controls start 5 px before the trailing edge and
send three real touch moves followed by release. Both frameworks stop
at the edge during the drag and stay there. A native extreme-value
control also verifies finite clamping when the sum of two finite
logical values would overflow. Three authored Flutter probes and 57
focused native scroll and mounted-position checks passed.

### Page snap is separate from the selection edge gate

The pinned authored `scroll_physics_page_precedence_test.dart` compares
both orders at pixels 35, viewport 100 and release velocity 300.
Clamping over page uses a clamping simulation and allows implicit
scrolling. Page over clamping uses a spring and lands at 100, without
implicit scrolling. Both orders prohibit selection-edge scrolling.

The native baseline produced Spring with an outer clamp, where Flutter
produced Clamping. Incular now resolves the page-release choice and the
inherited selection-edge restriction independently. Explicit bouncing
also owns release over a page ancestor, and a second wrapper retains
the ancestor's edge restriction. The new `ScrollPhysics::PAGE` preset
snaps in-range and defers edge ballistics and bounds to its parent;
over bouncing it springs to 100 from 35, then a separate outward
release at 400 uses bouncing and accepts the proposed 410 boundary
sample. Always/NeverScrollable delegate page release but keep their
own implicit-reveal choices.

The mounted ListView checks the actual selection-scroll owner and
overshoot geometry with bare clamping as the positive control. With
the layered policy it has no selection-scroll owner, but its attached
release still uses clamping. These authored controls do not change
upstream registration coverage.

### Rejecting touch does not necessarily reject implicit reveal

The pinned authored `scroll_physics_inherited_never_test.dart` places
NeverScrollable under clamping, then under another bouncing wrapper.
Both receivers reject touch through `shouldAcceptUserOffset` but keep
their own local `allowUserScrolling` and `allowImplicitScrolling`
switches. Making NeverScrollable the outer policy disables both.
AlwaysScrollable can override the inherited touch rejection, and a
Page receiver keeps its own implicit and selection restrictions.

Incular previously used its effective input gate for implicit
reveal too, preventing it even with outer clamping. The effective
gate still blocks drag and wheel input; the new `allows_user_scrolling`
getter exposes the local switch separately. In mounted ListViews,
showing a partially clipped row moves both implementations from
35 px to 0 with a clamping receiver, but leaves the offset at 35 px
with a NeverScrollable receiver. These two authored references add
no upstream registration coverage.

### Page release reads the live viewport fraction and origin

The pinned authored `page_ballistic_live_geometry_test.dart` mounts
PageViews with fractions 0.75 and 1.25 in a 100 px viewport. A generic
PageScrollPhysics applied to the live positions snaps from 35 to 75
and from 60 to 137.5 at velocity 300. The second target includes a
12.5 px centering origin. A Dart `copyWith()` metrics object is not a
live page position, and both copies instead target 100.

Native release previously ignored the position fraction and reported
100 even from a mounted fractional PageView. `release_for_metrics`
now uses the typed geometry carried by the actual Rust snapshot.
Explicit fixed-extent page snapping, ordinary snapshots, a fallback
configured fraction, and custom factories are unchanged. Unlike the
two Dart runtime types, Rust snapshots explicitly encode whether
they carry live page geometry. No original registration is added.

### Page release after deep overscroll

The pinned `page_ballistic_overscroll_test.dart` drives real touch
moves more than 65 px beyond each edge of a 100 px viewport (fraction
1.25), then tests both velocity directions against the live position.
An inward leading release at 300 px/s targets 137.5 px. A trailing
inward release at −300 px/s targets 637.5 px because the half-page
tie rounds up at page 4.5. Outward motion delegates to bouncing.

The native simulation previously based both snap decisions and spring
origin on raw overscroll. It now uses bounded pixels to choose the
target but starts the spring at the actual displaced position. Native
direct metrics with bounds 12.5–637.5 match; the live Incular control
exposed a separate mismatch, publishing bounds 0–650 instead.
The direct simulation fix does not yet establish mounted edge parity.

### Oversized PageViews publish their centered endpoints

For fraction 1.25 in a 100 px viewport, a PageView starts at 12.5 px.
The Flutter position publishes 12.5–637.5 for six pages, not the raw
sliver's 0–650 range. For zero or one page both bounds are 12.5.
Flutter applies this adjustment at the position, leaving the sliver's
physical layout geometry alone. This also applies to reversed
vertical PageViews with end padding disabled.

The native extent publication now keeps that same separation: it
insets both logical bounds but preserves the raw content extent.
This aligns the first and last finite resting positions and lets the
mounted overscroll probe exercise the actual corrected bounds.
A retained attachment sends one metrics notification when those bounds
change without a content resize, and none on a repeated identical layout.
Neither authored geometry probe adds original registration credit.

### Range maintenance keeps the driven pixels on the resize frame

The authored Flutter `range_maintaining_active_velocity_test.dart`
checks velocity 0 and ±300 px/s while an extent shrinks. A zero-velocity
position clamps or preserves prior overscroll as before; at nonzero
velocity it keeps its current pixels, even temporarily beyond the new
extent. The native controller had clamped 90 px to 60 during that
publication. It now looks up velocity from the current activity only.
A retired activity or velocity implied by a jump does not count.

The mounted ListView comparison takes a real linear drive from 70
toward 100 and shrinks the end from 100 to 50 while it is at 90.
The layout frame retains 90 in both implementations. This does not
claim identical subsequent animation frames or settling behavior.
The authored probes add no original registration credit.

The next frame exposed a second difference. With the driven position
still at 90 and the new end at 50, an outward sample wants another
1.6 px at 100 px/s. Flutter rejects it, emits one Overscroll (still at
90), then ends the drive without a position update. The former native
drive hard-clamped from 90 to 50. Its retained incremental ticker now
uses directional boundary conditions for a position already outside
the range. An inward sample can keep following its trajectory instead
of teleporting; an outward sample reports the rejected movement.
Both mounted outward traces now remain at 90 and report one End with
no Update. The direct jump-style drive and the separate custom
absolute-sample path retain their existing contracts.


## Stock order precedence

The unchanged :67 original and a companion behavior probe both passed.
For its five stock `applyTo` orders, Flutter and native agree on the
measurable result, not only on which policies were supplied:

| Outermost policy | Accepts user input | Rejected part of crossing 200 px from 195 to 205 | Zero-speed release at 40 px | Implicit reveal |
| --- | --- | --- | --- | --- |
| Bouncing | no | 0 px | idle | yes |
| Clamping | no | 5 px | idle | yes |
| NeverScrollable | no | 0 px | settles to page zero | no |
| AlwaysScrollable | yes | 0 px | settles to page zero | yes |
| Page | no | 0 px | settles to page zero | no |

All five block selection-edge scrolling. A composed fast bounce retains
its 0.26 initial friction and 0.3 spring mass. Native `chain()` lists
the same five type orders as Flutter's `runtimeType` walk, and
`bounceDesktop.applyTo(always)` keeps its fast rate as the nearest
`ScrollPhysicsKind::Bouncing(Fast)`.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/scroll_physics_test.dart 'ScrollPhysics subclasses applyTo()'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe \
  scroll_physics_stock_order_test.dart
cargo test --locked --offline -j1 -p incular-scroll \
  --test flutter350_scroll_physics_composition --test flutter350_scroll_physics_page_precedence \
  --test flutter350_scroll_physics_boundaries -- --test-threads=1
```

## Custom policy order and flattened ancestry

The unchanged pinned Flutter :43 preserves the named chain after
attaching a third rule and appending a second two-rule chain:
`a b`, `a b c`, `d e`, and `a b c d e`. A mounted reference probe
then uses the active scroller and checks which override actually runs.
Adding the distant rules keeps the nearer rule b active. If b is
absent, d wins even above the root velocity threshold. A local a
override wins over both; with no override, speed 900 does not defer
and speed −901 does, for a physical view side of 900 px.

The native controller builds the rules with `ScrollPhysics::custom`
and reads the same names from `chain()`: `a b`, `a b c`, `d e` and
`a b c d e` (`Display`: `a -> b -> c -> d -> e`). It checks the same
six answers and the winning callback, using the actual 40 px offset,
100 px viewport, 200 px scroll range and DPR 2. It also restores the
earlier policy on the same controller and verifies that b runs again.
