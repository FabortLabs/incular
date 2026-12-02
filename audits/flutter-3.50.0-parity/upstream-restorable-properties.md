# Restorable property types and editing controller

All eleven original registrations in `widgets/restorable_property_test.dart`
passed on pinned Flutter. For the dynamic registration at :61 the actual
reporter title was `RestorableProperty<dynamic> dispatches creation in constructor`.

- :70 and :134 now compare [the full mounted property set](#mounted-property-types-and-restart).
- :224 now compares [live rollback and empty defaults](#live-checkpoint-rollback).
- :10 now compares [registration-checked reads](#registration-checked-values).
  The legacy detached getter intentionally remains available for local state.
- :321 and :502 compare [assignment notifications and prior values](#assignment-notifications).
- :61 matches: a nullable date with default null reports exactly one
  creation and disposal with the same allocation identity. Clones and a
  rejected second dispose do not add lifetime events.
- :525, :544 and :561 now have native comparisons. Both ordinary and
  nullable enum properties reject a default, assignment or saved string
  outside the allowed set. They store only the stable names, preserve
  explicit null for the nullable form, and never overwrite a rejected
  checkpoint. Flutter asserts in the pinned debug tests; Rust reports
  typed errors. In a Flutter release build an unknown saved name instead
  decodes to the default. Incular reports the error in any build rather
  than silently using the fallback.
- :578 matches: a native test passes the values to functions requiring
  `Option<i64>` and `Option<f64>`, exercises 24 and 1.5, checks their
  exact persistent representations, and verifies explicit null.

The authored pinned test `restoration_text_controller_test.dart` uses
a mounted, registered editor property, stores `café 🌲`, and verifies
that live rollback replaces the controller without remounting its state.
Selection and composing ranges do not survive either live rollback or
relaunch. An empty checkpoint instead restores the original full value,
including its selection and composing range.

The native wrapper uses a separate text-only binding so the existing
native controller's explicit text-and-selection restoration is unchanged.
It persists the same string, does not request saves for selection or
composition edits, stops the previous controller from writing after
restoration and stops persistence across clones when disposed.
Thirty-six focused native tests passed across the new editor-property
fixture, bucket parity and restoration mixin.

The enum targets passed thirty focused native checks with the text and
restoration-mixin regressions. The no-default-features facade check passed.


The pinned authored date precision probe checks live microseconds, nullable
values and an actual relaunch. The saved values are 1234 and -2 milliseconds,
not microseconds; -1500 microseconds floors to -2 milliseconds before 1970.
The restored instants are 1234000 and -2000 microseconds. Incular retains the
same signed instants and explicit nulls in its native store. Its Rust value
does not carry Dart's local-time/UTC display flag. Thirteen focused date,
enum and editor tests passed together, as did the facade check.


## Registration-checked values

The unchanged :10 reference passed for primitive, nullable, date, enum,
editor and custom values. Native checked reads reject each equivalent
detached value, accept registered defaults or the restored checkpoint,
and reject both unregistered and disposed aliases. A mounted owner
without a persistence bucket can still register and use local values;
disabling persistence does not revoke access. Dropping a registry
revokes its registrations without deleting their previous checkpoints.
The editor test restores real text and verifies its already-issued
local controller survives an explicit property disposal.

This is paired with a language/API difference: Flutter asserts on its
ordinary getter in debug; the native opt-in getter returns a typed
lifecycle error in all builds. The existing local getter still works.
All 38 focused runtime tests and the app facade test passed.


## Mounted property types and restart

The exact pinned :70 and :134 tests passed. The native mounted fixtures
exercise all 16 values together: number (including an int-to-double
change), scalar primitives, dates, enums, nullable values, a real text
editing controller and a custom value. With no scope they verify typed
local values and mounted text/controller updates while the keyed
message and editor keep their identity. At restart they check that a
new Application loads the saved values before any frame and that the
first built and painted view uses the restored text.

The cases are paired with deliberate API differences: the Rust fixtures
declare explicitly keyed properties instead of a RestorationMixin class,
use a transparent serde value instead of a Dart subclass, and store UTC
epoch instants. The restart uses a shared in-memory persistence store,
not a disk or platform channel test. Both focused Rust cases passed.


## Live checkpoint rollback

The exact pinned :224 test passed. The native fixture saves all sixteen
edited values into real snapshot bytes, changes every field again, and
restores the previous snapshot while the message and editor stay mounted.
It verifies both widget identities, the mounted text and controller, and
all typed values. The replacement controller cannot be overwritten by
edits through the old handle. Rolling back next to an empty checkpoint
restores defaults, not the most recent live edits. A subsequent edit
writes only to the newly active checkpoint.

Unlike Flutter's test binding and RestorationMixin, the portable runtime
hands the saved scope to each live property explicitly; this is not an
application-global rollback hook or a transactional group API. A checked
native guard rejects a registry-owned property's transfer to a foreign
scope. Supplemental cases verify same-address restoration, explicit null,
invalid enum names, corrupt integer data, and disabled/disposed properties.
All 42 focused Rust tests passed.


## Assignment notifications

Both exact pinned registrations passed. Native subscriptions report
each of the same 16 individual changes synchronously and in order,
then stay silent when all the assignments are repeated. The mounted
text really changes to bar. The wrapped editor also forwards a
selection-only update without persisting the selection, follows the
new controller after rollback without a spurious update, and stops
forwarding after disposal. An ordinary subscription can be dropped
without changing the property.

The custom native hook sees the old value 55 before an observer sees
the new value 44; a repeated 44 calls neither hook nor observer. The
Rust API returns RAII subscriptions rather than Dart addListener
callbacks, and passes the hook to an assignment instead of requiring
a subclass override. The editor's previously issued handle remains a
local controller after disposal; it no longer notifies the property.
All 44 focused runtime tests passed.
