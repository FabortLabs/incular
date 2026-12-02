# Embedded view creation and placement at the host boundary

Ten unchanged pinned `services/platform_views_test.dart` originals
passed through the mock host. The corresponding native fixture is a
host-command consumer, not a real mobile view compositor.

- :300 and :421 pair at that boundary. Two mounted controllers create
  distinct instances using the original 100×100 and 200×300 sizes.
  Resizing the second to 500×500 edits only that host entry. Moving it
  to (10,20) reuses the acknowledged ID, with no rerender request to
  create either native view again. An unchanged frame sends nothing.
- :604 and :642 pair at the same boundary. Two layoutless UIKit-style
  instances acknowledge creation independently, even at zero size.
  Disposing the second leaves only the first installed and issues no
  redundant follow-up disposal. This does not test actual UIKit drawing.
- :433 is partial. A layout-required native instance does not publish
  a position when its zero-sized slot moves before creation. Its eventual
  create includes the first real placement. The portable API has no
  standalone imperative Android `setOffset` method.
- :52, :83, and :116 are partial. Create payloads preserve factory,
  identity, dimensions or layoutless creation, and both directions.
  They do not select Flutter's virtual-display or hybrid-composition
  modes. :149 and :160 remain reference-only: the supported Incular host
  capability is either no embedding or a view above the WGPU surface.
  Neither choice implements Android's texture-layer fallback policy.

All 52 focused native cases passed, including three new mounted-host
checks. No Android or iOS device or emulator is required for this
limited boundary comparison; it is not evidence of real host support.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream services/platform_views_test.dart \
  'Android create VD-fallback Android views' 'Android create HC-fallback Android views' \
  'Android create HC-only Android views' 'Android default view does not use view composition by default' \
  'Android default view does not use view composition in fallback mode'
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream services/platform_views_test.dart \
  'Android resize Android view' "Android set Android view's offset if view is created" \
  "Android doesn't set Android view's offset if view isn't created" \
  'iOS create iOS views' 'iOS dispose iOS view'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_platform_view_host_placement --test platform_views \
  --test flutter350_platform_view_hit_paths -- --test-threads=1
```

## Transparent semantics and native touch routing

Ten `rendering/platform_view_test.dart` originals passed. Native
projection pairs :52 and :619 at the framework boundary: the opaque
pointer target has its own transparent named-platform semantic leaf.
Explicitly dirtying the same leaf produces no outbound change.
Replacing the acknowledged controller ID, then projecting the
settled frame, sends exactly one changed leaf with its existing
accessibility identity and no removal or parent update. This does
not graft a real operating-system view's accessibility children.

The four Darwin before/after layout registrations are partial.
An unlaid or zero-sized mounted view gets no framework pointer;
the same ID gets Down and Up in its local coordinates once laid
out. Flutter's positive assertion uses a Darwin reject callback,
not the portable raw Pointer command. The multi-finger registration
is also partial: normalized native events preserve the first
finger's full translated stream after cancelling the second, but the
test does not replay Flutter's raw engine add/remove packet format.

The three explicit rejectGesture registrations (:635, :666, :707)
passed unchanged upstream and now pair at the typed host boundary.
Incular formerly dropped a losing view's buffered touch samples
without notifying the host. It now retains the opaque Down packet
embedder ID through conversion and the mounted gesture arena. A
Flutter-side winner sends one RejectGesture to the addressed host
view, with the original ID rather than the framework pointer or a
later sample's different ID. Another already accepted finger keeps
its own stream, a Down ID of zero sends nothing, and native
cancellation does not echo a rejection.

The end-to-end regressions send actual engine-style packets to mounted
competing drag recognizers and inspect the commands delivered to the
view host. Four rejection, thirteen packet-delivery, and twenty-six
converter/projection/primitive tests passed. This verifies framework
routing and a typed native command, not Android's separate binary
channel payload or OS MotionEvent tracker.

```sh
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_platform_view_host_placement -- --test-threads=1
```

## Remaining Android-specific service transport

The remaining eight pinned service registrations were executed
and passed. The three composition queries (:173, :184, :197)
distinguish default surface, surface falling back to hybrid, and
hybrid-only creation. The portable Incular host bridge has no
equivalent negotiation or native compositor, so none are paired.

The four service reject cases (:747, :779, :806, :832) now pair
through the actual StandardMethodCodec transport. A hybrid view sends
to `flutter/platform_views_2`; an expensive, texture, or surface view
sends to `flutter/platform_views`. Both use one `rejectGesture` method
with its addressed `id`, and an absent optional `gestureId` is omitted,
not encoded as null. The hybrid fixture also sends an actual typed
runtime RejectGesture command and verifies the value 999 reaches the
host. All four unchanged originals and three focused native transport
tests passed. A host that has already created the view chooses its
channel explicitly; the adapter does not negotiate composition or
change the runtime's renderer.

The motion-event diagnostic (:681) remains open: the portable Pointer
record carries local coordinates and phases, not the Android
MotionEvent envelope's timing, tool geometry, and nested diagnostics.
This is reference-run rather than credited as native coverage.
