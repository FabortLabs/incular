# Image frame, source handoff, and loading while scrolling

The unchanged reference tests at `widgets/image_test.dart:1394,1447,
1497,1668,1840,2270,2296,2322` passed. Each source swap family ran
both of Flutter's TickerMode and MediaQuery variants.

- **1394, 1447:** Cold and already-resolved streams build exactly
  the expected callback sequence. A cold image starts at no frame,
  then rebuilds once for frame zero; a warm mount paints frame zero
  synchronously. Idle frames add no builder calls in either case.
- **1497, 1668:** Native exercises both scopes, two real frame
  publishers, active and fully muted source swaps, and subsequent
  resumption. Tests inspect every rendered pixel and frame index
  as well as the original step-by-step build counts. A stale source
  does not rebuild its replacement; disabled animations hold the
  displayed frame; the first frame of a replacement uses index zero.
- **1840:** Active/muted replacements and final tree removal drop
  their observers and all actual native decoded resources once the
  last external sources are released. Dart's per-clone stack trace
  and exact private diagnostic handle counts have no Incular
  counterpart, so this is a compared mismatch for that diagnostic.
- **2270, 2296:** Replacing a provider unregisters the old widget's
  frame/error interest. Publishing to it does not wake the tree or
  invoke either error builder, while the new source's data/error is
  delivered. Incular does not expose Flutter's separate internal
  cache listener in that same count; these two inspections are
  recorded as compared mismatches for the diagnostic topology.
- **2322:** A mounted three-column, 1,000-cell grid at 800 × 600
  creates and resolves its initial 12 providers. During a 30,000 px
  two-second linear drive, 309 more providers are built and only the
  15 destination cells (333 through 347) resolve their pixels. None
  resolve during the fast portion, and the final view paints the
  newly decoded data.
