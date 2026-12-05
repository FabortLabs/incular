# Escape handling, modal barriers, keyboard listeners, and path bounds

Pinned Flutter 3.50.0 `ab2912035e`; unchanged Incular production `c647cb85`.

- All three RawTooltip Escape originals pass on Flutter. Rust
  leaves a hovered single tooltip (:1186) and both programmatically
  opened tooltips (:1241) mounted after Escape. Explicit hiding
  closes them as a reachability control. A scoped Rust ancestor
  shortcut fires on both presses while the tooltip stays open
  (:3290), whereas Flutter closes the tooltip on the first without
  invoking the ancestor, and invokes it on the second. The third
  case is partial because it uses Incular's named shortcut action,
  not Flutter's typed DismissIntent. Rust's default tooltip
  transient policy opts out of Escape and its portal has no
  dismissal callback. See `flutter350_raw_tooltip_escape_parity`.
- Flutter and Incular block taps behind AnimatedModalBarrier and
  allow those in front (:510, :556). With a real mounted route,
  primary release pops, but secondary release leaves Incular's
  modal in place (:665, :696). In the normalized test both buttons
  are Touch samples to match Flutter's tester default. These route
  comparisons are partial (no-transition RouteOutlet rather than
  Flutter's named route), not mouse or third-button claims.
  See `flutter_modal_barrier_upstream_parity`.
- KeyboardListener no-key removal (:10) matches completely.
  Left Meta Down/Up (:42) and removal stopping future delivery
  (:66) match normalized Rust inputs rather than the browser/
  Fuchsia source adapters. See `flutter350_keyboard_listener_parity`.
- A separate authored Path API check finds Rust returns tight
  curve-extrema bounds where Flutter includes Bézier control
  points. Two closed paths from (10,10) have equal width 40,
  and Flutter quadratic/cubic heights 40/60 vs Incular 20/45.
  Rectangle, translation, and containment controls agree. This
  is a public bounds difference, not erroneous rendered or hit
  pixels and not necessarily wrong for internal culling.
  See `flutter350_path_curve_bounds` and
  `path_curve_bounds_test.dart`.

## Public Bézier bounds repair

The same pinned quadratic and cubic probes now agree on public heights
40 and 60. Actual geometry bounds remain 20 and 45, and both containment
samples still agree; the public bounds change does not expand the
painted shape. The immutable geometry shares a lazily computed public
control box, while shape sizing, culling and damage use its cached tight
geometry box. A same-geometry path keeps its resource identity. Twelve
focused rendering tests, 48 widget paint/layout tests, two wgpu
tessellation tests (no GPU device required) and both Flutter probes
passed. This closes an authored probe, not an additional upstream
registration site.

## Current RawTooltip Escape routing

The three original Escape registrations (:1186, :1241, :3290) passed on the
pinned Flutter checkout and all three mounted Incular tests now pass.
One Escape closes a hovered tooltip without mouse exit or closes both
programmatically opened tooltips. When an ancestor has an Escape dismissal
shortcut, the first press closes the tooltip without invoking that shortcut;
the next press invokes it. The early stage only dismisses tooltip portals;
other transient roles keep their ordinary key routing. The old named shortcut
was only a partial comparison; it remains as a custom-binding control.

The :3223 and :3290 originals both passed. A mounted focused sibling
now proves it receives no initial Escape while a tooltip is shown, then
receives the second Escape without losing primary focus. The :3290 native
case reproduced a missing default WidgetsApp Escape binding. The default
now dispatches the typed DismissIntent through the existing shortcut
scope, with the same unmodified-key requirement as Flutter. The first
press closes the tooltip, the next invokes the ancestor action, and
Control+Escape does neither once the popup is gone. All five Escape
checks plus 19 app activation, app focus, and editor toolbar controls
passed.

### Modal barrier contact and release

Pinned :665 and :696 now pair with actual anchor input opening a
named, animated route containing an AnimatedModalBarrier. At the
settled frame, both primary and secondary press leave the barrier
visible and the modal current; release and reverse-animation
settling return to the initial route and remove the barrier.

The authored pinned Flutter probe and native retained test also
verify tertiary, back, forward, and secondary+tertiary masks.
The barrier uses raw arena tap recognition rather than a
primary-button GestureDetector. No semantic activation is added
by that recognizer. Five focused runtime cases and four existing
raw-arena cases passed. This comparison is normalized pointer
input, not OS-level mouse button integration.

### Barrier competition and pop vetoes

Pinned :732 and the authored competition control now match the mounted
route. A translucent foreground drag recognizer and the barrier tap
enter the same arena. A touch drag, a canceled touch, and a moving
secondary mouse contact do not dismiss; a stable tap dismisses
exactly once. The initial native any-tap repair consumed the stream
in the raw route before the foreground recognizer could see it.
The shared ordinary arena preserves hit order and the target's
child-before-parent chain.

Pinned :762/:808 and the native guard fixture call the pop guard
once on release and respect both results. The reference guards
resolve immediately; the initial native control used a synchronous
boolean decision and compared settled route/marker presence.
The [legacy async follow-up](#legacy-async-vetoes-on-modal-dismissal)
now checks the actual mounted WillPopScope.
Pinned :854/:883 also pair: the supplied onDismiss runs once
instead of popping the route. Eight modal tests and focused
pointer, raw-arena, transformed-gesture and menu controls passed.

### Barrier semantics, hover and cursor

Pinned :525 and :600 and the mounted native Stack agree: an animated
locked barrier hides a MouseRegion behind it from hover, but the
MouseRegion in front sees both enter and exit. At :573 a translucent
20 px foreground drag reaches its recognizer even when the barrier is
locked. The pinned and native zero-area builds at :954 both lay out
without failing. For :1009 the actual runtime cursor remains Basic
over an underlying Click region; the native constant-color animated
path covers both locked and dismissible barriers.

Pinned :910 and native agree that a locked unlabeled barrier does not
add a semantic node. See [Platform-specific modal semantics](#platform-specific-modal-semantics)
for the :922 comparison and native host boundary.

Pinned :630 verifies the platform alert request. See the later system
sound comparison for the bound host seam and remaining playback gap.

### Rebuilding during a barrier contact

The authored Flutter probe replaces onDismiss between press and release
for primary and secondary contacts. There is no callback during the
replacement frame and release calls only the new handler. Incular
previously called the old handler. A retained arena member now preserves
the press-time button mask and competition but resolves its any-button
tap callback from the mounted widget at delivery. The new regression and
the earlier modal drag/cancel, pointer, and menu outside-tap tests pass.
This authored control is not counted as an upstream registration.

### Reactive accessibility bounds

Pinned :968 passed for iOS, macOS and Android. The native notifier
insets the local accessibility rectangle on each side before applying
world transforms. The exact reference vector (10, 20, 30, 40) on an
800×600 veil gives edges (10, 20, 770, 560) with Activate and Dismiss.
The pinned authored Android probe also verifies live replacement,
restoring zero insets and pointer delivery outside the semantic rect.
The native retained probe checks semantic hit edges, same semantic
node ID, identical paint commands, and zero rebuild, layout or repaint
work on notifier changes. It also verifies detachment when the notifier
is replaced, excluded or unmounted.

The geometry applies on platforms that expose the dismissal node;
suppressing that node detaches the inset notifier.

### Non-animated ModalBarrier

The public `incular::widgets::ModalBarrier` is the static veil; the
main prelude exports it as `ModalBarrierWidget` to preserve the existing
navigation route configuration named `ModalBarrier`. Static and animated
descriptors share input and semantics; the static one is transparent by
default and has no animation ticker. A supplied color produces one
edge-to-edge solid fill without a border.

Pinned :55/:67/:91/:105/:132 and the native static veils cover rear and
foreground taps and hover plus a 20 px translucent foreground drag.
Pinned :191/:222/:258/:288/:334 and the mounted outlet agree on press
versus release, drag competition, and honoring both guard results.
The original native boolean controls remain; the async follow-up
uses the real legacy registration. No fixture handler stands in for
the native static default. A nested-outlet test proves it addresses only
the nearest outlet and cannot pop that outlet's sole route or fall
through to an enclosing outlet. Pinned :380/:429 pair with explicit
callbacks, which bypass the default pop.

### Legacy async vetoes on modal dismissal

All four unchanged Flutter WillPopScope originals passed again
(:288/:334 and :762/:808). Two authored pinned probes then delay the
decision on both static and animated barriers. Pressing does not
call the veto. Releasing calls it once and leaves the route present
while waiting. A denial keeps the route; an approval dismisses it.

The mounted native baseline never entered the callback for an
actual legacy guard. The default barrier now submits an async
dismissal to its own mounted outlet. The owning driver lease and
outlet identity prevent the queued tap from reaching another
navigator or a replacement route. Route-owned barriers and Escape
also consult the callback, without turning modal dismissal into a
request to exit the application.

All 38 focused native modal, availability, and nested Back checks
passed, plus a focused recheck including the Escape input. These
originals were already paired; this strengthens the evidence without
adding original registration credit.

Pinned :456/:499 pair for a locked unlabeled barrier and for zero-area
layout. :1009 now exercises the static public type over a Click region.
:968 pairs with its exact static type, inset rectangle, label and
framework tap/dismiss actions. The native authored probe continues to
verify semantics-only invalidation. See the platform-specific comparison
below for :466.

Pinned :159 verifies the system-alert request; see the comparison below.
:409 now pairs; see Dismissal errors in the gesture context below.

### Platform-specific modal semantics

The exact pinned static :466 and animated :922 tests each passed on
Flutter's Android, iOS, and macOS test variants. A separate pinned
matrix mounts both kinds with each of Flutter's six target platforms.
A labeled, dismissible veil has a full-screen node with Tap and Dismiss,
the ambient text direction, and no explicit button flag. The word
“button” in the original test name does not imply that flag. The node
is absent on Linux, Windows, and Fuchsia, and when locked or explicitly
excluded, even with a supplied label. An unlabeled veil does not invent
a Dismiss action. A tap hint overrides the standard Tap description
without supplying a new action or generic node description.

The native red test reproduced a false Dismiss node on Linux. Both
mounted descriptors now read the owning tree's target OS, independently
of editor shortcut preferences, and remove ineligible annotations
without removing pointer dismissal or the block on earlier siblings.
The native tests switch platforms on the same retained barrier,
dispatch actual press/release pairs, and check full geometry and
separate Tap and Dismiss callbacks, including stale-action rejection.
All 77 focused native barrier, route, and navigation checks passed.
These two registrations compare the framework semantics tree, not a
physical screen reader. AccessKit does not expose a separate Dismiss
action; neither a platform-policy simulation nor this framework match
claims otherwise.

### Window-bound system sound requests

Pinned services/system_sound_test.dart:11 records one Click method-channel
request. The native window service forwards one Click to its current bound
host, likewise forwards Tick and Alert in order, and ignores requests when
unbound. Tests replace and unbind the host through the same service handle,
including a reentrant unbind.

Pinned modal :159/:630 and the authored contact probe see one Alert after
a locked veil wins a stable tap on release, never on press or cancel. The
mounted runtime now delivers that Alert to its bound service for both
static and animated veils. An explicit Basic MouseRegion still prevents
hover from leaking behind the veil while allowing the front drag to
compete in the same gesture arena.

The desktop host forwards only Alert for a live window. The pinned
[Windows handler](https://github.com/flutter/flutter/blob/ab2912035e160d9cad6306df307576da6128ebdb/engine/src/flutter/shell/platform/windows/platform_handler.cc)
uses `MessageBeep(MB_OK)`, the pinned
[macOS engine](https://github.com/flutter/flutter/blob/ab2912035e160d9cad6306df307576da6128ebdb/engine/src/flutter/shell/platform/darwin/macos/framework/Source/FlutterEngine.mm)
uses `NSBeep()`, and the pinned
[Linux handler](https://github.com/flutter/flutter/blob/ab2912035e160d9cad6306df307576da6128ebdb/engine/src/flutter/shell/platform/linux/fl_platform_handler.cc)
asks GDK to beep. Incular uses the corresponding platform API on
Windows and macOS, and the same default-volume XKB bell as
[GDK's X11 backend](https://github.com/GNOME/gtk/blob/gtk-3-24/gdk/x11/gdkdisplay-x11.c).
The shared host test verifies that Click and Tick do not ring, and
that closing one window unbinds only that window's sound service.
The Linux facade compiled, both pinned widget originals passed, and all
30 focused native feedback, barrier and desktop routing checks passed.
These are still partial platform comparisons: actual playback was not
verified. Native Wayland does not yet have an equivalent of the
[GDK compositor bell](https://github.com/GNOME/gtk/blob/gtk-3-24/gdk/wayland/gdkdisplay-wayland.c).
Unsupported hosts never play a substitute.

### Legacy curve regression backfill

Two older rendering tests still called the public bounds API when
asserting tight curve extrema. Both failed on the pre-detachment
compositor as well as the updated compositor. Their fixtures now
guard both contracts: the mixed-sign cubic's public box is
(-4,-2,14,10) and the quadratic's public height is 20, while the
corresponding tight checks and quadratic containment are preserved.
All 72 cases in the focused rendering target, the dedicated native
curve case, and both pinned Flutter curve probes passed. No
production code or upstream registration count changed.

### Dismissal errors in the gesture context

The pinned static :409 original passes. The native Runtime sends a
real primary touch press and release to a mounted ModalBarrier with
an onDismiss callback that fails. It reports exactly one tap failure
in the gesture library, with context “while handling a gesture”,
and keeps the original typed error payload. The next contact invokes
the callback normally. Existing user-facing callback formatting is
unchanged. The three focused gesture and 22 Runtime tests passed.

### Full alert request through a compatible host

Both unchanged :159 and :630 registrations pass. The native comparison
mounts the same static and animated locked barriers in front of a
tappable target. A real contact sends nothing on press, then the
released barrier prevents the target tap and emits exactly one
`SystemSound.play` call on `flutter/platform` with argument
`SystemSoundType.alert`. The test connects the runtime's bound sound
service to the existing Flutter-compatible adapter and decoded mock
messenger; it does not manufacture the alert from the expected value.

All 23 focused modal tests passed, including the native host's typed
alert, cancellation and shutdown controls. The originals are paired
with a transport difference: Flutter uses its default binary messenger
and Incular uses a window service with an explicitly bound adapter.
This verifies requests only, not playback or Wayland support.

## Implicit path contours and exceptional conic weights

The pinned path probe sees the first line, quadratic, cubic, or conic
begin at (0,0). After a contour closes, each of those verbs starts a
new contour at the closed contour's first point, not its endpoint.
Native line construction previously reached an uninitialized Kurbo
subpath, and a conic after close could drop the whole new segment.

A conic with nonpositive weight, including negative infinity, emits a
line straight to its endpoint. Positive infinity and NaN instead emit
two lines through the control point; the resulting open fill contains
the sample (10,17). Weight one gives the ordinary quadratic. Both
pinned cases and 18 focused native path tests passed. No original
registration was added. Positive rational-conic public control bounds
are a separate comparison from topology and containment.

## Rational conic control bounds

For a conic with control point (50,-70), Flutter reports top=-70 even
though the drawn curve does not reach that point. Native previously
reported top=-10.945432, from the approximation cubics. The new public
bounds use the original conic control and endpoint rather than exposing
the internal subdivision. Adding the path to a longer contour and
translating or rotating it preserve the relevant controls, and
weights 0.4, 2 and 1000 retain the same input bounds. Tight culling
bounds and the interned mesh identity are still based on drawn geometry.

The pinned probe and 27 focused native curve, stencil and clip tests
passed. This authored comparison adds no original registration.

## Relative path verbs

The pinned probe uses relative line, quadratic, cubic, and conic commands
on a new path, on an open path, and immediately after a close. The same
endpoint delta reaches (18,7), (46,50), and (40,38) respectively. All
control offsets use the point at entry to the verb. A relative move
after the close starts at (26,37), and the next relative line ends at
(44,44).

The native builder now exposes all five relative commands and shares the
absolute command path, including the original conic controls for bounds.
The test compares the actual path representation against explicit
absolute commands. The pinned probe and 20 focused native path checks
passed; no original registration count changes.

## Unused moves and redundant closes

The pinned bounds probe moves to (90,100) and then to (20,30)
without drawing in between. Only the second point contributes to
bounds. After drawing to (35,52), neither absolute nor relative
repositioning leaves the discarded point in the rectangle. Native
previously kept both move coordinates. Repeated close is now
idempotent and keeps the same native geometry identity; a real
empty close still establishes its origin for a following line.

Both pinned cases and 22 focused native path checks passed. This
does not alter the intentionally optional bounds of a native path
with no verbs at all.

## A pending move keeps its position without expanding bounds

After drawing a line from (1,2) to (4,6), Flutter lets a move to
(22,24) become the current point while keeping the bounds at the
original line. Closing the pending contour includes the move;
drawing from it does too. A path with only its first move still
reports that point. The native public bounds use the same rule,
including paths that carry rational-conic controls. Drawing
geometry and tight culling bounds are unchanged. The pinned
probe and 23 focused native checks passed.

## Adding and extending subpaths

Adding a source path keeps its contours separate. Extending joins its
first contour to the destination, and the source's later contours stay
independent. A closed destination begins the join at its closed origin;
an equal join point needs no connector. A source with just a move is
not silently dropped: it changes the pending current point when added
and draws a connector when extended. The native affine API applies
the source transform before the offset, matching the pinned scaled
and translated fixture. Perspective transforms are not covered.

Both pinned cases and all 25 focused native path checks passed,
including an equal-point join that preserves a rational conic's
source control bounds.

## Reusing a path builder

Reset clears the recorded contours, pending move, and conic control
metadata. The next relative line starts at the origin and interns as
the same geometry as a fresh builder. The pinned Flutter reset probe
and 26 focused native path checks passed.
