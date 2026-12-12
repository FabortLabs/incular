# Pinned Flutter ScrollBehavior

Reference: `packages/flutter/test/widgets/scroll_behavior_test.dart`.
Native target: `cargo test -p incular-widgets --test scroll_behavior`.

## Inherited policy and decorators

The four original registrations passed, including all six platform
variants for the explicit scrollbar (:35). Native tests call the actual
`build_scrollbar` method without a controller; it is a no-op on mobile
and gives a precise programmer-error diagnostic only on enabled desktop
bars. With a controller it mounts a raw scrollbar render object. A
disabled bar does not require a controller, even on desktop.

Equivalent copies do not notify or rebuild an inherited reader (:84).
Switching from clamping/least-squares to bouncing/iOS velocity tracking
updates the reader and the existing scroll position, retains its
attachment, and preserves 600 px viewport and 400 px following extent
(:91). The native behavior can override the built-in velocity tracker
kind independently of platform and physics; it does not introduce
Dart-style subclassing.

Flutter Android defaults to glow without a design-system override
(:134). A real held drag paints one glow path and no stretch filter,
both with the automatic policy and when explicitly applying the
public decorator to a scroll view with automatic decoration disabled.

## Live multitouch

All 12 platform variants of the three original registrations passed.
The native test uses two simultaneously held touch contacts and
checks the real scroll offset before and after updating the retained
configuration. Every platform moves 50 px by default and 150 px after
switching to sum-all (:151). Non-Apple platforms start at 40 px and
stop at 110 px after switching to average-boundary (:211); Apple
platforms start at 50 px and stop at 90 px after switching to latest
pointer (:290). None of the switches replaces the scroll attachment.

The secondary Apple contact previously applied the 3.5 px bouncing
start threshold a second time. Its resolved 10 px increment became
1.1667 px, producing 41.1667 px rather than 50 px. A single scroll
activity now owns the threshold across all contacts. The focused
physics test verifies that it still re-arms after stationary input,
resets for a fresh activity, and preserves deliberate flings.

## Copied policies

The remaining five registrations passed (seven platform variants in
total). Native clones retain the policy changes across multiple copies:
a real mouse drag goes from ignored to an 80 px scroll (:367), and
nested inherited readers see the exact changed physics and platform
(:389 and :434). The changed physics drives the actual scroll position
and allows it to move beyond the leading extent.

On Linux, macOS, and Windows the default scrollbar responds at the
center of the thumb after a real scroll update and fade-in. Cloned
opt-outs have neither enabled thumb geometry nor pointer response
(:495). The Android default paints one glow path on a held edge drag;
both disabled copies paint none (:515). The Incular tests do not
force thumb visibility or substitute getter checks for painting and
hit testing. All 12 original registrations now have paired evidence.

## Turning off a held desktop scrollbar

A pinned neutral Flutter probe starts with the ordinary desktop
RawScrollbar and uses a real mouse drag, not a direct controller
update. Turning off inherited scrollbars removes the decoration.
Further movement and release do not scroll the retained viewport.
Re-enabling the policy keeps its position.

Before the native fix, disabling the decoration hid its geometry
but kept the press alive. Another move silently jumped the viewport
from 200 to 300 px. The viewport now releases only that thumb's
owned activity when the decoration disappears. The mounted controls
exercise retirement in the usual frame, a move before the next
fade tick, and a release before the next tick. All keep the offset,
and a new drag works after re-enabling the decoration. This authored
lifecycle comparison adds no upstream registration credit.

The pinned probe and 38 focused native scroll-policy, pointer and
painting checks passed.

## Square automatic thumb on desktop

Pinned Flutter's neutral Linux policy mounts an actual default
RawScrollbar. It paints no pixels before scrolling, then a six-pixel
square thumb on a red viewport, and returns to the clean red frame
after the fade. The active thumb has 19 fully covered rows and one
fractional row. Incular's automatic painter incorrectly rounded both
ends; at (74, 4) it left bare red instead of (228, 75, 75, 255).

Automatic thumb and track drawing now use the neutral square shape.
All 7,680 active pixels agree with Flutter, including the fractional
edge, and the tested idle and post-fade frames stay plain red.
Explicit radius and track-style painting remain separate and still
pass their required Vulkan checks. The pinned probe and 59 selected
Rust input, fade, and wgpu tests passed. This probe is authored.

### Moving the automatic bar on a live direction change

Changing a mounted vertical viewport from LTR to RTL moves Flutter's
visible desktop thumb from the physical right edge to the left. This
keeps its measured y position, the same scroll position, and the same
viewport element. The old native right-edge assumption left x=0
unpainted after the change.

The lowered scrollbar policy now follows the inherited direction.
The active paint and pointer geometry share the selected edge; the
larger hit region moves with it. A horizontal scrollbar stays on the
bottom, independently of its main-axis reversal.

The pinned probe and required Vulkan readback match every active
pixel after the flip. Both native box and sliver viewports retain the
same keyed element; a touch on the previous edge no longer owns the
drag, and a touch on the new thumb does. All 60 focused tests passed.

### Nearest MediaQuery padding

A pinned Linux CustomScrollView paints its automatic thumb inside
asymmetric media padding. At offset 192 the same 80 × 96 viewport
uses the right-hand box (68, 37)–(74, 55). Replacing the padding and
switching to RTL moves that box to (7, 41)–(13, 59), without changing
the scroll position. Incular previously painted at the raw viewport
edge and left the expected inset positions empty.

The automatic decoration now inherits media padding and uses the same
padding, usable track, and minimum thumb calculation as the explicit
RawScrollbar. Without padding it keeps the existing box geometry.
The pinned and required Vulkan captures compare every pixel in both
live configurations, including the old edge where no ink remains.

The pinned test and 65 focused native input, semantics, and GPU
checks passed. This comparison is authored.

The explicit RawScrollbar already followed the nearest MediaQuery.
A companion pinned and wgpu readback now verifies both inset frames
and checks that an explicit zero padding keeps the thumb at the
physical edge, overriding the inherited value. No explicit-bar
production change was needed.

## Horizontal automatic thumb at fractional edges

The authored pinned Linux case and the mounted Vulkan wgpu fixture
check a horizontal 96 × 80 viewport at offset 96. All 23,040 pixels
agree across the initial LTR frame, the updated RTL frame, and a live
padding change. Both one-half-pixel thumb edges have the same
straight-RGBA coverage, the 18 × 6 thumb stays square, and the rest of
the viewport has no border.

The same mouse drag does nothing on the old physical bottom edge
but moves the thumb on its actual padded track. In RTL, a 14.5 px
leftward drag moves the scroll offset from 96 to 192 in both engines.
Flutter paints the old horizontal thumb placement for one frame after
the direction change. Incular updates its paint and hit geometry in the
first new frame; the difference is retained rather than adding a delay.
These are authored probes and add no original registration credit.

### Moving the track during a held drag

Pinned Flutter's neutral desktop scrollbar starts at offset 96. A
14.5 px horizontal drag reaches offset 192. Changing the leading padding
then moves the track by eight pixels but leaves 58 px of thumb travel.
One more pixel in the drag direction moves to 198.62069 in both LTR and
RTL, without restarting the drag.

Incular previously interpreted the moved track as pointer motion:
the same extra pixel in LTR drove the content backward to 145.65517.
Automatic and explicit thumbs now share the press-relative calculation.
Track placement can change the painted and hit geometry without shifting
the origin of an already captured drag. Two pinned authored variants, 53 focused
native scrollbar tests, and two required Vulkan pixel checks passed.
This is not an additional original registration.
