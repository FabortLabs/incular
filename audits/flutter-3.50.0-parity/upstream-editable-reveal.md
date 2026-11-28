# EditableText automatic viewport reveal

Four exact `widgets/editable_text_show_on_screen_test.dart` originals
passed against the pinned Flutter reference. The retained native
ListView cases open the keyboard with the editor half obscured and
verify offsets of 0 at the leading edge and approximately 150 with
a 200 px spacer and a 50 px inset. A focused editor scrolled out of
view remains editable and comes back when typing, without remounting.
With implicit scrolling disabled it remains off screen and still
accepts input. The last native case previously scrolled to offset 86
despite the policy.

Automatic caret reveal now calls the ordinary render ShowOnScreen
path with the padded local caret rectangle, instead of duplicating
ancestor viewport traversal. This respects implicit-scrolling
physics and retains pinned-sliver and nested-reveal behavior.
All 15 focused native cases passed. These checks cover the settled
viewport position, not Flutter's reveal animation duration.

## PageView and multiline input

Three more pinned originals passed. Typing on the middle page leaves
the page at index 1, with no active animation and no request for
another immediate frame. In a tall 40-line editor, entering text
at the off-screen end reveals its caret. Replacing that old caret
with the selection 26→27 there scrolls to exactly 28 px, not back to
the end or to a later line. The three focused native runtime tests
use real input events and the retained layouts.

## Large insets and pinned header editors

Three exact originals passed. The bottom inset can be as tall as the
300 px viewport; opening the keyboard then moves the preceding
200 px row completely out of view. Focusing a field in a 50 px
persistent header pinned at scroll offset 1500 no longer rewinds the
outer viewport to 1480 to accommodate the caret's 20 px padding.
The pinned header trims the requested rectangle at its growth-leading
edge, independently of the floating-header expansion option.

The Rust cases retain focus and leave offset 1500 unchanged for both
timed and immediate ShowOnScreen paths, with no running viewport
animation. The two upstream cases differ in whether the delegate
supplies vsync; the Rust layout uses explicit request durations
instead of an external ticker provider. All 14 focused native
reveal and pinned-sliver checks passed.

## Read-only focus and caret repaint

Both read-only expansions of two pinned registrations passed. A
field whose existing caret is off screen can receive focus even
when read-only. Focus alone then leaves both the editor's horizontal
scroll and its enclosing list unchanged. The corresponding editable
field scrolls both to reveal its pre-existing caret. Native behavior
previously revealed the read-only field too. The guard is limited
to initial reveal, so later selection changes within a focused
read-only field can still scroll.

A separate native fixture also advances actual blink boundaries
after explicitly scrolling the focused editor horizontally, verifying
that paint activity never snaps the scroll back. All 24 focused native
caret, focus, and reveal cases passed.

## Selecting through the native keyboard and selection delegate

Both read-only and editable expansions of both pinned registrations
passed. A selection-only update from the native keyboard moves the
selection and reveals the caret in an editable field, but is ignored
by a read-only native field. The field's own selection delegate
can reveal the caret even when read-only. The native fixtures reset
both scroll positions before each update and check both positions,
the unchanged text, the selection, and retained focus. The same
results hold with a formatter which would reject replacement text.
Both focused native tests passed. This completes all 14 registration
sites in the pinned show-on-screen test file.

## Explicit reveal inside a 200 px scroll viewport

Pinned `widgets/editable_text_test.dart:9937` passed. The native
route uses the original four-line paragraph repeated 20 times and
an unfocused, height-unbounded EditableText in a 200×200
SingleChildScrollView. Both offsets start at zero. Revealing the
final caret moves only the outer scroll controller to its maximum
while leaving the editor's local offset at zero. The caret is
inside the viewport with the same retained editor, no focus change,
and no newly created selection. All nine focused reveal and
scaled-position tests passed.

## Disabling the editor's own implicit caret scroll

Pinned `widgets/editable_text_test.dart:9983` passed. A 200×200
native field containing the original paragraph repeated 20 times
reveals its final caret at the local maximum scroll extent. After
an explicit return to zero, disabling implicit caret scrolling
keeps the same renderer and stops subsequent bring-into-view and
selection changes from moving the local viewport. Explicit
scroll-to-end still works. Enclosing viewports keep their separate
policy, matching Flutter's forwarding of the unchanged caret
rectangle when local implicit movement is disabled.

Marked partial because Incular exposes this editor-local policy but
does not bind arbitrary Flutter ScrollPhysics or a ScrollController
to the editor's private viewport. All 16 focused reveal, read-only
and scroll-key checks passed.

## Supplied editable scroll controller

The native `flutter350_editable_scroll_controller` fixture now runs
three more exact comparisons with Flutter
`ab2912035e160d9cad6306df307576da6128ebdb`.

- `editable_text_test.dart:9802`: the two-line viewport is 28 px high
  and has 14 px of scrollable overflow. An attached programmatic jump
  to 20 remains visible on the first frame. Explicit caret reveals
  then place the viewport at 0 and 14, not beyond its bounds.
- `:9983`: the 200×200 editor's supplied controller observes the end
  reveal. Replacing its local scroll physics blocks the implicit
  reveal while leaving explicit controller jumps available. This
  closes the controller and physics gap noted above.
- `:10033`: the retained single-line editor accepts the first
  controller, switches to a second controller, returns to its
  internal position, and reattaches the second without remounting.

The authored focused Flutter control also verifies real viewport
position during a swap. Position 28 survives replacement (even
though the incoming controller requested initial position 3),
removal, and reattachment. The native counterpart additionally
checks that the published offset changes the rendered caret
geometry and requests paint. A controller rejected by Incular's
single-live-attachment contract cannot clobber the incumbent.

Automatic reveal publishes after paint, so position listeners do
not run in the paint phase. Explicit keyboard/page/drag movement
and caret reveal use the same controller, when supplied. The
option does not change defaults for an editor with no supplied
controller. This slice does not assert a global native input
device's wheel or overscroll animation against Flutter. All 34
focused native controller, reveal, scroll and keyboard tests passed.
