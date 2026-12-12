# SelectableRegion mouse and touch transitions

All thirteen previously open cases in the original
`widgets/selectable_region_test.dart` group passed on pinned Flutter.

- Two mouse drag movements retain the first content anchor and move
  only the selected extent (:233). A mouse activation collapses that
  range and holding the mouse does not select a word (:715/:960).
- A double mouse or touch activation selects the complete word under
  the pointer (:272/:302). A drag without a touch hold does not select
  text. A 500ms hold selects the word; dragging afterwards extends by
  whole words; pointer cancellation keeps the selection and emits no
  cleared-content notification (:385/:751/:859/:891).
- On a real mounted paragraph, both handles mount at the two outer
  selection edges (:356).
- Covering the selected region with a declarative foreground page
  leaves the retained tree valid (:329). A 90px wheel scroll in the
  enclosing view keeps the prior selected text and range (:919).
  A zero-sized region mounts and lays out as zero (:989).

The earlier native controls verified selected ranges and handles on a
real paragraph. The custom-surface comparisons below cover nine
original pointer-event registrations and the original boundary-handle
case with a real application-defined receiver.

The existing Android build-order :6768 also ran again. It found a
native toolbar constructed before the two selection handles. Both
accessories now share a retained owner and ordered sibling slots:
the handles build first and remain below the toolbar. The exact
three-callback order passes again, along with 36 neighboring native
selection, overlay, and layout checks.

## Hit order where the toolbar and handle overlap

The authored `selectable_toolbar_overlap_test.dart` probe taps at
the mounted handle's center with an interactive toolbar above it.
Flutter invokes the toolbar callback once and leaves the selected
range unchanged. Incular initially found the correct retained hit
target but its independent handle geometry captured the same touch,
so the callback never fired. The native pointer route now reuses
its frontmost hit: an actual toolbar hit wins, while empty toolbar
space still lets handles drag. The authored comparison adds no
registration to the denominator. Thirty-two focused native
selection and overlay tests passed.

## Desktop mouse reanchors an existing selection

The authored `selectable_mouse_reanchor_test.dart` uses a real mounted
paragraph. On Linux the first unmodified mouse press sends absent content
and then the empty caret range, before release. Shift-click moves only the
extent and does not emit a clear. With the same mouse on Android, down
leaves the old range intact and up reports the empty caret range once.

Incular skipped the cleared-content notification on Linux
(`[Some("")]` instead of `[None, Some("")]`). The desktop mouse path now
clears the old range before placing the new caret, without clearing on
Shift-click or changing Android's release behavior. Both pinned variants
and the focused native regression passed. The seven source-side pointer
dispatch registrations reran unchanged and passed; this authored callback
comparison does not add upstream registration credit.

### A covered route can park pending paint

The original Navigator case (:329) covers a mounted selected paragraph
with a foreground page. A native invariant check began reporting that
pending paint did not reach every ancestor. It failed identically before
the desktop reanchor change. The covered route parks paint under a
hidden maintained Visibility boundary, where the subtree's dirty flag
is retained for reveal but deliberately stops propagating. The checker
now accepts that boundary and still checks propagation in visible
subtrees. The affected case and 70 neighboring focused tests passed,
including capture while hidden and paint after reveal.

## A hold inside a range does not select a smaller word

The authored Android reference holds on the first word of an existing
range. Flutter keeps the complete range with no content callback. When
the pointer then moves, only the end moves to a word boundary. The second
probe places the original anchor in an earlier paragraph and verifies
that it stays selected while the end moves within the later paragraph.
Clearing the range first allows the identical hold to select just a word.

Incular previously replaced the range at the hold deadline, narrowing
offsets 0..11 to 0..5 and firing a content callback. A held existing
range now keeps its anchor and uses the word boundary only when moving
the extent, including when handling edge-scroll updates. Both pinned
probes and 64 focused native checks passed. The original delegates'
custom selectable event payloads remain partial; this is an authored
gesture and content comparison, not additional registration credit.

## Direct word commands and inline fragment routing

The pinned authored probe dispatches actual selection commands to the
paragraph's registered fragments. A word event inside an existing range
returns End without replacing the range. Once cleared, the same event
returns End and selects the word. A word on the other side of a
WidgetSpan instead returns Next or Previous, depending on its direction,
without altering already selected text.

Incular now applies the same outcomes in its retained paragraph command,
using the caret and fragment bounds rather than clamping an unrelated
word to the requested fragment. The portable controller still models one
active range for the region; this does not claim a general custom Flutter
Selectable registrar. These authored comparisons add no registration
credit.
Both Flutter probes and 14 focused native tests passed with pinned Ahem.

## Direct paragraph commands

The pinned authored probe dispatches `SelectParagraphSelectionEvent` to real
registered text fragments. Unlike a direct word event, it replaces an existing
larger selection. It includes the logical line break. Across a WidgetSpan the
first fragment selects its own intersection and returns Next; the last
intersection returns End. A wholly earlier or later paragraph returns Previous
or Next without mutation. Absorb ignores the hit point, selects the complete
addressed fragment, and returns Next.

Incular exposes the same direct dispatch outcomes on its retained widgets.
Its controller still stores one active range; these checks do not claim
simultaneous independent selections for arbitrary custom fragments. They
are authored comparisons and add no upstream registration credit.

Both authored Flutter probes passed, as did the unchanged upstream
backward WidgetSpan drag (:6878) and all 20 focused native checks.

## Selection handles on the physical viewport edges

The pinned authored probe selects all ten glyphs of a real Ahem line
that is exactly as wide as its 160 px Android-policy viewport.
A real hold and release leaves both handles attached, exactly at
x=0 and x=160 on the bottom edge of the line. The native fixture
checks both mounted controls, the same endpoints and the opacity of
each independently. The pinned :356 original, the authored probe and
24 focused native selection-handle tests passed. The original remains
partial because its arbitrary Flutter Selectable receives two explicit
layer links, whereas this comparison uses an actual retained paragraph.

## Mouse selection follows the projected read-only glyphs

A pinned neutral SelectableRegion probe drags through Ahem text under
perspective. The two actual painted positions x=25 and x=75
correspond to local text positions x=28 and x=84. Flutter selects
offsets 2 through 6, or `cdef`. Incular previously selected
`cde` because its read-only path still used a flat coordinate.

Read-only selection now uses the same paint-plane localization as
EditableText. A noninvertible projected plane cannot fall back to
an unprojected glyph hit. The native gesture selects `cdef`;
the pinned probe and 91 focused native selection, scrolling, caret,
and perspective tests passed. No additional upstream registration
credit is taken.

## Nested delegate geometry follows the selected paint rectangles

The pinned nested delegate reports a bottom-of-line anchor even for
the ordinary, untransformed selection. Under perspective, the
anchors for offsets 2 and 6 project from (28, 14) and (84, 14)
to approximately (24.5613, 12.2807) and (73.6839, 12.2807).
The selected rectangle has those projected bottom edges but still
reaches x=84 on the top edge. Its line-height metadata stays 14.

Incular previously published line-top anchors and flat rectangles.
The retained controller now anchors to the bottom of the caret and
uses the relative paint matrix for its projected geometry. Both
pinned variants and 119 focused native selection, handles, and
scrolling tests passed. The new fixture verifies the delegate's
published geometry, not the rendered artwork of a platform handle,
and adds no upstream registration credit.

## Mounted read-only handles follow the projected word edges

The pinned Android-policy long press selects a full 10-glyph Ahem
word. Its two custom handles attach at (0, 12.2807) and
(122.8070, 12.2807), projected from the local bottom edge.
Incular selected the same word but still mounted its handle row at
the flat y=14. The geometry now uses the same paint projection as
the paragraph, and the native test checks both handle anchors and
both actually mounted custom handle positions. This is a position
comparison, not a comparison of handle artwork.

The pinned probe and all 66 focused native selection, wheel-like
projection and scroll-pointer cases passed. No original
registration count changes.

### Read-only handles follow a changed projection in the first frame

The same pinned long-press probe varies perspective through
0.01 → 0 → −0.01 → 0.01. One pump per change moves the same
two mounted Flutter handles. Incular updated its handle data in
that frame but left the actual first marker at y=12.2807 when
the unprojected line moved to y=14.

The read-only region now keeps its controls in a separate
zero-sized sibling slot. When geometry changes after layout,
the same presentation pass refreshes the slot for both editable
and read-only selection without rebuilding the content. A direct
revision of the zero-sized slot no longer requests a new sliver
measurement. The mounted
comparisons check both handle positions and retained identities
with and without a toolbar builder. Enabling and removing the
optional toolbar also keeps the selected paragraph, selection,
and both handle IDs unchanged.

The pinned probe, all 69 focused native selection/editor cases,
and 12 structural performance contracts passed. These authored
cases add no upstream registration credit.

The required wgpu editable-transition pixel check also passed after
the shared presentation pass changed.

## Character-granularity pointer commands

The pinned RenderParagraph fixture sends start and end edge commands to
a registered selectable. An isolated first edge does not publish a
selection. After the other edge arrives, the range can collapse or
extend; clearing cancels any unfinished pair. For left-to-right
`how are you`, moving an edge inside the line, to its right, above it,
or below it keeps the opposite edge fixed and returns the appropriate
End, Next, or Previous result. The RTL fixture distinguishes a point
far to screen-left (snap to the start) from one just inside the same
left edge (select the complete word).

`SelectionEvent::CharacterEdgeUpdate` now exposes that direct command
for mounted Incular paragraphs and fragments. It resolves in the
paint plane and computes the caret using only the addressed fragment's
bounds. This does not implement separate word/paragraph pointer
commands, general custom-selectable dispatch, or additional registrations
from the upstream spy suite.

Both pinned cases and all 35 focused native selection tests passed.

## Word-granularity pointer commands

The pinned RenderParagraph word trace sends edge commands after selecting
`are` in `how are you`. Reversing an edge across the anchor keeps the
whole origin word in the selected range, and returning to it can leave
the endpoints reversed (7 → 4 rather than 4 → 7). The exact sequence is
4 → 7, 4 → 11, 7 → 0, 7 → 4, 0 → 7, and 11 → 4. Starting again after
Clear has no retained word anchor: the first edge publishes no range,
and the second gives 7 → 11, including the leading space.

Incular's direct `WordEdgeUpdate` uses the painted fragment and retains
word-boundary context only for the originating selection sequence. This
is the direct, single-fragment comparison; arbitrary custom selectable
payloads and paragraph-granularity pointer commands are not proven.
The authored probe does not add an original registration.

All three pinned cases and 41 focused native selection checks passed.


## Actual pointer events delivered to a custom selectable

`SelectableSurface` routes mounted gestures to an application-defined
`Selectable`. The receiver owns content, geometry and selection state;
the surface publishes its real results to the controller. It shares the
raw gesture arena and its press deadlines, rather than translating a
paragraph's final text range into a synthetic event log.

The pinned :233 mouse drag sends the original global start point and
first end on its first movement, then sends only the new global end.
The single click (:715) sends both character edges at the click. Mouse
and touch doubles (:272/:302) each send one word command. A plain
finger drag (:385) emits no edge. The real 500 ms touch hold (:751)
selects a word; the held drag (:859) updates the word-granular end only;
canceling it (:891) retains the selection without a clear. A held mouse
press (:960) sends no word command.

The native tap-and-drag adapter had let a recognizer filtered to the
wrong device win the release without handling its input. It now declines
that arena entry before the remaining recognizers sweep. The authored
comparisons also verify global coordinates through a displaced surface,
no pointer reach outside it, and a vertical finger drag consumed by the
actual parent scroll view. The dispatcher targets one custom selectable
surface. This pointer comparison does not claim multi-child custom
registration or automatic toolbars. Handle-link behavior is checked
separately below.

All nine unchanged Flutter registrations, two authored reference
controls, and 64 focused Rust checks passed.


### Layer links at a custom surface's physical edges

The unchanged :356 original and the authored custom-render probe pass.
A touch hold on a leaf with anchors exactly at its left and right edges
publishes two real leader layers. Android connects those anchors while
the hold is active but does not show the artwork until release. The
authored pinned panel's handles then paint at (298, 350) and (480, 350).
Shifting the host moves the same linked handles to (378, 400) and
(560, 400), without replacing either link.

The opt-in native handle builder paints both real composited followers at
those positions, supplies the builder with the actual anchor positions,
and retains the links across a rebuilt and moved host. Collapsing the
selection removes the old artworks and links, and unmounting a selected
surface clears its links even if an observer retains the old handles.
The mounted native recording contains two requested fill commands; this
does not claim a WGPU image comparison or custom handle drag behavior.

The original Flutter case, the authored handle probe, and 55 focused
Rust selection and layer follower checks passed.

A separate required Vulkan wgpu readback and the pinned Flutter
reference now agree on every pixel of the 800 × 600 visible-handle
frame. Only the two expected 22 × 22 rectangles are opaque; there is
no added border or background. The native capture also checks that the
whole frame is transparent before release and after the selection
collapses. This is an authored pixel control, not another registration.

### Dragging the real custom handle grip

The authored Flutter probe grips both handles outside their visible
22 × 22 artwork, but inside their centered 48 × 48 interactive target.
After the pan starts, a movement across the opposite edge still sends
one character update for the originally grabbed endpoint. The dispatch
position starts at its real linked tip, not the finger position, and
subtracts half the reported line height from Y. The probe checks the
exact (495, 355) start and (305, 331) end positions. Release and cancel
add no edge events.

The native overlay followers previously had artwork but no recognizer.
They now expose those same enlarged touch grips without painting them.
The mounted native test keeps the logical endpoint through the cross,
changes the controller to Changing only on an update, finalizes on Up
or Cancel, and retains both links and the custom content. This authors
coverage for custom geometry, not additional Flutter registration
credit. The painted handle responds to the first 1 × 2 movement. On the
unpainted grip, the translucent overlay allows a tap contender from the
route barrier. The handle wins when that tap rejects at 27 px, below
the pan's own 36 px threshold; only subsequent movement updates the
selection. Both hit routes preserve the original logical endpoint.
Magnification, toolbars and traversal across custom children are
separate checks.


### A scaled handle keeps the follower's motion

With a 2× scale over a real mounted selectable, the pinned left handle
is painted at (276, 450), with its tip at (320, 450). An 8 × 4 px movement
on its artwork sends a character start update at (324, 445) in both
implementations: the 2× follower converts movement to (4, 2), then
the region subtracts half the 14 px line height. It does not send an
edge on press or release. The raw recognizer's down-time input map
also survives a rescale; the native check asserts retained identity.
All seven pinned authored tests and 90 focused Rust checks passed.
No new original registration is credited.

### A pending handle edge retries only while held

A custom selectable returning Pending first receives (328, 347).
Another movement before the next frame sends nothing immediately.
The next two real frames receive the latest position, (330, 353),
until the receiver accepts it. Returning Pending again and releasing
before the next frame cancels the retry. Scheduling a retry does not
request an otherwise idle frame.

Incular had sent the second movement immediately and ignored the
Pending result. The mounted handle now defers at most one edge
per endpoint and keeps the newest adjusted position. Release,
cancel or removal retires the active gesture so a callback cannot
move a later drag. Six pinned Flutter probes and 48 focused native
checks passed. The authored comparison adds no registration credit.

### Mouse selection retries, but dragging a held word does not

In the pinned custom surface, mouse movement sets the character end
continuously. If the application returns Pending, a newer movement
replaces the queued position; release stops the remaining retry.
Touch movement after a long press is different: both word-edge events
arrive immediately, with no retries on the next frame.

Incular previously forwarded every custom mouse movement immediately.
The mounted surface now shares the handle retry machinery for continuous
pointer edges without changing the separate touch-hold route. Its cache
is retired on release, clear, or replacement of the scoped selectable.
Seven pinned authored probes and 49 focused native tests passed. No
additional original test registration is counted.

### Custom selection feedback follows movement, not contact noise

The Android and iOS pinned variants both send a selection-click
request when a real touch hold selects the word. Dragging on either
platform with unchanged endpoint geometry sends no further request.
Changing the reported start point sends exactly one more request on
Android and none on iOS. More movement that leaves that point
unchanged, and ending the drag, cause no repeat.

The native custom surface now emits through its own window's feedback
sink. It compares the actual local endpoint positions, in the visual
order used by Flutter, while an Android touch grip is active. It does
not treat input motion, changing line height, or moving the entire view
as changing the selection. Nine pinned authored runs and 46 focused
Rust tests passed. The native checks observe the host command, not
a physical haptic motor, and add no registration to the ledger.

### Sibling focus clears selection; app deactivation does not

A pinned Linux-policy custom selectable selects a word and starts
a handle drag whose first edge returns Pending. A programmatic focus
request for a sibling, with no outside press, delivers exactly one
Clear. It removes the custom participant's content and its handles,
and the old pending drag cannot restore them. Reselecting and then
deactivating the application really removes focus but sends no Clear;
the same selection survives when focus returns.

Incular previously moved focus without informing the custom receiver.
The mounted focus callback now dispatches the real Clear when the
application is active, which also updates the published controller and
retires the queued edge. The runtime publishes its focus activity
before changing the focused node, so deactivation does not clear
the selection. Ten pinned authored runs and 99 focused native checks
passed. The original ordinary-paragraph lifecycle registration is
already paired; the custom case is additional evidence.

### Android can move two custom touch handles; iOS serializes them

The pinned two-contact fixture drags the start handle while another
finger takes the end handle. Android reports both edges as they move.
On iOS the second finger is tracked but cannot move its edge until
the first releases; the next sample starts from the live endpoint and
does not apply the blocked motion. Ending the permitted first drag
also retires an outstanding retry without discarding the other
pointer's ongoing drag.

The native iOS baseline delivered the blocked movement. The custom
overlay now applies Flutter's one-touch-grip policy on Apple and web
builds and retains both grips on Android. The Android and iOS
reference variants, 12 pinned authored runs in total, and 51 focused
native tests passed. Browser and macOS input have not been run for
this custom fixture; no additional original registration is counted.

### A stylus re-reads the live endpoint for each update

With a fixed line tip, the pinned custom pen gesture sends its first
edge at (328, 345) then a second at (331, 346). It uses each new
sample's movement from the reported tip rather than accumulating
earlier pen deltas like a touch grip. Incular had sent (339, 348) on
the second sample. The native handler now rebases non-touch grips
without dropping an outstanding edge retry or changing touch
behavior. Thirteen pinned authored runs and 53 focused Rust checks
passed. No original registration is added.

### The ordinary paragraph uses the same two-finger rules

The pinned mounted paragraph starts with range 4 → 7. Dragging the
start handle brings it to 3 → 7. On Android the other contact extends
the end to 8, then 9 after the first finger lifts. On iOS it stays at
7 while the first contact is held, then extends to 8 using only the
post-release movement. The native test uses measured caret positions
so differing font advances do not hide the directional edge result.

Incular's ordinary selection previously shared a single legacy pointer
slot, so Android ignored the second drag. The runtime now captures
each visible logical handle by its own input stream. A waiting iOS
contact rebases against the current edge before using its next
movement. Ending one grip stops the queued scroll without hiding
the magnifier or opening the menu over another held grip. Fifteen
pinned authored runs and 53 focused native tests passed. This checks
read-only paragraph selection, not two-grip behavior in an editor;
no new original registration is counted.

### Editable text captures both handles without losing keyboard focus

A neutral EditableText with an active 4 → 7 selection follows both
physical contacts on Android. On iOS the end waits until the first
finger lifts. The resumed editor uses absolute horizontal pointer
position, unlike read-only selection's follower-local deltas, so the
final sorted range is 3 → 9 on both platforms. Focus stays in the
same editor throughout.

The runtime previously filtered the second contact through its legacy
single-pointer path. It now captures the editable grips independently,
honors the iOS touch restriction, and keeps the existing magnifier
and toolbar ownership until the last grip ends. The retained-field,
magnifier, scroll, and handle cases run with the pinned Ahem font
available. Seventeen pinned authored runs and 57 focused native
checks passed. No additional original test registration is counted.

### Device filtering on ordinary and editable handles

The pinned Android read-only and editable controls accept a drag from
an unknown pointer kind, but leave the range alone for an inverted
stylus. These samples do not send a touch haptic request. The native
baseline either did not capture the unknown grip or edited the range
as an ordinary pointer target instead.

Native handles now use Flutter's device allowlist independently of
the text long-press recognizers. An unknown grip can change the
selection without producing a touch-haptic click. The native ordinary
case uses painted handle artwork and a real text layout. All four
pinned device variants and 53 focused native checks passed (21
authored pinned runs in total); no original registration is added.

### A custom magnifier follows the handle and the selectable, separately

The configured Flutter lens appears at drag start, not at the
word hold. It receives the physical grip (306, 360), the actual
custom surface bounds (320, 250, 160, 100), and caret geometry
(320, 336, 0, 14). When the recipient moves the endpoint locally,
the grip reports (314, 364) and the caret moves to x=332; the two
coordinates are not interchangeable. The same lens follows the
gesture with a 25 px vertical offset, and cancellation removes its
overlay without clearing the word.

The custom Incular surface now accepts the neutral
TextMagnifierConfiguration. It supplies measured view geometry with
live selection points, retains the mounted lens through movement,
and removes it on cancellation, clearing or unmount. Without the
optional builder it creates no lens. Twenty-two pinned authored
runs and 57 focused native checks passed. No original registration
is added.

The configured paint order is also verified by real WGPU readback.
On both sides of the flag, the lens appears outside the handle and
leaves the uncovered handle pixel unchanged. The shared pixel is
navy with the lens below and rose with the lens above, matching the
pinned Flutter pixels exactly. Cancel removes the lens and leaves
the ordinary glyph handle pixels in place. The no-lens frame and
the empty editable caret/focus WGPU regression also passed.
