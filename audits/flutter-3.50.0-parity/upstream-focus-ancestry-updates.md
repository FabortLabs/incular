# Focus ancestry, sibling removal, and scope history

Five exact pinned `focus_manager_test.dart` registrations passed.
The native mounted cases pair :23, :46, :547 and :592. Appending
or removing focus nodes updates both sides of the parent link and
preserves the surviving sibling's identity. An ordinary parent
receives descendant focus without becoming primary, and the
enclosing scope tracks the active leaf. Removing the middle
ancestor drops its grandchild from scope history.

For :518, an authored Flutter probe separates the two phases.
Immediately after explicit `FocusAttachment.detach`, the old
leaf and scope have no focus and history is empty. After pumping,
the empty scope itself becomes primary. The native test now removes
the retained leaf synchronously before pumping. Previously the scope
still reported focus even though the leaf and scope history were gone.
The ancestor path now holds a weak reference to the real primary node,
so the leaf's existing notification already observes both ancestors as
unfocused. The next runtime frame restores the scope without focusing
the sibling. This pairs the before/after detachment behavior, not a
claim that Rust exposes the same BuildContext attachment API.

The exact original, authored Flutter probe, and 50 focused native
ancestry, scope, and mounted-editor cases passed.
