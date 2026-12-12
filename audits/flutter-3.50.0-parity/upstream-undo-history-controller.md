# Undo controller notifications and host focus ownership

Eight unchanged `widgets/undo_history_test.dart` originals passed:
the three controller cases, three focus-client lifecycle cases,
and the two iOS transport cases.

The widget-level `UndoHistoryController` pairs :623, :643, and
:663. Its undo and redo listeners are separate and only run when
their current availability flag permits the request. Equal flags
do not notify value listeners, and a value listener sees the new
flags during its callback. The controller requests an operation;
it does not itself own the editor's stack. The preexisting
`incular_runtime::UndoHistoryController` still owns that stack.

The mounted iOS-policy native fixture registers only an active
editor for native undo. It seeds a valid initial caret, checks
the first edit at 499 ms and 500 ms, compares the two undo and one
redo status pairs, and sends real platform undo to the retained
editor. Blur and disposal both make an incoming request a no-op;
the stale held focus handle cannot restore the disposed client.

The first transport checks used an editable text control.
The integer state, mounted client identity and native command
outputs are now compared separately below. Incular deliberately
keeps the active client window-local; this does not claim a
process-global API or proof of the shipping UIKit shell.

## Attaching the widget controller to an editor

`EditableText::undo_controller` now binds this controller to the
editor's actual retained history. An unfocused editor can be driven
by its controller, while native undo still requires the active
client. The mounted regression checks the 500 ms group boundary,
two edits with synchronous undo/redo responses, a new edit clearing
redo, swapping controllers without discarding the stack, and
unmounting without leaving old listeners attached.

The original :140 passed in all six Flutter platform variants.
The native comparison uses editable text values `0` through `3`
and compares the same sequence and availability flags. The generic
counterpart is tested separately below.

## Value-backed undo history

The exact :140 integer sequence now pairs on all six pinned platform
variants. The native mounted history tracks a `ValueNotifier<i32>`;
an unfocused, unchanged value cannot undo, and focus alone does not
create another state. After 500 ms the controller restores the exact
prior value synchronously and reports the expected canUndo/canRedo
pairs through two committed steps and both directions. Recording a
new value after undo discards the redo branch.

The authored pinned policy probe and native counterpart verify
that the first change starts a 500 ms window, subsequent changes
replace its pending value instead of extending the deadline, the
predicate can reject values, the modifier determines the value
restored, and undo during a pending window restores the current
committed value first. The `onTriggered` write does not record
another change. Removing the mounted history cancels the timer
and detaches the notifier and controller listeners.

The original text-only `UndoHistory::new` capacity wrapper still
works. Its stale native fixture failed unchanged on the published
baseline as it had not allowed the two groups to commit. The updated
fixture pumps each 500 ms boundary and explicitly verifies that the
one-entry limit prevents a second undo. Three typed checks, the
editor controller and capacity checks, and the no-default-feature
façade check passed. The focused keyboard and iOS boundary are
verified separately below.


## Keyboard and focused platform undo

The unchanged :236, :333 and :386 originals each passed all six
platform variants. The retained native fixture drives the same
integers using the actual Control/Command-Z and Shift redo chords.
Duplicate values do not add a step or arm a new timer. The
onTriggered write does not record; an incorrect restored value
is rejected by the debug assertion, including the nontext host
path. An application action at the focused context still overrides
the default using the typed undo intent with Keyboard cause.

The unchanged :31, :66, :103, :437 and :531 originals passed.
The native host selects the exact keyed mounted history when its
node takes focus and loses the client on blur or disposal.
iOS reports both availability flags, including immediately after a
synchronous controller operation, and typed inbound undo/redo goes
to the active history. Other target policies do not emit iOS
commands. See the publication transcript below for equal flags.

The authored pinned/natively mounted two-history probe follows the
client from one keyed history to the other and verifies every
integer after native undo. Removing the second history revokes its
client. Refocusing the first resumes its own redo without affecting
the removed history. Incular uses the owning window's focus and
retained identity rather than an application-wide global object.

Ten focused native typed cases, the existing editable controller and
five native editor platform checks passed, as did the no-default
façade check. The iOS tests compare the framework's typed transport
boundary, not a physical UIKit device. The authored transfer fixture
adds no original count.


### iOS state publication and clearing the client

The authored pinned channel transcript reports (true, false)
when either of two equally enabled histories acquires focus. A
new committed value in the same focused history refreshes those
same flags at 500 ms, not at 499. Blur to a non-history control and
disposal without a next client send no synthetic (false, false).
Refocusing the surviving history publishes its live flags.

Incular already selected the new owner on equal-flags handoff,
but it missed the same-owner refresh after a committed value. The
mounted value history now records a publication revision, separate
from the equality-filtered controller notification. The iOS host
uses owner, flags and revision to distinguish a new publication
from polling the same state. Repeated polling sends nothing.
The common editor path is unchanged. This compares the typed
host drain for each observed transition, not batches of unobserved
synchronous commands or physical UIKit behavior.

The pinned transcript, all 11 focused native typed cases, the
editable-controller case and five native editor undo cases passed.
No original registration was added by this authored probe.
