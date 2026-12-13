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

## Apple platform variants

The distinct :9485 registration runs on iOS and macOS. Both original
variants passed. The counterpart uses the Apple policy and explicitly
requests visible handles, then taps and selects a word through the
mounted editor's word-selection entry point. Its own ScrollController
drives 20px, maximum extent, 150px, and zero. The two endpoints
independently track both-visible, either-visible, and both-hidden
states, while retaining the selection and focus.

The test measures the 75ms half-opacity in both directions, real paint
for one and two handles, and clamping at each viewport edge. It uses
neutral marker artwork rather than comparing Cupertino-specific
paint. Both native platform policies, the existing Android path,
and the adjacent right-aligned editor check pass. The two Apple
variants are one additional paired original registration.
