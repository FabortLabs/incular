# Arbitrary sliver grid layout

All three pinned originals passed. The native
`incular-widgets --test flutter350_custom_sliver_grid` checks real retained
geometry, hit paths and element identity.

- :277: a narrower layout replaces the cache candidates on rebuild.
  The previously keyed item 2 moves from slot 2 to slot 1 without
  remounting; every other cached tile drops out. The keyed callback
  sees the previous item and the x coordinate moves from 360 to 340.
- :1034 and :1402: delegate-built and static children use their
  individual 100-by-100 tile rectangles at x=200 and y=300/400.
  Actual taps reach only the intended child; all four outside probes
  are ignored.
- Incular now resolves custom tile geometry from the live sliver
  constraints, caches only the delegate's candidate index window
  plus requested kept-alive children, and uses independent offsets
  for hit testing. The existing regular-grid row packing stays on
  its original path.
