# Overlay portals created during layout

Five selected originals in `widgets/overlay_portal_test.dart`
passed. The Incular runtime matches :958, :992, :1039 and :1391:
a portal can open in a LayoutBuilder, a nested portal can be
inserted into an already open one, positioned parents are safe
when both controllers open in the insertion frame, and changing
a layout constraint can mount and remove a portal in that frame.
The native probes check real popup sizes, attachment and cleanup
rather than just verifying that no exception was thrown.

The deep layout case (:1124) remains partial. Across 50 boundaries,
the native popup's layout callbacks all see their anchor already
laid out, including when both branches change. The Rust anchored
popup performs extra measurements to place and constrain itself;
the pinned plain Overlay calls its callback only once per pump.
The fixture preserves that observed distinction instead of
counting callback frequency as a match. Twenty-six focused native
portal tests passed.
