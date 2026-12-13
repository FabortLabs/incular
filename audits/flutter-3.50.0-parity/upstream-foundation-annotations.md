# Foundation documentation metadata

All three exact pinned registrations in
`foundation/annotations_test.dart` pass. The public Incular foundation
values preserve the ordered category sections, image URL text, and
summary verbatim, including when created in constants. They borrow
their input and do not parse, normalize, or fetch anything.

The corresponding focused Rust checks pass, and the public façade
compiles without design-system features. This pairs the metadata value
constructors, not a Dart annotation parser or a rustdoc extension.
