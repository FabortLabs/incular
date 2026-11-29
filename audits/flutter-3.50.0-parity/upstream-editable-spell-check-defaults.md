# Editable spell check defaults and configuration validation

Pinned originals `widgets/editable_text_test.dart:16089,16112,16136,
16156,16189` all passed. A mounted Incular editor with no explicit
configuration stays off even when a native checker is installed.
An explicitly disabled configuration also stays off: it creates
no checker, queries no service, and publishes no suggestions.

An enabled configuration without a misspelling style previously
silently stayed off. The normal builder now asserts in debug builds,
with the pinned diagnostic, when that configuration is assigned
to an editor. The fallible builder also reports a typed error in
all builds. Having a style but neither a custom checker nor a
supported native checker still leaves the editor disabled.

Opting in with a style uses the host's default checker when supplied;
a custom checker takes precedence. Mounted controls exercise actual
native versus custom requests, per-editor service state, and suggestion
paint. Twenty focused runtime and widget tests passed, including
password-field suppression and spell-check toolbar behavior.
