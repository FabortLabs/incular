# Rendering transform diagnostics

Both selected original Flutter 3.50.0 registrations in
`rendering/debug_test.dart` passed: the identity description (:15) and
the named nullable transform property (:26).

Native tests verify the exact row strings for the identity, both text styles
for a non-unit scale, the original property name and numerical matrix, and
the behavior of a null value with and without a matching default. The compact
format is also checked via the production single-line diagnostics tree, not
just via a formatter in isolation. A separate control uses asymmetric
translation and perspective terms to detect row/column transposition and
checks rounding with the existing diagnostics precision code.

Three focused rendering checks and 34 adjacent core diagnostic checks passed.
The matrix is used for diagnostics only; this does not change the wgpu
transform pipeline.

## Unbounded viewport axis diagnostics

The pinned `debug_test.dart:248` checks that both vertical and horizontal
axis preflights reject unconstrained viewports. The exact registration passed.
The stand-alone native debug guard rejects the same combinations and
identifies the scrolling dimension first when both dimensions are unbounded.
Separate controls distinguish an unbounded cross axis, a fully bounded
viewport, and the shrink-wrapping exception (only the cross axis is
required).

Retained sliver layout now uses the same validator before attaching a
controller. All five native diagnostic and mounted-viewport tests passed.
