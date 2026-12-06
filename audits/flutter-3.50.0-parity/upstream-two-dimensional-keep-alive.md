# Automatic keep-alive in two-dimensional grids

All six pinned originals in `widgets/two_dimensional_viewport_test.dart`
passed unchanged. The first native builder test failed after valid
scrolling, at the assertion that the original live element was still
mounted. After the fix, builder and list cells that ask for keep-alive
park the same retained element and return it without remounting it.
Parked cells are not painted, hit tested or exposed to accessibility
semantics. Releasing the request evicts the parked cell even if the
viewport does not scroll again.

| Line | Native result |
| --- | --- |
| 216 | A builder cell starts without retention, is removed when scrolled away, and remains mounted on a subsequent trip after requesting keep-alive. It returns with the same identity and no new builder call. |
| 288 | A real tap toggles retention without changing the viewport's direct typed value 20. The visible, parked, and restored cell records agree with the original. |
| 390 | The builder opt-out discards the scrolled-away cell even with an active client request; returning mounts a new element. |
| 587 | An eager-list cell with an active request is retained by default and returns as the same element. Releasing the request while parked evicts it. |
| 655 | Real Runtime mouse input enters the eager cell, retains the same element through the scroll-away frame, and then releases the offscreen cell after the mouse exits. The unhovered cell is removed on the first scroll, as in the upstream fixture. |
| 718 | The eager-list opt-out discards the cell despite an active request and constructs a new element when the cell returns. |

The native focused editor check also verifies that parking retains the
input client, prevents invisible hit testing, and relinquishes the cell
after focus is cleared. This is an additional native check, not a paired
upstream registration. Explicit custom parent-data requests and
selection-driven retention are not covered by these registrations.
The separate [parked selection regression](upstream-scrollable-selection-mouse.md#retain-the-middle-of-a-selection-not-just-its-endpoints)
compares retention and hit testing for selected 2D cells.

Native targets: `flutter350_two_dimensional_keep_alive`,
`flutter350_two_dimensional_viewport_resize`,
`flutter350_two_dimensional_repaint_boundaries` and the Runtime
`flutter350_automatic_keep_alive` test, run offline with one Cargo job
and single-threaded test binaries.

The grouped-sliver focus test initially failed identically with and without
the 2D changes. Its separate correction is covered by the cross-axis editor
retention evidence.

The exact hover case is verified by the targeted Runtime
`flutter350_two_dimensional_hover_retention` test.

## Independent layout data and a live retention request

The unchanged :288 original passed again. With repaint boundaries
disabled in both fixtures, a valid first cell is evicted while its
control is unchecked. The newly mounted control then requests
retention after a real tap. The same checked control survives a
600 px trip away and back. Its native custom layout continues to
resolve child ID 20 and place the same 50 × 40 control at (20, 30).
A touch at the former visible location cannot activate the parked
control. All thirteen focused runtime retention tests passed.

The public `TwoDimensionalCellData` wrapper adds a separate typed value
to the viewport's direct cell record. For the unchanged :288 case, it
reports 20 and no keep-alive request before the tap, no cell after an
unretained trip, then 20 and an active request after the tap, while parked,
and after return. The same retained control and nested layout still behave
as before. The query does not build anything; parked offsets are absent
instead of reporting stale geometry. A type annotation under an
independent nested layout cannot be mistaken for the cell's parent data.
This pairs the observed behavior without requiring the Dart subclass
extension mechanism in Rust. The default delegate's repaint boundary
does not hide live typed data, and a descriptor replacement changes the
data without remounting its keyed contents.

## Explicit parent data without automatic wrapping

The [pinned authored probe](reference-probes/test/explicit_two_dimensional_keep_alive_test.dart)
uses a one-column viewport with 200 px cells, no cache padding and
no automatic keep-alive or repaint-boundary wrappers. An explicit
`KeepAlive` request issued while a cell is visible does not relayout
the viewport. The same cell stays mounted when moved 600 px out of
view, comes back unchanged, then parks again. Releasing the request
while parked unmounts it without changing the scroll offset. A
second run starts with the explicit request already set.

The native baseline lost the live-updated cell on the first scroll
away. The two-dimensional viewport now tracks explicit requests
separately from automatic and focus retention. A local change updates
the cached descriptor's parent data so a later scroll cannot restore
a stale request. The native comparison also checks that the parked
cell does not paint or publish its semantic label. The authored probe
does not add to the original registration count.

Both pinned variants and 29 focused native retention, layout, and
repaint-boundary checks passed.

Explicit retention also survives the native delegate's generated repaint
boundary. Previously the boundary dropped the explicit request, even
without custom cell data. Flutter's additional controls place a repaint
boundary inside the explicit parent-data widget and check the same
park-and-release sequence. The generated native boundary now forwards the
direct request, both for plain cells and for cells with typed data, with
automatic retention disabled. The exact :288 rerun, all four pinned
explicit variants, and 32 focused Rust checks passed.
