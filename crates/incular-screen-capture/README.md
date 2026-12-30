# incular-screen-capture

Captures the screen, as a stream of frames that stays on the GPU or as one
screenshot, with the same calls on every platform. Applications reach it as
`incular::screen_capture`, with the feature `screen-capture`.

```rust
use incular_platform::device::DeviceError;
use incular_screen_capture as screen_capture;

async fn share() -> Result<(), DeviceError> {
    // The system asks the user what to capture. `None`: they closed the dialog.
    let Some(capture) = screen_capture::start().await? else {
        return Ok(());
    };
    // `capture.view()` is a widget that shows it.
    let mut frames = capture.frames();
    while let Some(frame) = frames.try_next().await? {
        println!("{:?}", frame.size());
    }
    Ok(()) // The user stopped it.
}
```

| Contract | Value |
| --- | --- |
| API class | application; items are Beta unless the crate-root contract states otherwise. |
| Support | Android 8+, iOS 16+ (the app itself), macOS 12.3+, Windows 10 1903+, Linux (the ScreenCast portal with PipeWire, or X11) and browsers with `getDisplayMedia`. Any other target answers `Unsupported`. |
| Ownership | Captures the screen, as frames or a screenshot. |

## What each system does

| System | Through | `start` captures | Names a display | Frames |
| --- | --- | --- | --- | --- |
| Android | `MediaProjection`, in Kotlin | what the user chooses | no | hardware buffers, no copy with Vulkan |
| iOS | ReplayKit | the app itself | no | `CVPixelBuffer`s, no copy |
| macOS | ScreenCaptureKit | what the user chooses; before macOS 14 the main display | yes, with the permission | `CVPixelBuffer`s, no copy |
| Windows | Windows.Graphics.Capture | what the user chooses | yes | shared Direct3D textures, copied once by the GPU |
| Linux, Wayland | the ScreenCast portal and PipeWire | what the user chooses | no | dma-bufs or shared memory |
| Linux, X11 | the portal, or X11 itself | what the user chooses, or the main display | yes | shared memory |
| Web | `getDisplayMedia` in a video element | what the user chooses | no | copied by the GPU |

- The capture's handle ends it: dropping the last `ScreenCapture` stops it, and
  gives the system its buffers back even if a view still shows its texture.
- Systems send a frame when something on the screen changes. The newest one is
  kept, so that a new reader starts with it.
- A user who stops the capture in the system's own controls ends the frames
  without an error.
- PipeWire is loaded when it is used, so an app starts without it.
- Sound is not captured.

`TestScreen` stands in for a device in tests, and `fake` for a user who closes
the dialog.
