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
builder ran again. Initially both native layouts silently succeeded.

The fix now checks generated key claims against still-mounted owners in
the same validation walk, before moving, mounting, or replacing the
incoming child. The original element, render object, parent and root
children stay intact on rejection. A pending old builder can still
relinquish its key, which the tests verify in both branch orders. A
builder cannot redeclare its own ancestor key in its generated subtree.

The two registrations remain paired mismatches for diagnostic detail.
:951 describes an old branch that Flutter already truncated; Incular
rejects before it moves that element, so reports the collision instead.
:990's Flutter message names the two conflicting widget types while the
native typed error currently identifies the key and both parents.

## Duplicate object keys after a newer LayoutBuilder

The unchanged :1023 case passed. Incular dirties the old second stateful
child, replaces the enclosing LayoutBuilder, and checks that the old child
does not rebuild first. Each new child builds exactly once and requests
the same GlobalObjectKey. The typed error identifies that key and names
both native StatefulBuilder parents (Dart's fixture calls them _Stateful).
Ownership invariants still hold after the error. Thirty focused native
checks passed across duplicate, layout order, generated-subtree and
ordinary global key cases.

## Duplicate GlobalObjectKeys under identical and different parents

All four unchanged `widgets/global_keys_duplicated_test.dart` registrations
passed. The native test uses two declarations carrying one allocation
identity rather than two merely equal values.

- **12:** duplicate siblings are rejected as an ordinary sibling-key
  conflict, with the Stack and the offending object key in the message.
- **30:** distinct owners with the same description now produce one
  shared parent description, instead of two identical list items.
- **52:** giving just the second parent the key “x” keeps both separate
  owner descriptions in declaration order.
- **81:** a real mounted setter cannot acquire a key from a branch that
  did not relinquish it. The native error names the key, but rejects it
  before stealing the child. Flutter reports the previous parent did
  not update after its child was moved. The native owner, parent and
  render IDs remain intact, and a subsequent valid setter update works.

Native fixture type names and object identity hashes differ from the
Dart fixture. The printed key now uses its public GlobalObjectKey
description rather than the internal Rust enum wrapper. All 31 selected
native checks passed.
