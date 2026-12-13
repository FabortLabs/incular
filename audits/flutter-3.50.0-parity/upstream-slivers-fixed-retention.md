# Fixed-extent sliver retention

Three pinned `widgets/slivers_test.dart` registrations match the
mounted tests in `incular-widgets --test flutter350_fixed_sliver_retention`.

- :333: three real drags leave the scroll offset at 3,200 px. Rows
  4 and 5 are the published visible rows; earlier requested rows are
  kept alive but not exposed. Inserting a leading row keeps 3 and 4
  visible at the same pixels without a gap. A parked element retains
  its identity and the keyed delegate lookup is called.
- :374: a 5,400 px initial request clamps to 4,800. Only row 6 is
  initialized. Jumping to zero and moving row 6 to index zero in
  one frame reuses it without another builder invocation.
- :580: after rearranging, the five 10 px rows occupy the exact
  expected order, and the moved item retains its element identity.

The static child delegate builds its key index only on demand. The
fixed sliver accepts a child delegate, including its semantic index
offset, instead of requiring application-built wrapper widgets.
