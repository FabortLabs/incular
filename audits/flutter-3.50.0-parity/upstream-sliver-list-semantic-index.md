# SliverList builder semantic index offset

The pinned `widgets/sliver_list_test.dart:367` passes with explicit
indexes 5, 6, and 7 on its three children. The mounted Incular counterpart
uses `SliverList::builder(...).semantic_index_offset(5)` and checks the
semantic nodes for “Tile 0” through “Tile 2” for the same indexes. Their
physical top edges remain 200, 250, and 300 pixels. Separators do not
receive a logical index. Existing delegate-supplied explicit indexes
remain authoritative instead of being shifted twice.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_sliver_list_semantic_index -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/sliver_list_test.dart \
  'SliverList.builder respects semanticIndexOffset'
```

## Explicitly skipped indexes

The authored pinned probe `sliver_delegate_optional_indexes_test.dart`
checks mounted semantic rows, including an index on the labeled row's
ancestor when Flutter uses separate nodes. An alternating builder callback
produces 0, no index, and 1. Disabling generated indexes leaves the first
two rows unindexed and keeps the third row's explicit index 42, for both
builder and list delegates. Incular previously restored indices using the
physical slot, creating a duplicate index 1 in the callback case. The
native `sliver_child_delegates` checks cover these sequences. Both suites
also exercise a custom ListView with 12 pixels of ambient MediaQuery
padding: that padding must not cause the viewport to restore the skipped
index through its internal per-row scope. This is supplemental evidence,
not another original registration.

## ListView constructor defaults and opt-out

Built-in static, builder, and separated ListViews generate indexes by
default. Turning off `add_semantic_indexes` suppresses generated indexes
but preserves explicitly annotated children (index 42 in the probes).
This does not change the delegate's own policy in `ListView::custom`.
Incular also checks optional builders and the typed builder entry point.
The original underflow comparison still differs in default repaint
ownership and renderer diagnostic shape; the semantic option alone
does not change its disposition.

`ListView.custom` does not infer the scroll owner's announced count
from a counted delegate. A mounted Flutter probe clears, supplies,
and clears the count again (none → 2 → none), keeping the first
visible index at 0. The native baseline announced all three rows in
the omitted case; it now leaves the total unset unless explicitly
provided. A built-in list still announces its declared count.
