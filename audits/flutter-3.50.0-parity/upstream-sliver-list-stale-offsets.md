# SliverList after its old row offsets become invalid

The pinned `widgets/sliver_list_test.dart` registrations :188, :251, and
:307 and the corresponding mounted native interaction tests passed.

- Prepending a row after dragging to 800 pixels keeps that offset and
  paints exactly rows 15–18. Their top edges are 200, 250, 300, and 350;
  row 19 starts at 400 and does not paint. Dragging back shows the new
  leading row. Previously Incular used a default height of 48 for one
  unmeasured predecessor even though the measured rows agreed at 50.
  Rows started two pixels early and exposed an unintended strip of
  row 19. The keyed delegate now retains its measured uniform estimate
  across the edit. A mixed leading sample does not supply a uniform estimate.
- Swapping key 19 with key 3 preserves the 800-pixel position, replacing
  the last visible row with key 3.
- Removing the old layout prefix from a list at 900 pixels returns
  immediately to zero. The zero-height first child does not block layout
  of the two retained keyed rows, which start at 200 and 250 pixels.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_sliver_list_stale_offsets -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/sliver_list_test.dart \
  'SliverList should recalculate inaccurate layout offset case 1' 'SliverList should recalculate inaccurate layout offset case 2' \
  'SliverList should start to perform layout from the initial child when there is no valid offset'
```
