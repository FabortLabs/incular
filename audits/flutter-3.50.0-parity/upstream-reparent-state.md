# Retaining state across widget and lazy-list reparenting

The pinned `widgets/reparent_state_test.dart` cases :52, :123, :182,
:215 and :258 all passed. Each mounted Incular counterpart allocates
its marker state during mount, mutates it before moving the widget,
and checks both the actual state instance and the marker afterward.
Reusing the input descriptor alone could not pass these checks.

- Two keyed siblings swap positions while their unkeyed descendant
  retains its own state. Both the colored-wrapper fixture and the
  direct multichild fixture then move the surviving keyed child
  into a centered wrapper and verify the other key is removed.
- One keyed widget moves into the materialized row of a fixed-extent
  ListView and out again, without losing its marker.
- A keyed sibling moves behind and back ahead of an unkeyed box,
  then separate fixtures move the keyed child under either parent
  and back to its original sibling slot.

All five native tests also check retained-tree invariants after each
layout. No implementation change was needed for these scenarios.

## Simultaneous moves and the activation rebuild

Pinned cases :330 and :348 passed. In :348 three real state instances
survive a transition from one deeply nested branch to two sibling
branches. Each keeps its own mutated marker, exactly three global keys
remain registered, and the resulting layout has no orphaned children.

Before the Incular fix, moving the exact same stateful builder to a new
keyed parent preserved its mount but skipped its build entirely when it
had not subscribed to inherited values. That left the native build count
at one, versus Flutter's initial build and one activation build. The
retained builder now invalidates its cached output at reactivation without
replacing its state. A normal subsequent frame does not rebuild. Ordinary
render and other retained consumers keep their existing dependency fast
path. The native lifecycle trace observes deactivation and re-adoption
of the same element.

The mounted-state constructor now accepts a deactivation callback.
The pinned :330 test and its native pair both record exactly
`build, deactivate, build` as the same keyed state moves, with no
callback or rebuild on an idle frame. A nested unkeyed state also
receives its hook when its outer subtree moves. Both hooks run once
per attachment, including final removal after being parked. The native
callback receives retained state without an ancestor-lookup context;
the panic and activation-callback cases are separate.

All nine focused native reparenting checks and ten adjacent
global-key, typed-state and generated-layout handoff checks passed.

## A late LayoutBuilder adopts the earlier keyed state

The unchanged `widgets/reparent_state_harder_test.dart:82` passed.
The native test changes three live values before a single frame.
A and B switch order and change depth through a transparent wrapper.
A replaces its keyed leaf with a newly inflated unkeyed leaf.
B passes through three builders and a real LayoutBuilder before
replacing D with that same C.

The frame completes without a duplicate-key or ownership error.
A, B and C keep their mounted element identities. C changes ancestry
from A to B and its existing typed state preserves a mutable
sentinel value. D is absent, and the new unkeyed leaf remains
under A. All eight focused native reparenting tests passed.
