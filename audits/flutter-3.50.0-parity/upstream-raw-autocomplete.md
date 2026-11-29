# RawAutocomplete behavior

## Focus, filtering, and re-selection

Five original registrations in pinned `widgets/autocomplete_test.dart`
passed; the native checks mount the neutral RawAutocomplete with an
actual EditableText and options overlay.

* :1228: No options before a pointer focuses the field; "aardvark"
  appears in the very next frame.
* :1284: The focused empty query stays closed when the builder returns
  no options. Setting "ele" shows exactly "chameleon", "elephant".
* :3821: Replacing the keyed autocomplete while its overlay has never
  been shown does not strand its reused controller or focus node. The
  replacement accepts "trigger" and still has no options.
* :3867: Real taps select "test", clear it, then select it again after
  refocusing. Both callbacks are delivered.
* :3953: The popup deliberately contains focusable children. The Tab
  key skips both those children and the explicitly excluded intervening
  field, focuses the next editor, and closes the popup.

Before the fix, Tab entered the options overlay instead of reaching
the next field. The options subtree is now excluded from ordinary
focus, matching Flutter. The field's keyboard highlight handling and
the options' pointer handlers remain operational. All five focused
autocomplete tests and 17 adjacent form/editor tests passed.
