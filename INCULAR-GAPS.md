# Incular gaps

Framework gaps found while building and profiling Incular DevTools
(`tools/incular-devtools`). Each entry names the symptom, where it lives and
the workaround DevTools uses today.

## Widgets and controls

- **Prelude name clash.** `incular::prelude::Key` is the widget-key trait, so
  the keyboard key must be spelled `incular::core::KeyboardKey`.

## Performance

- **List item builders are not builds.** Lazy lists and grids call their item
  builder during layout, outside the element's build scope, so `Effect::mount`
  returns false there and an `Action` stays unmounted. Workaround: wrap the
  item in a `Builder`.
