# Independent selection-handle visibility and fades

Reference: exact pinned `widgets/editable_text_test.dart:6979`, "text
selection handle visibility", passed. The neutral native counterpart
uses the same two-word document and 100-pixel single-line viewport.
It selects both words in turn and scrolls the actual editor viewport
through both-visible, start-only, end-only, and neither-visible states
without remounting or blurring it.

The editor determines endpoint visibility from the laid-out caret
position, with Flutter's half-pixel boundary allowance. Each painted
anchor is clamped to the viewport before being transformed back into
window coordinates. A hidden endpoint keeps its range identity; only
its independent 150 ms linear opacity changes. The native control
checks the retained on-screen coordinates, midpoint opacity on each
endpoint, and actual paint commands for two, one, and no visible
handles. It uses the pinned Flutter Ahem font.

The independent path is exposed through `EditableText::selection_handle_builder`.
It accepts neutral/custom artwork without auditing a design system.
Existing grouped overlay builders keep their layout contract; the
separate Cupertino-controls registration is not counted here. The
new check and 42 neighboring native tests passed.
