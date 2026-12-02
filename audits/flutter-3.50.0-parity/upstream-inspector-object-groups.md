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

## Inspector project roots and URI paths

All seven unchanged registrations in the pinned
`widgets/widget_inspector_test.dart` project-root add/remove group passed
(:1623–:1683). The native API adds batches, retains earlier members, ignores
an empty later batch, deduplicates plain paths against file URIs, and
removes only requested roots. An unrelated removal is harmless.

Independent controls compare the actual URI paths produced by pinned
Dart with native results, including percent escape canonicalization,
Unicode, dot segments, relative paths, UNC and drive spellings, and
empty authorities. An explicitly empty list and an unconfigured
inspector have different classification defaults. Adding or removing a
root invalidates earlier decisions for both local and nonlocal sources.
Classification follows Flutter's literal path-prefix policy and is not
a permission or filesystem inspection check.

Twenty-four focused native tests passed across inspector roots, inspector
objects, URI serialization and platform route history. This slice
does not claim Dart creation metadata or selected-widget VM extensions.
