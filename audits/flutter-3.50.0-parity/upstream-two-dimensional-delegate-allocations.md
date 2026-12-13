# Two-dimensional child-source debug lifetimes

Both unchanged registrations in Flutter 3.50.0
`widgets/scroll_delegate_test.dart:10, :20` passed at
`ab2912035e160d9cad6306df307576da6128ebdb`.

The native builder and eager-list constructors now each report one
creation and one disposal with the same debug object ID. Neither
reports an event for the other source type. Before the change, neither
constructor reported anything.

Flutter explicitly disposes the delegate. Incular retires a shared
source when its last descriptor is dropped. A native control verifies
that cloning causes no second creation or early disposal and that the
retained clone can still build its cell after the first handle is
dropped. The debug identity lives on the existing source allocation;
release builds do not add a wrapper or event work.

Nine focused native checks passed across the new allocation probes,
delegate bounds and retained cell replacement.
