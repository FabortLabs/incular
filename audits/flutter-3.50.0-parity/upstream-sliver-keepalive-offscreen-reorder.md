# SliverFillViewport keep-alive after moving a child offscreen

The first six unchanged `widgets/slivers_keepalive_test.dart`
registrations passed in Flutter and Incular. Each mounts one of
three viewport-filling children with zero cache, swaps the first
and third, and verifies which original state is disposed.

| Initial child | Outcome after moving to index 2 |
| --- | --- |
| Anonymous, keep-alive requested | Disposed |
| Anonymous, no keep-alive | Disposed |
| Global key, no keep-alive | Disposed |
| Global, unique, or value key with keep-alive | The same state and element are parked |

Child 1 is never built; child 2 mounts once and becomes the only
painted and accessible row. A parked child is not exposed to paint
or semantics. The native observer uses the real mounted state
destructor, not just matching widget names.

Previously the native static viewport looked for retained children
only at their old slots, disposing all three keyed variants. It
now resolves a kept child's new index from the supplied static
children. It constructs one key map only when there is a keyed
keep-alive candidate; no otherwise unrelated rows are built.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_sliver_keepalive_reorder -- --test-threads=1
```

Run the pinned reference runner with the six exact test names in
`upstream-dispositions.tsv`, at most five registrations per call.
