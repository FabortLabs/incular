# Global-key handoff through a LayoutBuilder

Both unchanged `widgets/reparent_state_with_layout_builder_test.dart`
originals passed on the pinned SDK.

At :68, adding a box wrapper around the LayoutBuilder does not remount
the globally keyed child. The native counterpart verifies a single
mount-local initializer call and the same element and render IDs while
adding and removing that wrapper.

At :78, the same child is dirtied before a deep ordinary branch claims
it, while the old LayoutBuilder receives a replacement to materialize
during layout. The native test repeats that ordering with a real inherited
MediaQuery dependency. It verifies a changed parent, unchanged element
and render IDs, a still-live old state setter, valid media reads, and
exactly two LayoutBuilder callbacks across the two frames. The tree's
invariants hold after the move.

All four `flutter350_layout_builder_retained_edges` native tests passed.
No production code changed.
