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

The three cases that assert Flutter's complete parent and key diagnostic
text remain partial. Native errors preserve the offending key and
conflict kind, but do not reproduce Flutter's widget-description prose.
The two cases that require only rejection are paired.
