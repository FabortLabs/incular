# Declarative page removal callbacks

All three original `widgets/navigator_on_did_remove_page_test.dart`
registrations pass. A declarative page-list replacement or shortening
does not notify the imperative callback. Popping a declarative page or
replacing it with a pushed route reports that page once, soon enough
for the application's page list to be updated before the animation
settles.

The native Navigator now exposes a typed callback with that scope.
It captures the most recent Page configuration at commit, including
the stable key, child, transition, presentation and focus policy;
reconciliation does not accidentally use the first configuration.
It invokes the callback outside the navigator state borrow, after
the route lifetime ends and before general navigation observers.
The mounted tests exercise two successive list replacements, both
imperative paths, the updated payload, actual paint after settling,
and reapplying the edited declarative list during the transition.

The pinned implementation does not call this callback for direct
`removeRoute` or the non-pop removes in `pushAndRemoveUntil`. Both
paths pass a separate authored Flutter probe and native controls.
A blocked pop or one handled by local history does not retire a
page. Clearing the callback leaves subsequent pops functional.
The three original registrations, not the extra controls, enter
the paired total.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream \
  widgets/navigator_on_did_remove_page_test.dart \
  'Page API will not call onDidRemovePage' 'pop calls onDidRemovePage' \
  'pushReplacement calls onDidRemovePage'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh \
  probe page_direct_removal_callbacks_test.dart
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_page_removal_callbacks --test flutter350_navigator_bulk_replace \
  --test flutter350_navigator_return_paint -- --test-threads=1
cargo test --locked --offline -j1 -p incular-navigation \
  --test flutter_navigator_observer_upstream_parity --test route_result -- --test-threads=1
```
