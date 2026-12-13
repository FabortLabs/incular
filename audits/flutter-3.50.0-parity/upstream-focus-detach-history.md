# Flutter focus fallback after detachment

Pinned `widgets/focus_manager_test.dart:1777` passed. Replacing the
autofocused node with a non-autofocus node in the same widget slot
now leaves neither child active and focuses the retained scope
itself. Before the fix, Incular left the scope unfocused.

Detachment now resolves the old hosted scope chain instead of the
replacement's ancestry. A real pending focus request wins. With no
request, the nearest still-live scope restores its most recent
eligible child, or takes primary focus itself. A retired node is
not restored, and a used autofocus request on a surviving child
does not replay.

The pinned authored probes and Rust tests cover an earlier history
entry, a fresh request on the replacement before it attaches, and
retention of a nonfocused surviving autofocus child. That survivor
test formerly expected no native focus; Flutter confirms that the
scope itself takes focus while the survivor stays inactive. A
separate native control replaces a pending autofocus before first
layout and verifies neither the dead node nor the reused slot gets it.

Twenty-nine focused Rust checks passed, covering mounted scopes,
editable focus, mount autofocus and retained focus history. The three
authored Flutter controls do not add upstream registrations.

## Programmatic scope autofocus

Pinned `widgets/focus_manager_test.dart:660` passed. The native
mounted scope now accepts an explicit autofocus candidate and
evaluates it after attachment and explicit focus requests. In the
matching test, the first request selects the second child of an
ordinary focus parent, and a later autofocus request does not
replace the explicitly focused child or change scope history.

The authored Flutter control verifies a target moved out of the
enqueuing scope is discarded and the first valid candidate wins.
Native controls also cover queue isolation between two runtimes
sharing one UI thread. The native API requires a mounted scope;
an unmounted scope does not enqueue a request. All 26 selected
Rust tests passed. The authored case does not add an upstream
registration.

## Scope skip traversal

Pinned `widgets/focus_manager_test.dart:846` passed. A new mounted
snapshot separates raw traversal descendants from actual Tab stops.
A scope anchor is eligible in the raw parent query by default;
setting its skip flag omits only that anchor. Both leaf nodes stay
in the scope snapshot, the active leaf keeps primary focus, and the
scope keeps the same focused child. Incular still does not make
the anchor an ordinary Tab stop.

A separate pinned authored control verifies child-first depth-first
order and the different behavior of `descendantsAreTraversable`:
that flag removes the descendants from traversal without changing
the active leaf or blocking explicit focus. All 34 selected native
focus checks passed. Nested Tab policy is not inferred from the
raw snapshot, and this authored case adds no upstream registration.

## Scope history and keyed reparenting

Pinned `widgets/focus_manager_test.dart:1825` passed. Incular dropped the
queued scoped autofocus when a scheduled build moved the same GlobalKey
element into a different scope. The mounted request now settles before
the scheduled build, so focus follows the retained element into the new
scope. A target moved synchronously before the focus boundary is still
rejected by its old scope; a target awaiting attachment is evaluated
after layout without letting later requests jump the queue.

Pinned `:1874` also passed. The native case changes a keyed leaf's
ordinary parent while its scope is inactive. The scope's focused child
remains the same, the other scope stays focused, and a later request
for the original scope restores that leaf. All 40 selected native
checks passed, including autofocus mount, direct requests, actual
reparenting, detach fallback, and per-runtime queue isolation.

## Scope permissions and empty Tab groups

Pinned `widgets/focus_manager_test.dart:801` passed. The mounted native
fixture verifies primary focus, historical focused child, raw descendant
membership and immediate focus children in both the scope and an ordinary
focus parent. Disabling the scope revokes primary focus and blocks a new
child request, but preserves the original child in history. Descendant
and direct-child traversal queries now both report no eligible child.
An additional boundary control ensures a skipped parent does not
promote its grandchildren into the raw immediate-child query.

Pinned `widgets/focus_traversal_test.dart:4160` also passed. The native
fixture uses the enabled and disabled FocusableActionDetector states that
Flutter's test button uses. Real keyboard down/up inputs focus the first
enabled control and cross the group containing only disabled controls
in one further Tab press. No disabled node takes focus. All 33 selected
native checks passed.

## Moving or removing the whole focused branch

Pinned widget originals `focus_scope_test.dart:128,1331` passed.
The native fixture gives the first scope primary focus, focuses its
child explicitly, then selects the second empty scope. Moving the
globally keyed child into the second scope and back preserves its
identity and updates its parent link without stealing focus. Removing
both an active Focus and its owning FocusScope clears primary focus,
the retained parent and descendant links, and the scope's remembered
child.

:128 is a paired mismatch. The retained test now selects the newly
registered empty scope before its first layout. History records it
immediately, the old leaf still owns primary focus until the frame
boundary, and the new scope owns primary focus after the frame. Moving
the existing leaf in and out retains its element and updates its parent
without stealing focus. Flutter can register a detached scope via a
BuildContext before mounting its widget; Incular registers the retained
scope descriptor first. The native host also uses different root
diagnostics. The exact original and ten focused native checks passed.

:1331 is a paired difference. The unchanged original verifies that
only Flutter's two synthetic root descendants survive complete removal.
The native snapshot of the whole mounted tree has no focus descendants,
and the retired node and scope have no remaining links or history.
The separate pinned `focus_removed_listener_test.dart` and matching
native fixture also verify that the removed widget gets exactly one
focus callback before removal and no callback after disposal. All ten
focused Rust checks passed.

## Scope-level autofocus target

The retained :128 fixture now uses scope autofocus itself, rather than
requesting the scope directly to work around the old first-child policy.
Pinned authored controls independently establish that the scope takes
primary focus when no child opts in, an explicit second child can take
primary focus, and blocking descendant focus does not block the scope.
The first and third cases failed in the native baseline and pass after
the repair, including with focus semantics disabled.

The old traversal-first convenience remains opt-in. Its direct consumer
was migrated without changing ListTile's behavior, and its neutral
tests still select the first eligible control by the scope's traversal
policy. The authored probes do not increase the upstream count.

All three authored Flutter checks and the exact :128 original passed.
Thirty-four focused runtime tests and six action-focus checks passed.
The existing pointer wrapper target passes 17 cases and repeats its
three failures at the unchanged parent (scope wrapper lookup, row
order fixture ancestry, and keyboard-listener semantic node lookup).
The existing ListTile native control reaches the same selected action
and activates it once on Enter; its later Tab assertion reproduces
at the unchanged parent with the same element IDs. No design-system
comparison or claim was added.

## Enabling autofocus on a retained scope

The authored pinned Flutter probe starts with autofocus disabled, then
turns it on while preserving the same scope and child. An idle enclosing
focus context grants primary focus to the scope, not its ordinary leaf.
A focused sibling is not disturbed, and the skipped attempt still
consumes the one-shot request so another off/on update cannot steal
later focus. Before this repair the idle native scope failed to focus
at all. The mounted runtime now queues the scope's actual retained
anchor with the same identity and enclosing-scope checks as an
ordinary autofocus request. Twenty-five focused runtime controls and
both authored pinned scenarios passed; no upstream count was added.

## Reactivating a skipped autofocus during a keyed move

A focus request can be skipped because the original scope already has
an active child. The pinned authored test moves that same globally
keyed element into another scope. An empty destination grants its
primary focus and records the moved child. A destination with a
remembered child does not steal the current focus. A normal rebuild
does not revive a spent request, and a keyed move that turns autofocus
off in the same update cannot queue the old request. Turning it on
later still works.

Incular previously retained the spent flag through the physical graft.
The fix resets it only during actual GlobalKey reactivation, in the
existing inherited-context walk, and resolves the current descriptor
and scope after reconciliation. All four pinned authored scenarios,
both original :1825/:1874 reparent controls, and 65 focused native
checks passed. No new original registration was counted.

## Inserting and removing scopes around focused content

Pinned widgets/focus_scope_test.dart:394, :611, :941 and :1105
passed. Inserting an intermediate scope keeps the same focused
element and child scope, updates both parent links and scope
history, and sends no transient blur. Nearest-focus lookup skips
the element being queried, respects the scope boundary, and finds
the correct outer or inner Focus from each of six keyed positions.

Removing the branch detaches both externally and widget-owned scope
nodes, clears their histories, and leaves no focusable descendants
of the retained application scope. Requesting that idle root scope
focuses it directly, not its ordinary Focus child. A raw Incular
runtime has no synthetic Flutter test-binding view scope and
traversal group, so counts and implicit root lookup from :611 and
:941 are paired differences. All 15 selected native tests passed.
