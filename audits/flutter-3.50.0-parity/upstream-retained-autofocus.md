# Mounted Focus lookup and autofocus

Pinned source: `widgets/focus_scope.dart` (`_handleAutofocus` and
`didUpdateWidget`), `widgets/focus_manager.dart` (`_Autofocus.applyIfValid`),
and `widgets/focus_scope_test.dart`.

- **955:** changing `autofocus` from false to true on the same mounted Focus
  and FocusNode now requests primary focus. The Incular regression failed
  before the change: only initial layout and new mount handling saw the flag.
- **969:** inserting an autofocus node does not displace the already-focused
  node in the same scope.
- **1213:** a child resolves the closest Focus node and programmatically
  focuses it; the mounted wrapper receives exactly one true callback.

Two authored Flutter references exercise the one-shot guard after unfocus
and a toggle inside an empty nested scope while a separate scope owns
primary focus. The Incular integration tests assert both outcomes. Runtime
processes the changed retained node after layout and verifies the original
scope and attachment before applying the request. No steady-frame tree scan
was added; a stable view has no pending updates. Existing deferred initial
layout, editor focus, and scope-history suites were also run.

## Partial matches

- **941:** a real retained top-level FocusScope can receive focus; Incular
  still uses an explicit scope in the fixture and does not expose Flutter's
  implicit view/traversal scope ancestry under the FocusManager root.
- **1105:** Focus lookup excludes the starting element, stops at the nearest
  scope (unless permitted), and is independent of semantics. The retained
  BuildContext lookup now also supports subscription (below). The native
  test does not assert Flutter's implicit enclosing view/traversal depth.

The change does not extend autofocus to every new subtree mounted after
startup, change the existing initial frame policy, or settle the ordering
of multiple concurrent autofocus requests in different scopes.

Native: `flutter350_focus_root_and_autofocus`, `initial_focus`,
`flutter350_owned_focus_scopes`, and `flutter350_editable_focus_node` in
`incular-runtime`. Flutter probe: `retained_focus_autofocus_test.dart`.

## Focus lookup while building

`Focus::maybe_of_context` registers a dependency only when requested;
`Focus::is_at` reports the enclosing node's primary or descendant focus.
An enclosing scope stops lookup whether it is returned or not. The
retained scope payload reuses its identity when the mounted node stays
the same, and it adds no render proxy.

The pinned authored probe and mounted native test verify false, true,
false across actual focus requests while a non-subscribing sibling
builds only once. Programmatic focus is visible to the native dependent
in the first focused frame; the pinned Flutter test needs the next
pump for that build. The neighboring original :1105 and all 12 focused
native tests passed. Its implicit tree-depth assertion is still partial.
