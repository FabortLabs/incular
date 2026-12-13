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

## Placement, safe areas, and retained width

The mounted native fixture checks default downward placement (:886),
explicit downward and upward placement (:921, :958), and the automatic
side chosen from available height (:994). Moving the same focused field
from the top to the bottom flips its already-open suggestions.
Default and explicit Down meet the field's bottom edge; Up meets its
top edge. `OptionsViewOpenDirection` exposes those three choices.

The options use the live top/bottom safe-area padding and keyboard
insets from MediaQuery. In the lower placement test (:3711), the
available height shrinks by 50 pixels for padding and by another 70
pixels with the keyboard open. In the upper placement (:3776), 100
pixels of top padding reduces the height by 100. The checks update the
runtime view with the popup still mounted.

At :2227 and :2305, widths change from 100 to 200 after both an
outer rebuild and a rebuild owned only by the field. The live field
and options identities remain in place and both widths change on the
next frame. All 13 focused native geometry and focus tests passed.

### Transformed field and popup hit testing

Two authored Flutter and Rust cases place the field under a 2× scale
or a 90° rotation. In each, the popup's local origin and axes coincide
with the field's transformed lower edge. A real pointer tap at the
transformed center of the option selects it and closes the popup.
Previously a scaled option's 30-pixel edge still covered 30 screen
pixels instead of 60, and the rotated popup began at y=400 instead of
y=200.

The overlay now resolves the available view rectangle in the field's
local coordinates and applies the same affine transform to both paint
and hit geometry. A rebuilt portal keeps the options tree while it
waits for its new layout, so an ordinary width update does not remount
it. Fifteen focused autocomplete tests and four adjacent portal tests
passed. These two authored checks are not additional original credits.

## Initial editing value

Pinned :1433 and :1502 passed. The internally owned editor initially
contains "lem" without showing options. Focusing it filters to "lemur";
selecting the result fills the controller and closes the popup. Supplying
both an external controller and an initial value is rejected when the
configuration is made, including the reverse setter order in Rust.

The initial value is consumed only on mount: a retained editor keeps
live text, selection, and focus when a later configuration changes the
seed. The ordinary undecorated, unseeded editor starts with an unset
selection while unfocused. These controls verify retained state rather
than only reading back builder parameters.

## Asynchronous queries and stale results

All five pinned async registrations passed (:1543, :2996, :3074,
:3161, :3650). The native RawAutocomplete accepts a UI future while
retaining its synchronous builder. Mounted tests control completion
order rather than sleeping: a delayed query renders no options until
completion; an already complete follow-up changes the rendered
options in the next frame. A slow older query cannot replace a
newer one, and neither of two earlier completions can publish while
the latest query is still waiting.

Returning to "ele" after dismissing the popup and entering "eleo"
reopens the options only when the new "ele" call finishes. Removing
the editor before a completion leaves the replacement mounted
without invoking the old options view. An authored native control
also moves the caret during a pending query: the text result still
arrives and the caret keeps its new selection. The retained view
observes only the current future, so old completions cannot write
to the widget or retain it after removal.

Six native async tests and 18 adjacent native focus and geometry
tests passed. The library check passed with no default features.
