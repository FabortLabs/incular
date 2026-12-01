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
