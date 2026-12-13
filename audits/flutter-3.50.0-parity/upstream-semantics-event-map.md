# Semantic event maps

The three unchanged `widgets/semantics_event_test.dart` originals
passed on Flutter 3.50.0. The FocusSemanticEvent comparison pairs:
encoding with no node produces exactly a `focus` type and an
empty data map, with no `nodeId` field. The adjacent Incular test
also verifies an addressed focus request, which does carry the ID.

## Custom event diagnostics and delivery

The exact custom originals at :9 and :18 now also pair. A Rust
CustomSemanticsEvent separates the wire type from the diagnostic
name. The same four optional field combinations print exactly as
Flutter does, sorting present keys and leaving text unquoted. The
event map omits nodeId when none is supplied and places it beside
the unchanged type and data for node 123. The native test encodes,
decodes and sends the data through flutter/accessibility, not just
through an isolated map builder. An absent node sends nothing.

An authored Flutter control and native test also replace a nested
field without changing insertion order, preserve integer keys and
null values, and distinguish UTF-16 diagnostic sort order from UTF-8
order. Nine focused platform tests passed. Custom events are intended
for a compatible embedder; this does not add native OS support for
arbitrary event names.
