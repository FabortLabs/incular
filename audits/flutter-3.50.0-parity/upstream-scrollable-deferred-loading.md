# Scrollable deferred loading

The four selected `widgets/scrollable_test.dart` originals pass on the
pinned Flutter framework. The Incular test target is
`incular-widgets --test flutter350_scrollable_deferred_loading`.

Both sides use an **uncounted** list with a builder that always returns
a 50-pixel item, the same viewport and device scale, and no force-built
prefix. The earlier Incular fixture supplied a count of 300, introducing
a different cold-cache estimation path and an extra initial build. Using
the equivalent uncounted delegate needs no production code change.

| Original | Flutter expensive / cheap builds | Incular expensive / cheap builds | Result |
| --- | --- | --- | --- |
| :817, 5,000 px linear drive | (17, 0) → (17, 25) → (22, 95) | (17, 0) → (17, 23) → (22, 93) | Compared mismatch |
| :875, default ballistic | (17, 0) → (40, 21) | (17, 0) → (40, 21) | Match |
| :915, velocity > 1 | (17, 0) → (17, 44) | (17, 0) → (17, 44) | Match |
| :963, always defer | (0, 17) → (0, 61) | (0, 17) → (0, 61) | Match |

Both engines agree that row 52 uses expensive content by default and
cheap content with either custom policy. The low-cutoff callback runs
61 times on each side. The native callback also verifies the device
scale and the longest physical dimension.

The authored pinned Flutter probe records a complete index/decision trace.
At the exact 1,250-pixel sample its cache begins at 1,000 pixels. Flutter
walks forward from its previous layout and builds rows 17 and 18, which
end before the cache starts. The native extent index seeks directly to
row 19, whose end touches the cache boundary, and skips those two
intervening builds. All subsequent builds and all loading decisions for
rows built by both sides agree, as do offsets at 500 ms and at rest.
The original still differs in observable builder calls, so it remains
a mismatch.

An earlier fix kept extent refinements from shifting the author's 500 ms
position from 1,250 to 1,260 pixels. Refinements preserve the stationary
visual anchor without rebasing authoritative pixels during a driven
shift. Explicit sliver corrections and viewport bounds still apply.
