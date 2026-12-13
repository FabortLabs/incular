# ListView.custom defers nullable builders and honors their key map

The authored pinned Flutter and native checks build the real viewport
using a custom child delegate, not the simpler builder constructor.

- An omitted count does not call the source when constructing the
  widget or mounting its descriptor. The first layout calls 0–8 and
  reports an open ending. A jump to 600 resolves it at the first
  missing row, index 12, and publishes a maximum of 600.
- A declared count of 42 does not force 42 rows when the first missing
  child is index 4. Only 0–4 are requested, and the four rows give
  the 600-pixel viewport zero scroll range.
- Changing the order from 1,2,3 to 2,1,3 calls the delegate's key lookup.
  The original element for key 1 moves from y=0 to y=100 without
  being remounted.

Before the change, native construction read all indexes 0–12 for the
uncounted fixture. The list now shares the optional hint and nullable
builder path with SliverList. An application-supplied view-level index
lookup still takes precedence over the delegate's own lookup.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_list_view_custom_lazy_delegate -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe list_view_custom_lazy_delegate_test.dart
```
