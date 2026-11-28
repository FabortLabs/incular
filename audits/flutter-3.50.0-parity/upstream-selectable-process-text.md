# Selected-text processing actions

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `widgets/selectable_region_test.dart:5882`. All six originals passed. Flutter's test mocks native discovery; only Android receives the two action labels.

The mounted Incular regression confirms those labels appear in their supplied order only on native Android after a long press selects “are”. Choosing a button queues the exact plain text and action identifier with read-only set to true. The toolbar stays mounted until successful completion, failures do not close it, successful completion hides it and its handles without changing the selection, and an obsolete callback is inert.

This is partial parity until Android's Kotlin activity automatically discovers ACTION_PROCESS_TEXT targets and handles their invocation/results. The runtime, application, and mobile host hand-off is present; no installed Android app or real third-party text processing was tested.

Focused Rust checks: 16 mounted selection cases, 15 context-menu cases, 4 platform service cases, and a successful `incular-mobile` host type check. No full workspace tests were run.
