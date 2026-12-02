# Flutter's semantic assertion generator

Both original registrations in
`semantics_tester_generate_test_semantics_expression_for_current_semantics_tree_test.dart`
passed on pinned Flutter: :57 generates the Dart assertion, and :99
checks the generated assertion against the mounted tree. The assertion
includes the list's ordering and implicit scrolling flag, the checked
and selected flags, tap and decrease actions, both alternate values,
and an RTL label with directional embedding marks.

These registrations test Flutter's own Dart `SemanticsTester` fixture,
not an application-facing widget contract. Incular has native semantic
assertions and tree inspection, but neither produces Dart
`TestSemantics` source nor consumes that generated Dart in a test.
These are reference-only results, not additional paired coverage.
