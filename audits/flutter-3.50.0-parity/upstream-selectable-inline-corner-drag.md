# Backward drag starts and ends at exact mixed-paragraph corners

Reference: Flutter `ab2912035e160d9cad6306df307576da6128ebdb`, `widgets/selectable_region_test.dart:6810`. The original passes on all six target platforms.

The mounted Incular case uses the same five rows with an inline numbered prefix. It starts at the last paragraph's exact bottom-right and drags to the first paragraph's exact top-left. Before the fix the first inline prefix had no retained range and “1. ” was missing from the selected string. The outer paragraph received the hit, but its nearest literal fragment started after the inline widget. A character drag now resolves an outer boundary to the registered edge child before clamping to literal text. All ten paragraph ranges are backward and complete, and the clipboard-ready string contains all five prefixes.

The native inline and handle suites passed 46 and 12 tests. No full workspace tests were run.

## Half-open hit-test regression, rechecked December 2

The unchanged Flutter regression passed again on all six variants. At
the same bottom-right coordinate, Incular's ordinary paragraph hit
correctly returns no target: the right and bottom boundaries are
half-open. The surrounding Flutter region still receives the press
through its translucent detector; Incular previously never captured the
mouse. Incular now uses the mounted region's pointer annotation to
start a selection even when no paragraph is hit, then ranks its enabled
members in view coordinates. Ordinary hits stay half-open, and another
opaque hit is not replaced. The native regression asserts the ordinary
miss as well as all ten reversed ranges and the complete copied text.
The 53 focused selection and inline scaling tests passed.
