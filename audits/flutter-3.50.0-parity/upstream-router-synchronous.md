# Router: synchronous startup, back, and configuration
Pinned Flutter source: `packages/flutter/test/widgets/router_test.dart` and
`packages/flutter/lib/src/widgets/router.dart` at
`ab2912035e160d9cad6306df307576da6128ebdb`.

Incular evidence: `crates/incular-runtime/tests/flutter350_widgets_app_router_defaults.rs`.
Each route is asserted from the mounted runtime's text semantics, not merely
from the provider value or a delegate counter.

| Flutter registration | Result | Observed on both sides |
| --- | --- | --- |
| 19, synchronous startup and update | Match | Exactly one `initial` text on the first frame; publishing `update` removes `initial` and paints exactly one `update` on the next frame. |
| 193, synchronous pop | Match | The supplied root dispatcher reports handled before pumping the next frame; the route changes from `initial` to `popped`. |
| 234, provider without parser | Mismatch in diagnostic surface | Construction fails before mounting. Flutter raises an assertion with the specified provider/parser message; Incular returns a typed `RouterError::InvalidConfiguration` with its own message, tested verbatim. |
| 1662, explicit RouterConfig | Match | The exact configured provider, parser, delegate, and root dispatcher survive construction; the mounted delegate renders `text`. Incular asserts pointer identity for the first three and verifies that the external dispatcher is the one wired to the live delegate. |

The relative URI cases use Incular's platform URI constructor so the parser
sees the same unchanged `initial`, `update`, and `popped` that Flutter receives.
This is not a claim that Incular's separate named-location constructor, which
systematically adds a leading slash, behaves like Dart's `Uri.parse`.

Verification: five focused Incular tests and four unmodified pinned Flutter
tests passed. Asynchronous parsing and application, inherited parse
dependencies, and configuration replacement are separate cases.
