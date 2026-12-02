# Two-dimensional primary controller selection

The unchanged pinned registration `widgets/two_dimensional_scroll_view_test.dart:130`
passed on Android, iOS, Fuchsia, Linux, macOS and Windows. The native
mounted comparison uses the same six platform policies, both main axes,
and all three primary settings: omitted, explicitly enabled, and
explicitly disabled.

The default adopts only a vertical primary controller under the three
default mobile policies. An explicit enable adopts the declared main axis
on every platform, an explicit disable never adopts, and the other axis
retains its independent controller. The tests move the adopted position
100 logical pixels and read both actual controller offsets and the correct
19,200 or 19,400 px bound. The selected scope is masked below the grid;
descendant scrollables cannot attach to it again.

An explicit controller on the other axis remains valid. An explicit
controller on the selected primary axis is rejected in debug mode before
mounting on both axes. Rust reports this invalid descriptor with a debug
panic rather than Flutter's captured AssertionError. The mounted parity
case is paired with this diagnostic-boundary difference.

An authored live control switches the main axis from vertical to
horizontal. It checks the same mounted element and position scope, the
original primary controller still at 100 px, and the new independent
vertical position at zero. This is extra coverage, not another upstream
registration. All 12 focused native position, policy and input tests passed.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_two_dimensional_primary --test flutter350_two_dimensional_positions \
  --test flutter350_two_dimensional_scroll_contact -- --test-threads=1
```
