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

## Visible reordering and removal

The pinned upstream tests at lines 286, 319, and 357 pass unchanged. The
native cases exercise the same visible reorder sequences in a fraction-0.1
`SliverFillViewport` and a naturally sized `SliverList`, and the same visible
child removal. They check actual paint order after each update, stable element
identity and a single mount for each surviving key, disposal of unkeyed state
on a slot change, and disposal of the removed key without losing the other
one. All nine tests in the focused runtime target pass.

## Repeated offscreen swaps

The two unchanged upstream sequences at lines 156 and 200 and the
matching native runtime sequences pass. After each swap the tests check
the currently painted and exposed child, whether previously mounted
keys are still live, and when the unkeyed child is disposed. Across the
final swap both originally mounted GlobalKeys survive in case one; case
two disposes the non-retained UniqueKey while preserving the retained
GlobalKey. Each of the three children mounts exactly once.

## Lazy viewport delegate and global key ownership

The pinned upstream registration at line 243 also passes unchanged.
The native counterpart uses `SliverFillViewport::delegate`, the
`SliverChildBuilderDelegate` index callback and mounted automatic
keep-alive clients. The same four reorders retain the original UniqueKey
element while it leaves and returns to the viewport; the non-retained
GlobalKey and the unkeyed client both dispose. Before the fix, mounting
the non-retained global child failed because the wrapper and its descendant
both carried the same GlobalKey. Like Flutter's local salted wrapper key,
Incular's wrapper now uses a local alias and supplies the original key
to index callbacks. The added retained-GlobalKey variant verifies that
the real global child retains its element without exposing its
offscreen state to paint or semantics.

All 12 original registrations in this upstream file are now paired.
The 13 keep-alive reorder, 9 adjacent automatic keep-alive, and 1 custom
lazy page runtime tests pass.
