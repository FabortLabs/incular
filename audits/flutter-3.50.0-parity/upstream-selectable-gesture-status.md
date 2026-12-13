# Selection region status during pointer gestures

* `widgets/selectable_region_test.dart:1888`: a physical mouse drag
  publishes `Changing` from the nearest inherited region while held,
  then `Finalized` on release and leaves exactly one paragraph range.
  The native test verifies this across Android, Fuchsia, iOS, Linux,
  macOS and Windows, including repeated updates during the same drag.
* `widgets/selectable_region_test.dart:1930`: on Android, Fuchsia and
  iOS, a finger drag before a long press is accepted leaves the text
  unselected and emits no selection-status notification.

`flutter350_inline_selection_copy.rs` drives real runtime pointer events
against shaped text. The two pinned registrations passed in all nine
variants; all 20 focused Incular tests passed. The inherited status here
describes gesture lifetime, not whether the geometry is collapsed.

The inherited notifier is hosted by the retained region itself, not by an
extra layout wrapper. A nested-region test verifies the nearest notifier;
the focused runtime and two widget lifetime/pointer targets passed 44 tests.
