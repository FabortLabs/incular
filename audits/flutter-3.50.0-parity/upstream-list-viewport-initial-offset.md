# Open variable-extent ListView at a positive initial offset

The original `widgets/list_view_viewporting_test.dart:68` and `:140`
passed on the pinned Flutter revision. Their mounted native
counterparts verify the exact builder callback arrays:

| Axis | First frame | Jump to 600 and replace controller | Replace controller again |
| --- | --- | --- | --- |
| Vertical, initial 300 | 0–5 | 0–7 | 1–7 |
| Horizontal, initial 500 | 0–7 | 1–8 | 1–8 |

Both replacements inherit 600 pixels even though their newly supplied
controllers request the original initial offset. The vertical first
replacement calls row zero before evicting it; the second no longer
calls it.

Previously only the provisional zero-position pass selected row zero.
The real initial pixels were published before the viewport measured it,
so the next pass guessed the cache using 48-pixel rows. This caused
24 calls for the vertical fixture and 29 for the horizontal fixture,
including noncontiguous guesses. A near-start list now keeps its
leading measurement pending through those provisional layout passes
and uses it to locate the cache. Replacing a required open delegate
rebuilds its last cache once before relayout, reusing the same retained
window mechanism as the fixed-extent ListView.

An authored mixed-height fixture compares the actual screen bounds
of eight rows at a 270-pixel initial offset. An Incular-only resource
control demonstrates that an initial offset of 50,000 still avoids
walking the skipped prefix. That optimization is not claimed as a
Flutter callback-order match at arbitrary depths or for arbitrary
mixed-height prefixes.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_list_viewport_initial_offset --test flutter350_list_view_initial_offset_edges -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/list_view_viewporting_test.dart \
  'ListView vertical' 'ListView horizontal'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe list_view_mixed_initial_offset_test.dart
```
