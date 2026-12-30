//! The frames that a camera, a screen capture and a video decoder have in
//! common, and the widget that shows them.
//!
//! A [`VideoFrame`] is a handle: the picture stays where the system put it, on
//! the GPU or in a buffer of the driver, and cloning copies nothing. A
//! [`VideoTexture`] takes frames from any thread and keeps the newest for the
//! screen, and a [`VideoView`] is the widget that draws it, the right way up.
//!
//! ```
//! use incular_video::{PhysicalSize, RgbLayout, VideoFrame, VideoTexture, VideoView};
//!
//! let screen = VideoTexture::new();
//! let view = VideoView::new(&screen);
//! // Later, on whatever thread the frames come from:
//! let size = PhysicalSize::new(2, 1);
//! let frame = VideoFrame::from_rgb(RgbLayout::Rgba, size, vec![255; 8]).expect("8 bytes");
//! screen.show(frame);
//! # drop(view);
//! ```

mod frame;
mod native;
mod pixels;
mod texture;
mod view;

pub use frame::{Rotation, VideoFrame};
pub use incular_platform::PhysicalSize;
#[cfg(target_os = "linux")]
pub use incular_wgpu::{DmaBuf, DmaBufPlane};
pub use incular_wgpu::{RgbLayout, YuvColor, YuvLayout, YuvMatrix, YuvRange};
#[cfg(target_os = "windows")]
pub use native::SharedTexture;
#[cfg(target_os = "android")]
pub use native::{FrameQueue, FrameReader};
pub use pixels::{FramePixels, FramePlanes, InvalidFrame, PixelLayout, PixelPlane};
pub use texture::VideoTexture;
pub use view::VideoView;
