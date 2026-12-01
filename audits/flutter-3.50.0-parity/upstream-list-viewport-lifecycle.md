# ListView builder updates, padding, and short content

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

The exact mount and callback-count cases at :16 and :197 are tracked
separately. Their cold native baseline called 18 builders, compared to
9 for the 100-pixel rows and 4 for the 220-pixel rows in Flutter.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/list_view_viewporting_test.dart \
  'ListView mount/dismount smoke test' 'ListView reinvoke builders' 'ListView reinvoke builders' \
  'ListView padding' 'ListView underflow extents'
cargo test --locked --offline -j1 -p incular-runtime --test flutter350_list_viewport_lifecycle -- --test-threads=1
```
