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

## Duplicates that appear around an existing owner

All seven unchanged `framework_test.dart` registrations from :572 to :772
passed. Incular tests recreate both declaration orders, including moving an
existing key out of an earlier or later branch and declaring it twice in
the same update. The original element and render identity survive each
rejected update, and the previously mounted root can still be laid out.

The mount and update probes also reproduce multiple repeated declarations
at once. Two independent GlobalKeys with the same debug label remain
distinct. The failed declaration diagnoses the first actual duplicate in
sibling order with the same Stack explanation as Flutter; it neither
registers partial children on mount nor changes the three live owners on
update. Seven focused duplicate-key tests and five adjacent notification
checks passed.

## Direct-to-nested moves

The unchanged :828, :856, :886, and :914 cases passed. The native test
moves an existing container from a direct Stack child into a different
keyed sibling. It checks both declaration orders. Removing the old
declaration preserves the same element and render slots and moves
the element beneath the intended parent; leaving the old declaration
rejects the update and preserves the old owner. This delivers one typed
error for the conflicting update. All eight focused duplicate-key tests
passed, and the retained tree still satisfies ownership invariants.

## State-only conflicts with an unchanged owner

Both unchanged pinned references (:951 and :990) reject the conflict.
The native tests mount the same three sibling branches, then update only
the first stateful builder to request a key still used by the last
branch. The last branch is either a compatible Container or a SizedBox
inside a colored wrapper. The captured setter proves that the first
builder ran again, but both native layout calls unexpectedly succeed.
These are intentionally red regression tests pending the fix. A valid
fix must not steal or replace the original retained element, its render
object, or the old parent's state.
