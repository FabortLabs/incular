//! Asynchronous export of immutable retained pictures. The renderer is
//! dedicated to capture; neither a native window nor the presented scene moves.
use crate::{CapturedFrame, PictureCaptureError, SharedGpuContext, WgpuRenderer};
use incular_core::Size;
use incular_rendering::{DisplayList, LayerImageScene, PaintCommand, expand_pictures};

/// A reusable asynchronous picture exporter. Native captures run on one
/// dedicated worker; web captures submit on the page thread and asynchronously
/// wait for mapped GPU pixels. No capture presents or resizes a window.
pub struct PictureCapture {
    #[cfg(not(target_arch = "wasm32"))]
    queue: std::sync::mpsc::SyncSender<CaptureJob>,
    #[cfg(target_arch = "wasm32")]
    renderer: WgpuRenderer,
}

#[cfg(not(target_arch = "wasm32"))]
struct CaptureJob {
    scene: LayerImageScene,
    reply: futures_channel::oneshot::Sender<Result<CapturedFrame, PictureCaptureError>>,
}

impl PictureCapture {
    /// Creates an independent offscreen renderer. An unavailable GPU/backend
    /// is returned as an error rather than substituting a different renderer.
    pub async fn new() -> Result<Self, PictureCaptureError> {
        Self::create(None).await
    }

    /// Shares an existing renderer's device and caches when the application
    /// already has one, including a browser context with a compatible surface.
    pub async fn with_shared_context(
        shared: SharedGpuContext,
    ) -> Result<Self, PictureCaptureError> {
        Self::create(Some(shared)).await
    }

    #[cfg(not(target_arch = "wasm32"))]
    async fn create(shared: Option<SharedGpuContext>) -> Result<Self, PictureCaptureError> {
        let (queue, jobs) = std::sync::mpsc::sync_channel::<CaptureJob>(1);
        let (ready, initialized) = futures_channel::oneshot::channel();
        std::thread::Builder::new()
            .name("incular-picture-capture".into())
            .spawn(move || {
                let renderer = pollster::block_on(create_renderer(shared));
                let mut renderer = match renderer {
                    Ok(renderer) => renderer,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                if ready.send(Ok(())).is_err() {
                    return;
                }
                while let Ok(job) = jobs.recv() {
                    if job.reply.is_canceled() {
                        continue;
                    }
                    let result = renderer
                        .submit_layer_image(&job.scene)
                        .map_err(PictureCaptureError::Renderer)
                        .and_then(|image| {
                            image.read_rgba8().map_err(PictureCaptureError::Readback)
                        });
                    let _ = job.reply.send(result);
                }
            })
            .map_err(|error| PictureCaptureError::Unsupported(error.to_string()))?;
        initialized.await.map_err(|_| {
            PictureCaptureError::Unsupported("capture worker stopped during startup".into())
        })??;
        Ok(Self { queue })
    }

    #[cfg(target_arch = "wasm32")]
    async fn create(shared: Option<SharedGpuContext>) -> Result<Self, PictureCaptureError> {
        Ok(Self {
            renderer: create_renderer(shared).await?,
        })
    }

    /// Renders an immutable scene (e.g. recorded from a RepaintBoundary)
    /// to tightly packed straight-alpha RGBA8. Native view overlays and
    /// external texture streams cannot be captured by an independent renderer.
    pub async fn capture(
        &mut self,
        scene: LayerImageScene,
    ) -> Result<CapturedFrame, PictureCaptureError> {
        validate_scene(&scene)?;
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (reply, pixels) = futures_channel::oneshot::channel();
            self.queue
                .try_send(CaptureJob { scene, reply })
                .map_err(|error| {
                    PictureCaptureError::Unsupported(format!(
                        "capture worker is busy or stopped: {error}"
                    ))
                })?;
            pixels
                .await
                .map_err(|_| PictureCaptureError::Readback("capture worker stopped".into()))?
        }
        #[cfg(target_arch = "wasm32")]
        {
            self.renderer
                .submit_layer_image(&scene)
                .map_err(PictureCaptureError::Renderer)?
                .read_rgba8_async()
                .await
                .map_err(PictureCaptureError::Readback)
        }
    }

    /// Captures a standalone display list. Pixel ratio is independent of the
    /// window's scale (e.g. 2.0 yields twice the physical resolution).
    pub async fn capture_display_list(
        &mut self,
        list: DisplayList,
        size: Size,
        pixel_ratio: f64,
    ) -> Result<CapturedFrame, PictureCaptureError> {
        self.capture(LayerImageScene::from_display_list(list, size, pixel_ratio)?)
            .await
    }
}

async fn create_renderer(
    shared: Option<SharedGpuContext>,
) -> Result<WgpuRenderer, PictureCaptureError> {
    match shared {
        Some(shared) => WgpuRenderer::new_headless_with_shared(shared).await,
        None => {
            #[cfg(all(target_arch = "wasm32", feature = "webgl"))]
            return create_browser_renderer().await;
            #[cfg(not(all(target_arch = "wasm32", feature = "webgl")))]
            WgpuRenderer::new_headless().await
        }
    }
    .map_err(|error| PictureCaptureError::Renderer(error.to_string()))
}

// WebGL adapter selection requires a compatible canvas. Reuse the public
// surface-aware device bootstrap, which also selects WebGPU when available.
// The temporary canvas is detached and never configured or displayed.
#[cfg(all(target_arch = "wasm32", feature = "webgl"))]
async fn create_browser_renderer() -> Result<WgpuRenderer, PictureCaptureError> {
    use wasm_bindgen::JsCast as _;
    use wgpu::rwh::{
        DisplayHandle, HandleError, HasDisplayHandle, HasWindowHandle, WebCanvasWindowHandle,
        WindowHandle,
    };

    struct CaptureCanvas(web_sys::HtmlCanvasElement);

    impl HasDisplayHandle for CaptureCanvas {
        fn display_handle(&self) -> Result<DisplayHandle<'_>, HandleError> {
            Ok(DisplayHandle::web())
        }
    }
    impl HasWindowHandle for CaptureCanvas {
        fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
            let value: &wasm_bindgen::JsValue = self.0.as_ref();
            let handle = WebCanvasWindowHandle::new(std::ptr::NonNull::from(value).cast());
            // SAFETY: this handle borrows the JsValue of the real canvas
            // kept in self. WindowSurfaceTarget owns self in an Arc for
            // the whole lifetime of the borrowed surface.
            Ok(unsafe { WindowHandle::borrow_raw(handle.into()) })
        }
    }

    let canvas = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.create_element("canvas").ok())
        .and_then(|element| element.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        .ok_or_else(|| {
            PictureCaptureError::Unsupported("could not create detached browser canvas".into())
        })?;
    let shared = SharedGpuContext::new(
        crate::WindowSurfaceTarget::new(std::sync::Arc::new(CaptureCanvas(canvas))),
        incular_config::TransparencyMode::Opaque,
    )
    .await
    .map_err(|error| PictureCaptureError::Renderer(error.to_string()))?;
    WgpuRenderer::new_headless_with_shared(shared)
        .await
        .map_err(|error| PictureCaptureError::Renderer(error.to_string()))
}

fn validate_scene(scene: &LayerImageScene) -> Result<(), PictureCaptureError> {
    let mut pending = vec![scene];
    while let Some(scene) = pending.pop() {
        let list = scene.display_list();
        if list.recording_scope_imbalance() != 0 {
            return Err(PictureCaptureError::InvalidRecording);
        }
        for command in expand_pictures(list.commands()) {
            match command {
                PaintCommand::ExternalTexture { .. } => {
                    return Err(PictureCaptureError::UnsupportedContent);
                }
                PaintCommand::LayerImage { image, .. } => pending.push(image),
                _ => {}
            }
        }
    }
    Ok(())
}

impl CapturedFrame {
    /// Encodes straight-alpha pixels as PNG without waiting on the UI thread.
    /// Consumes the image to avoid a second full-size pixel buffer.
    /// The web encoder yields between bounded chunks and retains exact RGBA8.
    pub async fn encode_png_async(self) -> Result<Vec<u8>, PictureCaptureError> {
        let expected = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|pixels| pixels.checked_mul(4));
        if self.width == 0 || self.height == 0 || expected != Some(self.rgba8.len()) {
            return Err(PictureCaptureError::InvalidDimensions);
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            incular_core::compute(self, encode_png)
                .await
                .map_err(|error| match error {
                    incular_core::ComputeError::Callback(error) => error,
                    scheduling => PictureCaptureError::Encode(scheduling.to_string()),
                })
        }
        #[cfg(target_arch = "wasm32")]
        {
            encode_png_web(self).await
        }
    }
}

fn png_encoder<'a>(
    frame: &CapturedFrame,
    bytes: &'a mut Vec<u8>,
) -> Result<png::Writer<&'a mut Vec<u8>>, PictureCaptureError> {
    let mut encoder = png::Encoder::new(bytes, frame.width, frame.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .map_err(|error| PictureCaptureError::Encode(error.to_string()))
}

#[cfg(not(target_arch = "wasm32"))]
fn encode_png(frame: CapturedFrame) -> Result<Vec<u8>, PictureCaptureError> {
    let mut bytes = Vec::new();
    let mut writer = png_encoder(&frame, &mut bytes)?;
    writer
        .write_image_data(&frame.rgba8)
        .map_err(|error| PictureCaptureError::Encode(error.to_string()))?;
    writer
        .finish()
        .map_err(|error| PictureCaptureError::Encode(error.to_string()))?;
    Ok(bytes)
}

#[cfg(target_arch = "wasm32")]
async fn encode_png_web(frame: CapturedFrame) -> Result<Vec<u8>, PictureCaptureError> {
    use std::io::Write;
    let mut bytes = Vec::new();
    let mut writer = png_encoder(&frame, &mut bytes)?;
    let mut stream = writer
        .stream_writer()
        .map_err(|error| PictureCaptureError::Encode(error.to_string()))?;
    for chunk in frame.rgba8.chunks(64 * 1024) {
        stream
            .write_all(chunk)
            .map_err(|error| PictureCaptureError::Encode(error.to_string()))?;
        yield_browser().await?;
    }
    stream
        .finish()
        .map_err(|error| PictureCaptureError::Encode(error.to_string()))?;
    writer
        .finish()
        .map_err(|error| PictureCaptureError::Encode(error.to_string()))?;
    Ok(bytes)
}

#[cfg(target_arch = "wasm32")]
pub(crate) async fn yield_browser() -> Result<(), PictureCaptureError> {
    let window = web_sys::window()
        .ok_or_else(|| PictureCaptureError::Unsupported("browser window unavailable".into()))?;
    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        if let Err(error) =
            window.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, 0)
        {
            let _ = reject.call1(&wasm_bindgen::JsValue::UNDEFINED, &error);
        }
    });
    wasm_bindgen_futures::JsFuture::from(promise)
        .await
        .map_err(|error| {
            PictureCaptureError::Unsupported(format!("browser scheduling failed: {error:?}"))
        })?;
    Ok(())
}
