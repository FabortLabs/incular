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
