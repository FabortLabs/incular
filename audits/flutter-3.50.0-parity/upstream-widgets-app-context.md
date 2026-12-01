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

## Named navigation failures

The two pinned `widgets/app_test.dart:184,208` registrations and
all ten selected native checks passed. An unknown named push now
returns a structured error that distinguishes a missing fallback
from one that returns no route. The complete wrapped text matches
the pinned diagnostics, including the route settings and search
order. Each fixture invokes its failing callback exactly once
and leaves the mounted route stack unchanged. Successful fallbacks
and the initial/deep-link route behavior still pass. Rust’s ordinary
fallback callback still requires a widget; a separate optional
callback models nullable results from hosts or adapters.

## Locale-resolution callbacks

Pinned `widgets/app_test.dart:778` and an additional Flutter probe
passed. The app list callback sees the real ordered view preferences
and the declared supported locales (en-US by default). If the
callback forces a locale absent from the application resource
catalog, the primary diagnostic matches Flutter exactly, and the
application still mounts using the selected locale. The original
uses a permissive POSIX spelling; the authored paired test uses the
valid but unsupported `fr-FR` in both frameworks.

Native tests also verify the list-to-single callback fallback and
recompute the generated title on a real view locale change without
rerunning the callbacks on an unrelated text scale change. The
default widget resources themselves can serve the English fallback
regardless of the selected locale. Six focused native checks passed.

## Router input exclusivity

The pinned `widgets/app_test.dart:382` passed. The native validated
app constructor accepts a complete RouterConfig or separate inputs,
not both. It checks a conflicting delegate, provider, parser, and
back dispatcher independently, before a route or widget is built.
A config without extra inputs actually mounts. The separate-input
controls verify that a delegate is required, that a provider alone
is invalid, and that a parser without an explicit provider receives
the default root path. Rust reports a typed configuration error
instead of throwing during construction. All 19 selected native
router options, defaults, dispatch, and context checks passed.
