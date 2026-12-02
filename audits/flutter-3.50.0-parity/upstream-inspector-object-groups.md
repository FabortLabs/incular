# Widget inspector object references and groups

The five unchanged pinned Flutter 3.50.0 registrations
`widgets/widget_inspector_test.dart:382, :1694, :1700, :1716, :1747`
passed on Linux. The native registry pairs the underlying object
protocol, not a Dart VM service channel.

- A null ID resolves to no object and creates no reference.
- Adding the same actual object to multiple groups gives the same ID.
  Repeated registration in one group is idempotent. Distinct widget
  allocations, even with equal labels, have distinct IDs.
- Releasing an ID or a group keeps the remaining groups live. Wrong
  group and expired ID errors differ, and an unknown group is a no-op.
- Tracking does not own the app object. Dropping its last external
  owner runs its destructor immediately; an issued token then
  resolves to no live object until its final group is removed, at
  which point lookup reports an invalid ID.
- The Rust registry deliberately never recycles a token even after
  clearing all groups. Flutter's test-only reset restarts numbering.
  Native object lookup is typed and weak; Flutter's special treatment
  of primitive Dart scalars is not claimed.

Six focused native tests passed, including the extra stale-token
and registry-isolation control.
