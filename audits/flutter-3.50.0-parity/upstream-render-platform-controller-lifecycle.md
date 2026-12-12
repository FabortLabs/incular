# Rendering platform-view controller lifecycle

Four unchanged pinned tests in `rendering/platform_view_test.dart`
passed. The three new native tests and the 44 existing platform-view
integration checks passed. These drive the runtime and its real model of
host commands and acknowledgements; they do not launch Android or iOS.

| Original line | Native comparison |
| --- | --- |
| 228, reset creation callback after controller change | Partial. Replacing a pending owned view disposes the old host controller. Its delayed acknowledgment neither reports through the old callback nor wakes the view. The replacement reports its own ID once. Incular does not expose Flutter's RenderAndroidView callback-list registration. |
| 260, visual appearance after texture creation | Partial. A pending native view appears only as a placeholder. Its host acknowledgment schedules a frame; only the next frame issues a visible host placement. Flutter inserts an Android TextureLayer instead of placing a host-owned surface. |
| 304, do not repaint a disposed render object | Paired. The caller-owned native controller still accepts the host's delayed creation, but the retired render identity has no paint work and cannot request a frame. A remount observes the created controller and places it without a second Create. The native regression reproduced the extra frame request before the fix. |
| 406, set the same controller | Paired. A mounted surface assigned the same controller retains its render object, never marks paint dirty or increases actual paint work, and emits no duplicate host commands. |

Two exact behavioral comparisons add paired credit. Existing tests for
focus, create/resize and pointer routing remained green.

```sh
bash audits/flutter-3.50.0-parity/run-reference-linux.sh upstream rendering/platform_view_test.dart \
  'created callback is reset when controller is changed' \
  'render object changed its visual appearance after texture is created' \
  'markNeedsPaint does not get called on a disposed RO' \
  'markNeedsPaint does not get called when setting the same viewController'
cargo test --locked --offline -j1 -p incular-runtime --features devtools,hot-reload \
  --test flutter350_platform_view_controller_lifecycle --test platform_views -- --test-threads=1
```
