# Monodrag arena ownership and callback thresholds

Pinned `gestures/monodrag_test.dart` :16, :71 and :102 ran
and have complete paired Rust assertions.

- An initial Down records its original timestamp until the
  drag starts. Acceptance clears that pending timestamp; a
  later rejection and duplicate accept leave it clear and do
  not replay onStart. Before the repair, Incular returned a
  null source timestamp for a drag that won at the press.
- With `only_accept_drag_on_threshold` enabled, the same
  uncontested arena can resolve at the press without starting
  the drag. Down→Up with no movement emits no start, update, or
  end. With the flag off, the exact same press emits start and
  end, with no update.

Both authored Flutter and Rust probes then move 17, 18, and
19px with the flag enabled and an already-owned arena. Start
fires only at 19px, with the crossing coordinate and
timestamp; the crossing move is not replayed as an update
under Start behavior. The Rust control also reuses one
recognizer on a new press to ensure the previous arena win
does not bypass slop in a later stream.

## Start, Down, and event timestamps

Seven exact `gestures/drag_test.dart` registrations are paired.
:85 and :107 use the winning movement at (30,0) for default
and explicit Start behavior, with no replayed update. :460
holds (10,10) as the start under Down behavior and projects
the first update to (30,10) with delta (20,0).

:137, :1603, and :1665 have the same exact reporter name;
all three were selected and run together. A sole horizontal
drag emits one start, then the original movement and a
stationary zero-delta event as distinct updates, then an end
on release. Diagonal movement retains its true world position
while each update drops the y component of its delta. :423
anchors the monotonic test clock and observes the original
100/200/300ms timestamps, including the stationary sample.

## A pan wins after its only sibling tap rejects

The pinned `gestures/drag_test.dart:14` keeps the pan pending
through the press and 14px diagonal move. At 22px, the tap
has rejected and the pan becomes the default winner, despite
remaining below normal pan slop. A subsequent move produces
(0,-5), and release sends exactly one end without a tap.

Before the repair the combined Incular detector waited for
pan slop and did not start. The new default extends the same
sole-member fallback used by the prior axis drag repair. It
still does not override an explicit slop requirement or steal
a claim from another detector in the same pointer arena.

## Button changes terminate the current drag

Four pinned `gestures/drag_test.dart` registrations (:1806,
:1824, :1857, :1880) check a real button-mask change on a
mouse move. Before winning, a changed press reports cancel
immediately, even if that event would have crossed slop.
After winning, it emits end without applying the changed
move, and later moves of that pointer produce nothing.
The reused recognizer still starts and ends the following
unmodified pointer normally.

The core routes the changed sample through the same terminal
path as a cancelled drag; prior state decides cancel versus
end. It keeps the prior drag position and Flutter's ordering
of velocity sampling before the button check. Ordinary tap
and long-press button controls remain green.

## Supported device filtering

Pinned `gestures/drag_test.dart:189,241,1699` verifies that touch-only
horizontal and vertical recognizers ignore a mouse sequence and that a
mouse-only recognizer ignores touch before handling a normal mouse drag.
Incular now filters on pointer down before entering the gesture arena. An
omitted device set accepts every device; an explicitly empty set accepts none.
Subsequent events for an accepted pointer retain its original device.

The three matching assertions run in `flutter350_drag_supported_devices`.
The separate retained-tree test `flutter350_gesture_device_allowlist` verifies
that an excluded inner detector does not delay an eligible ancestor, and that
the touch-only child still wins for touch. Existing button-change, transformed
drag, device slop and tap/drag targets also passed.

## Explicit press button filters

Pinned `gestures/monodrag_test.dart:212` and `:222` passed. Two
horizontal drags compete at (10,10); only the recognizer accepting
the initial button mask enters the arena, so it starts at arena
close without a movement sample. A primary press calls only the
primary callback and a secondary press only the secondary callback.
A native control rejects a combined mask in both exact-match
filters.

Raw recognizers can now set a press filter without rewriting device
allowlists, button-change cancellation, or the widget-level
GestureDetector's button-specific callback routing. Filters are
evaluated on Down, not repeated over the active stream. Fourteen
focused native drag checks passed.

## Pending pointer released after a different pointer wins

The pinned `gestures/monodrag_test.dart:41` regression passed. The mounted
`flutter350_monodrag_arbitration` fixture registers one vertical contender at
(10,10) and horizontal followed by the shared vertical contender at (20,20).
The sole vertical entrant starts without a move. Releasing 90 then 91 through
the normal event path does not throw. As an extra native cleanup assertion,
a third contact on the same detector starts and ends independently.

## Raw pan competing with a mounted scroll view

Pinned `gestures/monodrag_test.dart:134` passed with a custom raw pan
accepting at touch slop. The native fixture uses a custom raw factory inside
a real `CustomScrollView`; movement (30,19) crosses both the eager pan and
vertical scroll thresholds. The eager child starts, ends once, and leaves
the offset at 30. With ordinary pan slop the same first movement crosses
only the scroll threshold; the follow-up move scrolls the offset to 20
without a child callback. Both controls also passed in the authored pinned
`raw_pan_scroll_competition_test.dart` probe.

Before the repair, raw hit presence bypassed the ordinary detector entirely:
even the default pan stole the sequence on the second move. Raw and ordinary
recognizers now share the event's arena in the runtime, while an explicitly
consuming `TapRegion` remains a boundary. Ending the raw stream no longer
erases a scrolling contestant before its terminal event. The paired credit
is for this descendant raw recognizer and ancestor scrollable; arbitrary raw
and ordinary ancestor order or multi-button raw recognizers were not
exercised by this pair.


### A raw factory drag wins by default

The authored `raw_axis_default_acceptance_test.dart` checks the actual
Flutter RawGestureDetector with a factory-owned pan. An uncontested
press reports its start without crossing slop, and the first 1 × 2 px
movement reports its full delta. With a tap competing, the pan wins
when the tap withdraws after 25 px, still below pan slop. Start policy
uses the latest point and emits no earlier delta; Down policy uses the
initial point and emits all 25 px. An explicit threshold policy still
holds callbacks after the arena is won.

Incular previously allowed default wins for mounted drags and raw
taps, but its factory-owned drag did not implement that arena path.
Raw pan and axis drags now resolve through the existing deferred
default winner hook, and forward the pending first update only for
Down policy. A rejected arena entry clears only the named contact.
A translucent raw detector still receives its own arena entry but no
longer replaces the ordinary hit when none of its children were hit.
This lets the underlying route-barrier tap compete on the enlarged
unpainted margin, while pressing painted artwork needs no competing
tap. The custom handle probes exercise both routes. These comparisons
are authored; previously paired originals are unchanged, and no new
registration is credited.


### Raw axis coordinate maps survive a repaint

The pinned `raw_axis_captured_coordinates_test.dart` presses at (90, 100)
on a target translated by (50, 50) and scaled to 2×. The actual raw
pan has local start (20, 25). Repainting at 3× before an (8, 6) move
leaves the recognizer's original input map intact: it reports local
(24, 28) and delta (4, 3), at global (98, 106).
Disabling transform hit testing instead preserves the translation and
reports local start (40, 50), next position (48, 56), and delta (8, 6).

Incular had sent global positions as local and skipped the scaling
step. Factory-owned raw axis drags now capture the same hit mapping used
by retained gesture and pointer routes. This setup runs at press, not
for every movement. Both pinned variants and the mounted native
comparisons (including the actual scaled custom handle) passed.
