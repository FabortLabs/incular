# Retained Stack child order

Three exact pinned `widgets/multichild_test.dart` registrations passed.
The native counterpart replays their direct insert/remove/reorder,
one- and two-level stateless wrapper changes, and mounted state flip
sequence. Each frame checks the exact decoration order in actual paint
commands, rejects any unintended border, and validates tree invariants.
Small explicit child sizes make the decorations paintable; the
Flutter originals inspect the real RenderStack sibling sequence.

Swapping keyed direct children and keyed wrapper children keeps both
element IDs. The stateful case changes its shown color after a real
mount-local update, remains in the selected state when the adjacent
child disappears, then retains both state and keyed element identity
when its slot moves past a sibling. All three focused
`flutter350_multichild_reconciliation` native tests passed.
