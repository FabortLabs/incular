# Custom page transition builder

The unchanged `widgets/page_transitions_builder_test.dart:85` passed.
The native fixture sends a real pointer down and up to the mounted
home button. Its custom PageRouteBuilder wraps the new page in a live
primary fade and a center-pivot scale from 0.5 to 1 with easeInOut.
Both route animations are supplied at the initial sample. The home
still paints on the first incoming frame, both colors paint at 50 ms,
and only the new page paints after the 300 ms transition. Native
checks also read the actual opacity layer and transformed coordinates:
one-sixth progress at 50 ms, rounded 8-bit alpha, and scale about the
unchanged screen center. The new page retains its mounted identity.
All 21 selected native route checks passed.

This compares the neutral Navigator/custom-route case. The Rust
callback receives animations and child; it does not implement the
Material PageTransitionsTheme routing or its PageRoute/BuildContext
callback signature. The six other registrations exercise Material
theme wiring or concrete Material FadeUpwards/OpenUpwards transitions.
Those design-system contracts are excluded even in tests that mount
the concrete transitions in an otherwise neutral Navigator.
