# Retained grid child geometry and vicinity lookup

All 12 unchanged Flutter test expansions passed for
`widgets/two_dimensional_viewport_test.dart:1827,2226`.

- The live layout's logical offset does not change when a physical
  axis reverses. The visible cell (0,0) lands at (0,0), (0,400),
  (600,0), or (600,400). The cached cell (5,5) remains at logical
  (1000,1000), maps to the expected physical offset in all four
  directions, and is not marked visible. These are the real retained
  bounds, not a detached calculation. Scrolling both axes 50 then
  puts the first cell's two offsets at (−50,−50).
- A lookup of (0,0) returns the actual first child after layout, and
  an absent vicinity returns nothing. No lookup calls the builder.

The native query exposes the retained layout and mounted child ID without
allocating, building, scrolling, or changing geometry. Both focused cases
passed with one offline Cargo build job and serial test execution.
