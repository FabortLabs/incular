# Composition callbacks on retained layers

Five exact pinned Flutter 3.50.0 layer originals passed. They cover
callback presence after registration, cancellation and detachment
from a parent, and actual notification for both a freshly built
scene and a clean retained one.

Incular's UI-thread subscriptions fire on retained scene publication,
even when the previous command buffer is reused. Observers receive
the original layer identity; dropping or cancelling a subscription
removes it, and a detached retained layer no longer contributes to
the previous ancestor's observer query. The observer pass skips
unobserved branches and does not dirty an otherwise clean scene.

All 26 focused native observer, topology, flatten reuse and
annotation tests passed. These are scene-publication observers,
not notifications that a GPU texture was presented to a screen.

## Detachment and observer lifetime

Five more pinned lifecycle registrations passed. In the three native
pairs, explicitly detaching a scene root notifies children before the
parent and preserves subscriptions for the next attachment; two observers
keep a branch observed until both are removed; and cancellation after
destroying the layer is safe. All 20 focused native observer and topology
regressions passed.

The native RAII subscription still treats double cancellation as
idempotent so explicit cancellation and scope drop compose safely.
A separate explicit-remover API covers Flutter's assertion contract
below. The native detachment fixture exercises the explicit root lifecycle,
not a window-system presentation event.

The mutation assertion at :898 now pairs on the read-only callback
contract. Flutter debug rejects attempts to remove, dispose, dirty or
alter the observed layer. Rust gives the callback a layer identity
rather than mutable access. The native test deliberately captures
an application-owned shared tree and attempts the equivalent seven
write routes, including disposal, republishing, reparenting, root
replacement and transform mutation. Each exclusive borrow is rejected
before any write, the hierarchy stays unchanged, and the next clean
publication still reuses its buffer and notifies the same observer.
The protection is always-on ownership, not Flutter's debug error type.

## Observer notification on attached branch removal

A pinned Flutter probe showed that removing a branch with an observer
from an attached parent notifies the removed branch before the parent.
The Rust callbacks now run in that order for actual branch detachment.
The native controls distinguish this from reordering, staging in an
unattached tree, and atomic reparenting between two attached parents.
Moving from an attached branch to an unattached parent notifies the
detached subtree; reconnecting and composing it resumes its existing
subscription. The initial native regressions failed before this fix.
All 44 focused native observer, topology, layer reuse and shader cases
passed. These are additional authored scenarios, not new paired credit
against the upstream manifest.

## Explicit Flutter removal

The pinned :978 and :986 cases and the observer-count neighbor passed.
An explicit remover now tracks the same lifetime as its retained parent
layer: its first call removes the callback, a second call against the
live layer returns a typed error, and a call after disposal succeeds.
This distinction survives weak registration pruning. Dropping a Flutter
remover alone keeps the callback registered. The native RAII API is
unchanged; both registrations observe scenes in their original order.
The two existing disposal and count dispositions do not add credit.
All seventeen focused observer and eleven topology cases passed.

## Nested follower coordinate lookup

Pinned `widgets/composited_transform_test.dart:388` passed. Its custom
engine layer calls the child render object's `globalToLocal` from
`addToScene`, below a follower nested under its own leader.

The native counterpart builds that leader/follower relationship in a
real retained LayerTree, with a further transformed container beneath
the follower and one actual picture. Its scene observer reads the live
published link and inverts the resulting coordinates. The inverse agrees
with the picture's actual world position on both rebuilt and clean
cached scenes, including after root movement. All 12 focused native
topology tests passed.

This is a paired API/timing difference: native observers run at
publication and consult a resolved link, rather than overriding a
Dart engine layer's scene emission and calling through a live render
object during it. No production code changed.
