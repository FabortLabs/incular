# Reorderable constructor validation and builder choices

The seven selected originals in pinned `widgets/reorderable_list_test.dart`
passed. The native tests exercise built widgets with real layout and pointer
input rather than checking builder fields.

- **:266, negative item count:** Flutter rejects a signed negative value in
  a debug assertion. Incular's public count is `usize`, so the same invalid
  input cannot reach a widget at runtime. This is a typed difference and
  not counted as a paired runtime match.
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
