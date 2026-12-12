# RawAutocomplete field and popup lifecycle

All five selected original registrations in `widgets/autocomplete_test.dart`
passed unchanged on the pinned Linux Flutter tester. Native tests mount a
real editable field and options view in the retained widget tree, rather
than calling only the filtering state machine.

| Original | Verified native behavior |
| --- | --- |
| :815 | With options filtered to chameleon and elephant, invoking the field builder's actual submit callback selects chameleon, puts the caret at the end, hides the popup and retains the field. This is the callback contract, not a claim about every hardware Enter/IME mapping. |
| :1900 | Escape closes options; both arrows can reopen them. Blur/refocus and a changed query reopen them. Changing only the caret does not. |
| :1999 | First Escape closes options without calling the wrapping typed dismiss action, second Escape calls it exactly once and preserves focus. |
| :3556 | A centered zero-constraint autocomplete retains initial X and an exactly zero-sized editor, without a popup. The centered wrapper supplies the same loose parent constraints before the zero-sized box tightens them. |
| :3584 | Actual option selection hides options. Refocusing the unchanged selected value reopens them without any additional edit. |

The 13 mounted focus tests and six async-neighbor tests passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/autocomplete_test.dart \
  'onFieldSubmitted selects the first option' 'can hide and show options with the keyboard' \
  're-invokes DismissIntent if options not shown' 'RawAutocomplete renders at zero area' \
  'floating menu is displayed when the field is focused and already has a selected value'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_raw_autocomplete_focus --test flutter350_raw_autocomplete_async -- --test-threads=1
```

## Keyboard navigation and selection

Five more unchanged Flutter originals passed. Each native test reads
the actual published index from `AutocompleteHighlightedOption` in a
mounted options builder. The common six-option query reports chameleon,
elephant, goose, lemur, mouse and northern white rhinoceros, in that order.

- **:1613:** Down highlights elephant for the two-result query, and the
  actual submit callback selects it. In the six-result query repeated
  arrows stop at both ends rather than wrapping.
- **:1724:** Control+Down jumps to index 5; Control+Up jumps to 0.
  Repeating either stays at the endpoint.
- **:1815:** PageDown yields indices 4, 5, 5; PageUp yields 1, 0, 0.
- **:2067:** The mounted options builder itself reports the expected
  ascending and descending indices through both ends.
- **:2172:** The selection callback closes the mounted floating menu,
  retains the field and publishes the selected text.

All 18 native focus and 10 adjacent geometry tests passed.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/autocomplete_test.dart \
  'can navigate options with the arrow keys' 'can jump to ends with keyboard' \
  'can navigate with page up/down keys' \
  'optionsViewBuilders can use AutocompleteHighlightedOption to highlight selected option' \
  'floating menu goes away on select'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_raw_autocomplete_focus --test flutter350_raw_autocomplete_geometry -- --test-threads=1
```
