# Selection handle timing and overlay order

* `widgets/selectable_region_test.dart:2909`: iOS shows two fully
  opaque handles while holding and dragging the long press; Android
  waits until release. Both select `0..3`, then `0..11`, and both
  open the toolbar only after release.
* `widgets/selectable_region_test.dart:6768`: releasing on Android
  builds the two handle widgets and then the context menu, exactly
  once each. Retaining the logical builders across portal placement
  removes the extra callbacks seen in the first Incular run.

The region only renders caller-supplied handle artwork. It uses the
existing retained wgpu-path overlays and shaped endpoint geometry,
with no design-system defaults. All three pinned variants and 59
focused native selection and context-menu tests passed.
