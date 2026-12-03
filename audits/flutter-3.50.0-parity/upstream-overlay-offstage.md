# Overlay offstage entries, disposal and insertion validation

| Original line and registration in widgets/overlay_test.dart | Native test | Comparison |
| --- | --- | --- |
| 14 `OverlayEntry dispatches memory events` | `overlay_entry_allocation_has_one_create_and_one_explicit_dispose` | Debug allocation observation reports one creation and one explicit disposal for the same identity. A cloned handle neither creates a second event nor delays or repeats disposal. |
| 24 `OverflowEntries context contains Overlay` | `each_onstage_entry_builder_sees_its_actual_overlay_and_fills_the_surface` (paired difference) | Both builders see the same real Overlay in LTR and receive tight 800 × 600 constraints. Exactly two clean onstage entries paint in order at origin without offstage siblings. Incular's retained tree does not use Flutter's RenderTheater/RenderLimitedBox string format. |
| 106 `Offstage overlay` | `an_opaque_entry_keeps_lower_retained_entries_mounted_but_out_of_layout_and_input` (paired difference) | The two retained lower renders have no layout size and remain dirty for layout and paint, while the onstage entry has clean 800 × 600 geometry. The hidden entries receive no paint, semantics or hits. Removing the top lays out and paints the same retained middle element, clearing its dirty flags. Flutter's exact debug tree format remains distinct. |
| 788 `debugVerifyInsertPosition` | `invalid_overlay_anchors_leave_the_live_order_and_incoming_entry_untouched` (paired difference) | Detached anchors are rejected for both directions; detached anchors and otherwise live entries omitted from the rearrangement are rejected without consuming a candidate or changing mounted entries or paint order. Legal above and below insertions paint in order. An enum makes simultaneous above/below unrepresentable, and the typed MissingAnchor error differs from the two Dart diagnostic messages. |

All four unchanged pinned Flutter tests and all four focused native
comparisons passed. Native command:
`cargo test --locked --offline -j1 -p incular-runtime --test flutter350_overlay_offstage -- --test-threads=1`.

The exact :24 and :106 tests were rerun with the strengthened native assertions. The architectural differences are in the diagnostic presentation, not the checked layout, retained state or stage counts.
