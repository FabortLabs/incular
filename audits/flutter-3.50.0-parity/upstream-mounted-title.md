# Mounted Title and application-switcher metadata

All seven original registrations in `widgets/title_test.dart` passed against
the pinned SDK. The native `flutter350_title_switcher` target compares safe
diagnostics, the default empty title, opaque color validation, the platform
message, equal rebuilds, changed titles/colors, and zero-area layout.

A mounted Title emits the combined description once: the empty label is
`""`, not null, and the opaque green fixture encodes as unsigned ARGB
`4278255360`. A changed label and color emit
`{"label":"title2","primaryColor":4278255362}`. Changes to only one field
also emit a complete description. Equal descriptors, including independently
constructed ones, are silent. Changing to a different sink sends the
current metadata once. A discarded descriptor has no native effect.

The native composition test mounts the real widget and decodes its
`SystemChrome.setApplicationSwitcherDescription` wire command, not just a
same-named callback. Hosts without a combined switcher operation retain the
per-field native window-title/color fallback. A retained controller update
and a WidgetsApp-provided sink are covered separately.

Fifty-six focused native title, app-shell and environment checks passed.

## WidgetsApp title and live locales

The three unchanged `widgets/app_title_test.dart` registrations
(:35, :41, :50) passed. The native mounted title bridge observes
`Hello World` and opaque gray, turns 0xDD0000FF into 0xFF0000FF, and
publishes `en_US`, `en_GB`, then the fallback `en_US` when the host
reports an unsupported locale. Without a custom resolver, Incular
previously published `en_US` again at the second step because it
never subscribed to later locale preferences.

The retained application shell now watches host locale changes
when it has a generated title, regardless of which resolver it uses.
Locale updates leave the mounted route intact. Text scaling does not
resend the metadata, and a generated title prepared for native bootstrap
is used only on the first mount if its locale matches. Explicitly
configured snapshots and the omitted web-title policy are unchanged.
The native probes observe the window chrome sink, not an OS switcher.
