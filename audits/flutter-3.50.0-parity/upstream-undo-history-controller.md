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

The first five originals remain partial. Flutter mounts an
`UndoHistory<int>` and exposes a global client reference, while
the Incular host chooses the current editor per window. The
typed command outcomes and lifetime checks match for editors.
The value-backed history's programmatic path is paired below;
its global client and transport paths are separate comparisons.
The shipping UIKit shell is not tested.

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
façade check passed. Keyboard and iOS client routing for ordinary
values are not claimed in this batch.
