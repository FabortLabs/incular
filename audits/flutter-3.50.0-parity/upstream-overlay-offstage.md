# Overlay offstage entries, disposal and insertion validation

| Original line and registration in widgets/overlay_test.dart | Native test | Comparison |
| --- | --- | --- |
| 14 `OverlayEntry dispatches memory events` | `overlay_entry_allocation_has_one_create_and_one_explicit_dispose` | Debug allocation observation reports one creation and one explicit disposal for the same identity. A cloned handle neither creates a second event nor delays or repeats disposal. |
| 24 `OverflowEntries context contains Overlay` | `each_onstage_entry_builder_sees_its_actual_overlay_and_fills_the_surface` (partial) | Each mounted builder resolves the same actual Overlay. Both entries paint in order at the full 800 × 600 bounds. Incular does not expose Flutter's internal RenderTheater/RenderLimitedBox diagnostic tree verbatim. |
| 106 `Offstage overlay` | `an_opaque_entry_keeps_lower_retained_entries_mounted_but_out_of_layout_and_input` (partial) | Two retained lower entries mount but do not lay out, paint, enter visible semantics or take a tap while covered. Removing the top reveals the same retained middle element. Flutter's internal exact debug tree format remains distinct. |
| 788 `debugVerifyInsertPosition` | `invalid_overlay_anchors_leave_the_live_order_and_incoming_entry_untouched` (partial) | Detached relative anchors and anchors omitted from the rearrangement are rejected without changing painted state or consuming the candidate. A legal anchor inserts normally. Rust's position enum prevents supplying both directions at once, so the Dart assertion and exact wording for that invalid call have no native runtime equivalent. |

All four unchanged pinned Flutter tests and all four focused native
comparisons passed. Native command:
`cargo test --locked --offline -j1 -p incular-runtime --test flutter350_overlay_offstage -- --test-threads=1`.
