# Design-neutral widget state properties

All eight unchanged `widgets/widget_state_property_test.dart`
registrations passed. Incular now exposes the neutral state,
constraint and resolver types through `incular_widgets`; its Material
state types and policy are unchanged.

The standalone native tests cover singleton and insertion
order resolution, boolean constraints, first matching map entry,
nullable fallback, constant values, diagnostics, and deferred
interpolation of state-resolved text styles and border sides.
Structural map equality ignores entry order, as Flutter's map
equality does, while resolving still follows order.

The authored Flutter probe adds exact color precision to the
original tolerant BorderSide matcher. The midpoint is width 8,
with red and blue both 0.5. Its packed ARGB is `0xff800080`, not
the original check's tolerated `0xff7f007f`. An absent endpoint
produces a zero-width fully transparent stroke of the other
endpoint's hue, not an opaque hairline or a black no-style side.
Both resolved sides absent returns null. The native packed-byte,
style and width checks match these observations without changing
the renderer.

For :135 the native structural comparisons use the same cursor
values as Flutter, including the neutral Uncontrolled value.
A separate pinned Flutter probe places an uncontrolled,
non-opaque region over a click cursor. The mouse-cursor channel
gets a text cursor before entering, no activation while inside,
and a new text activation when leaving. The native retained hit
path selects Uncontrolled rather than the annotation behind it.
The desktop cursor coordinator sends no cursor change inside it
and resumes management when leaving, even if the requested
icon equals the last managed icon.
All eight original registrations pair. The focused native runs passed
12 runtime cursor cases, four desktop pointer cases and eight widget
state-property cases. The desktop check tests the adapter request,
not a separate OS-native cursor readback.
