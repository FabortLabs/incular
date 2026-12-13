# Basic semantic attributes and role boundaries

Five exact pinned `widgets/basic_test.dart` registrations passed:

- **342:** attributed label, value and hint retain their own ranges and
  annotation type, including en-MX on the value. The existing runtime
  integration test also verifies the mobile projection and that replacing
  metadata with plain strings clears the attributes in place.
- **412, 429, 489, 523:** nesting a text field, link, image or keyboard-key
  annotation under an explicit Dialog does not replace or absorb the
  original role. A separate child node retains the annotation.

Native: `flutter350_semantics_role_boundaries` and
`flutter350_attributed_semantics` (six passed). No production changes
were needed; other semantic roles and metadata are separate comparisons.

The pinned route-scope and slider cases at `:446,506,540` also
pass. The two originals titled "scopes route" are distinct:
`:446` applies scopesRoute with explicit child nodes; `:540` uses
the same slider arrangement as `:506`. The runtime checks both
physical node identities and the parent-to-child relationship while
preserving the child's independent flag. All 11 focused role tests
passed.

### Legacy header trait on native and web

The pinned `:468` original passed on Linux and in headless Chrome.
An unlabelled legacy header under an explicit Dialog merges into the
Dialog on native, without changing the Dialog role. The native
retained runtime now does the same, and a separately authored control
keeps the heading child when the parent requires explicit child nodes.
The native role and ordinary flag targets passed all 13 tests.

The actual Incular widget tree compiled to WASM and running in headless
Chrome keeps the same header as a separate Heading node under the
Dialog. Both the native and browser tests verify the annotation flag
and node topology, not the operating system's screen-reader output.
Label or value conflicts are outside this bare-header comparison.

The browser originals and counterpart are runnable with
`run-reference-linux.sh web-basic` and
`native-probes/browser-semantic-header/run.sh`, respectively.
