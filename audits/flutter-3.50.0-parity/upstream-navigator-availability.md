# Mounted navigator availability notifications

The exact `routes_test.dart:2674` Flutter original and native counterpart
both deliver exactly one false notification for one unguarded initial
route. The native outlet bubbles it through actual mounted listeners
after a successful frame commit; the inner listener can consume it.
Additional cases exercise real Back with push/pop, quiet frames and
a synchronous listener that starts another navigation without seeing
a half-committed tree.

A retained PopScope that switches from allowing to blocking and back
changes the observed availability to true then false without adding a
route. Both the authored pinned Flutter probe and mounted native
counterpart verify the actual Back outcomes. Four direct tests and
eleven mounted PopScope and nested Back controls passed.

## Legacy asynchronous WillPopScope

Pinned `routes_test.dart:2705` and the mounted native comparison both
emit exactly false, then true during the first committed frame of a
sole guarded route. A quiet frame does not repeat the notifications,
and registration does not invoke the guard.

The authored Flutter probes and focused Rust tests also compare
ordered async vetoes. A first callback can wait across frames, decline
the pop and prevent a later callback from running. On approval, a
permitted second callback runs and the mounted route receives the
original typed result. A newer route is never popped by the old
pending approval. In the host path a higher-priority listener can
consume Back without starting that old callback at all.
A legacy rejection does not invoke the modern PopScope callback.
When the legacy callback approves but PopScope still blocks, the
mount reports that later veto once.

The native host does not exit while the answer is pending. On a sole
route, denial consumes the original Back; approval can bubble to the
host once the answer is available. The Flutter channel mock similarly
waits before replying or issuing its host fallback. A mounted named
inner route can defer Back; its approval bubbles to the named parent
and does not exit the host when the parent consumes it. These checks
exercise a mounted runtime and mock platform messaging, not a
physical Android gesture. The synchronous Rust `maybe_pop` cannot wait
for a legacy veto; the async counterpart and host path can.

The unchanged original, three authored pinned probes, and 35 focused
Rust tests passed. The Android Rust shell cross-checked for
`aarch64-linux-android` with NDK r27c; the Kotlin shell compiled against
API 35 and exposes the matching deferred-host callback descriptor.

### Updating retained legacy scopes

An authored pinned Flutter probe removes and reinstalls the veto
while keeping the same child element. After the initial false/true
pair, notifications report false when the callback is removed and
true when it returns. Back only enters the callback when installed.

The mounted native counterpart checks the same notification sequence,
the same child element, and both Back outcomes. Rebuilding an
existing scope with the same callback no longer moves it behind its
child's callback in registration order. A superseding navigation
also releases the old pending future without requiring it to wake.
All 40 focused native tests passed; this adds no original credit.
