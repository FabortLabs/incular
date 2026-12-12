# Retained scroll and pointer edge cases

## Scroll position behind an opaque overlay

Both pinned `widgets/scrollable_in_overlay_test.dart` originals passed.
At :21 Incular mounts a maintained opaque entry with a horizontal scroll
view, underneath a second opaque entry. The first frame keeps the lower
entry mounted but out of layout and semantics; its controller has no
viewport attachment. Removing the upper entry gives the lower viewport
its first layout at 800×600, publishes the expected label and zero
offset, and attaches the original controller. Removing the lower entry
detaches that controller. The actual retained-tree invariants hold
through all three frames.

:9 destroys a standalone Flutter ScrollPosition whose pixels are unset.
The native standalone comparison owns a fresh metric lease with no
published content dimensions. Dropping it releases ownership silently;
the next owner can publish its own 80-pixel range and one initial
Metrics notification without inheriting work or activity. Incular
exposes zero as the attached controller's provisional offset, rather
than Flutter's absent pixels. This is a paired API mismatch, not a
claim that the hidden overlay case is the same comparison. The exact
pinned case and 27 focused attachment checks passed.

The separate pinned `discard_hidden_scroll_position_test.dart` probe and
mounted Rust fixture discard the lower entry without ever revealing it.
Flutter creates a position before dimensions are known; Incular has no
attachment before layout. Neither reports activity when the hidden view
is discarded. The same controller then attaches to a visible replacement
at zero and emits exactly Start, Update and End for a 60-pixel jump. Flutter
reports geometry separately; Incular's direct controller subscriber
receives one initial Metrics event. The authored check adds no original
registration.

## Cancelled sibling contact

Pinned `widgets/gesture_disambiguation_test.dart:9` and the mounted
native sequence both deliver one tap to each of two sibling detectors.
The first pointer goes down in the first detector, the second goes down
in its sibling, then the first releases and the second is cancelled.
Only a third fresh pointer can tap the second detector. The native
regression checks intermediate counts after each release. It also adds
a real ancestor drag recognizer as a control, since the pinned fixture
does not install one despite the test name.

## Widgets-only scroll cache constructors

Pinned `widgets/scroll_cache_extent_export_test.dart:11` passed. The
native fixture imports only the widgets library's ScrollCacheExtent
and creates both policies as constants. It also verifies that changing
the viewport from 400 to 600 changes the relative cache length while
leaving a 100-pixel cache unchanged.
