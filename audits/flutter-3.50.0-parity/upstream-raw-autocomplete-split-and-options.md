# RawAutocomplete split field, submit, and typed results

The five exact pinned Flutter originals passed unchanged. They pair
against actual mounted native fields and options views.

| Original | Observed native behavior |
| --- | --- |
| :58 | An empty focused query opens 14 choices. `ele` narrows to chameleon/elephant; selecting elephant updates the editor and closes the popup. Editing to `e` repopulates exactly six choices. |
| :151 | One real external editor drives an independent 800×0 popup anchor. Empty focus opens the full list, filtering and selection write the shared editor, and the next edit reopens the same options viewer. |
| :636 | The native typed user retains its name and email identity. Matching `example` finds Alice and Bob; selecting Bob sends the actual typed value and inserts `Bob, bob@example.com`. Matching `B` then finds only Bob. |
| :723 | A custom display mapper inserts `Bob` only, with the same selected user and filtering behavior. |
| :1358 | A real platform `TextInputAction::Done` from a separately mounted editable field submits its live autocomplete, chooses chameleon and closes options. A disposed autocomplete is not callable through an old handle. |

`split_field` shares the editor controller and focus but renders no
second editor. It opts into the full-width, zero-height anchor used by
Flutter's split widget. The native `AutocompleteSubmitController`
binds weakly to the live autocomplete rather than performing a static
global-key lookup. This preserves the existing Incular default editor for
code which does not request a split. Native typed constructors provide
the display mapper explicitly; these tests compare the inserted text and
selected value, not syntax. Fifty focused tests passed across mounted
focus, geometry, asynchronous options and native IME submission.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream widgets/autocomplete_test.dart \
  'can filter and select a list of string options' 'can split the field and options' \
  'can filter and select a list of custom User options' \
  'can specify a custom display string for a list of custom User options' \
  'can create a field outside of fieldViewBuilder'
cargo test --locked --offline -j1 -p incular-runtime \
  --test flutter350_raw_autocomplete_focus --test flutter350_raw_autocomplete_geometry \
  --test flutter350_raw_autocomplete_async --test flutter_editable_enter_ime_parity -- --test-threads=1
```
