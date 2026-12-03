# Flutter 3.50 allocation event dispatch

Exact `scheduler/ticker_test.dart:208` passed: a ticker produces one
create and one dispose event for the same identity, in that order.
Rust sends stable IDs rather than references, so listening does not
extend the lifetime of the observed object. The debug-enable default
also matches `foundation/memory_allocations_test.dart:172`; instrumentation
is disabled in Rust release builds.

The pinned foundation registrations :42, :62, :101, and :131 passed.
Rust reproduces listener add/remove/delivery, deferral of registrations
made during the current event, immediate skipping of a removed
registration, and continuing past two throwing observers in order.
These four are paired differences: Dart also checks mutable Image/Picture
SDK hook installation, and its error reporter aggregates structured
exceptions.
Rust catches observer panics, the standard panic hook reports each,
and the dispatch call returns the number of failures. Fresh native
checks and all four exact pinned registrations passed; the Image
observations below are the concrete publisher counterpart, not mutable
Dart SDK hooks.

## Notifier publishers

Pinned :176 passed. The two neutral notifier lifetimes now pair:
a ValueNotifier is observed immediately and ends when its final Rust
owner drops; a plain ChangeNotifier is observed on its first
listener and ends once on explicit disposal. Cloning the handle,
adding later listeners, or disposing a never-observed notifier
does not add events. The native image publisher is verified below
against the same observer lifecycle.

## Render-object and layer publishers

Pinned `rendering/memory_allocations_test.dart:23` pairs a real render
object and a compositor layer, each with one creation and one disposal
for its own stable identity. The Rust fixture further verifies that a
retained render object recolored during an update produces neither an
extra creation nor a disposal. The instrumentation is debug-only.

## Mounted State lifetime

Pinned `widgets/memory_allocations_test.dart:40` matches a managed
stateful widget: mounting creates a State event, updating its compatible
descriptor keeps that identity, and replacing the widget disposes it.
An immutable unmounted descriptor does not publish an event or retain
a mounted state's instrumentation.

Pinned :20 now has an actual retained publisher comparison. The
observed debug lifetime of an Element starts on mount, follows its
render identity through a GlobalKey move without a second allocation,
and ends once on its final removal. The real WidgetTree, FocusManager,
FocusScopeNode and RenderObject publishers also balance by identity
at teardown. The event lives in already out-of-line optional element
state and is allocated only when an observer exists. Production
elements have no new field.

This is a paired mismatch, not a copy of Dart's aggregate count.
Incular's WidgetTree owns the build and render pipeline roles, and
its highlight policy is not a separate allocation publisher. The exact
Flutter case and nine focused debug allocation, context and focus
checks passed. The adjacent memory-size test exposed older footprint
regressions: the unmodified parent already has a 200-byte Element
and 192-byte RenderKind against budgets of 160 and 128 bytes.
That is tracked separately from the allocation lifetime comparison.

## Explicit creation and disposal

The explicit debug disposal original
`foundation/debug_test.dart:87` now pairs. It emits one event for
the specified object identity even if no creation was reported.
ObjectAllocation can emit either event on demand without retaining
the observed object or emitting extra events when dropped.
ObjectLifetime still sends one automatic pair using the same event
path, and release storage remains empty.

The exact creation case (:69) passed and is paired with a metadata
difference. For the same inputs `library` and `class`, the native event
preserves the caller's label verbatim rather than inventing a Dart
package URI. It synchronously reports one creation with the supplied
class and the object's stable ID. Two objects with identical metadata
remain distinct, delivery follows dispatch order, and registering an
observer does not replay a creation previously issued without one.
Dropping the manual token does not publish disposal. All eight focused
native allocation checks passed.

## Focus allocation identities

Pinned `widgets/focus_manager_test.dart:2093,2100` passed. The native
`flutter350_focus_allocation_events` checks actual debug registry
delivery during construction and at final disposal. Manager and node
pairs carry the same identity, cloning a node does not publish a new
object, and a scope's internal manager and lazy focus handle do not
duplicate the public scope's lifecycle. Release structures omit these
debug-only fields. All three focused tests and the 12 focus-highlight
controls passed.

## Native decoded and GPU image ownership

The exact pinned :155 and :176 registrations passed. Real decoded images
now publish one identity on allocation and release it when the final
same-thread clone drops, while an observer is installed. Removing the
first of two listeners keeps the second working. Removing the last
listener prevents new images from allocating an event identity; installing
a new listener later does not generate a stale disposal. Release builds
carry neither the event record nor this image field.

For an actual Vulkan-rendered capture, a debug listener gets one
LayerGpuImage creation and one disposal with the same ID. Synchronous
pixel readback does not create another handle event. The renderer's
separate ownership counter also returns to zero. The event subscriber is
thread-local; these checks do not assert per-observer delivery across
worker-thread drops or driver memory retirement.

Incular does not register mutable Dart Image/Picture SDK callbacks or
produce Dart's picture lifecycle event count. The two cases record
interface differences. Nine focused native allocation tests passed.

## Native retained-record size budgets

The adjacent memory guards passed unchanged in their thresholds after
moving seldom-used fields out of the common records. On the same
64-bit Linux profile, Element shrank from 200 to 152 bytes (limit
160), and RenderKind from 192 to 120 bytes (limit 128).

Inherited-scope metadata is boxed only on the Elements that publish a
scope, and an update can reuse the box. RawScrollbar style is shared
out of line. A custom painter's erased operations, state and captured
callbacks share one allocation rather than being copied into every
render descriptor. The existing paint, repaint, inherited-context,
scrollbar, and allocation-lifetime checks all passed: 46 focused Rust
tests, including the two size guards. No extra Flutter registration
credit is assigned to this native performance repair.
