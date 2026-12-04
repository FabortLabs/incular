# Raw keyboard behavior

## Fuchsia key payload interpretation

Pinned `services/raw_keyboard_test.dart:1546,1574,1610,1624,1636,1664`
passed. The native explicit legacy payload adapter checks all 13
individual/side-specific masks and the 12 Caps Lock combinations.
Printable A carries its code point, key label and USB HID identity.
Escape and left Shift remain named nonprintable events without labels.
The original metadata survives construction; changing any part of the
packet can be observed through value equality.

The diagnostic registration at **1648** also pairs: the actual converted
packet displays the same type spelling and decimal HID usage, code point
and modifiers. Only Dart's runtime object hash suffix is omitted. The
tests use the explicit host payload adapter, not a physical Fuchsia
machine or a claim about every Flutter JSON route. All 33 focused native
packet and diagnostics checks passed across the four platforms.

## Passive listener ordering and error recovery

Pinned **1018** passed in both legacy raw-only and paired UI/raw transit
modes. A mounted listener sees each raw event first, followed by the
window-level subscriptions in registration order. Adding the same
callback twice gives two observations, and dropping the first
subscription preserves the second in its original place. No raw
listener consumes the event; typed-only events never invent a raw
counterpart.

Pinned **1080** passed. Incular previously let a mounted raw
observer's panic escape dispatch. Window and mounted listeners now
report the original event and panic payload while other listeners
continue. Hardware state is recorded before callbacks, so KeyA is
pressed after the failed down and cleared normally on up.

## Pressed-key reconciliation from raw modifier flags

Pinned originals `services/raw_keyboard_test.dart:338` (Fuchsia,
`RawKeyEvent` variant) and `:520` (Web) passed. The native runtime
replays the corresponding platform packets in
`flutter350_raw_pressed_modifiers`: an A press can reveal a Shift
that was already held; a subsequent packet without Shift clears it.
Fuchsia specifies the exact side(s). A Web mask with no known side
defaults to left but preserves a right side already present.
Release uses the physical identity even if the logical layout
changes. The reconciled state is visible separately from modern
hardware state. Paired messages retain their independently supplied
modern events (see the raw-only projection below).

Adjacent native controls cover right Alt reported as AltGraph and
CapsLock remapped to a regular logical key. The original
browser-only registrations for those scenarios are not counted here.
This check replays framework packets rather than using Fuchsia or
browser hardware.

## Raw-only modifier projection into hardware callbacks

The pinned `hardware_keyboard_test.dart:139` passes on Linux
using its Android packet branch. The independent
`raw_keyboard_manager_modifiers_test.dart` probe exercises
both raw-only and typed-then-raw Web packets on the pinned
framework. The native tests use the same Web fields and
distinguish the origin of each modern callback. Only raw-only
input emits ShiftLeft before A and the corresponding ShiftLeft
release before A's release. Passive raw listeners get only the
actual A packet. Paired input uses the supplied typed A and
does not infer another hardware key from its legacy flags.

The original initially remained partial while only the authored
Web variant had a native replay. The exact Android packet now
also pairs on Linux; see [Android dispatch](upstream-android-raw-keyboard.md#mounted-responses-held-modifiers-and-soft-keyboard).
Reconstructed events reach global hardware handlers and the
focus routing described below.

## One raw packet is one focus batch

The authored pinned Flutter and native tests mount two focus
nodes. Each node receives ShiftLeft and A as typed callbacks,
then the original A once as legacy raw input. Only then is that
node's handling result applied to its parent. Handling synthesized
Shift at the leaf does not drop that leaf's A or raw callback,
but it prevents delivery of the whole batch to the parent.
The native early and late callback registries also use an ordered
snapshot for the typed events in the packet. Existing focused
single-event, custom-handler, and hardware-handler cases passed.
This authored batch probe is not an additional original registration.

## A raw press absent from its own modifier snapshot

A real browser-style raw ShiftLeft down with its Shift mask absent no
longer leaves Shift stuck in the hardware state. The supplied down
arrives before the reconstructed up. Focus receives both typed events
in that order before the single unchanged original raw down; the
unrelated held A remains down. A packet whose snapshot does contain
Shift still yields only the supplied down.

The pinned `hardware_keyboard_test.dart:263` RawKeyEvent variant passed.
The mounted native test failed on the missing up before the fix; 11
focused native tests passed afterward across the focus batch, raw
dispatch, inference, and hardware state. The two original typed/raw
engine queue timing tests (312 and 352) passed on Flutter but remain
open natively: they exercise a transit queue before the explicit
message-batch boundary checked here.

## Separate engine key-data and raw streams

The optional `FlutterKeyTransit` ingress now chooses the mode from its
first packet. An empty engine key-data marker selects paired mode but
produces no typed key. A solitary synthesized event dispatches immediately
when the waiting batch is empty; a synthesized release after a queued
press waits and reaches the focused listener after that press. The raw
listener gets the original platform sample once, not a synthetic copy.

The mounted native tests cover global-versus-focused delivery and hardware
pressed state. A custom receiver sees the complete typed sequence with
its synthesis flags. A Windows IME-only down and its matching release
leave the batch queued until the next deliverable raw event. Hosts that
already send complete messages do not go through this new ingress.

Pinned originals 312 and 352 ran in the typed-then-raw reference variant;
425 passed its empty-marker case. All 15 focused native tests passed
across the new bridge and adjacent hardware listeners, focus batches,
and legacy modifier inference. The CapsLock test compares the delivered
portable key batch, not a native macOS raw decoder.

## Cross-platform character delivery and pressed-key sequences

The four pinned RawKeyEvent originals at :20, :36, :56 and :150
passed. The authored fixture records the exact Flutter simulator
packets and the results of its real legacy raw handler. Native tests
replay 91 packets through the platform decoders and runtime dispatch,
not through an independently manufactured typed key. A passive raw
listener receives a printable A and backquote or no character for
Left Shift. After every step, the observable pressed-key state
matches for Linux GLFW, Android, macOS, Fuchsia, Windows, and iOS.
The nonprintable scenario also covers the Web packet.

The comparison includes Linux's sideless Shift/Control masks, the
platform-dependent Fn/F12 sequence, releasing Shift before A, and
the final empty set. This verifies framework packet behavior, not
physical hardware delivery on each OS.

## Exact Web side inference and remapping

Pinned Chromium ran the four original Web registrations at :488, :825,
:960 and :989. The native raw ingress replay verifies the same DOM
packets: a physical CapsLock remapped to Backspace remains pressed as
Backspace; sideless Shift, Alt, Control and Meta resolve to the left on
Web; and AltRight can report either AltGraph or Alt without requiring
the contradictory modifier flag. The raw observer receives the original
physical code and logical identity once. This is a browser framework
test plus native packet replay, not a claim about physical keyboard
drivers.

The pinned Linux GLFW :786 counterpart resolves those same sideless
families to both sides. The original GLFW and GTK payload equality
registrations (:2687, :2939) also agree with the native value comparison:
numeric fields and the Linux toolkit participate in equality. All ten
focused native dispatch and modifier controls passed.

## Removing a listener before its turn

The authored `raw_keyboard_listener_removal_test.dart` removes the
second of three raw listeners from the first listener's callback.
Only the first and third receive that same key-down and its later
key-up in both Flutter key transit modes. The unchanged native
snapshot incorrectly sent the key-down to the removed listener.

Each native subscription now marks its own registration inactive
before removing it from the live list. The dispatch snapshot still
fixes event order, but skips inactive entries. No per-callback list
scan is needed; independently registered duplicates remain distinct.
The modern hardware path intentionally keeps its current event
snapshot: a removed modern handler sees the current down but not
the next up. This comparison adds no original registration.
Three pinned variants and all 22 focused native tests passed.

## Mounted and window listeners share chronological registration

The authored pinned `nested_raw_keyboard_order_test.dart` registers
one window callback before focus and one after two nested listeners
gain focus. The exact down and up traces are early, outer, inner,
late. When focus moves to outer, inner leaves the list; when inner
regains focus, it joins after late without moving outer.

The native baseline dispatched the innermost widget first, then
the outer widget and both window callbacks. The hosted focus
chain now preserves each existing registration and merges new ones
in the same sequence as window callbacks. Raw observers still run
before consuming focus handlers; typed-only events do not trigger
these listeners. The authored pinned test and 23 focused native
checks passed. This does not add an original registration.

A second authored case starts a focused raw listener with no callback,
adds a global listener, then supplies, replaces, clears and restores
the mounted callback. Only the current callback runs, ahead of the
later global listener, and it remains silent while unset. The native
baseline put the first supplied callback after the global listener.
The retained descriptor now keeps its chronological registration
even when its callback is temporarily absent. No callback is invoked
or copied for a silent registration. This adds no original credit.
Both authored Flutter checks, the three unchanged raw dispatch variants,
and all 24 focused native keyboard checks passed. The memory and six
structural performance contracts also passed.
