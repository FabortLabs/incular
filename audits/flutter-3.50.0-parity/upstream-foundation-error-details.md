# Structured framework error messages

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`.

Four original `foundation/assertions_test.dart` registrations pass on the pinned Linux reference and the native implementation. An ErrorDescription displays its own text. A FlutterError built from plain text assigns summary level to the first line, information level to the rest, and preserves blank lines, including trailing blank lines, in the actual diagnostics tree. The message report renders the boxed details with the selected or default library, context and deferred supporting diagnostics. The short form preserves the library's case and does not call the information collector.

The native types feed the existing structured diagnostics renderer, including its text wrapping and property levels, rather than defining a separate formatter for the test fixture. All 27 focused native error and diagnostics tree tests passed. This comparison does not cover classifying arbitrary language exceptions, capturing live call stacks, console deduplication, or dispatch through a global error handler.

## Assertion stack attribution

The pinned raw traces from :341 and :372 are retained in the native diagnostic nodes. The first compares a single framework frame followed by caller code, which should not get a framework bug hint. The second compares two leading framework frames after language plumbing, which gets the hint before the stack. Attribution reads the unfiltered stack; display uses the existing stack filter. The first original is paired. The second is partial by design: the native hint sends Incular issues to FabortLabs rather than directing its users to Flutter's issue form. Both exact reference registrations and all 13 targeted native report/stack tests passed.

## Console reports

The console gives the first error a complete 100-column report, then summarizes subsequent reported errors without running the full report's supporting diagnostics. Forcing a full report and resetting the count both have focused controls. A supplied empty stack keeps its heading without a colon or frames. The actual original long trace retains all non-elided frames through frame 10, and its assertion heading preserves the quoted message. Ten focused native tests passed.

The four selected Flutter console registrations passed. The second registration named `Error reporting - NoSuchMethodError` actually throws ordinary strings and was paired, together with the empty and long-stack cases. The first registration has a real Dart NoSuchMethodError and remains reference-only; testing strings is not evidence for Dart's dynamic member exception classification.

## Assertion source coordinates and message ordering

The three exact located assertion registrations compare a short message, a 100-word message, and an assertion without a message. The native console receives structured source coordinates and a failed condition. Full reports place a supplied message before the source, wrap the long message into five lines, and retain filtered stack and supporting diagnostics. The next console report keeps only the unwrapped first message line, or the source and condition when there was no message. The Rust entry point can also capture the real caller's file, line and column. The pinned originals and all 14 focused native console/details tests passed; a language-specific assertion object is not required by the Rust API.

## Live stack capture

Both original `debugPrintStack` registrations passed on the pinned reference. The first native fixture captures a real Rust stack, writes its label first and caps it at seven frames without cutting a frame's source lines. The second captures a live caller during report construction, emits it through the actual throttled console sink, and checks the uppercase library header, context, exception, caller and separately collected information in order. Rust uses native symbols instead of pretending to have Dart stack frames.

All 16 focused native core tests passed. A separate neutral Foundation façade test passed with no default features, so applications can use these reporting APIs without a design-system dependency.

## Typed summaries and malformed diagnostic parts

Message strings and real typed input errors now retain exactly one ErrorSummary node, including its typed diagnostic value, rather than only presenting the message as unstructured text. The original summary registration compares the same two cases.

The Rust structured constructor reports empty, missing-leading-summary, and multiple-summary errors as typed results. It preserves and displays all supplied parts, including a misplaced summary and the order of duplicate summaries. The malformed original now pairs all four complete assertion reports, including their headers, line wrapping, duplicate summaries and footer. The native API returns a typed error rather than throwing a Dart assertion, and the bug-report link points to Incular, so this is a paired difference. Both original Flutter registrations and all 20 selected native core/façade tests passed.

The recheck of `:372` verifies each diagnostic property in order,
including the assertion label and summary, two spacers, the full
reporting hint, and the unchanged stack payload. The hint still points
to Incular rather than Flutter, which is recorded as a paired
difference. The user-origin control does not receive that hint. Three
unchanged Flutter originals and ten targeted native checks passed.
