//! Brings frames to an encoder: upright, cropped, and without a detour through
//! the CPU for those that the browser has itself.

use super::js::{self, object};
use crate::picture::{encoded_color, write_nv12};
use incular_platform::{PhysicalSize, device::DeviceError};
use incular_video::{FramePixels, Rotation, VideoFrame, YuvColor, YuvMatrix, YuvRange};
use js_sys::{Array, Uint8Array};
use std::{
    future::Future as _,
    pin::pin,
    task::{Context, Poll, Waker},
};
use wasm_bindgen::{JsCast as _, JsValue};
use web_sys::{
    DomRectInit, OffscreenCanvas, OffscreenCanvasRenderingContext2d, VideoFrameBufferInit,
    VideoFrameInit,
};

/// Closed when it goes: browsers have few of these, and collect them late.
pub(super) struct Ready(pub(super) web_sys::VideoFrame);

impl Drop for Ready {
    fn drop(&mut self) {
        self.0.close();
    }
}

pub(super) struct Input {
    /// What the encoder gets.
    size: PhysicalSize,
    /// For frames that have to be turned.
    canvas: Option<(OffscreenCanvas, OffscreenCanvasRenderingContext2d)>,
    /// For frames in CPU memory.
    pixels: Vec<u8>,
}

impl Input {
    pub(super) const fn new(size: PhysicalSize) -> Self {
        Self {
            size,
            canvas: None,
            pixels: Vec::new(),
        }
    }

    /// `frame` as the encoder needs it, for `time` in microseconds.
    pub(super) fn bring(&mut self, frame: &VideoFrame, time: f64) -> Result<Ready, DeviceError> {
        let Some(stored) = frame.to_browser_frame()? else {
            return self.copy(frame, time);
        };
        let stored = Ready(stored);
        let failure = |error: JsValue| js::failure(&error);
        match self.cut(frame, &stored.0) {
            Cut::Nothing => Ok(stored),
            Cut::Sides(area) => {
                let init = VideoFrameInit::new();
                init.set_timestamp_f64(time);
                init.set_visible_rect(&area);
                web_sys::VideoFrame::new_with_video_frame_and_video_frame_init(&stored.0, &init)
                    .map(Ready)
                    .map_err(failure)
            }
            Cut::Redraw => self.draw(frame, &stored.0, time).map_err(failure),
        }
    }

    fn cut(&self, frame: &VideoFrame, stored: &web_sys::VideoFrame) -> Cut {
        // New browsers have frames that carry a rotation or a flip.
        let is_turned = frame.rotation() != Rotation::None
            || js::number(stored, "rotation") != 0.
            || js::get(stored, "flip").is_truthy();
        let Some(visible) = stored.visible_rect().filter(|_| !is_turned) else {
            return Cut::Redraw;
        };
        let shown = (stored.display_width(), stored.display_height());
        // The pixels are not square.
        if (visible.width(), visible.height()) != (shown.0.into(), shown.1.into()) {
            return Cut::Redraw;
        }
        let (left, top, _) = frame.crop();
        if (left, top) == (0, 0) && shown == (self.size.width, self.size.height) {
            return Cut::Nothing;
        }
        let (x, y) = (visible.x() + f64::from(left), visible.y() + f64::from(top));
        // Two pixels share a color.
        if x % 2. != 0. || y % 2. != 0. {
            return Cut::Redraw;
        }
        let area = DomRectInit::new();
        area.set_x(x);
        area.set_y(y);
        area.set_width(self.size.width.into());
        area.set_height(self.size.height.into());
        Cut::Sides(area)
    }

    /// Lets the browser turn the picture, on the GPU where it can.
    fn draw(
        &mut self,
        frame: &VideoFrame,
        stored: &web_sys::VideoFrame,
        time: f64,
    ) -> Result<Ready, JsValue> {
        let (canvas, context) = match &mut self.canvas {
            Some(canvas) => canvas,
            none => none.insert(canvas(self.size)?),
        };
        let (left, top, area) = frame.crop();
        let [width, height] = [area.width, area.height].map(f64::from);
        match frame.rotation() {
            Rotation::None => context.set_transform(1., 0., 0., 1., 0., 0.)?,
            Rotation::Quarter => context.set_transform(0., 1., -1., 0., height, 0.)?,
            Rotation::Half => context.set_transform(-1., 0., 0., -1., width, height)?,
            Rotation::ThreeQuarters => context.set_transform(0., -1., 1., 0., 0., width)?,
        }
        context.draw_image_with_video_frame_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
            stored,
            left.into(),
            top.into(),
            width,
            height,
            0.,
            0.,
            width,
            height,
        )?;
        let init = VideoFrameInit::new();
        init.set_timestamp_f64(time);
        web_sys::VideoFrame::new_with_offscreen_canvas_and_video_frame_init(canvas, &init)
            .map(Ready)
    }

    fn copy(&mut self, frame: &VideoFrame, time: f64) -> Result<Ready, DeviceError> {
        let pixels = read(frame)?;
        let PhysicalSize { width, height } = self.size;
        let (stride, rows) = (width as usize, height as usize);
        self.pixels.resize(stride * rows / 2 * 3, 0);
        let (luma, chroma) = self.pixels.split_at_mut(stride * rows);
        write_nv12(frame, &pixels, luma, chroma, stride);
        let data = Uint8Array::from(&*self.pixels);
        let init: VideoFrameBufferInit = object([
            ("format", "NV12".into()),
            ("codedWidth", width.into()),
            ("codedHeight", height.into()),
            ("timestamp", time.into()),
            ("colorSpace", color_space(encoded_color(&pixels))),
            // Spares a second copy.
            ("transfer", Array::of1(&data.buffer()).into()),
        ])
        .unchecked_into();
        web_sys::VideoFrame::new_with_u8_array_and_video_frame_buffer_init(&data, &init)
            .map(Ready)
            .map_err(|error| js::failure(&error))
    }
}

/// What a frame of the browser needs before it is encoded.
enum Cut {
    Nothing,
    /// Only this area is seen.
    Sides(DomRectInit),
    /// It has to go through a canvas.
    Redraw,
}

fn canvas(
    size: PhysicalSize,
) -> Result<(OffscreenCanvas, OffscreenCanvasRenderingContext2d), JsValue> {
    let canvas = OffscreenCanvas::new(size.width, size.height)?;
    let options = object([("alpha", false.into())]);
    let context = canvas
        .get_context_with_context_options("2d", &options)?
        .ok_or("no 2D canvas")?;
    Ok((canvas, context.unchecked_into()))
}

/// Frames in CPU memory are there at once.
fn read(frame: &VideoFrame) -> Result<FramePixels, DeviceError> {
    match pin!(frame.read()).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(pixels) => pixels,
        Poll::Pending => Err(crate::failure("the frame cannot be read")),
    }
}

fn color_space(color: YuvColor) -> JsValue {
    let (primaries, transfer, matrix) = match color.matrix {
        YuvMatrix::Bt601 => ("smpte170m", "smpte170m", "smpte170m"),
        YuvMatrix::Bt709 => ("bt709", "bt709", "bt709"),
        YuvMatrix::Bt2020 => ("bt2020", "bt709", "bt2020-ncl"),
    };
    object([
        ("primaries", primaries.into()),
        ("transfer", transfer.into()),
        ("matrix", matrix.into()),
        ("fullRange", (color.range == YuvRange::Full).into()),
    ])
}
