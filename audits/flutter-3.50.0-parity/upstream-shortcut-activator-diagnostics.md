# Shortcut activator diagnostic properties

Seven unchanged Flutter registrations from `widgets/shortcuts_test.dart`
and seven native tests passed. Native assertions read the actual
`DiagnosticsNode` properties, not debug strings from a second hand-written
test formatter.

- :265 `LogicalKeySet diagnostics work.`: one canonical property,
  `keys: Key A + Key B`, without repeats or input ordering artifacts.
- :655, :671, :691 `SingleActivator diagnostics.`: one logical key property
  by default, the second `excluding repeats` flag when set, and exact
  Control → Alt → Meta → Shift order before Key A.
- :1550, :1566, :1583 `CharacterActivator diagnostics.`: preserve the
  produced character's case and single quotes, include the flag only when
  repeat is disabled, and report Control and Meta before the character.
  The native combination test also checks Alt precedes both for a
  CharacterActivator, as in the pinned implementation.

Native command:
`cargo test --locked --offline -j1 -p incular-gestures --test flutter350_shortcut_activator_diagnostics -- --test-threads=1`.
