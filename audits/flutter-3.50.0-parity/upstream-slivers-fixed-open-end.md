# Lazy fixed slivers with an initially unknown end

Both pinned auto-correction tests passed. Native evidence is in
`incular-widgets --test flutter350_fixed_sliver_open_end`, with
real pointer dispatch and layout.

- :645: with a 600 px initial offset and no cache extension, the
  1,000 px drag momentarily gives the controller 1,600 px before
  layout. The next rendered frame is already at the discovered
  800 px limit with the last row visible; no further animation
  is required.
- :695: a 210 px drag reaches 810 before layout and settles at the
  same discovered 800 px limit.
- A separate native check jumps directly to 100,000,000 px before
  discovering the bound. The builder uses at most 36 probes, never
  enumerates the skipped leading slots, and still lands exactly at
  800 px.

An unknown length uses a finite representable slot bound in the
native scroll controller rather than Flutter's initial infinity.
Once a missing child is observed, the highest previously successful
sample bounds a binary search for the exact end. The first provisional
native layout may call the leading three builders before publishing
the initial 600 px offset, but only the requested window is mounted.
