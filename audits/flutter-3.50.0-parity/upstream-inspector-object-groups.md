# Widget inspector object references and groups

The five unchanged pinned Flutter 3.50.0 registrations
`widgets/widget_inspector_test.dart:382, :1694, :1700, :1716, :1747`
passed on Linux. The native registry pairs the underlying object
protocol, not a Dart VM service channel.

- A null ID resolves to no object and creates no reference.
- Adding the same actual object to multiple groups gives the same ID.
  Repeated registration in one group is idempotent. Distinct widget
  allocations, even with equal labels, have distinct IDs.
- Releasing an ID or a group keeps the remaining groups live. Wrong
  group and expired ID errors differ, and an unknown group is a no-op.
- Tracking does not own the app object. Dropping its last external
  owner runs its destructor immediately; an issued token then
  resolves to no live object until its final group is removed, at
  which point lookup reports an invalid ID.
- The Rust registry deliberately never recycles a token even after
  clearing all groups. Flutter's test-only reset restarts numbering.
  Native object lookup is typed and weak; Flutter's special treatment
  of primitive Dart scalars is not claimed.

Six focused native tests passed, including the extra stale-token
and registry-isolation control.

## Inspector project roots and URI paths

All seven unchanged registrations in the pinned
`widgets/widget_inspector_test.dart` project-root add/remove group passed
(:1623–:1683). The native API adds batches, retains earlier members, ignores
an empty later batch, deduplicates plain paths against file URIs, and
removes only requested roots. An unrelated removal is harmless.

Independent controls compare the actual URI paths produced by pinned
Dart with native results, including percent escape canonicalization,
Unicode, dot segments, relative paths, UNC and drive spellings, and
empty authorities. An explicitly empty list and an unconfigured
inspector have different classification defaults. Adding or removing a
root invalidates earlier decisions for both local and nonlocal sources.
Classification follows Flutter's literal path-prefix policy and is not
a permission or filesystem inspection check.

Twenty-four focused native tests passed across inspector roots, inspector
objects, URI serialization and platform route history. This slice
does not claim Dart creation metadata or selected-widget VM extensions.

## Creation location of a selected widget

Both pinned originals `widgets/widget_inspector_test.dart:2278, :3150`
passed with Flutter's creation tracking. Incular now exposes exact
application source file, line and column in live DevTools node details
when a widget opts in through `track_inspector_source()`. The native
fixture verifies three mounted Text nodes with consecutive line numbers,
equal nonzero columns and matching Rust call locations. The reported
source can be classified with the same project-root API.

Changing just the location on an otherwise identical retained widget
updates the inspected metadata without changing element, render, or
layout counters. Removing the annotation clears it. Preview-provided
source remains the fallback when the widget has no explicit location.
Builds without DevTools do not attach source metadata.

These pairs record an API and transport difference: Incular uses
opt-in Rust call sites and typed native node details, not Dart's
compiler-generated constructor names or VM service extension payload.
Fourteen focused tests passed with DevTools enabled, and nine project
root tests also passed with the default features.

## Inspector selection notifications

Pinned `widgets/widget_inspector_test.dart:3198, :3230` passed. With two
mounted text renders, candidate assignment, index changes, clearing all
state, choosing a render, and then choosing its distinct transparent
logical ancestor notify exactly once each (1–5). The fifth change keeps
the same effective render, but changes the logical element, so it is not
a duplicate. Native notifications are synchronous; no frame or layout
is required to project the identities.

Clearing only candidates leaves the selected render and element
unchanged without a notification. An out-of-range index clears the
projection. Removing the selected subtree makes its old IDs stop
resolving. Foreign runtimes cannot query or mutate another runtime's
selection. The native registry uses retained IDs instead of Dart
`RenderObject` references; the desktop picker and Dart VM transport
are separate layers.

Six focused native tests passed. :3230 is a recheck of an existing
entry, not additional credit.

## DevTools inspector deep links

Pinned widgets/widget_inspector_test.dart:6332 and :6343 passed. The
native builder preserves the inspector route, the connection endpoint
and the selected object reference as two independent parameters. The
diagnostic property keeps the human-readable description separate
from the typed URL in JSON. Three focused native tests passed, with an
additional control for nested URL escapes, spaces and Unicode. This
checks link construction and serialization, not a live Dart VM service
or an active DevTools session.

## Custom inspector serialization

Pinned widgets/widget_inspector_test.dart:6200 passed. A delegate adds
a callback marker and the real RenderFlex snapshot to a mounted
Column's serialized element. The nested render uses the same delegate
with zero child depth; an empty callback leaves default JSON unchanged.
The native snapshot also follows layout changes on the same retained
render ID, omits unmeasured geometry, and rejects stale and non-Flex
IDs. Eight focused native tests passed in the batch. Native size and
constraint property strings use Rust formatting.

## Application and framework creation sites

Pinned widgets/widget_inspector_test.dart:6248 and :6282 ran with
widget creation tracking enabled; :6310 ran with it disabled. The
actual application Text and the Padding generated by Container are
classified independently, without inheriting the other's source.
Changing project roots reclassifies the mounted Text immediately.
Unmounted elements do not retain a classification. A widget without
a recorded location is not local, and the non-DevTools build cannot
record one.

Flutter automatically records construction locations in tracked
builds. Incular requires a Rust call site to opt in explicitly via
the DevTools feature and widget tracking method. The two tracked
cases are paired differences; the disabled result matches. The
mounted-element query is debug-only. Selected native runs passed
with DevTools (15 cases) and without it (10 cases).

## Explicit selection and grouped disposal

The exact pinned inspector service registrations :3416, :3440 and
:3465 passed. The native group and ID operations preserve the same
object token while another group owns a reference and reject it after
the last removal. Disposing one ID does not disturb a second object
under the same group.

A native selection target now records the runtime that created it.
On a mounted view, selecting A's element, B's actual render object,
and then A through its grouped token emits exactly three synchronous
notifications. Re-selecting the same object is silent. A changed
selection clears stale overlay candidates; null and foreign targets
retain both selection and notification count. A live token for an
unmounted element stops selecting it, even if the caller still owns the
token target. Disposing the last group reports an unknown ID without
changing the selected live element.

These are paired differences: the native operations are typed local
calls rather than Dart VM extensions, and group references are weak.
The native tests do not claim Dart ToolEvent navigation messages.
All four runtime selection tests and six object-group tests passed.

## Live selected-widget roots

Seven unchanged pinned creation-tracking originals, :1972, :1991,
:2007, :2022, :2037, :2052 and :2067, passed. The first six are paired
transport differences. Incular classifies the currently selected
mounted element using its own opt-in Rust call site, not Dart's
serialized `createdByLocalProject` field. The native test uses an actual
absolute source call site and reclassifies the same selected Text as
the root list is reset, populated, given a bad prefix or suffix, supplied
as a file URI, or supplied with two candidates. Removing an unrelated
root changes nothing; URI removal of the matching plain root invalidates
the cached positive result. No element, render, rebuild or layout
changes are needed to classify the selection.

The generated framework child at :2067 is compared in
[generated framework source locations](#generated-framework-source-locations).

All five focused runtime selection tests passed with DevTools enabled.

## Serialized source for the selected element

All six pinned `ext.flutter.inspector.addPubRootDirectories` group
registrations :3740–:3843 passed. The native selected element snapshot
serializes its actual creation file, line and column, and emits
`createdByLocalProject: true` only for a matching root. The marker is
absent for mismatching roots, including extra prefixes or suffixes.
The exact file URI and a two-root combination both work. Selecting
generated Padding does not inherit its tracked child's marker or
creation location. All five focused DevTools selection tests passed.

The five root-path cases are paired differences: native callers use
typed root and selection operations and serialize a native snapshot;
there is no Dart VM extension transport. The generated framework
child case :3843 is compared in
[generated framework source locations](#generated-framework-source-locations).

## Reclassification of live selected nodes across source roots

Six unchanged pinned `widgets/widget_inspector_test.dart` direct-service
registrations (:2130, :2157, :2174, :2189, :2201 and :2221) passed
with creation tracking enabled. Seven focused native selection tests
passed with DevTools enabled. They check the selected object's actual
serialized JSON, not just raw path helpers: unrelated prefixes and
suffixes stay unmarked; adding a matching file URI marks the node;
consecutive adds keep previous roots; unrelated removal leaves the
mark; and removing the normalized matching root drops it immediately.

A separate test mounts a tracked parent and its RichParagraph child
from two real, separate source directories. Selecting each under
parent-only, child-only and combined roots checks both exact reported
filenames and independent local-project classification. The child does
not acquire its parent's classification. The native counterpart still
uses opt-in Rust call sites and an explicit RichParagraph under a
Builder, not a Dart compiler-instrumented RichText generated by Text
or the Flutter VM selection service. These are paired architecture
differences, not a claim of identical creation or VM protocols.

## Summary selection stays separate from the actual selection

Pinned `widgets/widget_inspector_test.dart:3079` passed with creation
tracking enabled. The summary has no selection when no project roots
are configured. With a matching root, it resolves to the nearest
local ancestor of the selected implementation widget. The ordinary
selection continues to identify the original widget.

The native runtime now gives the same projected behavior for a
mounted RichParagraph and its Builder from two separate source
directories. Adding or removing either root updates the summary's
actual creation metadata without moving the regular selection,
changing its render, emitting a selection event or doing layout.
A build without DevTools tracking returns the regular selection.
Eight tracked native tests and the one focused untracked test passed.
This is a paired architecture difference: Rust uses opted-in call
sites and retained IDs, not compiler-created Dart RichText and VM
object-group references.

## Weak references for mixed inspector values

All 26 selected Flutter test executions passed across five
registration sites (:254, :260, :267, :277 and :378). These include
eight value types, the Dart Record rejection, assigning and removing
weak-map values, absent keys, and a non-diagnosticable Alignment.

The native group registry round-trips the same nine value shapes
through one heterogeneous interface. Both groups resolve the same
live object; neither owns it, and after the caller drops it the
registry returns no object. Removing the last group retires the
token. All seven focused native tests passed.

The reference-data cases are paired differences. Flutter retains
primitive values directly and rejects records; Incular uses weak
Rust allocations for primitives too and accepts tuples. Flutter's
generic WeakMap value API and dynamic object-to-diagnostics conversion
have no corresponding native contract, so their three original
registrations are reference-only.

## Find the object that supplies a source location

Pinned `:1733` passed: an ordinary widget reference is returned
unchanged, while an Element reference resolves to its configuring
widget. Disposing the group invalidates both lookups.

Incular now reads that same distinction from real registered
references and the mounted tree. A widget or render reference keeps
its original identity; an Element reference yields its current
widget descriptor. The inspection changes neither build nor layout
counts. Foreign runtime targets and disposed tokens are rejected;
a retired local element has no descriptor. Native arena elements
are live handles rather than detached Dart Element objects, so the
original is recorded as a paired difference.

Nine focused native selection tests passed with DevTools enabled,
and the source lookup test also passed without that feature.

## Root changes through Inspector service extensions

Sixteen more unchanged Flutter registrations passed with creation
tracking enabled. They cover the compatibility payload with an extra
isolate field, direct root addition and removal, file URIs, invalid
prefixes and suffixes, repeated additions, unrelated removals, and a
selected RichText generated by the framework rather than by the
project whose Text configured it.

Four focused native tests rechecked the actual selected diagnostic
JSON for these predicates as roots changed on mounted nodes. A
Rust parent and child from separate source directories remain
independently classified; the child changes status only when its
own root matches. Neither layout nor builds are repeated. These
are paired differences: Incular uses typed operations with no
Dart VM isolate payload and explicit source sites.

## Programmatic selection retains the actual origin

Four pinned source-notification originals (:2382, :2397, :2413
and :2433) passed with creation tracking enabled. They select both
Elements and RenderObjects on either side of the project boundary
and verify the object passed to Dart inspection and its navigation
location.

The native fixture mounts a local Stack and a foreign RichParagraph
from two source directories. All four element/render combinations
notify once and resolve to the correct retained element, render,
file, line and column. Only the local component receives the
project marker. All ten focused native tests passed. The comparison
is paired with a transport difference: Rust exposes the retained
selection and its diagnostics, not a Dart VM navigation event.

## Generated framework source locations

Both unchanged pinned Flutter cases :2067 and :3843 passed. Their
framework-generated RichText reports its own source file rather
than the application's Text call site. Configuring only the app
root leaves the selected generated node unmarked; configuring the
framework root marks only the generated node. Both are marked once
both roots are configured.

The native fixture uses a real Padding created by Container lowering.
Before this fix it had no recorded creation location. Tracked generated
padding now reports the exact framework call site in
`incular-widgets/src/layout/container.rs` and remains distinct from
the tracked text below it. Reading and reclassifying either selected
node does not rebuild or lay out the view. The no-DevTools production
path does not store any provenance. This pairs both originals with an
interface and implementation difference: the native framework records
an explicitly tracked Rust location and serializes its typed inspector
selection, not a Dart compiler-created RichText or VM service result.

The missing-source assertion failed on the unchanged native parent.
All 11 DevTools selection cases, three adjacent Container focus
checks, and six no-DevTools selection cases passed after the fix.
