# SliverList retained key reordering and range updates

The unchanged Flutter registrations in `widgets/sliver_list_test.dart`
at lines 9, 61, 118, and 165 passed. The paired native runtime
tests use real display lists, an attached controller, and the child
delegate's key lookup, not a fixed-extent substitute.

| Line | Behavior |
| --- | --- |
| 9 | At 5,400 pixels, reversing all twenty keyed rows leaves pixels unchanged and paints keys 1 and 0. A subsequent jump to zero paints 19 and 18. |
| 61 | Replacing all keys at the same offset paints 118 and 119 without a bounce. Jumping to zero shows 100 and 101. |
| 118 | Deleting the final 300-pixel row clamps from 5,500 to 5,200 immediately, keeping the position attached and painting 17 and 18. |
| 165 | Reordering two keyed children with a fresh controller lays out and paints both in the new order. |

The native public `SliverChildBuilderDelegate` now supplies a
`find_child_index_callback` to `SliverList::delegate`. It is not called
on cold mount; rebuilding queries the old keys through the new
delegate. A finite natural-height list can now measure its
leading cache before a guessed content range consumes the requested
startup offset. A compatible rebuild retains that provisional scale
until it measures the new rows rather than snapping against the fallback.

A separate native resource control seeks to 3,000,000 pixels in a
20,000-row list without enumerating its skipped prefix. This is
a bounded-work check, not a claim about Flutter's callback count.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_sliver_list_keyed_relayout -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/sliver_list_test.dart \
  'SliverList reverse children (with keys)' 'SliverList replace children (with keys)' \
  'SliverList replace with shorter children list (with keys)' \
  'SliverList should layout first child in case of child reordering'
```
