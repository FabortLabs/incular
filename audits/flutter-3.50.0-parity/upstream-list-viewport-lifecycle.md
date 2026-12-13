# ListView builder updates, cold materialization, padding, and short content

The pinned Flutter run passed the original fixtures, including both
registrations named `ListView reinvoke builders`.

- At :253, replacing the item builder updates the painted color from
  blue to green without any old blue rectangle remaining.
- At :292, leading padding offsets the first child's origin to (7, 3).
  The child requests width 500, but vertical-list cross constraints
  make it 788 pixels wide inside an 800-pixel viewport.
- At :319, three 100-pixel rows occupy exactly 300 pixels of content in a
  600-pixel viewport. Minimum and maximum scroll offsets both remain
  zero. This is a partial match: the separate exact Flutter
  RenderSliverList debug-tree string was not reproduced by this test.

- At :16, a fresh mount and a remount each call exactly builders 0–8
  for the 100-pixel rows. The detached frame calls none.
- At :197, the new and replacement delegates each call exactly
  builders 0–3 for the 220-pixel rows, and all four slots remain mounted.

Both cases previously called 18 builders on cold mount because the
viewport applied its 48-pixel guess to the whole cache before measuring
any row. At logical zero, an open-ended variable list now measures the
first extant row before placing the cache window. A shorter first row
does not lower the estimate until another measured row agrees, guarding
against unbounded speculative calls after a collapsed or very short
first row. The authored pinned short-row probe and its native counterpart
both fill the same 850-pixel cache with 85 ten-pixel rows. Nonzero starts
with variable rows are [verified separately](upstream-list-viewport-initial-offset.md).
Fixed extents and separators use their own strategies.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/list_view_viewporting_test.dart \
  'ListView mount/dismount smoke test' 'ListView reinvoke builders' 'ListView reinvoke builders' \
  'ListView padding' 'ListView underflow extents'
cargo test --locked --offline -j1 -p incular-runtime --test flutter350_list_viewport_lifecycle -- --test-threads=1
```

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe list_view_cold_short_rows_test.dart
```


## Underfilled list rows and layer ownership

The unchanged pinned `:319` fixture passed. The mounted native ListView
also lays out three height-only Containers at offsets 0, 100, and 200,
with 300 pixels of content in the 600-pixel viewport and no scroll range.
Its retained diagnostics report exactly live laid-out indices 0–2,
no parked children, and a 250-pixel extra cache budget (850 pixels
including the viewport). Each keyed row has the same parent and no
independent compositing layer. Flutter's default delegate inserts
a RenderRepaintBoundary with an OffsetLayer for each row and reports
Dart-specific tree and repaint statistics. That explicit structural
difference is recorded as paired-mismatch, not a geometry regression.
Fourteen focused native list and repaint-layer tests passed.

## Opt-in repaint isolation

The authored pinned Flutter probe checks its default, explicit true,
and explicit false. The default and explicit true give each row its
own retained layer: invalidating the first row changes paint counts
from [1, 1] to [2, 1], with both layers preserved. With false both
rows share their enclosing paint scope and the counts become [2, 2].

Incular's built-in ListViews now accept `add_repaint_boundaries(true)`.
The mounted fixed-extent builder preserves both layers, records the
two actual painted rectangles, and changes the same counters from
[1, 1] to [2, 1]. A typed static list keeps all three globally keyed
elements, their layers and their new y offsets across a reorder. The
nullable separated builder wraps items and already-requested separators
without materializing a missing item; explicit custom delegates still
control their own wrapping. Keyboard paging retains the focused row
inside the cache and releases it on eviction in either mode.

All 13 focused native tests and the authored Flutter probe passed.
This leaves the default ListView underflow comparison a difference:
Incular keeps shared layers by default. There is no additional original
registration credit. Docs lint and type checks could not start because
Biome and TypeScript are not installed in this checkout.
