# A selectable inline link activates on a click, not a drag

Pinned Flutter authored fixture: `reference-probes/test/selectable_span_claim_test.dart` against `ab2912035e160d9cad6306df307576da6128ebdb`. It passed and is not an original registration.

The Rust mount uses a real literal-glyph mouse hit, an inline Tap recognizer and its enclosing SelectableRegion. A click sends the link callback once and leaves the region without a selected range. A second press moved from byte 1 to byte 10 does not activate the link again; it selects “ink other” in directed range 1–10. Before the fix the enclosing region received no drag and selected nothing.

The region now competes in the same mouse gesture arena. It defers selection and focus while the link can win the tap, and uses the original press location only when dragging wins. Touch word selection keeps its existing horizontal arena participant.

Focused native suites passed: 46 inline selection cases, 5 paragraph gesture cases, and 16 selection handle/scroll cases. No full workspace tests were run.
