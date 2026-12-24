# Selected-text processing actions

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `widgets/selectable_region_test.dart:5882`. All six originals passed. Flutter's test mocks native discovery; only Android receives the two action labels.

The mounted Incular regression confirms those labels appear in their supplied order only on native Android after a long press selects “are”. Choosing a button queues the exact plain text and action identifier with read-only set to true. The toolbar stays mounted until successful completion, failures do not close it, successful completion hides it and its handles without changing the selection, and an obsolete callback is inert.

This is partial parity until Android's Kotlin activity automatically discovers ACTION_PROCESS_TEXT targets and handles their invocation/results. The runtime, application, and mobile host hand-off is present; no installed Android app or real third-party text processing was tested.

Focused Rust checks: 16 mounted selection cases, 15 context-menu cases, 4 platform service cases, and a successful `incular-mobile` host type check. No full workspace tests were run.


## Returning processed text to an editable field

The authored mounted-editor probe uses the real Flutter service with a
mock Android messenger. Its button sends the reversed emoji selection
as plain text, with the exact action ID and read-only flag. A writable
editor replaces the emoji with the reply and puts the caret after it.
A read-only editor stays unchanged. The Fuchsia target offers neither
this action nor the Android Share button.

Incular's mounted menu now offers the same host-provided actions.
The MobileEngine and window bridge pass a returned string through the
existing toolbar edit path. A reply to a read-only request cannot edit.
Unlike the pinned editor's unguarded async replacement, Incular rejects
a reply if focus, the controller, its editing revision, or the toolbar
presentation has changed. A canceled request leaves the toolbar visible;
an obsolete button or consumed result cannot rewrite a new field.
The runtime uses the actual Fuchsia platform for adaptive menu items,
not the Android shortcut family.

This checks the framework and mobile boundary, not the Android Activity:
automatic app discovery, invocation, and device results remain open.
The authored probe does not change upstream registration coverage.

Four pinned Android/Fuchsia probe variants, 40 focused Rust menu and
selection tests, and a focused `incular-mobile` type check passed.

## Discovery on Android

The original checks the toolbar's labels for each platform with a mocked
service, which the mounted regression above repeats. What kept it open was
the Activity side, and that exists now: `TextServices.kt` asks the package
manager for the `ACTION_PROCESS_TEXT` activities, opens the chosen one with
`startActivityForResult`, and hands its reply to the runtime. `:5882` is
therefore a match. The round trip through a real app on a phone is not
covered by a test.
