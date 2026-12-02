# Platform menu structure

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`,
`packages/flutter/test/widgets/platform_menu_bar_test.dart`.

## Nested groups and empty menus

The original callback-backed nested menu (:49; unchanged reference passed)
puts a divider between consecutive nonempty sections, but not before the
first or after the last item. Adjacent groups must produce a single
separator. The deepest original menu is
`110 | 111 | 112 | 113`, and the empty top-level menu is disabled. This
is framework behavior, not a choice made separately by each menu backend.

Incular previously flattened a group like an ordinary list of items and
retained leading, adjacent, and trailing explicit separators. Its menu
snapshot also marked an empty submenu enabled. The two `app_shell`
regressions first reproduced the missing or extra separators. The corrected
snapshot emits one interior separator across mixed group and explicit
divider boundaries. It retains the original order and IDs of real items,
keeps a menu with disabled children enabled, and disables an empty menu
without turning it into a command.

The original callback and intent structures are compared in full in the
[focused follow-up](#intent-backed-menus-use-live-focus) below.

## Delegate ownership

The unchanged :116 original mounts nested platform menu bars sharing the
same delegate, and Flutter raises an assertion. The corresponding native
fixture mounts and lays out two actual nested menu bars with the same
explicit delegate. Incular keeps the outer owner and its installed snapshot,
reports `RejectedOwnedByOther` to the inner controller, and leaves the
widget tree running. Detaching the rejected owner cannot clear the first
owner's native snapshot. The single-owner rule is shared, but the public
failure mode differs, so this is a paired mismatch.

An adjacent regression found that Incular ignored a separate
`RejectedByPlatform` result returned by `acquire` and continued into
event-handler installation and menu updates. It now returns the original
rejection before attempting either operation. This is a native transaction
fix, not a match for :157: that original tests failures after an actual
`Menu.setMenus` invocation and the framework's error reporting.

## Native mutation failures

Pinned :157 passed. The Flutter channel sends an empty menu at mount,
then the desired menu, then another empty menu at disposal. When all
three futures reject, Flutter reports each underlying exception through
its error handler with the context `while setting the platform menu`.

Incular previously returned `RejectedByPlatform` to direct callers but
the mounted bar silently discarded it. It now reports rejected native menu
mutations to the framework error handler with that context, after its
transactional state has been updated. The mounted regression rejects the
first install, sees no callback sink, ownership or committed snapshot,
recovers and installs successfully, then verifies a rejected clear is
reported at disposal without leaving a stale handler or owner. All 15
focused platform-menu tests in `app_shell` passed. The host deliberately
does not send the extra initial clear, and its typed backend result does
not preserve an arbitrary exception object, so this remains a paired
mismatch.

## Developer menu tree

Both pinned diagnostics registrations passed. The native diagnostic
tree omits the bar's visual child, lists its configured menu descriptors
and their children, and reports each leaf's label, configured tooltip,
portable shortcut and disabled state. The same effective enabled rule
drives both the diagnostic and the delegate snapshot, including a leaf
whose callback exists but whose explicit enabled flag is false.
The enabled submenu has only the original's visible label property, so
the :201 assertion matches.

The :133 original places a leaf directly in the top-level array and
prints Dart `SingleActivator` identity and logical key metadata. The
native top-level array accepts submenus, so the equivalent command is
nested, and the portable shortcut is shown as `A` rather than as a Dart
object identifying `Key A`. Those are measured output differences.
All 16 focused `app_shell` platform-menu tests passed.

## Intent-backed menus use live focus

Both unchanged `:49` and `:82` originals publish the same four top-level
menus through `Menu.setMenus`. The mounted native comparison checks
the entire normalized nested structure for both callback and intent
variants: labels, tooltips, four modifiers and triggers, all dividers,
and disabled items and empty menus. Incular exposes a typed native
snapshot with stable string IDs, not Flutter's numbered IDs or keyed
method-channel map. The ledger records those wire differences rather
than claiming literal message identity.

The pinned [focused dispatch probe](reference-probes/test/platform_menu_intent_focus_reference_test.dart)
sends the same native selection callback after focusing each of two
different action scopes and a third unmapped scope. Flutter invokes
only the first two scope actions. The mounted Incular control drives
the retained delegate event with the same primary-focus transitions,
checks the context supplied to each action, and confirms disabled
items do not dispatch. A second native control moves active focus to
another live window without reinstalling the menu: the callback wakes
the host and resolves the action in that window. No keyboard event is
synthesized. Rust's builder keeps callback versus intent mutually
exclusive by replacing the previous handler.

All 27 focused Rust platform-menu and action tests passed. Queued commands
from a window that has since closed are discarded.
