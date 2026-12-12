# Draggable sheet shared position and rebound

Pinned Flutter passed :773 on all six platform variants and passed
:789 and :1897. The native target is
`incular-runtime --test flutter350_draggable_sheet_geometry`.

- :773: replacing a builder that initially ignores the sheet-supplied
  controller attaches that controller without an exception or any
  unsolicited move. The mounted sheet stays at its .5 extent.
- :789: an AnimatedSwitcher initially rendered a ListView and tried
  to attach its incoming SingleChildScrollView to the very same
  native position while the outgoing list still owned it. The
  transition now gives a fading-out viewport a private snapshot of
  its pixels and leaves the shared primary controller for the
  incoming child. Both children's public primary lookup still
  returns the same handle. Both children mount during the transition,
  the outgoing pixels remain unchanged, and the incoming child
  still owns a live attachment after the fade. This works even when
  a custom layout builds the incoming viewport first. Unrelated
  duplicate controller attachments still fail.
- :1897: a bouncing CustomScrollView drives the sheet at its maximum.
  Two opposite real flings and the intervening settling frames leave
  the final announced and rendered sheet extent exactly at 1.
