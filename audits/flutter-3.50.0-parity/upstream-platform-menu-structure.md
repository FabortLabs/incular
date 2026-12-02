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

This is a **partial** comparison of :49. It inspects the real retained menu
snapshot sent through the Incular delegate, not the complete Flutter JSON
message. Flutter's full channel schema and its use of numeric menu IDs are
not verified by this fixture. The `onSelectedIntent` original (:82) also
passed unchanged, but the native callback fixture does not establish intent
dispatch and does not count it as a match.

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
