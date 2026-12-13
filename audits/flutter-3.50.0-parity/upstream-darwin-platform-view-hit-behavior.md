# UIKit and AppKit platform-view hit behavior

Pinned source: `widgets/platform_view_test.dart` from
`ab2912035e160d9cad6306df307576da6128ebdb`.
The unchanged original fixture ran six cases and reported four skips.

The native test mounts both concrete Darwin widget descriptors, takes
their actual create command, supplies a fake native creation
acknowledgment, and sends touch packets through the runtime. No command
is delivered to an uncreated view. After creation the exact (50,50)
tap and background listener reproduce these UIKit results:

| Case | Native view receives the tap | Background receives the down |
| --- | --- | --- |
| :1750 default acceptance | yes | no |
| :1778 transparent | no | yes |
| :1823 translucent | yes | yes |
| :1868 opaque/default | yes | no |

An accepted tap travels as Down and Up for the same addressed view
and pointer; Flutter's mock counts an accept callback instead of
Incular's forwarded stream. At :1908 the parent vertical drag wins,
no buffered down is sent to the view, and exactly one rejection
carries the original down's native identity, not the later move
or release identity. The repeated :2784 case is actually UIKit
inside the AppKit test group: it mounts UiKitView and uses the
iOS fake; it passed too.

Flutter disables :2626, :2654, :2699 and :2744 unconditionally in this
revision. Incular's AppKit mock controls pass, but do not count as
reference comparisons or prove physical AppKit routing. These are
framework and normalized host-boundary checks, not real-device
validation. All 16 focused native tests passed.

## Recognizer deadlines, mounted replacement, and occlusion

All 18 additional unchanged UIKit cases passed. Nine of these are
duplicates in the AppKit group, but still mount UiKitView with the
iOS fake controller. The native cases use the actual mounted
UiKitView, not a substitute recognizer on a bare controller.

- The native gesture wins on down with Eager, on the 100 px move with
  VerticalDrag, at the 600 ms observed deadline with LongPress, and
  on release for a tap and for default fallback after the parent
  recognizers decline. The competing parent does not claim the touch.
- Rebuilding a default view mid-stream forwards the original up and
  never creates another native view. Changing only the hit policy
  constructs the Eager factory once and does not reset its active
  touch. These comparisons distinguish the label in the source test
  from the actual configured recognizer.
- Before the fix a solid sibling still let UIKit's metadata enter the
  pointer route. ColoredBox and filled Box now stop the sibling search
  on an actual hit. A presented UIKit view whose local bounds contain
  an addressed native down, but whose gesture did not enter the hit
  route, receives one explicit rejection. Both the simple painted
  cover and the translated (150,550) case reject only the original
  native identity. A half-open right edge and a missing native ID
  produce no rejection. Non-UIKit hosts do not run this interceptor
  rule. The frame-space behavior is checked through actual typed
  packets, not an iOS-device assertion.


The [direct global-router comparison](upstream-platform-view-host-placement.md#original-darwin-global-touch-rejection)
separately verifies the four rendering layout originals and the
view-ID-only Darwin wire call. It is not a rerun of the skipped
AppKit widget tests.

## Native acceptance wire detail

The unchanged UIKit defaults and claim-after-release originals at
:1750 and :2074 passed again. The native bridge now interprets a
forwarded Down as arena acceptance and emits one `acceptGesture`
call on `flutter/platform_views`. The StandardMethodCodec mock
requires just the view ID. Up and other samples send no additional
acceptance. An uncontested press accepts on Down; the test with a
parent vertical drag and long press accepts on release, without
starting the parent drag.

All 17 focused runtime checks passed. The optional transport is a
mock-host comparison, not an Apple-device claim. Both originals were
already paired, so no new original registration was counted.

## A losing touch without a separately addressed Down

The UIKit loser original at :1908 and the repeated UIKit fixture
in the AppKit group at :2784 passed again. The retained native
comparison exercises both Apple widget types with an addressed and
an unaddressed Down. When the parent vertical drag wins, no buffered
touch reaches the view. The address-bearing command retains the
original Down ID; an unaddressed Darwin contact instead rejects the
view's current gesture. Neither route sends a second rejection on
release. Android still cannot reject an unaddressed native contact.

All 30 focused runtime packet, platform host, and recognizer tests
passed. The AppKit case here uses a mock host, not a claim about a
real NSView gesture recognizer. Both Flutter originals were already
paired; this recheck does not change the coverage count.

## Removing a UIKit view during a held touch

Two authored, pinned UIKit widget probes exercise the order of the
actual platform-channel calls. A previously accepted press sends only
`dispose` when the widget is removed. If a competing parent has kept
the touch unresolved, removal sends `rejectGesture` before `dispose`.
A later release sends nothing in either case.

The mounted Incular view previously sent only Dispose for the
unresolved touch. Removing its Flutter-side route now rejects the
pending contact before disposing the view. The native fixture checks
the addressed and unaddressed forms, and confirms that a contact the
host has already cancelled is not rejected again. Neither a previously
accepted touch nor a late release produces an additional rejection.

All 27 focused runtime tests passed. These are mock platform-host
checks, not Apple-device runs or new original registration credit.

## Replacing recognizer types while a touch is held

A separate authored Flutter probe adds an eager recognizer to a
mounted UIKit view while its parent is still competing for a press.
The existing view ID gets one `rejectGesture`; the new recognizer
does not receive the old release. The next press produces exactly one
`acceptGesture` with that same ID.

Incular initially discarded the old buffered press silently. The
reconfigured arena now rejects it before retiring its own recognizers.
The native fixture also verifies one new recognizer, no new native
view, empty output for the old release, and the fresh accepted touch's
Down and Up. Rebuilding with the same recognizer types still keeps the
old team and its touches.

All 28 focused native cases and the new pinned Flutter probe passed.
This mock-host comparison does not add original registration credit.

## Changing the native view type during a held touch

Three unchanged Flutter registrations rechecked UIKit/AppKit view
replacement and rebuilding with the same recognizer types. An authored
UIKit probe holds an unresolved touch while the view changes from
`webview` to `map`. Rejection is still addressed to the old view.
Releasing the old contact is silent; a new contact is accepted by the
new view. Flutter's channel sequence is dispose old, create new,
reject old. Incular's typed host receives create new, reject old,
dispose old, so the host can act on the rejection before disposal.

The native test acknowledges the new view and requires its visible
placement before releasing the stale touch. Only the fresh contact
forwards Down and Up. All 21 focused native cases and the authored
Flutter probe passed. The original cases were already paired; this
adds a lifecycle regression, not original registration credit or an
Apple-device result.
