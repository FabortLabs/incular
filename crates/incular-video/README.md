# incular-video

The video frames that Incular's camera, screen capture and codecs have in
common, and the widget that shows them. Applications reach it as
`incular::video`, with the feature `video`.

- `VideoFrame` is a handle to one picture. The picture stays where the system
  put it, and a clone copies nothing. `read` shows it to the CPU: the planes as
  they are, or copies in RGBA or of only the brightness.
- `VideoTexture` takes frames from any thread and keeps the newest for the
  screen. A frame that a newer one overtakes costs nothing.
- `VideoView` draws a texture, cropped and the right way up. A new frame
  repaints it without a build or layout.

```rust
use incular_video::{PhysicalSize, RgbLayout, VideoFrame, VideoTexture, VideoView};

let screen = VideoTexture::new();
let view = VideoView::new(&screen); // put it into the tree

// On whatever thread the frames come from:
let size = PhysicalSize::new(2, 1);
screen.show(VideoFrame::from_rgb(RgbLayout::Rgba, size, vec![255; 8])?);
# drop(view);
# Ok::<(), incular_video::InvalidFrame>(())
```

| Contract | Value |
| --- | --- |
| API class | application; items are Beta unless the crate-root contract states otherwise. |
| Support | Every system. The frames a system hands over on the GPU open without a copy where the renderer can; others are copied once. |
| Ownership | Video frames of cameras, screens and decoders, and the widget that shows them. |

## Making frames

| Where the picture is | Constructor | Copies to show it | `read` |
| --- | --- | --- | --- |
| CPU memory, everywhere | `from_planes`, `from_yuv`, `from_rgb` | One, by the CPU | Yes |
| Android: an `ImageReader`'s surface | `FrameReader::camera`, `FrameReader::yuv`, `FrameReader::rgb`, `FrameQueue::yuv` | None with Vulkan, else one | Yes |
| iOS, macOS: a `CVPixelBuffer` | `from_pixel_buffer` | None, but one in a simulator | Yes |
| Linux: a dma-buf | `from_dma_buf` | None with Vulkan, else one | Yes, with the linear layout |
| Windows: a shared Direct3D texture | `from_shared_texture` | None with Direct3D on the same GPU, else two | Yes, copied by the GPU first |
| Web: a video element or a WebCodecs `VideoFrame` | `from_video_element`, `from_browser_frame` | One, by the GPU | Yes, by way of a canvas |

`from_planes` takes an object that owns the memory, such as a mapped buffer of a
driver, and drops it with the last clone of the frame. Reuse the `Arc` of a
dma-buf or a shared texture from frame to frame: each is opened once.

A `VideoTexture` holds on to at most two frames, plus those whose commands the
GPU has yet to finish. Producers should have four buffers or more.

HDR pictures are not tone mapped, and ten bits a sample are shown as eight.
