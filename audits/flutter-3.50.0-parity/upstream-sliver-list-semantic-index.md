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
