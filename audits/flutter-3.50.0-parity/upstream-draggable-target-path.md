# Draggable target hit paths

Both pinned `widgets/draggable_test.dart:92,173` originals passed.
Their 300-wide upper target overlaps the left half of a separate
200-wide lower target. The pointer begins on the upper-only portion
and then enters the overlap. If the upper target rejected the payload,
entering the overlap now offers the lower target a chance to accept.
If the upper had accepted, it remains the only target to receive
the drop and the lower is never offered the payload.

Before the fix Incular searched only ancestors of the ordinary hit
target, so a translucent DragTarget with an empty child did not
receive an offer. The drag path now reads retained hit annotations
frontmost first, and a matching prefix can skip re-entry only after
acceptance or when the number of candidates did not grow. The mounted
native fixture compares actual offers and final accepted payloads.
Native controls also verify that a defer-to-child empty upper target
does not participate and an opaque upper target blocks a lower one.
All 35 focused mouse, target path and drag option tests passed.

## Feedback positions and update callbacks by axis

All eight pinned `widgets/draggable_test.dart` registrations at
:1108, :1125, :1142, :1162, :1179, :1248, :1285, and :1322 passed.
The native widget fixture tracks the actual feedback element and
its drag position after the original is replaced. Unrestricted
moves of ±(300,300) retain both components; locking each axis
retains only its component on both straight and diagonal moves.
Release removes feedback and restores the source.

The three update traces also compare real callback deltas. Before
movement the down-created feedback sends no update. The free drag
reports (10,10) once; vertical and horizontal locks report only
(0,10) or (10,0). Zero and suppressed-axis movement and release
do not add callbacks. Both focused native matrix tests passed.

## Detaching an entered target while dragging

Pinned :2173 and :2789 passed. The mounted native comparison first lets
a control tap finish one drag. It then moves a second drag onto an
accepting target and removes the target while the pointer is held.
Removal does not end the source or deliver a drop. The release ends
the still-active source but does not call the detached target.

Previously the removed target remained in the active drag and failed
the retained-tree invariant with a dead element ID. Unmount now
silently drops both accepted and rejected target records for that
element. The native fixture also verifies that no stale leave is
delivered and checks tree invariants between removal and release.
All 27 focused native tests passed.

Separate pinned registrations :2849 and :2514 confirm that Flutter
keeps an established avatar alive when only its source disappears and
can present two independent avatars from one source. Incular's
separate mouse-source removal check currently cancels its local
avatar, and the typed context then had a single feedback slot.
Independent feedback was repaired below; source lifetime remains open.

## Terminal pointer samples and diagonal locked-axis updates

The authored pinned cases send a horizontal-axis drag from (20,60)
through (145,75), then release or cancel at (260,80) over a different
target. Flutter reports one original pointer delta, (125,15), while
moving feedback only horizontally. It offers only the first target
and finishes from feedback position (135,50). Release drops there;
cancel does not drop. A terminal sample is not a movement update.

The native baseline instead reported (125,0) and a spurious (115,0)
on both terminal events. Incular now filters displacement but keeps
the original delta for callbacks that do fire. Release or cancel
uses the last real drag placement without a new offer or move.
Both pinned authored probes and all 40 focused native tests passed.
This authored comparison does not change the upstream count.

## Typed payload movement and leave callbacks

Pinned :15, :256, :328, :399 and :467 passed. With the pinned
FlutterTest font, the native control starts once on press, paints
feedback, sends one target move, and delivers payload 1 to both
drop callbacks exactly once at (358,57). Release removes feedback
and does not add another move.

Moving across two separate targets and back emits exactly three move
callbacks in order (first, second, first) and two leave callbacks in
order (first, second). Accepted release adds neither a move nor a
leave. The Dart callback signatures vary between precise and widened
types; native uses their equivalent typed closure and compares the
same delivered values and behavior. Both focused native tests ran
with the extracted embedded FlutterTest font.

## Independent active contacts and the drag limit

Pinned :2514 now pairs. A zero limit starts no feedback; a limit of
two admits two genuine touch contacts, rejects the third, and retains
both independently placed feedback widgets. Releasing one drops
payload 1 at (358,57) and removes only its own widget. Releasing the
second produces the same drop once; the refused third emits nothing.
Before the fix one contact replaced the other's feedback and could
clear its payload on release.

Each live drag now owns its position, grab offset, feedback, payload
and target-candidate identity. The same-context authored comparison
uses two separate sources and payloads 7 and 9. They track different
positions and both enter the same target. Canceling 7 leaves only 9
as a live candidate and does not remove 9's feedback or drop. This
does not change the context's single-snapshot convenience API; its
automatic overlay presents every active contact. The 44-case focused
regression run and both multi-contact checks passed.

### Rechecking capacity when a pending gesture wins

Two touch contacts first compete with separate child tap recognizers
under one source with a limit of one. Both can be enrolled before
either starts, but only the first accepted drag may create feedback.
The other contact remains refused even after the first releases.
Pinned Flutter passed; native previously started both. Incular now
checks capacity at activation as well as press and remembers refusal
for the rest of that contact. The authored fixture and 32 focused
native tests passed without adding an upstream registration.

## Feedback hit testing and accessibility

Pinned :3906, :3938 and :3970 passed. The native fixtures use the
active pointer route: mouse feedback under a stationary pointer
selects Grabbing only when its pointer exclusion is disabled. A
second touch can tap that opted-in feedback during either an immediate
or a long-press drag, without ending the first contact. The default
remains pointer-transparent.

Feedback accessibility now defaults to excluded and can be enabled
independently of pointer hits. The two authored Flutter cases and the
native semantics tree agree on label presence before feedback teardown.
All seven focused native cases passed. The comparison checks
framework cursor selection and semantics, not OS presentation.

## Source and target hit policies

Pinned :3395, :3886 and :4006 passed. The first registration's title
says DragTarget but it actually configures an opaque LongPressDraggable.
The native getters distinguish the ordinary source's defer-to-child
default, the long-press opaque override, and the target's translucent
default versus its explicit defer-to-child setting.

Mounted controls verify what those options do. An empty default
source leaves a lower tap target alone; an opaque source starts from
its empty bounds and blocks that target. A translucent source leaves
a tap available to the lower sibling but competes and can win when
the pointer actually drags. Opaque long press starts at the deadline
over the empty child. The authored Flutter cases and all 21 focused
native tests passed.

## Button-mask admission

Pinned :4045 and the mounted native fixture agree on default
primary-only admission, an explicit secondary-only filter rejecting
primary, a primary-or-tertiary filter accepting primary, and an
always-false filter. A pinned authored mouse fixture also checks
actual secondary and tertiary drags, an accepted chord, and rejection
of a default primary-plus-secondary chord. The native callback sees
the entire normalized mask once per press. This changes only the
Draggable member's admission, not sibling tap policies. All 19
focused native tests passed.

## Delayed drag activation

Pinned :730, :3120, :3161 and :3201 passed. The native long-press
fixture has no feedback at down, at the midpoint, or one
millisecond before the deadline. The default starts exactly at
500 ms; a configured two-second hold starts at exactly 2,000 ms.
Release removes feedback. A short tap or movement past slop before
the deadline sends no start or drop, even after waiting longer.
All nine focused native delay, hit, button and feedback tests passed.

### Haptic request at long-press start

Pinned :3240 and :3248 passed. The native mounted runtime calls an
installed host handler once, at actual drag activation, with
SelectionClick by default and when explicitly enabled. A disabled
option sends none, and no request occurs on down, before the hold
deadline, or on release. The captured host request encodes
`flutter/platform`, `HapticFeedback.vibrate`, and the exact
selectionClick argument through the existing platform codec.

All 12 focused runtime and platform cases passed. This exercises
the host request boundary, not a physical actuator; hosts without a
registered handler remain silent without retaining pending requests.

## Taps and ordinary drag arbitration

Pinned originals :581, :670, and :781 passed. The mounted native ports
use real touch contacts and compare callback order, not just whether a
drop happened. A translucent target above a button accepts the drag
without stealing taps under its ignored child, even from other fingers
during the drag. A button inside the drag source taps once on release,
or drops after movement without tapping. Despite the title, :781 uses
a regular Draggable; after a 20-second stationary hold it still drops,
and a stationary tap alone does not invoke either drop callback. Nine
focused native checks passed across these cases and adjacent multi-touch
and hit-policy targets.

## Dragging without data

Flutter still creates and moves a drag avatar without data. A target's
default admission accepts the null entry, but the typed move and both
drop callbacks remain silent. The original :539 and :2641 cases verify
that silence and the end of feedback; the additional pinned probe
`nullable_drag_data_test.dart` verifies a live null candidate, the source's
successful termination, and removal of the candidate and feedback.

Incular now represents a missing payload independently of the type
parameter, using the same local drag context as its typed sources.
`Draggable::without_data` can still show feedback. Nullable target
builders and predicates can inspect the missing entry, while typed
targets never receive synthetic data in a move or drop callback. The
native port also verifies explicit rejection, departure, re-entry,
cleanup, and rejection reported to the source. Seventeen focused native
checks passed. This does not claim dynamic cross-type context matching.

## Acceptance predicates and release callbacks

Ten pinned originals passed: :1360, :1432, :1510, :1651, :1731,
:1948, :2020, :2093, :2241, and :4089. A details-based predicate
receives the typed data and feedback origin at first entry, not the
pointer position. The two predicate forms are mutually exclusive;
the native builder rejects either ordering instead of silently
replacing one with the other.

For a default accepting target, both drop handlers run once at
(358,57), then source end and completion. Rejection by data or
details calls neither drop callback and never completes, but it
does call source end and cancellation at the last feedback
origin (400,64), with zero velocity for this one-move gesture.
No terminal callback fires before release; feedback disappears
after release, while the source and target remain mounted.
A separate accepting-details control places the first offer and
drop at the actual centered feedback origin, distinct from the
pointer. Fourteen focused native checks passed.

## Fling velocity, rejected feedback, and parent taps

Pinned :1589, :1812, :1866, :2752, and :2929 passed. The mounted
rejection fixture checks the actual target replacement when a drag
enters, leaves, and drops, including two successive drops with one
cancellation each and no stale feedback or rejected data. Parent taps
remain available above long-press draggables and do not disrupt another
contact's established drag.

The original 1,000 px/s fling (51 moves at 2 ms) previously sent zero
velocity to the retained source. It now emits the drag-end action even
without an installed gesture callback, deriving velocity from actual
world-position moves as MultiDrag does. It does not use monodrag's
fling filters or count synthetic moves as samples; the draggable's own
axis constraint still applies. The rejected fling reports exactly
(0,1000) and the last feedback origin. Adjacent drag, long-press, and
monodrag velocity targets passed.

## Axis affinity and local typed routing

Pinned originals :830 and :944 exercised four actual touch sequences
each inside a scrollable list. On either scroll axis, a draggable
competes on its affinity axis, can still win on a later movement after
initial perpendicular travel, and yields to the scrollable when the
other axis actually claims the gesture. The losing source does not
drop, and the target scrolls offscreen. Previously, generic monodrag
rejection retired the draggable on perpendicular motion. The retained
MultiDrag profile now stays pending, without changing ordinary
scroll recognizers.

Pinned :2313 verifies that an incompatible overlapping target does not
block a matching one. Two mounted typed contexts dispatch only their
own payload and deliver exact offsets (316,71) and (337,71). This does
not imply arbitrary Dart subtype dispatch across native contexts.
Pinned :2950 and :3040 match a real long-press drag: no feedback before
the 500 ms deadline, then one normal drop and one detailed drop before
source end and completion, with exact feedback coordinates and no
spurious fling. All 20 focused native checks passed.

## Feedback placement in overlay coordinates

All five pinned Flutter registrations :3256, :3260, :3746, :3775,
and :3807 passed. Mounted feedback now uses the selected overlay's
inverse paint transform and the actual child-local press anchor. The
width of feedback in a 0.5x overlay is scaled as well as its origin.
The original global and translated overlay deltas, scaled pointer
placement, and default scaled child-anchor comparisons are paired.
Incular uses the nearest overlay by default; opting into the root
changes the paint host.

For :3807, a real in-view 1-radian rotation also matches the pointer.
An exact transformed inclusive corner is recognized when inversion
of its rounded view coordinate falls just outside the local bounds.
A nearby exterior press still misses. The literal pinned scene,
however, synthesizes a down at (436.32,-198.68), outside the owning
view. Incular intentionally does not widen its owning view's hit-scene
boundary. The exact outside-view sequence is now a running test
of the intentional difference, rather than an ignored diagnostic.

## Custom anchors and data-free start

Pinned :3713 passes: a custom anchor is called at the first real drag
start even without a payload. The native callback receives the mounted
source context and both view and child-local press coordinates,
and genuinely places the feedback at the returned offset. It runs
before the payload-independent drag-start notification, and does not
rerun on moves or on release. A delayed control verifies the same
behavior beginning at precisely 500 ms with a nonzero anchor. The pinned
:4027 property checks passed on Flutter. Native delayed behavior is
verified, but the Rust descriptor uses composition rather than Dart
subclassing and implicit upcasting.

## Source and overlay lifetime

Pinned :2708 and :3840 pass in both runtimes. Real mounted fixtures
tear down a pending pointer recognizer before its up, or tear down the
whole overlay during an established drag before another move and up.
Neither path leaves a stale tap or visible feedback. The retained
tree is validated after every phase.

Pinned :2849 now matches in both runtimes. Removing just the source
keeps the overlay entry and winning pointer recognizer alive. The
remaining target receives payload 1 and detailed offset (358,43)
exactly once. Completion still fires, but the detached source's
mounted-only end callback does not.

Both pinned :3266 and :3331 now match actual logical ancestry, not
only paint order. Normal and long-press drags with the root flag own
an entry under the outer Overlay and not under the nested one; the
nearest-overlay control stays inside the nested Overlay. The managed
entry advances independently on a move, without rebuilding the
source subtree or inserting an extra clip/layout node. Controls
covered overlay clipping, entry ordering, pointer and accessibility
filters, concurrent contacts, and complete teardown.

## Owning view boundary and descriptor type

Both pinned originals :3807 and :4027 passed again unchanged. With the
exact 1-radian centered transform, the native source and overlay share
the projected top-left (436.32037, -198.67908). A synthesized down there
is outside the owning view and cannot begin a native drag. Its move and
release leave no feedback or partial drag, while the in-view rotation
control follows the pointer and removes feedback on release.

The native delayed descriptor's mounted callback still executes the
provided anchor exactly once after 500 ms and preserves the supplied
child and feedback. A compile-fail check confirms it is not implicitly
assignable to an ordinary Draggable, whereas Flutter's long-press
descriptor subclasses Draggable. The seven native runtime tests and
one type check passed. Both represent deliberate differences.

## Source callbacks after a rebuild during a drag

Four authored pinned probes rebuild the same source from payload 1 to
payload 2 while a pointer is held. The replacement child follows the
live configuration, but the active feedback and eventual drop retain
the initial avatar and payload 1. Further motion and a mounted drop
call the updated handlers, not the copies present when the drag
started. Removing the source after the rebuild suppresses its update
and end callbacks, while the updated completion or cancellation still
runs once. In the accepted case the target still receives payload 1.

Incular previously restored the ordinary source child and invoked
its old update, end, and cancellation closures. The active count and
callback set now belong to the mounted source; the pointer's avatar
still keeps its original payload and feedback. Both accepted and
canceled native controls check the callback sequence with and without
detaching the source. The four pinned probes and 28 focused native
checks passed. These are authored cases, not additional upstream
registrations.

## Rebuilding a target that already received a drag

Four authored pinned probes change a mounted target's acceptance
predicate and callbacks after a real pointer enters. The active drag
stays in the same candidate or rejected list, and the rebuilt child
still sees its payload. Continued motion, leaving and dropping use the
new handlers. The changed predicate applies only after leaving and
re-entering; it does not retroactively reject or approve an existing
entry.

Incular previously rebuilt those hover lists from empty state and
still called the old target's move or leave handler. Mounted targets
now own the hover lists and current callbacks independently of their
descriptors. Callback arguments are collected before invoking the app
builder. All four pinned cases and 23 focused native checks passed,
including overlap, routing, detached targets and the neighboring
draggable rebuild cases. There is no new original registration credit.
