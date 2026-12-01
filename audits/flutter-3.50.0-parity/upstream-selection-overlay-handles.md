# Selection overlay handle interaction

## Tap callbacks on both range endpoints

The pinned `widgets/text_selection_test.dart:1624` registration passes:
an explicit selection handle callback is invoked by a tap on either
knob. Flutter's EditableText also forwards its public callback to
that same overlay. The native counterpart mounts an editable range,
observes one painted left and right handle, taps their hit-tested
centers, and expects one callback per tap while the focus, selection,
and handle geometry remain intact.

Before the fix Incular only routed this callback for a collapsed
knob. The same range taps now reach the callback without changing
selection or opening a toolbar. When no application callback is
supplied, only the existing collapsed-knob fallback toggles the
toolbar. Existing enlarged drag-only hit areas are unchanged.

The 24 handle tests and 16 neighboring reconfiguration and scrolling
overlay checks pass. This pairs the user-facing tap behavior; it does
not introduce Flutter's separate standalone SelectionOverlay class.

## Independent visibility and collapsed selections

The pinned registrations at :1525 and :1570 also pass unchanged.
Mounted Incular checks exercise the same explicit sequence: show and
hide the two handles alone; show and hide the toolbar alone; then
show both and hide both. Each frame counts actual painted markers,
and the original focused element and range remain unchanged. A collapsed
selection requested on its mounted caret paints exactly one collapsed
handle and no range handles or toolbar. All 26 focused handle tests pass.

## Standalone overlay geometry and lifetime

The unchanged registrations at :1515 and :1590 pass on pinned Flutter.
The native `SelectionOverlay` hosts visual controls independently of
an EditableText. Its debug create/dispose pair shares a single object
identity and an explicit second dispose emits nothing. In the mounted
test a custom handle builder initially paints 10px left and 11px right
artwork; updating the same underlying endpoints paints 12px right and
13px left artwork without replacing the retained host child. Explicit
disposal removes both overlays and prevents reopening them.

The host uses the retained overlay portal with explicit endpoint
coordinates instead of requiring a design system or a text field for
standalone use. Two focused native tests and the 26 editor handle
controls pass. Raw standalone drag callbacks are tracked separately.
