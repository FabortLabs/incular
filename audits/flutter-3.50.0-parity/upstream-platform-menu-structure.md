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
