# Incular gaps

Framework gaps found while building and profiling Incular DevTools
(`tools/incular-devtools`). Each entry names the symptom, where it lives and
the workaround DevTools uses today.

## Widgets and controls

- **Small built-in icon set.** `widgets::internal::icons` has only chevrons,
  check, close, plus and minus. Workaround: `views::icons`, stroked Lucide-style
  paths drawn on a `Canvas`.
- **Prelude name clash.** `incular::prelude::Key` is the widget-key trait, so
  the keyboard key must be spelled `incular::core::KeyboardKey`.

## Performance

- **No subtree memoization primitive.** A root builder that rebuilds
  rebuilds everything under it unless the caller returns the identical
  `Widget` (only `ptr_eq` or leaf equality bails out of reconciliation).
  Workaround: `shell::WidgetCache`, keyed by a hash of the region's inputs.
