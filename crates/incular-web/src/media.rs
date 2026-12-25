//! Videos and sounds, played by `<video>` elements.
//!
//! The renderer copies their frames into a texture, so widgets can cover, clip
//! and turn the picture. A page may only read the frames of another site when
//! that site allows it (CORS). A video that is not allowed plays as an element
//! above the canvas instead.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    rc::{Rc, Weak},
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use incular_core::Size;
use incular_platform::PhysicalSize;
use incular_runtime::UiDispatcher;
use incular_wgpu::{
    GpuDevice, GpuTexture, GpuTextureSource, TextureAlpha, external_texture,
    wgpu::{
        self, CopyExternalImageDestInfo, CopyExternalImageSourceInfo, Extent3d, Origin2d, Origin3d,
        PredefinedColorSpace, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
        TextureUsages,
    },
};
use incular_widgets::{
    DurationRange, MediaError, MediaEvent, MediaEvents, MediaKind, MediaPlayerBackend,
    MediaPlayerPlatform, MediaRequest, MediaSource, VideoPicture,
};
use wasm_bindgen::{JsCast as _, JsValue, closure::Closure};
use web_sys::{Document, HtmlElement, HtmlVideoElement};

use crate::{HtmlElementView, register_view_factory};

/// The view type of a video shown as an element.
const VIEW_TYPE: &str = "incular-video";

thread_local! {
    static NEXT_ID: Cell<u64> = const { Cell::new(0) };
    /// The renderer's side of a player must be `Send`, which an element is
    /// not, so it finds it here.
    static ELEMENTS: RefCell<BTreeMap<u64, HtmlVideoElement>> =
        const { RefCell::new(BTreeMap::new()) };
}

/// Plays this thread's videos in elements of the page.
pub(crate) fn install(dispatcher: UiDispatcher) {
    register_view_factory(VIEW_TYPE, |_, params| {
        let video = params
            .and_then(serde_json::Value::as_u64)
            .and_then(element)
            .ok_or("the video is gone")?;
        // A box of its own for each view: the element moves to the newest, and
        // the view it leaves takes only the box away.
        let holder: HtmlElement = document()?.create_element("div")?.unchecked_into();
        for (name, value) in [("width", "100%"), ("height", "100%")] {
            holder.style().set_property(name, value)?;
            video.style().set_property(name, value)?;
        }
        video.style().set_property("object-fit", "fill")?;
        video.style().set_property("display", "block")?;
        holder.append_child(&video)?;
        Ok(holder)
    });
    incular_widgets::internal::install_media_player_platform(Rc::new(ElementPlayers {
        dispatcher,
    }));
}

fn document() -> Result<Document, JsValue> {
    web_sys::window()
        .and_then(|window| window.document())
        .ok_or_else(|| JsValue::from("no document"))
}

fn element(id: u64) -> Option<HtmlVideoElement> {
    ELEMENTS.with_borrow(|elements| elements.get(&id).cloned())
}

struct ElementPlayers {
    dispatcher: UiDispatcher,
}

impl MediaPlayerPlatform for ElementPlayers {
    fn create(
        &self,
        request: &MediaRequest,
        events: MediaEvents,
    ) -> Result<Box<dyn MediaPlayerBackend>, MediaError> {
        let failed = |message: &str| MediaError::Playback(message.into());
        let mut blob = None;
        let url = match &request.source {
            MediaSource::Network(url) => url,
            MediaSource::Bytes(bytes) => {
                let made = BlobUrl::new(bytes).map_err(|_| failed("the page cannot keep it"))?;
                &blob.insert(made).0
            }
            MediaSource::File(_) | MediaSource::ContentUri(_) => {
                return Err(failed("a web page can only play addresses and bytes"));
            }
        };
        if !request.http_headers.is_empty() {
            tracing::warn!("a web page cannot send HTTP headers for a video; they are left out");
        }
        let element: HtmlVideoElement = document()
            .and_then(|document| document.create_element("video"))
            .map_err(|_| failed("the page cannot make a video element"))?
            .unchecked_into();
        // Asks the server whether the page may read the frames. Its own files
        // need no permission.
        if request.kind == MediaKind::Video {
            element.set_cross_origin(Some("anonymous"));
        }
        element.set_preload("auto");
        // Phones would play it in full screen otherwise.
        let _ = element.set_attribute("playsinline", "");
        element.set_src(url);

        let id = NEXT_ID.replace(NEXT_ID.get() + 1);
        ELEMENTS.with_borrow_mut(|elements| elements.insert(id, element.clone()));
        let state = Rc::new(State {
            element,
            id,
            kind: request.kind,
            _blob: blob,
            events,
            dispatcher: self.dispatcher.clone(),
            texture: Frames {
                id,
                texture: Arc::default(),
            },
            as_view: Cell::new(false),
            ready: Cell::new(false),
            playing: Cell::new(false),
            buffering: Cell::new(false),
            size: Cell::new(Size::ZERO),
            listeners: RefCell::default(),
            frame_callback: RefCell::default(),
        });
        state.listen();
        Ok(Box::new(Player(state)))
    }
}

/// The address of bytes in the page's memory.
struct BlobUrl(String);

impl BlobUrl {
    fn new(bytes: &[u8]) -> Result<Self, JsValue> {
        let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
        let blob = web_sys::Blob::new_with_u8_array_sequence(&parts)?;
        web_sys::Url::create_object_url_with_blob(&blob).map(Self)
    }
}

impl Drop for BlobUrl {
    fn drop(&mut self) {
        let _ = web_sys::Url::revoke_object_url(&self.0);
    }
}

type Listener = Closure<dyn FnMut()>;

struct State {
    element: HtmlVideoElement,
    id: u64,
    kind: MediaKind,
    _blob: Option<BlobUrl>,
    events: MediaEvents,
    dispatcher: UiDispatcher,
    texture: Frames,
    /// Whether the page may not read the frames.
    as_view: Cell<bool>,
    ready: Cell<bool>,
    /// Whether the controller wants it to play.
    playing: Cell<bool>,
    buffering: Cell<bool>,
    size: Cell<Size>,
    listeners: RefCell<Vec<(&'static str, Listener)>>,
    frame_callback: RefCell<Option<Listener>>,
}

const EVENTS: [&str; 13] = [
    "loadedmetadata",
    "loadeddata",
    "resize",
    "timeupdate",
    "seeked",
    "progress",
    "waiting",
    "playing",
    "canplay",
    "pause",
    "ended",
    "durationchange",
    "error",
];

impl State {
    fn listen(self: &Rc<Self>) {
        for kind in EVENTS {
            let state = Rc::downgrade(self);
            let listener = Listener::new(move || {
                if let Some(state) = Weak::upgrade(&state) {
                    state.hear(kind);
                }
            });
            let _ = self
                .element
                .add_event_listener_with_callback(kind, listener.as_ref().unchecked_ref());
            self.listeners.borrow_mut().push((kind, listener));
        }
        if self.kind == MediaKind::Audio {
            return;
        }
        let state = Rc::downgrade(self);
        self.frame_callback.replace(Some(Listener::new(move || {
            if let Some(state) = Weak::upgrade(&state) {
                state.await_frame();
                state.send(MediaEvent::Frame);
            }
        })));
        self.await_frame();
    }

    /// Asks to hear of the next frame. `web-sys` has no name for it yet; a
    /// browser without it only shows frames as often as `timeupdate` comes.
    fn await_frame(&self) {
        let name = JsValue::from("requestVideoFrameCallback");
        let request = js_sys::Reflect::get(&self.element, &name)
            .ok()
            .and_then(|request| request.dyn_into::<js_sys::Function>().ok());
        if let (Some(request), Some(callback)) = (request, &*self.frame_callback.borrow()) {
            let _ = request.call1(&self.element, callback.as_ref());
        }
    }

    fn send(&self, event: MediaEvent) {
        // Listeners may do anything, also drop this player.
        self.events.send(event);
        // The page's events come from outside of the event loop.
        self.dispatcher.dispatch(|_| ());
    }

    fn hear(&self, kind: &str) {
        match kind {
            "loadedmetadata" if !self.ready.replace(true) => {
                self.size.set(self.current_size());
                self.send(MediaEvent::Initialized {
                    duration: seconds(self.element.duration()),
                    size: self.size.get(),
                });
            }
            "resize" if self.ready.get() => {
                let size = self.current_size();
                if self.size.replace(size) != size {
                    self.send(MediaEvent::Resized(size));
                }
            }
            "loadeddata" => self.send(MediaEvent::Frame),
            "timeupdate" | "seeked" => {
                self.send(MediaEvent::Position(seconds(self.element.current_time())));
                self.send(MediaEvent::Frame);
            }
            "progress" => self.send(MediaEvent::Buffered(self.buffered())),
            "waiting" if !self.buffering.replace(true) => self.send(MediaEvent::Buffering(true)),
            "playing" | "canplay" => {
                if self.buffering.replace(false) {
                    self.send(MediaEvent::Buffering(false));
                }
            }
            // By headphones that were pulled out or keys of the keyboard. The
            // end pauses too, just before it is told.
            "pause" if !self.element.ended() && self.playing.replace(false) => {
                self.send(MediaEvent::Playing(false));
            }
            "ended" => {
                self.playing.set(false);
                self.send(MediaEvent::Completed);
            }
            "error" => self.fail(),
            _ => {}
        }
    }

    fn fail(&self) {
        // Perhaps only reading the frames was refused.
        if !self.ready.get() && self.element.cross_origin().is_some() {
            self.element.set_cross_origin(None);
            self.as_view.set(true);
            self.element.load();
            self.send(MediaEvent::PictureChanged);
            return;
        }
        let message = self.element.error().map(|error| match error.message() {
            message if message.is_empty() => format!("media error {}", error.code()),
            message => message,
        });
        self.send(MediaEvent::Failed(
            message.unwrap_or_else(|| "unknown error".into()),
        ));
    }

    #[expect(clippy::cast_precision_loss, reason = "sizes are small")]
    fn current_size(&self) -> Size {
        if self.kind == MediaKind::Audio {
            return Size::ZERO;
        }
        Size::new(
            self.element.video_width() as f32,
            self.element.video_height() as f32,
        )
    }

    fn buffered(&self) -> Vec<DurationRange> {
        let ranges = self.element.buffered();
        (0..ranges.length())
            .filter_map(|index| {
                Some(DurationRange {
                    start: seconds(ranges.start(index).ok()?),
                    end: seconds(ranges.end(index).ok()?),
                })
            })
            .collect()
    }

    fn play(self: &Rc<Self>) {
        self.playing.set(true);
        let Ok(started) = self.element.play() else {
            return;
        };
        let state = Rc::downgrade(self);
        wasm_bindgen_futures::spawn_local(async move {
            let started = wasm_bindgen_futures::JsFuture::from(started).await;
            // A page plays sound only after a click or a key. `pause` refuses
            // it too, but then nobody expects it to play.
            if let (Err(reason), Some(state)) = (started, state.upgrade())
                && state.element.paused()
                && state.playing.replace(false)
            {
                tracing::warn!("the browser refused to play a video: {reason:?}");
                state.send(MediaEvent::Playing(false));
            }
        });
    }
}

/// Zero for streams, whose length is infinite.
fn seconds(time: f64) -> Duration {
    Duration::try_from_secs_f64(time).unwrap_or(Duration::ZERO)
}

struct Player(Rc<State>);

impl MediaPlayerBackend for Player {
    fn picture(&self) -> VideoPicture {
        if self.0.as_view.get() {
            VideoPicture::Widget(
                HtmlElementView::new(VIEW_TYPE)
                    .creation_params(self.0.id.into())
                    .hit_test_behavior(incular_widgets::PlatformViewHitTestBehavior::Transparent)
                    .into(),
            )
        } else {
            VideoPicture::Texture(external_texture(self.0.texture.clone()))
        }
    }

    fn play(&self) {
        self.0.play();
    }

    fn pause(&self) {
        self.0.playing.set(false);
        let _ = self.0.element.pause();
    }

    fn seek_to(&self, position: Duration) {
        self.0.element.set_current_time(position.as_secs_f64());
    }

    fn set_looping(&self, looping: bool) {
        self.0.element.set_loop(looping);
    }

    fn set_volume(&self, volume: f32) {
        self.0.element.set_volume(volume.into());
        // Phones ignore the volume but not this, and allow a muted video to
        // start without a click.
        self.0.element.set_muted(volume == 0.);
    }

    fn set_playback_speed(&self, speed: f32) {
        self.0.element.set_playback_rate(speed.into());
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        let element = &self.0.element;
        for (kind, listener) in self.0.listeners.take() {
            let _ = element
                .remove_event_listener_with_callback(kind, listener.as_ref().unchecked_ref());
        }
        let _ = element.pause();
        // Ends the download.
        let _ = element.remove_attribute("src");
        element.load();
        element.remove();
        ELEMENTS.with_borrow_mut(|elements| elements.remove(&self.0.id));
        // The browser may hold a request for a frame, so the callback outlives
        // the player. It holds the player only weakly.
        if let Some(callback) = self.0.frame_callback.take() {
            callback.forget();
        }
    }
}

/// The renderer's side of a player.
#[derive(Clone)]
struct Frames {
    id: u64,
    texture: Arc<Mutex<Option<GpuTexture>>>,
}

/// `HTMLMediaElement.HAVE_CURRENT_DATA`: there is a frame to read.
const HAVE_CURRENT_DATA: u16 = 2;

impl GpuTextureSource for Frames {
    fn texture(&self, gpu: &GpuDevice, _size: PhysicalSize) -> Option<GpuTexture> {
        let mut shown = self.texture.lock().unwrap_or_else(PoisonError::into_inner);
        let kept = shown.take().filter(|old| old.gpu() == gpu);
        let element = element(self.id)?;
        let size = Extent3d {
            width: element.video_width(),
            height: element.video_height(),
            depth_or_array_layers: 1,
        };
        if element.ready_state() < HAVE_CURRENT_DATA || size.width == 0 || size.height == 0 {
            // Between two frames of a seek: the old one stays.
            shown.clone_from(&kept);
            return kept;
        }
        let texture = match kept.filter(|old| old.texture().size() == size) {
            Some(texture) => texture,
            None => match gpu.create_texture(&TextureDescriptor {
                label: Some("incular video"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsages::COPY_DST
                    | TextureUsages::RENDER_ATTACHMENT
                    | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            }) {
                Ok(texture) => texture.with_alpha(TextureAlpha::Opaque),
                Err(error) => {
                    tracing::warn!("cannot show a video frame: {error}");
                    return None;
                }
            },
        };
        gpu.queue().copy_external_image_to_texture(
            &CopyExternalImageSourceInfo {
                source: wgpu::ExternalImageSource::HTMLVideoElement(element),
                origin: Origin2d::ZERO,
                flip_y: false,
            },
            CopyExternalImageDestInfo {
                texture: texture.texture(),
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
                color_space: PredefinedColorSpace::Srgb,
                premultiplied_alpha: false,
            },
            size,
        );
        *shown = Some(texture.clone());
        Some(texture)
    }

    fn release(&self, _gpu: &GpuDevice) {
        *self.texture.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}
