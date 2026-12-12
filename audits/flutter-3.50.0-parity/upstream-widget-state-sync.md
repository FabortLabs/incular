# Synchronizing a widget descriptor without swapping mounted state

All three original registrations in Flutter 3.50.0
(`ab2912035e160d9cad6306df307576da6128ebdb`)
`widgets/syncing_test.dart` passed. The mounted Incular fixtures
check real state initializer/update counts and text from the
published semantics tree.

- **:50:** replacing the descriptor in the same slot keeps
  the original persistent value 1 even when the new initializer
  would supply 2. The replacement updates once; a later idle frame
  does not build it a second time. Removing it drops state once.
- **:82:** removing an intermediate proxy remounts the unkeyed
  child with persistent value 11 from the new descriptor and zero
  previous updates. Persistent value 10 retires exactly once.
- **:113:** swapping immutable descriptors between keyed parents
  changes the displayed label and synchronized byte, but keeps
  persistent bytes 0x61 and 0x62 in the original slots. Identical
  descriptors did not rebuild on a prior unchanged update. Neither
  state retires on the swap.

The source uses Dart `didUpdateWidget`; the native fixture captures
descriptor changes in a mount-scoped builder, observing actual
updates and retirement rather than matching API names. Eight
focused native state and inherited-dependency tests passed.

## A failure while disposing widget state

Pinned `widgets/framework_test.dart:2153` passed. Flutter installs an
error handler and verifies that a child is defunct when its parent
throws in `dispose`. The native mounted-value fixture panics in the
framework-owned state's destructor. Before the fix, that panic unwound
the frame rather than allowing the teardown to finish.

The retained slot now reports the original error through the framework
handler before teardown continues. The old global key and its render
object are gone, the neighboring cleanup runs once, and the replacement
appears in published semantics. The next frame still runs without
repeating either disposal. This compares the unmount behavior, not
Dart's virtual dispose API or dropping a separate application-owned
state handle.

Nine focused native checks passed across disposal, inherited removal,
mounted state and state synchronization.

## Reparenting and removal from an inherited provider

Pinned `widgets/framework_test.dart:1816, :1863` passed. The native
fixtures exercise the same state transitions on mounted trees:

- **:1816:** Wrapping an unkeyed child disposes the original state,
  creates fresh state and builds it. A globally keyed child instead
  retains the same element/render and existing state with native
  Deactivated/Adopted tracing. Subsequent removal traces
  Deactivated/Discarded and disposes exactly once. Timing differs:
  Incular releases the unkeyed state before building its replacement,
  whereas Flutter reports deactivation first and disposes after the
  replacement builds. Native tracing is not Dart's virtual activation
  or widget-update callback.
- **:1863:** Removing a keyed inherited reader without altering provider
  data leaves no build of the removed child. On the next change the
  provider consults only the remaining aspect, which rebuilds exactly
  once. This verifies detachment through real notifications, not
  Flutter's subclass override of `InheritedElement.removeDependent`;
  it remains a paired API difference.

Five focused native reparenting, inherited removal and cleanup cases
passed. No production change in this slice.
