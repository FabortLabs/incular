# Services: opt-in delta text-input channel

All five exact `services/delta_text_input_test.dart` registrations
passed on pinned Flutter 3.50.0. The native tests pair `:29` through a
real encoded `TextInput.setClient` and `TextInputClient.updateEditingStateWithDeltas`
round trip at the embedder boundary. Existing text-input configuration
fields are retained and `enableDeltaModel` is set only for an explicit
`FlutterDeltaTextInputConnection`.

The `:65`, `:115`, `:161` and `:214` controls use each original invalid
payload on its own and after a valid prefix. Rust reports the failing
selection, replacement or composing field and its delta index; no part
of either batch is delivered. Each is a paired diagnostic difference:
Flutter's debug assertion includes the editing text, while Rust's typed
error omits it. Stale-client and
non-delta method messages do not invoke the callback, and the Flutter
test-only wildcard ID is ignored in release builds.

Seven focused Rust tests passed. This is an opt-in API for a Flutter
protocol embedder, not a change to the default winit, Android, iOS, or
Web IME path.

The supplementary pinned Unicode probe replaces an emoji with a
two-scalar accent, preserves the reversed selection and composing
range, then clears composition in a metadata-only delta. The encoded
native batch preserves direction and affinity on the wire and maps the
same selection and composition to UTF-8 byte offsets for editing.
Dart can keep a lone surrogate after splitting the emoji; Incular
rejects the whole malformed batch. Neither Display nor Debug includes
the old text or replacement. This probe adds no original registration.
