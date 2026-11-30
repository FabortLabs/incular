# Scrollable deferred loading

The four selected `widgets/scrollable_test.dart` originals pass on the
pinned Flutter framework. The Incular test target is
`incular-widgets --test flutter350_scrollable_deferred_loading`.

| Original | Flutter expensive / cheap builds | Incular expensive / cheap builds |
| --- | --- | --- |
| :817, 5,000 px linear drive | (17, 0) → (17, 25) → (22, 95) | (18, 0) → (18, 23) → (23, 93) |
| :875, default ballistic | (17, 0) → (40, 21) | (18, 0) → (43, 21) |
| :915, velocity > 1 | (17, 0) → (17, 44) | (18, 0) → (18, 46) |
| :963, always defer | (0, 17) → (0, 61) | (0, 18) → (0, 64) |

Incular uses a real lazy viewport with 50 px natural-height items and
the same display size and DPR. The motion and loading decisions now
agree, but build counts differ; these are paired mismatches, not
matches. The custom low cutoff checks viewport metrics and runs once
per built item; Flutter calls it 61 times and Incular 64 times. Both
engines agree that row 52 uses expensive content by default and cheap
content with either custom policy.

An unrelated offset error surfaced during the driven test: refining
lazy item estimates could shift the 500 ms position from 1,250 px to
1,260 px. Refinements preserve the stationary visual anchor, but no
longer rebase authoritative scroll pixels on a frame where the
position moved. The test checks the exact intermediate and 5,000 px
terminal positions. Explicit sliver correction and viewport bounds
still apply.
