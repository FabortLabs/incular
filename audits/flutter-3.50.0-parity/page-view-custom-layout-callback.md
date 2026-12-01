# PageView custom child delegate layout completion

In a 600-pixel vertical viewport with quarter-height pages and no
end padding, the pinned Flutter and native controls record the same
callback order with implicit caching disabled:

- At mount: build pages 0–3, then report `didFinishLayout(0, 3)`.
- After a 300-pixel jump: build only pages 4–5, then report `(2, 5)`.
- For an empty list: report `(0, 0)` without building a page.

Before this change, the native constructor retained the builder and
key lookup but never notified the delegate. It now routes the callback
through the same final-layout observer as a custom ListView.

With implicit caching enabled, both runtimes include cached pages
in the first completion range, `(0, 7)`. A subsequent jump that
does not change those retained pages is an intentional difference:
Flutter performs layout and repeats `(0, 7)`; Incular reuses the
layout, moves page 2 to y=0, and does not synthesize a layout callback.

These are authored controls, separate from the upstream tally and
from the finite maximum retained by the open-ended pager.

```sh
cargo test --locked -j1 -p incular-runtime --test flutter350_page_view_custom_layout_callback -- --test-threads=1
bash audits/flutter-3.50.0-parity/run-reference-linux.sh probe page_view_custom_layout_callback_test.dart
```
