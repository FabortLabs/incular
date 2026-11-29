# Semantic event maps

The three unchanged `widgets/semantics_event_test.dart` originals
passed on Flutter 3.50.0. The FocusSemanticEvent comparison pairs:
encoding with no node produces exactly a `focus` type and an
empty data map, with no `nodeId` field. The adjacent Incular test
also verifies an addressed focus request, which does carry the ID.

The custom TestSemanticsEvent registrations remain open. Flutter's
base event accepts arbitrary subtype data and has subtype-specific
debug diagnostics. Incular's transport currently exposes a closed
typed set of semantic events; testing the built-in variants does
not establish the custom subtype contract.
