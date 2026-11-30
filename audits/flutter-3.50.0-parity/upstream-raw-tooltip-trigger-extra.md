# RawTooltip touch trigger repetition and idle overlays

Five exact pinned `widgets/raw_tooltip_test.dart` registrations
passed (510, 1782, 1807, 2129, 2155). Native tests observe actual
overlay surfaces after input is dispatched to a mounted runtime.

- A long press opens the tooltip. A subsequent ordinary tap dismisses
  it without incrementing the long-press callback. A second press is
  hidden at 300 ms, opens at the 500 ms threshold, and stays visible
  while held. Tap and long-press modes each call onTriggered for the
  corresponding accepted gesture.
- The two Flutter registrations labeled “empty message” actually
  supply a nonempty semantics tooltip and an overlay builder and
  inspect the first build without triggering either tooltip.
  Their native counterpart checks that the text anchor or zero-size
  anchor is mounted while no overlay surface is registered. As a
  positive control, a programmatic show opens each existing builder.

All ten targeted native tooltip trigger tests passed. The four
native Dismissible pending-confirmation tests also passed again
after the retained-row diagnostic change.
