# Querying a two-dimensional reveal offset

The unchanged original
`widgets/two_dimensional_viewport_test.dart:2458` passed against the pin.
With a 200 × 200 target at (1000,1000) in an 800 × 600 viewport, alignment
1 produces horizontal offset 400 and projected origin (600,1000), or
vertical offset 600 and projected origin (1000,400). An omitted axis
defaults to the viewport's current main axis. Querying does not move the
view. The native mounted test checks both explicit and both default cases.

The native test initially returned no reveal result because the ancestor
walk skipped the 2D viewport. The query now selects the appropriate
retained position. One-dimensional viewports still ignore a cross-axis
request and wheels still use their row-centering calculation.

The dedicated native query test, four Runtime wheel-reveal checks and ten
Runtime viewport-reveal geometry checks passed. Actual movement and focus
requests are separate from this query case.
