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
- :433 also pairs. A layout-required native instance does not publish
  a position when its zero-sized slot moves before creation. The
  separate legacy adapter now checks the exact imperative offset
  transport for :421 and :433, described below.
- The mounted commands for :52, :83 and :116 preserve geometry and
  direction, but the stock runtime host still does not provide Android
  texture or hybrid compositing. The opt-in Flutter-compatible binary
  adapter exercises the exact creation and fallback contracts below.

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

An unlaid or zero-sized mounted view gets no framework pointer;
the same ID gets Down and Up in its local coordinates once laid
out. The four Darwin originals instead exercise a global reject
callback; the direct comparison below supersedes the partial
normalized-pointer evidence. Normalized native events also
preserve the first finger’s full translated stream after cancelling
the second. The separate raw-packet comparison below pairs the
original multi-finger registration.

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

The nine selected legacy creation and capability originals
(:20, :52, :83, :116, :149, :160, :173, :184, :197) passed unchanged.
The native adapter encodes actual StandardMethodCodec `create` messages
on `flutter/platform_views`, preserving IDs, factory, direction, optional
position and encoded parameters. It now verifies:

- Texture creation including Virtual Display fallback returns a texture ID
  without requiring native view composition. It supplies dimensions but no
  hybrid setting.
- The surface request sets `hybridFallback`. It requires view composition
  only after the host's null fallback reply. A later capability change
  does not reinterpret an already returned result.
- Hybrid-only creation sets `hybrid`, omits dimensions, and requires a
  native view. A texture-only request never treats a null reply as success.
- An unregistered factory's platform error is preserved. Registering that
  factory then allows the original explicit ID and another ID to succeed.

Seven focused native creation tests and three neighboring gesture
transport tests passed. This is service transport parity against a
controllable host, as in the original fixtures. It is not evidence of
stock Android views, Android IME support or hybrid raster compositing.
Incular keeps the WGPU renderer and does not negotiate an alternate one.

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

The motion-event diagnostic (:681) now pairs through the
[Android motion packet formatter](upstream-android-view-motion-packets.md#pointer-and-motion-event-diagnostic-strings).
This is separate from native view composition negotiation.


## Imperative Android texture placement

Pinned :421 and :433 both passed unchanged. A persistent native legacy
adapter sends no offset before creation, then sends exactly
`offset` for ID 7 at top 20 and left 10 after successful creation.
An identical update does not send again. The test host rejects offset
messages to an uninstalled ID and checks that creating and moving ID 8
does not reset ID 7's offset cache. Closing ID 7 suppresses subsequent
moves without affecting ID 8. Hybrid views reject texture offsets and
dispose with the correct explicit flag. Twelve focused native transport
tests passed. This compares the boundary, not real Android view painting.

## Acknowledged Android texture size

The unchanged :300 resize original and the authored Android channel
probe both passed. The probe requests 500 × 500 on view ID 1, but its
host acknowledges 499.5 × 480.25. Both adapters return the acknowledged
size without modifying the first view or sharing its texture ID.

The native adapter checks the real StandardMethodCodec request and
reply, rejects malformed dimensions, and does not resize a hybrid,
uncreated or disposed view. Fourteen focused native transport tests
passed. This exposes the size available from the host, not a claim
about rendering the old texture during an asynchronous resize.
The authored probe adds no registration credit.

## Layout direction after Android creation

The original direction cases :377 and :399 both change direction before
creation. The authored pinned channel probe instead changes an already
created view from LTR to RTL twice, then back to LTR. In both texture and
legacy hybrid modes, the host receives exactly two `setDirection`
messages for ID 7, with values 1 and 0; ID 8 receives none.

The native adapter now forwards the runtime's live direction command
by the same ID, skips duplicates, and sends nothing for uncreated or
disposed IDs. All 15 focused native transport tests and the authored
Flutter probe passed. This does not add a registration or claim
stock Android compositor or IME support.


## Original multi-finger device packets

The unchanged pinned rendering original at :121 passed again.
The retained test now sends the same three engine-style packets,
rather than starting from already-converted pointer events. They
add, press and remove pointer 1 without Up; add, press and cancel
pointer 2; then add, move and remove pointer 1 without another
Down. Both contacts use the same device identity and the records
carry the original opaque embedder IDs.

All nine records reach Incular's mounted input pipeline without a
crash. A following fresh contact on the same device reaches the
same view as exact Down, Move and Up commands, at the expected local
positions and with the new pointer ID. This extra recovery control
is separate from the original's no-crash assertion. All 22 focused
host placement and packet delivery tests passed. The original
now pairs at the mounted framework boundary; actual Android
MotionEvent delivery and composition are not claimed.


## Original Darwin global touch rejection

All four unchanged pinned originals at :477, :509, :548 and :580
passed. They send a default in-bounds Down directly through the
global router, so the embedded view is not in the normal hit
path. UIKit and AppKit count zero rejection calls before layout
and one after layout for that same embedded view.

The mounted native fixture acknowledges creation, checks that the
render object needs layout, and sends the same missed Down through
the global fallback. It receives no command. After real layout the
same render and view produce one current-Darwin-gesture rejection;
application hit delivery and a point exactly on the exterior edge
produce none. The binary mock decodes the actual
`flutter/platform_views` `rejectGesture` call and requires the
map to contain only the view `id`, even when a retained command
also carries a nonzero embedder ID. The fallback now applies to
both Apple view kinds. The Android addressed-contact path still
does not send a rejection when it lacks a native Down identity.

These are four paired matches at the framework and mock-service
boundary. The new codec adapter does not claim stock UIKit or AppKit
integration, real native compositing, or a different renderer.

All 25 focused runtime tests and three Android codec-isolation tests
passed, including the existing rule that an unaddressed Android packet
cannot enqueue a contact rejection.
