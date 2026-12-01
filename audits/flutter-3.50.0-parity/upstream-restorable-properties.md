# Restorable property types and editing controller

All eleven original registrations in `widgets/restorable_property_test.dart`
passed on pinned Flutter. For the dynamic registration at :61 the actual
reporter title was `RestorableProperty<dynamic> dispatches creation in constructor`.

- :70, :134 and :224 are partial. The native suite exercises a local editor
  without restoration enabled, persistence across relaunch, a live checkpoint
  replacement without remounting the field, and an empty rollback which
  restores the initial value. The Dart originals cover a larger combined
  fixture including multiple property types and a subclassed value.
  The native editor, enum and date cases test the types separately.
- :10 differs for access before registration. Creating an explicitly
  detached Incular property starts usable local state, rather than creating
  a restricted unregistered Flutter property.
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
