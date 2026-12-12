# Floating header gestures, snap mode, and timing

All three original `widgets/sliver_floating_header_test.dart`
registrations passed. The mounted native viewport receives real
500 ms touch sequences on both axes and in both directions. The
header leaves the paint list on a forward drag and returns to its
exact edge when the direction reverses. The linear one-second
reveal samples y = -175, -87.5, and 0. Scroll mode moves the row
exactly 200 px further than overlay mode during snapping, after
accounting for the same 25 px gesture.

An authored pinned probe also reveals over 1,000 ms with a linear
curve and then conceals over 200 ms with ease-in. The new
`animation_style` API independently selects each direction's
duration and curve. Existing common duration/curve setters remain
the defaults when no direction-specific override is supplied.
The four native gesture cases passed. The extra probe adds no
original-registration credit.
