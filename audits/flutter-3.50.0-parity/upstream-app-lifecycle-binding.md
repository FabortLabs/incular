# Application lifecycle, observers, and frame scheduling

The pinned Flutter 3.50.0 originals in `widgets/binding_test.dart`
(:422, :705, :759, and the observer error group at :843) passed on
the Linux reference harness. Their companions use the retained
`Runtime`, real Flutter lifecycle channel payloads, and real frames.

- The first host notification reports its own state without inventing
  past events. Later jumps report every intermediate state in order.
  Flutter's detached state can resume, unlike native process termination.
- Each state is applied to the scheduler before observer delivery. A
  failing observer emits a structured framework error and does not hide
  the notification from subsequent observers.
- Resumed and inactive admit ordinary frames. Moving from disabled to
  enabled requests a fresh frame. While paused, ordinary frame demand
  does not wake the host, but a forced frame and an explicitly reserved
  warm-up frame still work. A post-frame observer alone does not drive a
  frame, and it fires once during a warm-up while paused.
- Reset returns the Flutter lifecycle state to unknown and restores
  ordinary frame permission without a new notification. It does not
  override a separate native shutdown or suspension.

An authored two-root control leaves an ordinary redraw and deadline
pending while pausing one root. The other root remains eligible, and
the paused root catches up on resume instead of repeatedly waking the
host while unable to draw. The preexisting native lifecycle controls
are separate from the exact Flutter compatibility channel.

## Startup frame admission

Both pinned originals passed: `binding_cannot_schedule_frame_test.dart:11`
and `binding_frame_scheduling_test.dart:13`. In Flutter the binding exists
before a root is attached; resume and acquired semantics alone do
not register engine frame callbacks or request a frame. Attaching the
first widget installs the callbacks and schedules work.

Native construction is atomic with root attachment, so first-frame demand
is already present. It does not execute callbacks early. A detached
native view retains semantic demand without admitting a frame or
publishing semantics. The real resumed channel enables the first frame,
which executes a queued callback once at its actual frame timestamp and
publishes the root label. An ordinary mounted root also runs no callback
until the host admits its first frame. These are paired differences
in attachment and host callback wiring, not missing draw checks. All
eight native lifecycle tests passed.
