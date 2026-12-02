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
