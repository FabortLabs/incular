# Restorable property types and editing controller

All eleven original registrations in `widgets/restorable_property_test.dart`
passed on pinned Flutter. For the dynamic registration at :61 the actual
reporter title was `RestorableProperty<dynamic> dispatches creation in constructor`.

- :70 and :134 now compare [the full mounted property set](#mounted-property-types-and-restart).
- :224 remains partial. Native tests exercise live checkpoint replacement
  without remounting the editor and an empty rollback to its initial value.
  They do not yet cover live rollback of the complete property set.
- :10 now compares [registration-checked reads](#registration-checked-values).
  The legacy detached getter intentionally remains available for local state.
- :321 and :502 remain partial. Native editing observers persist only when
  the text changes and native value signals suppress equal updates. This
  does not implement every Flutter property subclass or hook for its prior
  value.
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
