//! What a browser shows itself: video elements and WebCodecs frames.

use crate::{
    VideoFrame,
    frame::{Opened, Picture},
    pixels::{PixelLayout, ReadPlanes, Tight},
};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_wgpu::{GpuDevice, GpuTexture, GpuTextureError, RgbLayout, wgpu::ExternalImageSource};
use std::{cell::OnceCell, time::Duration};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement, HtmlMediaElement, HtmlVideoElement};

pub(crate) enum NativePicture {
    /// Whatever the element shows when it is drawn or read.
    Element(HtmlVideoElement),
    Frame(OwnedFrame),
}

/// A page without shared memory has one thread, so nothing crosses threads.
#[cfg(not(target_feature = "atomics"))]
// SAFETY: as above.
unsafe impl Send for NativePicture {}
#[cfg(not(target_feature = "atomics"))]
// SAFETY: as above.
unsafe impl Sync for NativePicture {}

/// Browsers have few of these, and collect them late.
pub(crate) struct OwnedFrame(web_sys::VideoFrame);

impl Drop for OwnedFrame {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[derive(Default)]
pub(crate) struct Imports {}

impl VideoFrame {
    /// What a video element shows, for a camera or a captured screen that plays
    /// in it. `None` while it has no picture, such as while it loads or seeks.
    ///
    /// The frame does not hold on to the picture: it is what the element shows
    /// when the frame is drawn or read. Once the element has none any more,
    /// reading answers [`DeviceError::Unavailable`]. Make a frame for each
    /// callback of the element's `requestVideoFrameCallback`.
    #[must_use]
    pub fn from_video_element(element: HtmlVideoElement) -> Option<Self> {
        let size = PhysicalSize::new(element.video_width(), element.video_height());
        let time = Duration::try_from_secs_f64(element.current_time()).unwrap_or_default();
        (has_picture(&element) && !size.is_zero()).then(|| {
            Self::new(Picture::Native(NativePicture::Element(element)), size).with_timestamp(time)
        })
    }

    /// A frame of a WebCodecs decoder or a `MediaStreamTrackProcessor`. It is
    /// closed with the last clone.
    #[must_use]
    pub fn from_browser_frame(frame: web_sys::VideoFrame) -> Self {
        let size = PhysicalSize::new(frame.display_width(), frame.display_height());
        let microseconds = frame.timestamp();
        let time = Duration::try_from_secs_f64(microseconds / 1e6).unwrap_or_default();
        Self::new(
            Picture::Native(NativePicture::Frame(OwnedFrame(frame))),
            size,
        )
        .with_timestamp(time)
    }

    /// The picture as a WebCodecs frame of its own, for browser APIs that take
    /// one. It has the timestamp of this frame, but its crop and its rotation
    /// are left to you, and you have to close it. `None` for a frame in CPU
    /// memory.
    ///
    /// # Errors
    ///
    /// The browser does not give the picture out, for example that of a video
    /// from another site.
    pub fn to_browser_frame(&self) -> Result<Option<web_sys::VideoFrame>, DeviceError> {
        let Picture::Native(native) = &*self.picture else {
            return Ok(None);
        };
        let init = web_sys::VideoFrameInit::new();
        init.set_timestamp_f64(self.timestamp().as_micros() as f64);
        let copy = match native {
            NativePicture::Element(element) => {
                web_sys::VideoFrame::new_with_html_video_element_and_video_frame_init(
                    element, &init,
                )
            }
            NativePicture::Frame(frame) => {
                web_sys::VideoFrame::new_with_video_frame_and_video_frame_init(&frame.0, &init)
            }
        };
        copy.map(Some).map_err(|error| DeviceError::Platform {
            code: 0,
            message: format!("the browser does not give the frame out: {error:?}"),
        })
    }
}

/// Browsers refuse to draw it otherwise. It knows its size before that.
fn has_picture(element: &HtmlVideoElement) -> bool {
    element.ready_state() >= HtmlMediaElement::HAVE_CURRENT_DATA
}

impl NativePicture {
    pub(crate) fn open(
        &self,
        gpu: &GpuDevice,
        kept: Option<GpuTexture>,
        _imports: &mut Imports,
    ) -> Result<Opened, GpuTextureError> {
        let source = match self {
            Self::Element(element) if !has_picture(element) => {
                return Err(GpuTextureError::Rejected("the video has no picture".into()));
            }
            Self::Element(element) => ExternalImageSource::HTMLVideoElement(element.clone()),
            Self::Frame(frame) => ExternalImageSource::VideoFrame(Clone::clone(&frame.0)),
        };
        let texture = gpu.copy_browser_frame(source, kept)?;
        Ok(Opened {
            kept: Some(texture.clone()),
            texture,
            reads_frame: false,
        })
    }

    /// Browsers show pixels only through a canvas, in RGBA.
    pub(crate) fn read(&self) -> Result<ReadPlanes, DeviceError> {
        if let Self::Element(element) = self
            && !has_picture(element)
        {
            // Its camera or capture was closed. Drawing it would do nothing.
            return Err(DeviceError::Unavailable);
        }
        let (width, height) = match self {
            Self::Element(element) => (element.video_width(), element.video_height()),
            Self::Frame(frame) => (frame.0.display_width(), frame.0.display_height()),
        };
        let pixels = with_canvas(width, height, |context| {
            // The last frame would show through a translucent one.
            context.clear_rect(0., 0., width.into(), height.into());
            match self {
                Self::Element(element) => {
                    context.draw_image_with_html_video_element(element, 0., 0.)?;
                }
                Self::Frame(frame) => {
                    context.draw_image_with_video_frame(&frame.0, 0., 0.)?;
                }
            }
            let picture = context.get_image_data(0., 0., width.into(), height.into())?;
            Ok(picture.data().0)
        })
        .map_err(|error| DeviceError::Platform {
            code: 0,
            message: format!("the browser cannot read the frame: {error:?}"),
        })?;
        Ok(ReadPlanes {
            layout: PixelLayout::Rgb(RgbLayout::Rgba),
            planes: Box::new(Tight::new(pixels, [(0, width * 4)])),
            color: None,
            size: Some(PhysicalSize::new(width, height)),
        })
    }
}

/// Runs `draw` with the canvas that all frames are read through.
fn with_canvas<T>(
    width: u32,
    height: u32,
    draw: impl FnOnce(&CanvasRenderingContext2d) -> Result<T, JsValue>,
) -> Result<T, JsValue> {
    thread_local! {
        static CANVAS: OnceCell<(HtmlCanvasElement, CanvasRenderingContext2d)> =
            const { OnceCell::new() };
    }
    CANVAS.with(|kept| {
        if kept.get().is_none() {
            let document = web_sys::window()
                .and_then(|window| window.document())
                .ok_or("no page")?;
            let canvas: HtmlCanvasElement = document.create_element("canvas")?.unchecked_into();
            // Kept in memory instead of on the GPU, which is slow to read.
            let options = js_sys::Object::new();
            js_sys::Reflect::set(&options, &"willReadFrequently".into(), &JsValue::TRUE)?;
            let context = canvas
                .get_context_with_context_options("2d", &options)?
                .ok_or("no 2D canvas")?
                .unchecked_into();
            let _ = kept.set((canvas, context));
        }
        let (canvas, context) = kept.get().expect("set above");
        if canvas.width() != width || canvas.height() != height {
            canvas.set_width(width);
            canvas.set_height(height);
        }
        draw(context)
    })
}
