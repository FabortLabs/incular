# Form initial text, reset, and standalone validation defaults

The unchanged pinned `widgets/form_test.dart:584,627,672,890,1022` and
all 25 focused Incular runtime form tests passed.

- **:584 and :627:** With a form-owned editor or an explicit external
  controller, the real keyboard client's attach payload and editor
  both start at `hello`. A focused edit to `world` reaches the
  registered value and the active editor; the external controller is
  updated when supplied.
- **:672:** Programmatic text `Xyzzy` is reflected in both the field
  registry and the focused editor. Reset restores `Plover` to the
  registry, the controller, the visible editor and the keyboard
  client without removing focus.
- **:890 and :1022:** Standalone mounted fields with the same invalid
  initial value `foo` run no validation with the on-user-interaction
  policy. With the always policy the validator has already run on
  initial layout and the field reports invalid semantics.
