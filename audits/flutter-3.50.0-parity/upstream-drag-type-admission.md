# Drag payload admission across contexts and heterogeneous values

All four unchanged registrations in `widgets/draggable_test.dart`
(:2441, :3422, :3458 and :3495) passed.

- **2441:** two consecutive real pointer drags each pass through the
  translucent incompatible upper target, deliver the same original
  payload identity exactly once to the lower target, and report
  feedback origin (358, 57). The higher target receives neither an
  admission callback nor a drop. Feedback and hover state clear before
  the second gesture.
- **3422 and 3458:** the same integer is accepted by the broader
  destination or a destination applying an integer predicate to an
  erased source value. A float is rejected by the latter. Flutter
  uses Dart's implicit subtype and runtime data checks. Rust uses an
  explicitly shared context and `Rc<dyn Any>` only where the app wants
  heterogeneous payloads; the ordinary context remains typed. These
  are recorded as API differences, not drop failures.
- **3495:** an empty payload reaches optional admission as `None`;
  no typed drop callback runs. The feedback still starts and is
  removed normally after pointer release.

All 15 focused native drag admission and overlapping-target tests passed.
