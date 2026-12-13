# Expandable semantics checks

All six pinned `widgets/semantics_checks_test.dart` originals passed.
The mounted native comparisons publish the real expanded or collapsed
state, including a collapsed node with no actions. A collapsed node may
offer Expand, and an expanded node may offer Collapse. The two valid
actions are present on the published nodes and reach their bound callbacks.

Before the fix, all three invalid combinations in the pinned originals
published successfully. The debug semantics pass now checks the assembled
node, after action collection. Opposing actions take precedence over
state-specific errors. The three exact messages match Flutter, which also
checks this at debug publication time. An invalid native update leaves the
last valid publication in place, continues to report the error on retry,
and recovers without allocating a new semantic node when corrected.

All six focused cases and 25 adjacent role, merge and delegate tests
passed. The check imposes no release-mode graph scan.
