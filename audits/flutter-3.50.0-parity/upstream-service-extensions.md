# Service extensions and the widget inspector service

The earlier comparisons verified much of the behavior behind Flutter's
service extensions and left the rows open because Incular had no service: no
registered names, string parameters, JSON replies or state-changed events.
`Application::call_service_extension` now provides that surface. The DevTools
protocol carries it to tools (`CallServiceExtension`, `ServiceEvent`) over a
WebSocket rather than the Dart VM service. The originals do not assert the
transport: each calls the registered callback and compares its reply.

Native tests: `flutter350_service_extensions` and
`flutter350_widget_inspector_service` in `crates/incular-runtime/tests`. The
originals passed on the pinned reference in the earlier notes; they were not
rerun here. Names work with and without the `ext.flutter.` prefix.

## Named extensions

Matched, each by a native test that passed:

| Originals in `foundation/service_extensions_test.dart` | Checked natively |
| --- | --- |
| :403, :482, :545, :1088, :1151, :1214 | The default reads `false`. A changed value answers at once and requests one frame; the same value again requests none; turning it off requests one. |
| :1020 repaintRainbow | Turning it on requests no frame, turning it off requests one. |
| :612, :658, :704, :750 | Each flag is independent, reads back and never wakes the view. The `tracing` spans the flags open are not asserted, as in the originals. |
| :241, :796, :1309 | The shared value reads back and never wakes the view. |
| :1359 timeDilation | Values are Dart doubles as text (`1.0`, `100.0`); writes announce, reads do not. |
| :839 evict | Answers an empty value. Eviction itself is in [the root comparison](upstream-foundation-diagnostics.md#named-eviction-on-the-actual-root-asset-bundle). |
| :1436, :1460 | Settable strings, empty by default, that do not wake the view. |
| :1277 reassemble | Incomplete until the requested frame is drawn, then the builder has run once more. |
| :892 platformOverride, :1423 brightnessOverride | An unknown platform restores the host's. The reply completes with the rebuilt frame. A brightness the host reports meanwhile does not end the override. |
| :884 exit | Ends the application. |

Every write posts `Flutter.ServiceExtensionStateChanged` with the full
extension name and the new value as text.

Written, but without a passing run, so still open: :281, :294, :312, :363 and
:382 (the text dumps). Their test stopped at an earlier assertion on the
first-frame flags. `:335 debugDumpLayerTree` stays partial in any case:
Incular's layers have no engine layer object and no handle count, and the
dump does not invent those lines.

## Inspector service

These need the `devtools` feature. Tokens are grouped `inspector-N` ids.

| Originals in `widgets/widget_inspector_test.dart` | Checked natively |
| --- | --- |
| :3416, :3440 | One token across groups, invalid after the last is disposed; an extra `isolateId` is ignored. |
| :1779, :3465 | Only a changed selection notifies; elements, render objects and ids select; other values do not. |
| :1818 | A selected element that leaves the tree is no longer selected, still serializes, and selecting it again clears the selection. |
| :1910, :3551 | Every property carries the token of its value. |
| :3593, :3630 | Children in order with their properties; a property lists `children` only from depth 3. |
| :4852 | Announced on each write with a boolean, notified on each change, without requesting a frame. |
| :5789 | `Flutter.Error` events count from the last reassemble. |

Still open:

- :5390, :5503, :5547, :5666 and :5730, the layout explorer. The `Row` reply
  matched, but the test then failed on `Flexible`, which has no render object
  of its own in Flutter. The correction has not been compiled.
- :2722, :2776, :2813, :2878, :2944, :3009, :3079 and :6129, the summary and
  full trees. The tests that cover each assertion have not been compiled.
- The `createdByLocalProject` rows. The service marks a widget by project
  root in the same JSON, but only a widget that called
  `track_inspector_source()`; Flutter's compiler records every widget. The
  recording rows :2278, :3150, :6248, :6282 and :4456 are open for the same
  reason.
- :2382, :2397, :2413 and :2433 get the original's `navigate` event, but also
  require `developer.inspect`, which hands a live object to the Dart VM.
- :4946: the switch belongs to the `Application`, not to a static on
  `WidgetsApp`.
- :3689 walks an arbitrary cyclic Dart diagnostic; the service describes
  mounted elements only.
- `widget_inspector_structure_error_test.dart:20` expects structured errors
  to be on by default; here a tool turns them on.
- `trackRebuildDirtyWidgets`, `trackRepaintWidgets` and `screenshot`
  (:4429, :4502, :4724, :5042, :5880, :6000) are not registered, because
  nothing stands behind them yet.
