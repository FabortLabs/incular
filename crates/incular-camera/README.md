# incular-camera

The device's cameras: a preview that stays on the GPU, photos, and frames for
barcodes or machine vision, with the same calls on every platform. Applications
reach it as `incular::camera`, with the feature `camera`.

```rust
use incular_camera::{self as camera, Camera, CameraOptions};
use incular_platform::device::DeviceError;

async fn selfie() -> Result<Vec<u8>, DeviceError> {
    let camera: Camera = camera::open_with(CameraOptions::new().front()).await?;
    // `camera.view()` is a widget with the preview.
    Ok(camera.photo().await?.into_jpeg())
}
```

| Contract | Value |
| --- | --- |
| API class | application; items are Beta unless the crate-root contract states otherwise. |
| Support | Android 8+, iOS 16+, macOS, Windows, Linux (V4L2) and browsers (`getUserMedia`). Any other target answers `Unsupported`. |
| Ownership | The device's cameras: preview, photos and frames. |

## What each system does

| System | Through | Frames | Photos | Zoom | Torch |
| --- | --- | --- | --- | --- | --- |
| Android | Camera2, in Kotlin | hardware buffers, no copy with Vulkan | the sensor's full size | the lenses' own | yes |
| iOS | AVFoundation | `CVPixelBuffer`s, no copy | the largest the format allows | the lenses' own | yes |
| macOS | AVFoundation | `CVPixelBuffer`s, no copy | made of a frame | cuts frames | no |
| Windows | Media Foundation | copied twice: out of the driver, to the GPU | made of a frame | cuts frames | no |
| Linux | V4L2 | the driver's mapped buffers, copied to the GPU; MJPEG is decoded first | made of a frame | cuts frames | no |
| Web | `getUserMedia` in a video element | copied by the GPU | made of a frame, compressed by the browser | cuts frames | where the browser offers it |

- The camera's handle ends it: dropping the last `Camera` turns it off, and
  gives the driver its buffers back even if a view still shows its texture.
- While a phone's app is in the background, the system has the camera. It comes
  back by itself. Many iPads also take it while another app is beside this one:
  the picture stands still then, and `open` answers `Busy`.
- Windows N needs its Media Feature Pack. Without it the app runs, and opening
  a camera answers `Unsupported`.
- Linux cameras that need libcamera, as some newer laptops do, and sandboxes
  without access to `/dev/video*` have no V4L2 device and are not found.
- `frames()` plugs into `incular-codec` for a compressed video. There is no writer
  for MP4 files yet.

`TestCamera` stands in for a device in tests, and `fake` for one that fails.
`tests/video4linux.rs` films with a real `/dev/video*` where there is one.
