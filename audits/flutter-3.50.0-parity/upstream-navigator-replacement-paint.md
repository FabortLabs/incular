# Paint and back during route replacement

The original Flutter `widgets/navigator_replacement_test.dart:11`
passes. It uses opaque pages with a slide from 25% of the page
height, a completed /a, and an in-flight /b after 10ms. Only /a
and /b are onstage at that point. Popping then returns to home;
neither former page remains visible.

The native test uses the same default PageRouteBuilder durations,
slide, stack, and 10ms check. Rather than listing route names,
it checks the actual paint commands for three distinguishable
colors. Before the fix the halfway frame painted all three pages
instead of just /a and /b. A settled, opaque outgoing replacement
now continues to cover older pages while still presented. Its
stack slot stays valid even when an older nonretained route is
unmounted. A translucent outgoing page does not hide earlier
paint, and after Back the replaced page does not reappear.

All 20 focused native cases passed, including the original
comparison, the extra nonretained and translucent controls,
return painting, immediate removal, route results and focus
policy. Only the original registration adds to the ledger.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/navigator_replacement_test.dart 'Back during pushReplacement'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_navigator_return_paint --test flutter350_navigator_remove_scene \
  --test flutter350_navigator_route_result -- --test-threads=1
```
