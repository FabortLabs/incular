# WidgetsApp context and editing shortcuts

## Ancestor media changes

The pinned `widgets/app_test.dart:808` passed. A mounted Incular
application has a generated page with separate route-admission and
page-build counters. Updating only the outer MediaQuery text scale
from 10 to 20 does not readmit or rebuild the route. Neither the
generated route nor its mounted widget is replaced in the fixture.

## Default editing actions

Both pinned Apple variants at `widgets/app_test.dart:842` passed.
Incular's mounted context preserves the focused ordinary widget,
not an editor. The platform-appropriate Command+A/C/V chords
dispatch the independent select-all, copy, and paste actions once,
with no invocations from key-up or the wrong primary modifier.
A Linux control uses Control instead. Incular resolves these
commands in the native runtime’s platform default table rather
than installing a second keyboard scope. Unhandled commands still
fall through to normal editor behavior.

All 12 selected native context, activation, clipboard, and focus checks passed.
