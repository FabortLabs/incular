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

## Actual border pixels through the state transition

The authored Flutter probe and Linux wgpu software-Vulkan readback
compare an absent border, both transparent transition endpoints,
a visible hovered border, hover removal, and hover re-entry at DPR
1 and 2. Both engines reproduce the full baseline RGBA buffer
whenever the border should be absent. The midpoint only colors a
two-logical-pixel band. The final opaque border colors exactly four,
leaving the exterior black and the interior white. The native root
stays mounted across all updates; no default or residual hairline
appears.

There is one measured paint difference, not an antialias tolerance:
Flutter's interpolated exact 0.5 alpha gives [128, 128, 255, 255]
against white, whereas Incular gives [127, 127, 255, 255].
Both give [127, 127, 255, 255] for an explicitly packed 0x800000ff
input. The identical packing of the Flutter midpoint and the explicit
byte color therefore does not imply identical blending. The geometry
test passes, and the separate opt-in exact midpoint test reproduces
the failure. These authored readbacks add no original registration.

The focused `flutter350_half_alpha_blending` test isolates a second
cause below any widget or paint geometry. On Mesa 25.0.7 software
Vulkan, a straight 0.5 alpha submitted directly from the shader,
an explicit packed 128/255 alpha, and premultiplied exact 0.5 all
give [127, 127, 255, 255] when fixed-function blending targets
RGBA8. A shader composing first and writing the result once gives
[128, 128, 255, 255]. In RGBA16Float both exact-alpha blend modes
retain exactly 0.5 in the red and green output channels; the
packed control stays below 0.5. Keeping unrounded source color is
necessary but does not by itself fix the application pixels. The
production framebuffer and renderer are unchanged.

## WidgetStatesController

All four pinned `widgets/widget_states_controller_test.dart`
registrations passed (:10, :18, :25, :83). The Widgets crate now
exports a controller independent of Material. It owns a copy of the
initial state, preserves insertion order through removal, calls
listeners synchronously only when membership changes, and shares
one typed creation/disposal lifetime across Rust handles. Subscription
drop removes only its registration. A mounted Reader control verifies
that a same-state update does not rebuild, while an actual state change
and an ordered replacement do. The additive Widgets API does not
modify the compatibility controller in the Material crate.

Five controller tests and eight neighboring state-property tests passed.
The controller's Rust whole-value setter compares ordered contents;
this audit does not equate Dart Set object identity with Rust copies.

## Concrete WidgetStateMapper

A public neutral `WidgetStateMapper` shares internals with
`WidgetStateProperty::from_map`. Two authored pinned Flutter probes and
their native implementations verify first-match precedence, overwriting
a duplicate key without moving it, order-independent equality and
hashing, nullable fallback, and a non-nullable miss. Rust exposes
`maybe_resolve` for a typed non-panicking lookup; the strict `resolve`
panics when no rule matches, where Dart throws ArgumentError. Both
probe comparisons and all fifteen neighboring native tests passed.
These are supplemental and add no original-registration credit.
