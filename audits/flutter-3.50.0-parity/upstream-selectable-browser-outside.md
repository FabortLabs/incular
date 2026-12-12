# A resumed browser clears selection on outside contact

The pinned Chrome run of `widgets/selectable_region_test.dart:407`
selects “Hello world” by mouse, then sends a touch outside the
region. Flutter clears the rendered range. The first mounted Incular
WASM probe preserved it; the corrected runtime clears the range and
reported content on an outside press while resumed. The probe also
checks that the same contact during inactivation preserves selection.

Both use Chrome, not a mocked browser flag. Reproduce the original with
`run-reference-linux.sh web-selectable widgets/selectable_region_test.dart
'SelectableRegion tapping outside the selectable region dismisses selection'`
and the native comparison with
`native-probes/browser-selectable-region/run.sh PATH_TO_CHROME --no-sandbox`.
