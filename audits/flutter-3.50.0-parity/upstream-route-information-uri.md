# RouteInformation: full URI and legacy location
Pinned Flutter: `packages/flutter/test/widgets/router_test.dart` at
`ab2912035e160d9cad6306df307576da6128ebdb`.

| Upstream | Verified behavior |
| --- | --- |
| 1687, can produce correct uri from location | A rooted URI retains `/a`, both `abc` values in order, and `mno` as the fragment. A relative `1` has no scheme, authority, query, fragment, or added slash. |
| 1710, can produce correct location from uri | A bare `http://mydomain.com` retains exactly that URI while its legacy location is `/`. An absolute URI with a path, repeated query values, and a fragment returns that full URI and the authority-free legacy location. |

Incular exposes the serialized URI and legacy location directly as strings
rather than wrapping a Dart Uri. The new public `RouteInformation::from_uri`
and `with_uri_state` share the exact parser used by incoming platform messages.
The distinct named-route convenience constructor retains its leading-slash
normalization. A native regression also checks exact serialized and decoded
forms and a JSON round-trip with a non-null state payload.

Verification: two original pinned Flutter registrations, three focused
constructor tests, and thirteen incoming navigation regressions passed.
