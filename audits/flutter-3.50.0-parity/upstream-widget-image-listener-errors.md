# Widget image stream listener identity and errors

The six unchanged registrations at `widgets/image_test.dart:467,512,
567,614,664,711` passed in the pinned reference. The native checks
deliver a real failure through a source completer and resolution
handoff, not a mock of the dispatch logic.

- **467, 512:** A listener on the source before resolution receives
  the unchanged typed failure and prevents an unhandled report.
  Without a listener, the failure is reported once, then replayed to
  a new listener without another report or a successful image.
- **567, 614:** Registering the same image callback without an error
  callback does not cancel the first error callback. Two registrations
  with the same tuple receive two separate notifications.
- **664, 711:** Tuple removal now uses the whole callback identity and
  error-reporting policy. Omitting the error callback cannot remove the
  matching image callback's registration; removing an exact duplicate
  removes only the earliest one.

The first five references additionally require the stack trace that the
provider reported with the error. `ImageStreamCompleter::fail_with_stack`
takes one, and it reaches the error listeners, a late listener's replay and
the unhandled-error reporter unchanged, so all six are matches. Incular's
own loaders report typed errors without a trace: Rust errors carry none.

Native controls cover a removed tuple's progress subscription,
reentrant removal during synchronous frame delivery, handoff report
suppression, and the existing dispatch-snapshot rule (cancelling from
one listener does not erase that published event from another).
