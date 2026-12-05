# Secondary click on an application-defined selectable

The authored `custom_selectable_surface_test.dart` probe mounts a neutral
Flutter SelectableRegion with a custom render selectable. It compares the
selection events caused by mouse input, not toolbar styling. At (432, 288),
secondary click gives the region primary keyboard focus. Linux, Windows,
Android and Fuchsia dispatch a character edge for each endpoint without an
intermediate Clear. On iOS and macOS it dispatches SelectWord instead.

After touch selects a word, the non-Apple policies preserve it at (355, 281).
The selection rectangle is local to the centered target. The right edge at
x = 380 is excluded from containment and collapses the selection rather than
preserving it. Apple still dispatches SelectWord on both hits.

Incular's mounted custom surface initially did not receive a secondary
tap-down and failed to gain focus. The focused regression sends the real
secondary button with metadata and verifies the platform policy, event
coordinates and selected text. Existing primary tap, drag, handle and
editor-menu tests cover the neighboring input paths. All 30 expanded
Flutter probes and 36 focused Rust tests passed.

This comparison covers a translated surface and leaves custom context-menu
presentation and rotated or projected selection bounds outside this result.
It does not add an original Flutter registration to the coverage ledger.
