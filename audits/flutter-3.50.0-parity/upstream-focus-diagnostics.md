# Focus diagnostics

## Node and scope properties

The pinned Flutter originals at `widgets/focus_manager_test.dart:246` and
`:1641` passed. Detached native nodes and scopes produce the same six lines,
in order, including the null context and the default flags. Those defaults
remain inspectable but do not crowd a normal deep tree at debug level. A
second test checks the live flags, identity labels, focus role, and the
newest-first history after a child changes scopes or is dropped. The seven
targeted diagnostics and scope transition tests passed.

## Mounted focus-tree diagnostics

Flutter's three focus-debug originals at `widgets/focus_manager_test.dart:1659,
2314,2372` passed. Runtime diagnostics now walk actual focus parents, not
render or semantic ancestry, so a visually left-hand child appears beneath
its explicitly chosen right-hand parent. The native trace shows which
target is about to receive focus, the actual nodes notified, the primary
and ancestor roles, and focused-child history. Unlabeled scopes and children
are rendered in mount order without inventing labels.

The native focus fixture requests focus on a scope while its listener
is still quiet, then publishes two dirty nodes on the next frame; focusing
its child reports the old scope and new leaf with their distinct roles.
A separate control runs focus and removal with diagnostics off and on.
It emits nothing with diagnostics off and reports three genuinely dirty
nodes on initial child focus when enabled. The disabled path does not
construct diagnostic labels or snapshots. The enabled and disabled
logging cases are paired. The full tree spelling remains partial:
Flutter's private Dart test-view creator chain and object hashes have
no native equivalent.

All four new runtime checks passed. The nearby focus scope target returned
30 passes and four failures; a clean baseline at `22f000d` reproduced
all four, so they are not regressions from the diagnostic observer.
Five separate scope-removal checks passed on that baseline.
