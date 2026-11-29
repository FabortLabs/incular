# Structured framework error messages

Pinned Flutter: `ab2912035e160d9cad6306df307576da6128ebdb`.

Four original `foundation/assertions_test.dart` registrations pass on the pinned Linux reference and the native implementation. An ErrorDescription displays its own text. A FlutterError built from plain text assigns summary level to the first line, information level to the rest, and preserves blank lines, including trailing blank lines, in the actual diagnostics tree. The message report renders the boxed details with the selected or default library, context and deferred supporting diagnostics. The short form preserves the library's case and does not call the information collector.

The native types feed the existing structured diagnostics renderer, including its text wrapping and property levels, rather than defining a separate formatter for the test fixture. All 27 focused native error and diagnostics tree tests passed. This comparison does not cover classifying arbitrary language exceptions, capturing live call stacks, console deduplication, or dispatch through a global error handler.
