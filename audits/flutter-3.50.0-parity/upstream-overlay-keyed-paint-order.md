# Inverting nested keyed portals preserves a shared overlay's paint order

The unchanged `widgets/overlay_portal_test.dart:2345` passed.
An authored pinned comparison uses four distinct render markers
so their order is observable, both keyed elements can be checked
for identity, and the two overlapping interactive markers have
separate hit logs. Before inversion paint order is 1, 2, 3, 4
and marker 3 gets the click. Afterwards it is 1, 3, 2, 4 and
marker 2 gets the click. The original element identities survive.

Incular initially kept 1, 2, 3, 4 after the swap. Explicit
in-view controller popups now share chronological paint order
when they target the same overlay scope. They preserve their
positioning transforms, without inheriting the old parent's
clip. Pointer routing follows the same policy: an independently
lifted child is considered in z-order, not visited again inside
what used to be its visual parent.

Two separate controls keep the former nested paint and hit order
for Auto/native-surface presentation and for a separate OverlayHost.
The logical parent remains available for native hosting and
dismissal paths; this is an in-view stacking change.

The two display-list checks, 36 mounted portal cases, and a
production WGPU wasm32 library build passed. The software Vulkan
readback compares the full before and after 32 × 32 scene at
DPR 1 and 2. Only pixels where the red and blue rectangles
overlap change color when their order swaps. This is not a
physical GPU performance measurement.
