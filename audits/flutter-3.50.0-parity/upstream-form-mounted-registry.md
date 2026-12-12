# Mounted form registry and side-effect-free validity

The unchanged pinned `widgets/form_test.dart:2039,2066,2098` passed.
The native regressions use real mounted generic fields without Material
or Cupertino and the focused widget form suites passed.

- The nearest mounted form now registers generic fields even without
  an explicitly provided Rust field state. The two initial string values
  are available in registration order. A keyed rebuild retains an edited
  value and registration identity; unmount revokes the removed field's
  handle.
- Running validation on `foo` and `bar` exposes both invalid fields
  and both error presentations. Reading the validity of the initially
  invalid `foo` without validation leaves the error state and the
  mounted error label untouched.
- Type-erased handles support typed reads and edits, reject a mismatched
  Rust type without changing the existing value, and do not own the
  mounted field or form.
