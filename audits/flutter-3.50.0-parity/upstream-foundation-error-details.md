# Structured framework error messages

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`.

Four original `foundation/assertions_test.dart` registrations pass on the pinned Linux reference and the native implementation. An ErrorDescription displays its own text. A FlutterError built from plain text assigns summary level to the first line, information level to the rest, and preserves blank lines, including trailing blank lines, in the actual diagnostics tree. The message report renders the boxed details with the selected or default library, context and deferred supporting diagnostics. The short form preserves the library's case and does not call the information collector.

The native types feed the existing structured diagnostics renderer, including its text wrapping and property levels, rather than defining a separate formatter for the test fixture. All 27 focused native error and diagnostics tree tests passed. This comparison does not cover classifying arbitrary language exceptions, capturing live call stacks, console deduplication, or dispatch through a global error handler.

## Assertion stack attribution

The pinned raw traces from :341 and :372 are retained in the native diagnostic nodes. The first compares a single framework frame followed by caller code, which should not get a framework bug hint. The second compares two leading framework frames after language plumbing, which gets the hint before the stack. Attribution reads the unfiltered stack; display uses the existing stack filter. The first original is paired. The second is partial by design: the native hint sends Incular issues to FabortLabs rather than directing its users to Flutter's issue form. Both exact reference registrations and all 13 targeted native report/stack tests passed.

## Console reports

The console gives the first error a complete 100-column report, then summarizes subsequent reported errors without running the full report's supporting diagnostics. Forcing a full report and resetting the count both have focused controls. A supplied empty stack keeps its heading without a colon or frames. The actual original long trace retains all non-elided frames through frame 10, and its assertion heading preserves the quoted message. Ten focused native tests passed.

The four selected Flutter console registrations passed. The second registration named `Error reporting - NoSuchMethodError` actually throws ordinary strings and was paired, together with the empty and long-stack cases. The first registration has a real Dart NoSuchMethodError and remains reference-only; testing strings is not evidence for Dart's dynamic member exception classification.
