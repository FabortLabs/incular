# Overlay single insertion and layout

| Original line and registration in widgets/overlay_test.dart | Native test | Comparison |
| --- | --- | --- |
| 215 `insert top` | `inserting_a_single_entry_on_top_builds_base_then_new_and_gives_new_the_hit` | The host builds Base then New, paints in that order, and the later widget receives the real pointer tap. The Base element is retained. |
| 265 `insert below` | `inserting_a_single_entry_below_builds_new_before_base_and_keeps_base_the_hit` | New builds and paints ahead of Base; only Base receives the overlapping tap and its mounted identity is unchanged. |
| 316 `insert above` | `inserting_above_an_entry_places_the_new_entry_between_base_and_top` | A relative insertion builds and paints Base, New, Top in order and leaves Top as the hit target. |
| 1304 `Can use Positioned within OverlayEntry` | `a_positioned_overlay_child_uses_parent_data_without_an_extra_offset` | An explicit entry builder returns Positioned; its actual text starts at exactly (145, 123) at nonzero size. |
| 2015 `Overlay does not crash at zero area` | `two_overlay_entries_mount_safely_in_a_zero_area_overlay` | Both neutral Text children mount, while the measured overlay has zero width and height and retains valid frame/tree invariants. |

A fixed child descriptor still uses the retained fast path. An explicit
`OverlayEntry::from_builder` opts into Flutter's builder behavior: the manual
host rebuilds existing and incoming entry descriptions in painter order while
preserving actual mounted elements. The original three insertion comparisons
failed before that path existed because only the incoming description rebuilt.
All five unchanged Flutter registrations passed. Native evidence is the
`flutter350_overlay_single_entry` target plus the focused batch-insertion and
entry-layout-order regressions.
