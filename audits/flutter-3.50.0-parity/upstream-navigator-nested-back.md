# Ordinary System Back follows the mounted navigator tree

The authored Flutter 3.50.0 reference uses a real WidgetsApp, nested
NavigatorPopHandler, and an independent inner Navigator. An outer cover
is removed first, whether opaque or translucent. Only when the inner
branch becomes current does Back pop its detail. At the inner root,
Back falls through to the outer stack.

Previously Incular asked process-local Navigator observers in creation
order even when the view held a different active route. A hidden or
translucently covered child could pop its detail instead of dismissing
the cover. Constructing the parent after the child could instead skip
the now-current inner branch on the next Back.

Ordinary Back now follows the mounted current branches from the inside
out and excludes noncurrent branches even when their elements remain
painted. Navigator instances outside the view cannot handle its Back.
The focused key handler and popup dismissal keep their precedence;
other explicit platform observers still get the fallback. Both
authored reference variants and 26 focused native checks passed.
This does not cover predictive swipes or Android's platform capability
reporting, and adds no original registration credits.

## Predictive swipes

The portable native gesture path used to start both an outer covering
route's animation and the hidden inner route's animation. The mounted
view now picks one current branch, captures its retained scope and
navigation generation, and uses those for progress, commit, and cancel.
A noninteractive child that owns Back does not accidentally animate its
parent; a newly covered, replaced, or detached follower is cancelled
rather than receiving a late commit. Explicit platform observers are
still isolated and receive their usual gesture notifications.

The native fixture holds two real animated stacks. It compares the
outer-only progress at 25%, inner-only progress at 50%, the outcome of a
new covering route midway through the swipe, and a later inner-only
commit after the cover is dismissed. It passed alongside 20 focused
Back, keyboard, input, and predictive transition controls. Android
transport and Flutter design-system transitions are separate.

## Named WidgetsApp controllers

The named application path had equivalent failures: creation order
could pop an outer page instead of the active child, let a hidden
child consume Back, or allow a controller with no mounted application
at all to intercept a different view's Back. Named controllers now
publish their actual mounted scope and use the same inside-out order
as animated navigators. Direct controller calls still work without a
view, but they do not automatically subscribe to platform Back.

An animated parent does not follow a swipe while its active named child
can consume Back but has no interactive transition. The ordinary Back
fallback pops that child; when the child reaches its root, the parent
can follow the next swipe. Four focused native cases and 40 controls
passed. These are supplemental cases, with the mounted path compared
to the Flutter visibility probe above.

## Nested handler result

Pinned :6216 passed. A mounted native scene uses real taps to enter a
nested navigator and push its next page. The inner outlet now bubbles
its committed availability from its own mounted root. The pop handler
uses that notification to veto the parent's guarded pop and passes the
original typed string to its configured result callback. That callback
pops the nested route once, leaving the outer route untouched. Once the
inner navigator reaches its root, the next parent pop proceeds without
another nested callback. Separate focused controls verified existing
platform Back priority, explicit handler dispatchers, and mount teardown.

## Inactive IndexedStack tabs

The authored Android-policy `indexed_stack_navigator_back_test.dart`
keeps a nested navigator mounted behind an IndexedStack. Its explicit
handler is disabled when a different tab is picked or no child is
selected. Flutter returns Back to the host in both conditions and
keeps the nested detail mounted. Reselecting the tab restores Back
ownership and the next Back pops its detail exactly once.

Native previously reported that it owned Back while its tab was hidden
and popped the hidden detail even though the handler was disabled. The
mounted route scan now visits only the selected IndexedStack child,
without changing widgets, layouts, or registrations in retained sibling
tabs. Predictive updates also check the selected child along their
previously captured scope's ancestor path: switching tabs during a swipe
cancels the outgoing route's follower, so a late update or commit cannot
retire the hidden page. A fresh swipe after reselecting works normally.

The focused named and animated navigation, real dispatch and host
ownership targets passed all 33 native tests. This is an authored
ordinary Back comparison and native predictive-gesture check, not a
separate original registration or a physical Android device run.
