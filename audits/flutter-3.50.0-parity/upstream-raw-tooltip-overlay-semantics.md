# RawTooltip overlay accessibility

The two exact pinned native-Flutter tests at
`widgets/raw_tooltip_test.dart:1355,1422` passed. Both are explicitly
skipped by upstream on the web, where the physical tree uses
ARIA ownership rather than native traversal ancestry.

The paired Rust tests mount an actual Overlay, as the reference
does. An empty anchor publishes its tooltip annotation before
opening. Previously the first, fully transparent fade frame did
not attach a semantic child to that anchor. Animated tooltip
builders now have an unlabeled semantic container while presented;
opacity still controls whether the label inside it is exposed.
The annotation keeps its identity and the screen-reader branch
becomes visible without announcing fully transparent text.

The visible-list case verifies that the overlay label is a semantic
descendant of its anchor, not merged into the anchor's own label;
the traversal order remains before, child, tooltip, after. This
already worked with an explicit Overlay and now has a paired fixture.

The four native semantics cases passed, as did all 16 trigger and
all four nested-hover tests. The larger focused position run had
two failures when rebuilding the host: the keyboard-inset relayout
and recovery from a singular anchor transform. Both failed again
against the unchanged preceding master, without this fix; the other
seven position cases passed on both revisions. They are not new
failures caused by the semantic container.

## Accessibility channel notifications

Exact pinned case 1648 passed. A mounted native runtime long press sends
the node-associated longPress event and a separate tooltip message
without a node ID. The native test installs the window sink, routes
through SemanticsService and decodes the emitted platform bytes. It
matches the long-press node ID to the live anchor annotation, checks
that neither event fires before the deadline, and verifies no callback
repeats on release. With feedback disabled and on a later programmatic
show, the tooltip message still arrives without a gesture event.
All 29 focused native tooltip and platform accessibility codec tests
passed. Platform hosting is opt-in; the test verifies transport, not
physical screen-reader speech.

## Position probes in a retained host

Both additional pinned probes in
`reference-probes/test/raw_tooltip_live_position_test.dart` passed.
Moving the actual view inset from 0 to 200 and back moves the bubble
from (350, 380) to (350, 340) and back. A still-open bubble is also
omitted for a noninvertible anchor transform and appears again when
the transform becomes invertible.

The two initially failing native fixtures constructed a fresh
WidgetsAppController on each scene update, which replaced the
navigation owner and unmounted the tooltip. They now update the
configuration of the same mounted app and home route, allowing them
to check relayout and recovery rather than app replacement. The
separate native host-metrics fixture already supplies the exact
window-inset change. All nine position tests passed. These are added
probes, not extra pinned registration credit.
