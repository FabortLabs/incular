# Preview search query and clearing

The exact pinned `preview_search_controls_test.dart`:12 case passed.
Incular mounts a neutral, borderless editable search field over the
same controller the preview matcher reads. Native text input updates the
full query and removes the nonmatching rendered result. The “Clear
search” action appears for nonempty text and clears both the editor
and the filter, restoring the other result. The mounted test also
checks that the search field stays focused and typing can continue
without a second click.

The extra native cases verify programmatic text/caret synchronization
and trimmed case-insensitive matching against enabled group, name,
script, and package fields. Disabling the last searchable field is
rejected. This batch checks the search model and the editable/clear
UI; it does not claim the separate search-fields popup presentation.
Three focused and ten adjacent preview tests passed.

## Search field popup

The authored pinned scaffold probe
`reference-probes/scaffold/preview_search_fields_reference_test.dart`
uses the real controller with a fake Editor transport. Pointer selections
close the menu, toggle the four individual search fields, and leave the
query unchanged. The last checker cannot be turned off and the scaffold
shows the corresponding warning.

The neutral Incular popup uses the same retained search model as the
editor and preview filtering. Actual pointer selections change which
preview results render, close the popup, and emit the equivalent warning
through the host-provided presentation callback. When reopened, it uses
the current field state. The search prefix icon is vector painted, not
dependent on an installed icon font, and is excluded from accessibility.
Native geometry covers all six widths from the responsive scaffold test
as well as typing and clearing without losing the focused editor.

Five focused native tests passed. This authored interaction and the
search-only geometry do not credit the separate combined toolbar case.
