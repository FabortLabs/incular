# Reorderable constructor validation and builder choices

The seven selected originals in pinned `widgets/reorderable_list_test.dart`
passed. The native tests exercise built widgets with real layout and pointer
input rather than checking builder fields.

- **:266, negative item count:** Flutter rejects a signed negative value in
  a debug assertion. Incular's public count is `usize`, so the same invalid
  input cannot reach a widget at runtime. This is a typed difference and
  not counted as a matching runtime assertion. The compiler-checked
  follow-up below records this as a paired validation difference.
- **:1153 and :1293, no callbacks:** Flutter requires one public reorder
  callback; Incular supports the retained controller without a callback.
  The same 50-pixel drag mounts and moves the first item to slot 1 in
  both native widget types without notifying an application callback.
- **:1162 and :1302, conflicting callbacks:** Flutter asserts when both
  callbacks are passed. Incular makes each builder setter replace the
  other. A drop reports (0, 2) when the legacy setter is last, or
  (0, 1) when the adjusted setter is last. No duplicate callback is emitted.
- **:1316 and :1377, conflicting extents:** Flutter rejects a fixed
  extent and prototype in the same constructor. Incular makes those
  builder modes mutually exclusive by replacement. Three native rows
  with different intrinsic heights all have the last selected extent
  (30 fixed or 42 measured from the prototype), at the corresponding
  exact layout origins.

Builder replacement and controller-only use remain explicit API differences;
they are not recorded as matching Flutter's assertions.

## Negative and zero counts

The unchanged :266 negative-count assertion and adjacent :294
zero-count case passed on pinned Flutter. Both Rust constructors
reject the literal `-1` at the actual call site: the compiler reports
E0600 for each unsigned count. The two public compile-fail examples
keep that behavior checked. The positive controls mount the same
constructors at zero: the ordinary list builds no row and has no
scroll range, and the sliver calls no item factory while its neighbors
remain at y=0 and y=50. Runtime rejection versus compile-time
rejection is a paired interface difference for :266, not a matching
Dart assertion.
