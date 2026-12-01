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

Same-parent sibling diagnostics (:454 and :488) are still partial:
they preserve the offending key and typed conflict, but do not yet
show Flutter's full Stack description. Claims across separately
generated builder outputs may still fall back to a diagnostic without
both parent descriptions.
