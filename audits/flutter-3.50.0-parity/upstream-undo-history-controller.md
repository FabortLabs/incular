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
typed command outcomes and lifetime checks match; arbitrary
value-backed widget undo and the original client API are not
verified replacements. The shipping UIKit shell is not tested.
