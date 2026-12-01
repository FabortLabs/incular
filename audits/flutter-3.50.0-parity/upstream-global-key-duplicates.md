# Duplicate GlobalKeys while splitting an existing child

Five pinned cases in `widgets/framework_test.dart:405,454,488,522,547`
passed. The native test starts from one mounted global owner, proposes
the same key at two positions, and checks the exact typed failure. Two
separate parents report a global conflict; two siblings report a
sibling-key conflict whether neither, one, or both widget kinds change.

Every rejected native update is followed by a real layout of the old
tree. The old children, global element ID, and mounted element count
remain intact. Sixteen focused native duplicate, object-key and
reconciliation checks passed.

The distinct-parent split (:405) now matches Flutter's full diagnostic
apart from the process-local identity hash: both Container parents
and their keys are shown in declaration order, and the offending
GlobalKey has its label. The previous element and render object still
own the key when the update is rejected. The initial-mount version
(:374) checks the same diagnostic and a reusable tree with no leaked
claim.

The same-parent sibling reports (:454 and :488) now also match
the complete Flutter diagnostic. The incoming Stack prints default
directional alignment, explicit text direction, and fit. The native
test verifies changed alignment, direction, fit, and clip values as
well, so the message does not use the old descriptor or fixed text.
Both rejected updates retain the original element and render object.
The four pinned diagnostics and 29 focused native reconciliation,
validation, and error-policy checks passed.

Cross-branch claims from separately generated builder outputs can
still fall back to a diagnostic without both parent descriptions.
