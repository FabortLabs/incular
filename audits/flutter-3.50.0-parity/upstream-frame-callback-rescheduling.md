# Frame callback rescheduling diagnostics

Pinned Flutter 3.50.0 `widgets/binding_test.dart:776` passed.
The native companion attempts the invalid registration through the
real transient scheduler and checks its three diagnostic levels,
the corrective hint, the absence of an enqueued callback, and the
fact that its requested frame still runs.

An authored probe in each lane reschedules synchronously, rejects
the same option from an ensuing microtask, and records a failure
during the rescheduled callback. The framework report points to the
original submission rather than the nested resubmission. The next
callback still receives its frame. Incular records the Rust source
location, while Flutter supplies a full Dart registration stack.
Ten focused native tests passed.
