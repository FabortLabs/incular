# Tap and drag competition in a mounted arena

Five exact pinned `gestures/tap_and_drag_test.dart` cases paired:
:424, :453, :509, :543 and :649. The Incular tests mount two real
recognizer factories in a RawGestureDetector and route the original
moves through the retained arena. The winner and callback sequence
are asserted, not assigned by the test.

Two native defects caused the initial failures. Every erased factory
was keyed by the type of the Rc wrapper instead of the concrete
recognizer. A detector with multiple factories could therefore call
one recognizer twice for a sample and never mount its competitor.
After separating the keys, deferred acceptance still let a losing
pan process the same movement and lose its pending cancel. The raw
arena now resolves a candidate before forwarding that sample to the
next; the loser reports cancel before the winner starts.

The pinned controls cover a five-pixel mouse move beating tap slop,
an eager combined pan beating a pure pan, two vertical drags beating
their competing combination, and the non-eager combination yielding
to a pure pan. Six focused and four adjacent mounted raw arena tests
passed. Other tap-series timers and sole-member default wins are
independent cases.

## Horizontal wins, release ties, and factory replacement

The exact :577, :616, :839 and :902 registrations also pair. Horizontal
and diagonal motion cancel the vertical contender before the combined
start/update/end callbacks. A near-stationary release awards the first
registered combined member. Motion between the tap and pan thresholds
does not produce a spurious drag when both pan participants remain
unresolved until release; only the pure pan's cancel is observed.

An authored Flutter probe replaces a RawGestureDetector factory under
the same concrete type key. Incular's bulk and incremental builder
methods now follow the same replacement rule and keep the existing
key order. Previously the old factory remained active and raw routing
could visit it twice. The paired control delivers only the replacement
tap. Eleven focused and four adjacent native tests passed. The
authored factory control is not another original registration.

## Default wins after the sample is routed

The pinned :487 and :865 cases passed. Native :487 now lets the
only raw horizontal recognizer accept the press before a move that
exceeds overall pan distance but not the horizontal threshold. In
:865, a pure tap now leaves at its **tap** slop instead of staying
pending up to the wider pan slop. The remaining combined recognizer
wins before release and produces down, start and end. Reordering
the same mounted factories after a virtual one-second delay gives
the second tap to the first ordinary tap recognizer, without stale
state.

Default raw awards run after all routes have seen the current
sample, consistent with Flutter's deferred sole-member resolution.
A mounted ordinary vertical drag can still join before the raw
default is assigned and wins the mixed-route test. Explicit raw
resolutions still take effect immediately within their route.
Fourteen competition and four adjacent raw-widget tests passed.

## Losing a drag, then tapping or holding again

The pinned :682 and :744 cases passed. A standard horizontal drag
wins the 18.1-pixel movement over the non-eager combined recognizer
and a pending long press; the same physical pointer can then be
pressed again safely. The standalone long-press recognizer now
participates in the mounted raw arena. Its own withdrawal (including
a short release) reports cancel; an external loss stops tracking
without emitting a spurious second cancel.

The release sweep waits until the other raw contenders have processed
the release. The first tap's long-press withdrawal can therefore
cancel before the tap is reported. After the next consecutive tap,
the combined recognizer wins and delivers its numbered start/update/end
instead of a long press. Sixteen mounted competition cases, four
adjacent raw cases, and the direct long-press and tap-and-drag
suites passed. This comparison supplies the logical timestamps with
pointer samples; frame-driven raw deadlines are a separate check.

### Detector removal is not an arena loss

The authored `raw_long_press_dispose_test.dart` and retained native
fixture remove an idle raw detector after pointer down. The only
long-press candidate had already won by default, but had not met its
hold deadline. Removing the detector cancels the pending hold exactly
once. Neither a later frame nor the device release starts or ends it.
The router now passes the specific pointer to cancellation separately
from a competitor's rejection, which remains silent for long press.
This authored lifecycle test adds no original registration credit.

### Holds and consecutive taps with no intervening pointer motion

Two authored pinned `raw_gesture_deadlines_test.dart` cases verify that
an idle raw long press starts at 500 ms, not 499 ms, and ends only
on release. A second consecutive tap has an earlier 100 ms deadline.
Even if an application frame arrives at 500 ms and the hold was
registered first, the earlier deadline wins and no long press fires.

The raw widget arena now exposes those deadlines to the existing
frame timer pump and processes due raw contacts in chronological
order, checking that the original member is still live before each
poll. A due timer also runs before a later real input sample, and
does not manufacture pointer motion. Two focused timing, 21 adjacent
widget and two runtime arbitration tests passed. These authored
checks cover the raw long-press and combined tap/drag ports; this
does not claim every recognizer has a frame timer, or verify
ordering against a custom earlier deadline from a non-raw widget.

## A held sweep delays the first tap

The exact pinned `gestures/tap_and_drag_test.dart:797` registration
passed. The native test puts TapAndDrag, a plain Tap, and DoubleTap
in that order in the real explicitly managed arena. Down at
(10, 10) and Up at (11, 9) produce no callbacks when the arena is
swept while held and none at 299 ms. When the DoubleTap clock
releases the arena at 300 ms, only the first contender's
`down#1` and `up#1` are delivered. The other candidates are silent.

The authored Flutter mounted probe verifies those same boundaries.
The original exercises standalone recognizers; this pairing does
not claim that Incular's mounted raw-detector adapter can yet hold
a terminal contact. The adjacent native managed-arena, double-tap,
and tap-and-drag targets passed.

### Plain raw taps use the press deadline too

The public TapGestureRecognizer factory previously exposed no timer to the
retained raw arena. With a competing hold and no pointer movement, the
mounted tap never reported down at 100 ms. It also failed to report down
when it was the only recognizer and won immediately.

The pinned authored probe checks both cases. With a competing hold neither
handler runs at 99 ms; tap-down fires at 100 ms without claiming the arena.
At 500 ms the hold wins, the prior tap reports cancel, and release ends
only the hold. An uncontested tap instead reports down on default acceptance
before the deadline and completes normally on release. The native raw
adapter now forwards acceptance and the existing tap press timer to the same
state machine. A tap without a down or cancel callback does not need a new
timer. No upstream registration was added for these authored tests.

### Raw mouse taps keep button groups separate

The authored mounted Flutter test uses one detector through secondary,
primary, tertiary and primary clicks. Only the matching group receives
down/up or down/cancel. A simultaneous primary-plus-secondary press emits
nothing. The previous native adapter routed the first secondary down to
the primary callback, despite the installed secondary handlers.

The retained Rust adapter now admits only a single configured button
group and keeps that group's projection through release or cancellation.
Its accessibility callback source remains the primary configuration,
regardless of the last raw mouse button. The ordinary primary-only
configuration allocates no additional callback storage. The authored
test is separate from original test registration counts.

### A lost raw tap releases its contact for the next touch

The pinned mounted probe lets a long press defeat the first tap, ends
that hold, then taps with a different pointer ID. Flutter dispatches the
second tap normally. Incular previously left the first contact attached
to the losing recognizer, which stopped receiving events at arena loss;
the next unrelated touch was rejected.

Raw tap cancellation now clears the retired press rather than waiting
for an Up that will not be routed. A rejection for a different pointer
does not cancel the live one. The authored test is not a new upstream
registration.
