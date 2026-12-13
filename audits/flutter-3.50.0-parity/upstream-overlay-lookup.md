# Overlay lookup boundaries and diagnostics

`Overlay::maybe_of` and `Overlay::maybe_root_of` query the exact nearest and
furthest inherited owners without a build dependency, and stop at a lookup
boundary. `Overlay::of` and `Overlay::of_with_debug_context` return a typed
framework error instead of converting an absent owner to a panic. Diagnostics
carry distinct structured parts for the consuming widget and its element,
when supplied, and retain the normal Flutter summary, description and hint.

| Original line and registration in widgets/overlay_test.dart | Native test | Comparison |
| --- | --- | --- |
| 208 `of method calls getElementForInheritedWidgetOfExactType` | `maybe_of_reads_the_exact_provider_without_subscribing` | The native test uses the real retained context: no provider returns None, the exact Overlay is returned when present, and replacing that provider alone does not invalidate the consumer. |
| 864 `OverlayState.of() throws when called if an Overlay does not exist` | `a_missing_overlay_error_names_the_requiring_widget_and_context_with_a_hint` | The native error has five ordered parts, including the hint level, requiring Widget property and calling Element property. The requiring native descriptor is Text rather than Flutter's Container. |
| 1634 `LookupBoundary hides Overlay from Overlay.of` | `a_lookup_boundary_reports_the_hidden_overlay_rather_than_claiming_none_exists` | An actual enclosing Overlay exists, but both closest and root bounded lookups return none. The error identifies the hidden ancestor, requirement, hint and Builder context. |
| 1683 `LookupBoundary hides Overlay from debugCheckHasOverlay` | `the_debug_overlay_check_reports_the_ancestry_that_was_actually_searched` | The separate debug check reports the nearest fence, the Builder requirement, what an Overlay is for and how to provide it, plus the actual bounded ancestry. |
| 1975 `Overlay is not visible from sub-views` | `a_host_overlay_is_not_inherited_by_an_actual_auxiliary_view_request` | A real mounted ViewAnchor sees the enclosing Overlay and produces an auxiliary host request. Neither before nor inside the separately mounted View does Overlay lookup see the parent. Like Flutter's FakeView fixture, this uses a deterministic view host, not a physical OS window. |

An authored control checks three nested Overlay identities: root lookup stays
within the boundary and chooses the outermost of the two in that boundary.
All five exact Flutter originals passed. Native evidence:
`cargo test --locked --offline -j1 -p incular-runtime --test flutter350_overlay_lookup -- --test-threads=1`.
