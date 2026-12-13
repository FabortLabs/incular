# Expanding and shrink-wrapping viewport directions

The pinned `rendering/slivers_test.dart` originals ran in selected
groups. The native retained runtime builds five real SliverToBoxAdapter
children under Viewport or ShrinkWrappingViewport. For all four
directions, every child keeps the reference 400 logical-pixel main
extent and the full cross extent. At offsets 0, 200, 600 and 900,
the mounted boxes keep their exact projected positions, including
offscreen boxes. A real tap at the final reference point always
targets the third child.

The expanding up and left cases (213 and 358) and all four
shrink-wrapping direction cases (427, 486, 540 and 594) are paired.
The expanding down case (56) additionally asserts a large Dart
render diagnostics string; see the typed diagnostic follow-up below. The expanding right case
(274) also inspects the adapter-level paint transform, distinct from
the mounted box's position; it is partial until that view is compared.

Under the same loosened 800×600 centered constraint as pinned :648
and :668, a leftward shrink-wrap with one 400-wide child measures
400×600; a rightward one with 300 and 150-wide children measures
450×600. Both use the original 200 starting scroll request.

## Empty raw viewports pass input through

The pinned no-child originals (:15 and :416) and the authored
`empty_raw_viewport_hit_test.dart` passed. The authored reference stacks
each raw viewport over an opaque tap target under 800×600 constraints.
Both before and after replacing the zero offset with a fixed 900 px
offset, that target receives the tap. The native fixture likewise
mounts both real viewport types, verifies the exact layout size,
replaces the controller, and dispatches touch down/up to the sibling.
Under loose constraints, the expanding viewport still measures
800×600; the shrink-wrapping viewport collapses only the main axis.

Before the fix, the native raw ShrinkWrappingViewport could intercept
an otherwise unclaimed point. It now defers to a child, like native
Viewport and both Flutter render viewports. Scrollable-level hit policies
are unchanged. Native tests covered all 11 cases in the viewport target.
Ordinary native controller replacement in this comparison did not
exercise the fixed-position offset object or Dart diagnostic strings.
The later fixed-position tests compare those original cases separately.

## Adapter paint origins and diagnostic geometry

The four selected originals (:15, :56, :274 and :416) were rerun
unchanged and passed. The native `flutter350_render_viewport_geometry`
target observes each production SliverToBoxAdapter in a mounted raw
viewport. It calculates the actual adapter origin separately from the
box origin using the recorded local layout coordinate and local scroll.

- :274 is paired. Both sets of horizontal origins match at pixels 0,
  200, 600 and 900, and the exact hit at (150, 450) reaches box C.
- At this stage :56 was partial. The native layout inputs, geometry, overflow,
  nonzero and empty remaining cache, exact child sizes and positions,
  and hit target match the values printed by the original Dart test.
  Dart class names, dirty and compositing flags, depth text and ordinary
  RenderObject output are a separate diagnostic contract.
- The empty viewport cases :15 and :416 were partial at this stage.
  The fixed-position follow-up below supersedes those dispositions.

Both new native viewport tests and the 13 shared-fixture persistent
header tests passed.

## Fixed position for raw viewports

The unchanged expanding and shrink-wrapping originals at :15 and
:416 both passed. Native raw viewports now accept
`offset(ViewportOffset::fixed(900.0))` or `ViewportOffset::zero()`.
Both empty viewports keep the 900-pixel position under tight
800 × 600 bounds and continue passing input through. The retained
diagnostics report 900 pixels, a 600-pixel main extent and no
materialized children. The original Flutter diagnostic is a Dart
render-tree string; the native evidence is typed retained data.

A populated [pinned probe](reference-probes/test/raw_viewport_fixed_offset_test.dart)
also moves the same mounted 400-pixel slivers to y=-900 and y=-500,
even though the requested position exceeds the reachable scroll
range. Native matches that geometry. A fixed position does not
consume a real wheel signal over reachable content, and jump and
animation requests leave it still. A genuine 10-pixel sliver
correction retries layout at 910 without starting a spring. Ordinary
ScrollController initial requests still clamp to the actual range.
Native uses its existing one-viewport position lease rather than
Flutter's detached render owner and listener model. These are two
paired interface differences. All 49 focused native checks passed;
no workspace-wide test was run.

### Fixed viewports do not advertise scrolling

Pinned Flutter exposes the two visible sliver labels at fixed offset
100 without a scroll position or a scroll/reveal action. Native used
to emit a scroll-view node with metrics and mark fixed-only labels
as reveal targets, although those requests could not move it.
It now retains the same visible labels under a neutral viewport node,
without scroll fields in either the mobile or AccessKit projection.
An ordinary controller still exposes scrolling. A fixed viewport
nested inside a scrollable also preserves reveal: dispatching the
label's action moves the real outer position 40 px and leaves the
inner position unchanged. All three authored Flutter cases and 69
focused native checks passed. This adds no original registration
credit and does not claim a physical screen reader was exercised.

The fixed position also preserves a negative 25 px leading gap in all
four physical directions. Actual pointer taps half a pixel outside the
content do not reach it; taps half a pixel inside do. With a named
center and a 0.5 anchor, the before/center/after children retain the
matching y-origins 225, 325 and 475. All five pinned authored cases
and 30 focused native viewport checks passed. No registration count
changes for these extra cases.

## Retained viewport configuration diagnostics

The unchanged :56 and :274 render viewport cases passed again. The
native downward fixture checks the five real adapters' constraints,
paint and cache extents, overflow, projected box origins and exact
hit target. Its mounted viewport now also reports the actual physical
axis, cross-axis, live scroll pixels, center index and fractional
anchor in the diagnostic tree. The same root reports 0 then 900
after a real offset change. A separate RTL fixed-position control
reports leftward cross-axis, anchor 0.5 and pixels -25; reading the
diagnostics does not create a reactive subscription.

Flutter prints its nested Dart render objects and the offset object.
Incular exposes the mounted diagnostic properties and the adapters'
typed geometry. The original :56 is now a paired diagnostic
difference, not a byte-for-byte dump match. Forty-three focused
native checks passed.
