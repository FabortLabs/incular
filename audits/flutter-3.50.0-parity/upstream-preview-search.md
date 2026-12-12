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

## Search in the generated WebGPU gallery

The generated browser host now mounts a borderless, single-line search
field directly above its scrollable gallery. It uses the same
`PreviewSearch` matcher as the native controls and reads the discovered
entries' group, name, source URI and package. A clear action is available
while the field is nonempty. Its pointer target belongs to the editor's
tap region, so clicking it clears the query without ending the browser
text input session.

A mounted native fixture exposed a second bug: filtering out a preceding
preview remounted a still-visible editor. The gallery now accepts stable
entry keys, and the browser host keys each entry by its position in the
unfiltered registry. Hiding or restoring a neighboring entry does not
replace the retained editor, discard its draft, or move focus. Entries
that no longer match are removed; this does not promise to retain them
while hidden or across a browser reload.

The real CLI-launched Chromium test sends browser text input and checks
all 680 colored pixels of each matching card, including after clearing
and after a query matches nothing. The nearby controls verify all 680
pixels of a single-card gallery and scroll to the final card of a tall
gallery by moving the pointer over it and using the wheel. The generated
browser toolbar does not yet expose the field-selection popup documented
above. These are authored mounting and WebGPU checks for an already
paired original; they do not increase the original registration count.
