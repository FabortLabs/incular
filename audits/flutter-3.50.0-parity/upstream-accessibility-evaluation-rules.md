# Accessibility evaluations: tap targets and semantic leaves

Seventeen pinned registrations passed in the MinimumTapTargetEvaluation,
LabeledTapTargetEvaluation and UnlabeledLeafNodeEvaluation groups of
`widgets/accessibility_evaluations_test.dart`. Incular compares them
against the published graph of mounted widgets, not declaration names.

- A centered 48 × 48 target passes; a 40 × 40 target is reported with
  its exact retained ID and bounds. Hidden targets are skipped. Device
  pixel ratio is used for Flutter's 0.001 physical-pixel edge tolerance,
  not applied twice to already logical native bounds.
- Tap and long press can use a label or tooltip. Hidden, invisible and
  text-field nodes are skipped. A missing label is reported by node.
- A leaf may be described by label, tooltip, value or hint. Buttons,
  focusable leaves and actionable leaves need a description, while
  hidden leaves, passive containers and non-leaves are skipped.
  The native cases cover both labeled and unlabeled merged boundaries.

The pinned authored edge probe additionally verifies that a raw nonempty
whitespace label satisfies the tap-label rule but fails the leaf rule
after trimming. The supplemental scroll fixture exposes a difference:
Flutter reports no violation when the target is partly clipped or when
the entire 40 × 40 target is visible, even with the viewport at the
origin. Incular skips the clipped target but reports it when fully
visible. It compares logical world-space target and viewport rectangles
rather than applying ancestry transforms to a local rectangle. This
supplemental difference adds no upstream registration credit.

Twenty-three focused native checks passed across accessibility evaluation,
role checks and retained semantics tree geometry. Contrast, page title
and tools integration are separate audit slices.
