# EditableText toolbar during internal touch scrolling

## Short touch scroll with semantics off

Both pinned mobile variants of `widgets/editable_text_test.dart:19006`
passed. The mounted native comparison starts with a word selection and
a built toolbar, disables platform semantics, then moves a finger 20 px to win
the drag and a further 10 px to scroll. Before the fix the native editor did not scroll. A
vertical drag now scrolls its own multiline viewport without moving
the text selection. The toolbar is hidden while scrolling and, with
the same editing value and the selection still in view, a separate
paint frame mounts it again after release. The timed native fixture
holds still before lifting and asserts that the offset does not advance
after release, keeping this specifically a non-fling comparison.

The native assertion checks the actual newly mounted toolbar and the
runtime's request for that frame. It does not get a frame indirectly
from semantics. One focused scroll test (both policies) and all 19
selection-handle tests passed. Fling behavior, nested viewport
arbitration, and other scroll cases remain separate.

## Editing-value invalidation and returning to view

Pinned Android :18773 and :18846 passed. The native tests select the
first word in the same 50,000-character document, drive a real 200 px
touch drag, and replace the editing value before the release's
scheduled frame. The old toolbar does not reappear, including after a
second touch sequence immediately following the replacement. Both
cases keep the editor mounted and focused.

A native control keeps the original value instead: the toolbar stays
hidden when the selection is out of view, then reappears when the
next scroll brings the same selection back. All four focused native
scroll tests passed; the extra control adds no registration.

## Live drag origin

Pinned `widgets/editable_text_test.dart:15932` passed. The mounted
native editor updates `DragStartBehavior` without losing its element,
focus, or handles. For the first accepted handle move, Down includes
travel from the press and reaches a later line; Start uses the
winning position as the vertical origin and stays on the first line.
The same property controls the editor's direct viewport drag. In the
default Start mode the first 20 px hides the toolbar without moving
content; the next 10 px actually scrolls. All 34 focused native
scroll, handwriting, magnifier, and handle tests passed.

## Device geometry gate

An authored pinned Android probe uses a real multiline editor, live
touch scroll, and 120 px of bottom device padding. The selection stays
inside the editor but outside the drawable view. Flutter keeps the
toolbar closed after the scroll, then restores it when padding is
removed and the next scroll brings the selection into view.

The same native scenario initially failed because it only checked the
editor's own bounds. Its restore decision now also checks the visible
device rectangle, selection endpoints, and ancestor viewport geometry.
The older out-of-view and edited-value controls still pass. All six
native scroll tests passed; this authored comparison adds no upstream
registration and does not claim nested gesture arbitration.

## Live selection-handle tap callback

Pinned `widgets/editable_text_test.dart:15866` passed. A real touch on a
mounted collapsed knob initially invokes no application callback. A
retained rebuild supplies one; the next tap invokes it once without
recreating the editor or refocusing it. A drag does not invoke the tap
callback. Removing the callback stops notifications without replacing
the handle. All seven focused editor tests and 19 handle tests passed.

## Custom builders and retained menu content

Pinned `widgets/editable_text_test.dart:15633,15679,15746` all passed.
The native editor initially rejected an empty default action list even
though its custom builder supplied its own toolbar. It now opens this
builder on a real long press or a host show request, and an updated
builder can replace the menu's keyed child without refocusing the field.
An inline builder refresh keeps the same stateful menu and original live
state setter while replacing its current child.

A separate pinned authored probe confirms the bare custom builder
receives full overlay constraints, even when it returns a smaller
SizedBox directly. The native case matches this default; a builder can
position its own content inside that full viewport. Nine focused editor
tests and 14 existing context menu tests passed.

## Cut and paste may remove their editor

Pinned `widgets/editable_text_test.dart:15069,15120` both passed.
The native tests exercise the real Cut and Paste toolbar callbacks
with an in-memory clipboard. The edit fires the editor's change
listener, whose retained state update removes the editor. Both
operations complete, close the text client, and leave the replacement
mounted with no stale focus. Reusing the old toolbar callback does
nothing. Both native tests passed.

## Private scroll axis on mobile

Pinned `editable_text_test.dart:9693,9767` passed. Native carries the same
100 px-width fixtures and real finger drags. The overflowing single-line
iOS editor stays at its original offset, while the two-line editor
scrolls to the last line and stops at its maximum. Its field can scroll
without the drag being treated as a tap.

An authored Android Flutter probe supplies the same overflowing single-line
text and a 100 px horizontal drag. Its private viewport scrolls without
focusing the editor or setting a selection. Native formerly discarded the
drag because only multiline fields had a recognizer. The recognizer now
uses the editor's scroll axis and retains iOS's default horizontal
exclusion. This is a touch/viewport comparison, not an equivalence
claim for post-release velocity or externally attached editable scroll
controllers. All 20 focused native editor tests passed.

### Explicit physics on a single-line iOS editor

The authored pinned probe passes a real horizontal finger drag to three
overflowing editors. The default and explicit NeverScrollable settings
both stay at zero; explicit Clamping allows 80 px on the same gesture
without focusing the editor or setting a selection. Before the fix,
Incular's platform override also blocked the explicit Clamping case.
The mounted native fixture now verifies the same three outcomes and
keeps the default Android and multiline controls. This compares drag
acceptance, not the horizontal release trajectory or every physics
subclass. It adds no upstream registration credit.

### Surrounding scroll policy

The authored iOS probe
`editable_inherited_touch_scroll_physics_test.dart` wraps the same
overflowing editor in a no-scroll configuration. An explicit Clamping
single-line editor and a multiline editor with no local override
both stay at zero. Explicit AlwaysScrollable takes precedence and the
single-line editor moves 80 px without taking focus or changing selection.

The native comparison reproduced an incorrect 80 px drag in the
Clamping case. Drag acceptance now composes local and inherited
physics using the same resolver as vertical release. The default iOS
single-line restriction still applies when no local physics are
supplied. The test checks touch acceptance with overflowing content,
not the semantics of programmatic scrolling or a non-overflowing
AlwaysScrollable editor. All 25 focused native tests passed. There is
no new upstream registration credit.

## Upward reverse selections track the actively dragged end

Pinned **4226** (Android) and **4275** passed. In the 100-line native
fixture, a real leading-handle drag changes the range from `500→600` to
`0→600`. Before the correction the range changed but the viewport stayed
814 px down, at the stationary extent. It now reveals the moved base and
stays at offset zero after the handle is released. The non-Apple rule gives
a moved base priority; the usual extent-based reveal does not undo it.
Apple's extent behavior remains unchanged.

The second fixture starts at the bottom and drags a real mouse from
10 px above the bottom to 10 px below the top. The reverse selection
retains its anchor and the viewport no longer sits at its maximum. All
35 focused native scrollbar/selection/handle cases passed. The fixtures
do not require or claim parity for an externally attached editor
ScrollController.

## Mobile orientation and mounted paste action

Pinned **2736** passed on both Android and iOS. A real window-metrics
rotation used to leave the toolbar open. An orientation change now closes
the focused mobile editor's toolbar and cancels scroll-driven restoration.
Android also hides its handles; iOS leaves them mounted. A same-orientation
resize and a desktop rotation leave the toolbar alone. The focus, selection,
and keyboard client survive the rotation.

Pinned **3908** passed. The native test uses long press to mount a neutral
toolbar and clicks its actual Paste control. The clipboard text reaches
the editor and `on_changed` exactly once, the caret ends after the inserted
text, the toolbar closes, and the editing focus remains. All 32 focused
native menu, clipboard and scrolling tests passed.

## Explicit toolbar action options

All nine pinned `buttonItemsForToolbarOptions` cases at **3264, 3285,
3311, 3354, 3380, 3423, 3449, 3492, 3519** passed. The native
`Runtime::editable_button_items_for_toolbar_options` query is independent
of mounting a menu and of gaining focus. Empty options yield no override
(`None`), while explicit but unavailable actions yield an empty list.
Read-only blocks Cut and Paste, obscuring blocks Copy, and combining both
blocks Select All.

The four allowed one-action cases invoke their actual retained runtime
callbacks. Cut clears the selected text and writes it to the clipboard,
Copy leaves the text in place, Paste inserts new clipboard contents at the
end even if those contents arrive after the query, and Select All selects
the whole buffer without editing it. Nineteen focused native cases passed.
No Material or Cupertino toolbar widgets are part of the native fixture.

## Explicit toolbar with an empty or cleared value

Pinned `widgets/editable_text_test.dart:2592,2986` passed on Linux.
`Runtime::show_editable_text_toolbar` and `hide_editable_text_toolbar`
now expose the same retained menu used by gestures and the host. The
native cases check that an unfocused editor does not build it, the
focused empty caret can mount Paste, explicit hide removes the actual
overlay, and the same editor can show it again once it has text. A
whole empty value from the active input client returns the caret to
zero and still allows a new Paste toolbar. Show/hide does not edit
the value, change focus, or replay the text client.

The authored pinned `editor_empty_toolbar_test.dart` verifies the
same behavior with generic widgets and no Material/Cupertino toolbar.
Its no-op repeat is verified with modern selection controls;
Incular also treats repeats as no-ops when a custom menu is installed
without a handle builder. Flutter 3.50.0 can report a second show
as successful in that configuration. This comparison covers native
widget and clipboard behavior, not the browser's context menu or
Material toolbar artwork.

## Dismiss acts on the focused open editor before ancestors

Pinned `widgets/editable_text_test.dart:2705` passed. The native
empty editor actually mounts its Paste toolbar and hides it on Escape
without blurring or changing selection. An authored pinned control
also installs an ancestor Dismiss action and remaps F8 to that intent.
An open editor menu consumes both Escape and F8 locally; a second
press routes to the ancestor. Control+Escape leaves the menu open.

The retained action resolver now honors this local Dismiss for
the default key, a mapped shortcut, and direct action invocation.
It hides only the toolbar, including when both touch selection handles
are visible. The native control checks both handle geometries stay put
until an explicit full hide. Existing tooltip Escape precedence and
raw menu traversal passed their focused tests.

## Touch scrolling under perspective

The pinned Android-policy probes scroll an unfocused single-line
editor by 20 logical pixels on the second touch move. Both the flat
and projected hit paths agree. Setting `transformHitTests: false`
instead uses the unprojected input coordinates. In a separate probe,
changing perspective during the drag does not change the coordinates
of the already-held contact. Neither probe focuses or selects text.

The native baseline used an affine approximation for an editor in
perspective and moved only 18.69159 px. The editor now captures the
actual hit mapping on touch down and reuses it for each scroll delta
and for local velocity and travel distance. All four pinned probes
and 58 distinct focused native tests passed, including the existing
editor scrolling, toolbar, pointer, and simulated iOS fling checks.
These authored cases add no original registration credit or OS
keyboard verification.
