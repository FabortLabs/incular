# Widget gesture feedback

## Mounted gesture feedback

Ran all six original cases in the pinned Flutter
`packages/flutter/test/widgets/feedback_test.dart`, from the Android default
group and the explicit iOS platform variants. The Incular fixture
`flutter350_widget_feedback` drives real mounted pointer callbacks on a
gesture widget with semantics enabled. It verifies the exact semantic event
and node, platform requests, and whether feedback preceded the original
callback.

| Gesture | Android | iOS |
| --- | --- | --- |
| Tap | Tap event and one click; no haptic | Tap event only |
| Long press | LongPress event and one plain vibration; no click | LongPress event, one click and one heavy impact |

The Android callback wrappers emit feedback before running the supplied
handler. Additional Incular assertions leave absent handlers absent and
prevent a retained handle from emitting after its builder is unmounted.
The 18 adjacent mounted RawTooltip tests passed after its feedback policy
was shared with this implementation.

The comparison observes window-local requests with test host callbacks,
as Flutter uses mocked platform handlers. It does not certify physical
speaker or vibration output on either mobile embedder.

## Mobile host delivery

The shared mobile engine binds sound and haptic requests to the first window
and drains them together, in submission order, after the shell releases
its runtime borrow. The new engine test mounts an iOS-targeted widget and
checks a silent tap, then click followed by heavy impact, then an explicit
tick. An empty second drain and a separate engine are both unchanged.
All six focused mobile engine tests passed without a graphics surface.

The pinned Android host uses the Activity decor view for click and the
matching haptic constant, with notification effects gated at API 30. The
pinned iOS host uses AudioToolbox click/tick and standard vibration, plus
the corresponding UIKit generators. Incular uses those same APIs and
mappings. The real Rust adapters type-checked in isolation against their
Android JNI and iOS UIKit bindings on the two ARM64 targets. The full iOS
cross-check stops in `psm` because the cloud lacks Xcode/`xcrun`; the
full Android build requires an NDK and Android SDK. Kotlin, application
linking and physical feedback are not certified by these checks. No
additional framework registration is counted.
