# Form-wide validation, reset, and unfinished IME input

The unchanged pinned `widgets/form_test.dart:1057,1105,1136,1249`
and all 29 focused native runtime form tests passed.

- **:1057:** Two initial builds leave all three `foo` fields free of
  errors. Clearing only the first through the focused editor renders
  `error/` on that field and `error/foo` on both untouched fields.
- **:1105:** A single untouched empty field displays `error/` after
  the always-validation form's second frame.
- **:1136:** A focused edit from `foo` to `bar` displays `bar/error`;
  reset restores `foo`, removes the error, and clears the interaction
  flag. The next real edit displays a new error.
- **:1249:** The platform full-state IME update supplies `123456` with
  active composing range 2..5 under a five-character deferred limit.
  The exact composing range remains active and the form immediately
  saves all six characters and rejects them in validation.
