# Persistent header placement and accessibility

The selected originals ran directly from the pinned
`widgets/sliver_persistent_header_test.dart`. The native comparison uses
real persistent delegate headers mounted in a CustomScrollView.

- :851: a leading 550 px sliver and a driven scroll to 745 px leave
  the whole 800 × 200 px header box at (0, -195), with only 5 px in view.
- :945, :974, :1015, :1052: the header's real label is visible at 0 and
  180 px, retained but hidden at 220 px, and absent at 500 px with the
  250 px cache. At 180 px its box still measures 800 × 200.
- :400, :720, :883, :910: a 50 px leading bounce keeps the header at
  y=0 and moves the following list child from y=200 to y=250.
  The scroll, pinned, and floating modes are checked, including
  direct versus convenience construction of the static list delegate.
  Positive pinned scroll at 50 and 150 px puts the following child at
  y=150 and y=50 while the header stays at zero.

Previously a scrolling, non-stretching persistent header moved down
with the overscroll, leaving the gap above the header. The scrolling
persistent header now applies Flutter's negative overlap in paint
space, without changing its layout extent or the separately configured
Incular resizing-header policy.

## Floating headers under driven and wheel input

- :140: a linear drive toward 10,000 px stops at the true 1,600 px
  maximum; the limits are unchanged from the initial 0…1,600 px range.
- :759: real wheel deltas +300, -50 and -250 move the position to 300,
  250 and zero. The 56 px header paints exactly 0, 50 and 56 px.
  Row 5 remains visible and row 1 returns only on the last sample.
  `persistent_header_wheel_motion_test.dart` asserts the exact reference
  pixels and shows the ordinary scroll direction is already idle.

Previously Incular lost the discrete user direction before the sliver
could see it at layout time, so a 50 px backward wheel movement left
the header fully hidden. The controller now retains the direction only
for the revision committed by the wheel sample. The persistent header
uses that direction during layout; activity state and scroll
notifications retain their existing behavior.

## Floating header placement through driven and touch reversal

- :173: compares all seven driven offsets from 600 through 1,400 px,
  recording paint origins and visibility for the leading adapter, header,
  and trailing adapter. Independently verifies the mounted header's
  rectangle, including a 100 px box at y=-80 with only 20 px visible.
- :301: a drive back from 1,400 to 1,380 px leaves the header hidden,
  with the trailing adapter still visible at paint origin zero.
- :346: the same 20 px reversal with an active touch drag reveals 20 px,
  projecting the 800 × 100 px header box to (0, -80). Flutter's original
  injects the user direction on a driven reversal; the mounted native test
  supplies that direction using routed pointer down and move events.

The paint-origin observer forwards the production sliver layout. It checks
the viewport placement using the mounted box and the box's actual local
layout offset, separately from the sliver's reported visibility.

## Two headers pin, overlap, and scroll away

- :437 and :673: compare all five sliver paint origins and visibility
  after an overlong drive to 10,000 px. The true limits stay 1,450 and
  1,750 px for 550 and 650 px surrounding boxes respectively. The
  second pinned header begins at y=100 in both. The fourth sliver's
  visibility and fifth sliver's exact origin distinguish the two cases.
- :552: compare all five placements at zero and all nine slow-scroll
  offsets 550…950. Also verify the second header's full box at
  y=100: height 200 at offsets 650, 700 and 750, and height 100 at 950.
- :812: without pinning, the same drive stops at the same 1,450 px
  limit and reports the exact origins 0, 0, 0, 0 and 50.

All four pinned originals and the 11 focused native tests passed.

## Updating mounted header settings

The pinned :36, :70, and :105 originals and both supplemental
`persistent_header_stretch_settings_test.dart` cases passed.

- :36 and :70: the retained scrolling or pinned header replaces its
  trigger from 10 px to 20 px without replacing its mounted child.
  A 15 px bounce measures a 215 px header and invokes the old callback
  once. After the update another 15 px bounce still measures 215 px
  but invokes neither callback; a 25 px bounce measures 225 px and
  invokes only the new callback, once.
- :105: the retained pinned header's show-on-screen maximum changes
  from 1,000 to 2,000 px and preserves the child and its 800 × 200
  layout. A pinned-only header keeps Flutter's trim-only reveal
  behavior; floating expansion remains separate.

Native evidence: 13 persistent-header, 30 resizing-header, 4 floating-header,
and 23 snap-header tests, all focused.

## Delegate build timing and standalone viewports

The pinned authored probe creates the persistent header descriptor
without executing its delegate. Layout calls it once with (0, false);
scrolling to 37 pixels calls it once with (37, false), preserving the
child and taking its height from 200 to 163 pixels. A cross-axis relayout
at 500 pixels remeasures the same child without another delegate call.

Incular used to call the app during descriptor construction and call it
again on layout. In its standalone Sliver viewport, the initial
descriptor was then rendered as a fixed header instead of retaining the
delegate. Both mounted Rust paths now use the actual layout callback
and keep its last descriptor for an unchanged shrink/overlap pair.
Fresh delegate descriptors and child measurement invalidation can
rebuild it. The pinned authored probe and all 16 persistent header
widget cases passed; this is not an additional upstream registration.

## Short children in scrolling persistent headers

The authored pinned probe gives an unpinned, nonfloating header a
200-pixel scroll extent and a 30-pixel child. The child stays 30 pixels
tall and a physical tap in the gap at y=40 does not reach it. After a
190-pixel scroll, the same child is at y=−20, the body starts at y=10,
and only the visible 10 pixels accept header taps. The available scroll
range remains 400 pixels throughout.

The native child previously stretched to 200 pixels. It now receives
a maximum main-axis constraint and contributes its measured size to
the child position, without changing logical scroll extent. The native
checks assert actual hit targets at y=10 and y=40, then y=5 and y=15.
Existing full-height examples now request their intended size explicitly
in the fixtures, as the Flutter delegates do. All 17 focused persistent
header checks passed. This comparison is authored and does not change
coverage totals; it does not change pinned or floating child sizing.

## Short children in pinned and floating headers

The same authored comparison starts at 190 pixels with a 30-pixel
child in three additional modes. The body remains at y=10 and the
maximum scroll offset at 400. A plain floating header places the child
at y=−20; pinned and floating-pinned headers place it at y=0 and accept
the tap at y=20 above the body. None accepts a tap at y=35.

All three native baselines stretched the child to 80 pixels. The
plain floating header also shifted it to y=−70. The layout cap
now preserves the measured child in these modes. A floating-pinned
header still reserves its minimum paint extent separately from the
child's actual hit region. This comparison does not exercise invalid
geometry from an undersized pinned child at zero scroll. It adds
no upstream registration credit.

## Diagnostics without reentering the header delegate

The unchanged pinned :484 passed. Flutter's getter throws after
layout; the render-tree dump still contains the committed 200 px
sliver geometry and child and prints an inline
`EXCEPTION (FlutterError)` for the failing property.

The mounted Incular fixture uses the same 100–200 px pinned
extents in an 800 × 600 viewport. It verifies 200 px scroll,
paint, max-paint, and cache extents, a 100 px obstruction, and
the same painted 800 × 200 child at (0, 0). The test then arms
the live Rust header builder to panic if called again and
requests the actual retained diagnostic subtree twice. Both
reports include the mounted child and its measured size. They
do not execute layout or builds, move the child, or invalidate
the display list. All 21 focused native header tests passed.

This is a paired diagnostic difference. Incular takes typed
extent values rather than invoking Dart-style overridable
getters, so there is no exception sentinel for the property.
