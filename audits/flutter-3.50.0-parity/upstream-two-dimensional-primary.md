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

## Animated handoff with an outgoing grid

An authored Flutter probe passed with either child order in AnimatedSwitcher.
The outgoing grid stays on its vertical 120 px and horizontal 61 px
positions while the incoming grid starts at zero. Both vertical positions
are attached until the outgoing child finishes fading. Jumping the
incoming position to 220 px does not move the outgoing grid.

Before the native fix, laying out the incoming grid first failed with
`DuplicateScrollAttachment`. Incular's retained single-writer controller
now takes the same handoff path as a one-dimensional viewport. Only the
outgoing primary axis gets a private snapshot, leaving its orthogonal
lease and pixels intact. The incoming grid receives the live primary
controller at its existing 120 px rather than Flutter's fresh zero;
from then on it can move to 220 px without moving the outgoing grid.
After the transition both private leases are released. The authored
comparison adds no upstream registration credit. Four focused native
targets passed 14 tests, including the one-dimensional sheet handoff.
