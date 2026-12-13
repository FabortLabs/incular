# ListView relayout after a child-list change

All six unchanged registrations in the pinned
`widgets/list_view_relayout_test.dart` passed. The native paired tests in
`flutter350_list_view_relayout.rs` measure the real layout, rendered output,
or attached position:

| Line | Behavior verified |
| --- | --- |
| 10 | The two nested shrink-wrapped lists are contiguous and lay out all six text children. |
| 25 | A newly appended 200-pixel row occupies the full cross axis and starts at y=100. |
| 52 | The content extent changes from 100 to 300 and then zero without replacing the attached position. |
| 82 | Removing rows from an overflowing list removes their laid-out children, including after clearing the list. |
| 116 | The two existing rows stay in place and the appended offscreen row issues no paint command. |
| 152 | A previously underfilled list gains exactly 100 pixels of scroll range on the same attached position. |

Reproduce the native side with:

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_list_view_relayout -- --test-threads=1
```

Run the pinned reference runner with the exact names listed for this source
in `upstream-dispositions.tsv` (at most five registrations per call).
