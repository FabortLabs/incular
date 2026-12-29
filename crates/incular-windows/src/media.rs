//! Videos and sounds, played by `Windows.Media.Playback`.
//!
//! The player tells of its frames on threads of its own. The renderer asks for
//! the newest one as it draws: it is copied on the GPU into a texture that both
//! Direct3D devices share.

use std::{
    os::windows::io::{AsHandle as _, FromRawHandle as _, OwnedHandle},
    path::Path,
    rc::Rc,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
    time::{Duration, Instant},
};

use incular_core::Size;
use incular_host::{MediaEventSender, MediaFile, MediaLink};
use incular_platform::PhysicalSize;
use incular_runtime::UiDispatcher;
use incular_wgpu::{
    GpuDevice, GpuTexture, GpuTextureError, GpuTextureSource, TextureAlpha, external_texture,
};
use incular_widgets::{
    DurationRange, MediaError, MediaEvent, MediaEvents, MediaKind, MediaPlayerBackend,
    MediaPlayerPlatform, MediaRequest, MediaSource, VideoPicture,
};
use windows::{
    Foundation::{TimeSpan, TypedEventHandler, Uri},
    Graphics::DirectX::Direct3D11::IDirect3DSurface,
    Media::{
        Core::MediaSource as PlayerSource,
        Playback::{MediaPlaybackSession, MediaPlayer, MediaPlayerFailedEventArgs},
        Streaming::Adaptive::{AdaptiveMediaSource, AdaptiveMediaSourceCreationStatus},
    },
    Web::Http::HttpClient,
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1},
            Direct3D11::{
                D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_QUERY_DESC, D3D11_QUERY_EVENT,
                D3D11_RESOURCE_MISC_SHARED, D3D11_RESOURCE_MISC_SHARED_NTHANDLE, D3D11_SDK_VERSION,
                D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11CreateDevice, ID3D11Device,
                ID3D11DeviceContext, ID3D11Multithread, ID3D11Query, ID3D11Texture2D,
            },
            Dxgi::{
                Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC},
                CreateDXGIFactory1, DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE,
                IDXGIAdapter, IDXGIFactory4, IDXGIResource1, IDXGISurface,
            },
        },
        System::WinRT::Direct3D11::CreateDirect3D11SurfaceFromDXGISurface,
    },
    core::{BOOL, HSTRING, IInspectable, Interface as _, PCWSTR, Ref},
};

const POSITION_INTERVAL: Duration = Duration::from_millis(100);

/// Plays this thread's videos and sounds with `MediaPlayer`.
pub(crate) fn install(dispatcher: UiDispatcher) {
    incular_widgets::internal::install_media_player_platform(Rc::new(MediaPlayers { dispatcher }));
}

struct MediaPlayers {
    dispatcher: UiDispatcher,
}

fn failed(error: &windows::core::Error) -> MediaError {
    MediaError::Playback(error.message())
}

impl MediaPlayerPlatform for MediaPlayers {
    fn create(
        &self,
        request: &MediaRequest,
        events: MediaEvents,
    ) -> Result<Box<dyn MediaPlayerBackend>, MediaError> {
        let mut file = None;
        let address = match &request.source {
            MediaSource::Network(url) => url.clone(),
            MediaSource::File(path) => {
                let path = std::path::absolute(path)
                    .map_err(|error| MediaError::Playback(error.to_string()))?;
                file_uri(&path)
            }
            MediaSource::Bytes(bytes) => {
                let bytes = MediaFile::new(bytes)
                    .map_err(|error| MediaError::Playback(error.to_string()))?;
                file_uri(file.insert(bytes).path())
            }
            MediaSource::ContentUri(_) => {
                return Err(MediaError::Playback(
                    "content: addresses are for Android only".into(),
                ));
            }
        };
        let (link, events) = MediaLink::new(events, self.dispatcher.clone());
        let headers = request.http_headers.clone().into_iter().collect();
        let state = PlayerState::open(&address, request.kind, headers, events)
            .map_err(|error| failed(&error))?;
        Ok(Box::new(Player {
            state,
            _link: link,
            _file: file,
        }))
    }
}

/// `C:\Users\a b.mp4` as `file:///C:/Users/a%20b.mp4`.
fn file_uri(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    let path = path.strip_prefix("//?/").unwrap_or(&path);
    // A network share has its server where other addresses have theirs.
    let mut uri = String::from(if path.starts_with("//") {
        "file:"
    } else {
        "file:///"
    });
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:".contains(&byte) {
            uri.push(byte.into());
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

struct PlayerState {
    player: MediaPlayer,
    session: MediaPlaybackSession,
    events: MediaEventSender,
    frames: Frames,
    progress: Mutex<Progress>,
}

/// What the controller was told, to tell it changes only.
#[derive(Default)]
struct Progress {
    ready: bool,
    ended: bool,
    size: Size,
    position: Duration,
    position_at: Option<Instant>,
    buffered: Vec<DurationRange>,
}

type Headers = Vec<(String, String)>;

impl PlayerState {
    fn open(
        address: &str,
        kind: MediaKind,
        headers: Headers,
        events: MediaEventSender,
    ) -> windows::core::Result<Arc<Self>> {
        let uri = Uri::CreateUri(&HSTRING::from(address))?;
        let player = MediaPlayer::new()?;
        player.SetAutoPlay(false)?;
        player.SetIsVideoFrameServerEnabled(kind == MediaKind::Video)?;
        // The keyboard's media keys are the application's to handle.
        player.CommandManager()?.SetIsEnabled(false)?;
        let state = Arc::new(Self {
            session: player.PlaybackSession()?,
            frames: Frames(Arc::new(Mutex::new(FrameState {
                player: player.clone(),
                size: (0, 0),
                fresh: false,
                bridge: None,
                texture: None,
            }))),
            player,
            events,
            progress: Mutex::default(),
        });
        state.listen()?;
        if headers.is_empty() {
            state
                .player
                .SetSource(&PlayerSource::CreateFromUri(&uri)?)?;
        } else {
            // Waits for the server.
            let state = Arc::downgrade(&state);
            std::thread::spawn(move || {
                let source = stream_with_headers(&uri, &headers);
                if let Some(state) = state.upgrade() {
                    let opened = source.and_then(|source| state.player.SetSource(&source));
                    if let Err(error) = opened {
                        state.events.send(MediaEvent::Failed(error.message()));
                    }
                }
            });
        }
        Ok(state)
    }

    fn listen(self: &Arc<Self>) -> windows::core::Result<()> {
        let (player, session) = (&self.player, &self.session);
        player.MediaOpened(&self.on_player(Self::opened))?;
        player.MediaEnded(&self.on_player(|state| {
            state.progress().ended = true;
            state.events.send(MediaEvent::Completed);
        }))?;
        player.VideoFrameAvailable(&self.on_player(|state| {
            state.frames.lock().fresh = true;
            state.events.send(MediaEvent::Frame);
            state.report_position(false);
        }))?;
        let state = Arc::downgrade(self);
        player.MediaFailed(&TypedEventHandler::new(
            move |_, failure: Ref<'_, MediaPlayerFailedEventArgs>| {
                if let Some(state) = Weak::upgrade(&state) {
                    let failure = failure.ok()?;
                    let mut message = failure.ErrorMessage()?.to_string_lossy();
                    if message.is_empty() {
                        message =
                            windows::core::Error::from(failure.ExtendedErrorCode()?).message();
                    }
                    state.events.send(MediaEvent::Failed(message));
                }
                Ok(())
            },
        ))?;
        session.BufferingStarted(&self.on_session(|state| {
            state.events.send(MediaEvent::Buffering(true));
        }))?;
        session.BufferingEnded(&self.on_session(|state| {
            state.events.send(MediaEvent::Buffering(false));
        }))?;
        session.SeekCompleted(&self.on_session(|state| state.report_position(true)))?;
        session.PositionChanged(&self.on_session(|state| {
            state.report_position(false);
            state.report_buffered();
        }))?;
        session.NaturalVideoSizeChanged(&self.on_session(|state| {
            let size = state.measure();
            let mut progress = state.progress();
            let changed = std::mem::replace(&mut progress.size, size) != size && progress.ready;
            drop(progress);
            if changed {
                state.events.send(MediaEvent::Resized(size));
            }
        }))?;
        Ok(())
    }

    /// A handler that does not keep the player.
    fn on_player(
        self: &Arc<Self>,
        hear: impl Fn(&Self) + Send + 'static,
    ) -> TypedEventHandler<MediaPlayer, IInspectable> {
        let state = Arc::downgrade(self);
        TypedEventHandler::new(move |_, _| {
            if let Some(state) = Weak::upgrade(&state) {
                hear(&state);
            }
            Ok(())
        })
    }

    fn on_session(
        self: &Arc<Self>,
        hear: impl Fn(&Self) + Send + 'static,
    ) -> TypedEventHandler<MediaPlaybackSession, IInspectable> {
        let state = Arc::downgrade(self);
        TypedEventHandler::new(move |_, _| {
            if let Some(state) = Weak::upgrade(&state) {
                hear(&state);
            }
            Ok(())
        })
    }

    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.progress.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn opened(&self) {
        let size = self.measure();
        {
            let mut progress = self.progress();
            progress.size = size;
            progress.ready = true;
        }
        self.events.send(MediaEvent::Initialized {
            duration: self.session.NaturalDuration().map_or_default(duration),
            size,
        });
        self.report_buffered();
    }

    /// The picture's size, which the frames are copied in.
    fn measure(&self) -> Size {
        let width = self.session.NaturalVideoWidth().unwrap_or(0);
        let height = self.session.NaturalVideoHeight().unwrap_or(0);
        self.frames.lock().size = (width, height);
        #[expect(clippy::cast_precision_loss, reason = "sizes are small")]
        Size::new(width as f32, height as f32)
    }

    fn report_position(&self, at_once: bool) {
        let Ok(position) = self.session.Position().map(duration) else {
            return;
        };
        {
            let mut progress = self.progress();
            let soon = progress
                .position_at
                .is_some_and(|at| at.elapsed() < POSITION_INTERVAL);
            if !progress.ready || (!at_once && (soon || position == progress.position)) {
                return;
            }
            progress.position = position;
            progress.position_at = Some(Instant::now());
        }
        self.events.send(MediaEvent::Position(position));
    }

    fn report_buffered(&self) {
        let Ok(ranges) = self.session.GetBufferedRanges() else {
            return;
        };
        let buffered: Vec<_> = ranges
            .into_iter()
            .map(|range| DurationRange {
                start: duration(range.Start),
                end: duration(range.End),
            })
            .collect();
        {
            let mut progress = self.progress();
            if progress.buffered == buffered {
                return;
            }
            progress.buffered.clone_from(&buffered);
        }
        self.events.send(MediaEvent::Buffered(buffered));
    }
}

/// Windows only sends headers for streams with a playlist.
fn stream_with_headers(uri: &Uri, headers: &Headers) -> windows::core::Result<PlayerSource> {
    let client = HttpClient::new()?;
    let defaults = client.DefaultRequestHeaders()?;
    for (name, value) in headers {
        defaults.TryAppendWithoutValidation(&HSTRING::from(name), &HSTRING::from(value))?;
    }
    let opened = AdaptiveMediaSource::CreateFromUriWithDownloaderAsync(uri, &client)?.join()?;
    match opened.Status()? {
        AdaptiveMediaSourceCreationStatus::Success => {
            PlayerSource::CreateFromAdaptiveMediaSource(&opened.MediaSource()?)
        }
        AdaptiveMediaSourceCreationStatus::UnsupportedManifestContentType => {
            tracing::warn!(
                "Windows sends HTTP headers for HLS, DASH and Smooth Streaming only; this video \
                 is requested without them"
            );
            PlayerSource::CreateFromUri(uri)
        }
        status => Err(windows::core::Error::new(
            opened.ExtendedError()?,
            format!("cannot open the stream (status {})", status.0),
        )),
    }
}

/// Zero for negative times, and live streams have the largest there is.
fn duration(time: TimeSpan) -> Duration {
    match u64::try_from(time.Duration) {
        Ok(ticks) if time.Duration != i64::MAX => Duration::from_nanos(ticks.saturating_mul(100)),
        _ => Duration::ZERO,
    }
}

struct Player {
    state: Arc<PlayerState>,
    _link: MediaLink,
    /// Deleted after the player, which `drop` closes.
    _file: Option<MediaFile>,
}

/// A closed player refuses everything, and what else fails it tells itself.
fn attempt(result: windows::core::Result<()>) {
    if let Err(error) = result {
        tracing::debug!("a video player refused: {error}");
    }
}

impl MediaPlayerBackend for Player {
    fn picture(&self) -> VideoPicture {
        VideoPicture::Texture(external_texture(self.state.frames.clone()))
    }

    fn play(&self) {
        if std::mem::take(&mut self.state.progress().ended) {
            attempt(self.state.session.SetPosition(TimeSpan::default()));
        }
        attempt(self.state.player.Play());
    }

    fn pause(&self) {
        attempt(self.state.player.Pause());
    }

    fn seek_to(&self, position: Duration) {
        self.state.progress().ended = false;
        attempt(self.state.session.SetPosition(TimeSpan::from(position)));
    }

    fn set_looping(&self, looping: bool) {
        attempt(self.state.player.SetIsLoopingEnabled(looping));
    }

    fn set_volume(&self, volume: f32) {
        attempt(self.state.player.SetVolume(volume.into()));
    }

    fn set_playback_speed(&self, speed: f32) {
        attempt(self.state.session.SetPlaybackRate(speed.into()));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        attempt(self.state.player.Close());
    }
}

/// The renderer's side of a player.
#[derive(Clone)]
struct Frames(Arc<Mutex<FrameState>>);

struct FrameState {
    player: MediaPlayer,
    size: (u32, u32),
    /// Whether there is a frame that was not copied yet.
    fresh: bool,
    bridge: Option<Bridge>,
    texture: Option<GpuTexture>,
}

impl Frames {
    fn lock(&self) -> MutexGuard<'_, FrameState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl GpuTextureSource for Frames {
    fn texture(&self, gpu: &GpuDevice, _size: PhysicalSize) -> Option<GpuTexture> {
        let mut state = self.lock();
        let state = &mut *state;
        let fits = |bridge: &Bridge| bridge.gpu == *gpu && bridge.size == state.size;
        if !state.bridge.as_ref().is_some_and(fits) {
            state.texture = None;
            // The newest frame is wanted once more, in the new textures.
            state.fresh = true;
            state.bridge = None;
            if state.size.0 == 0 || state.size.1 == 0 {
                return None;
            }
            match Bridge::new(gpu, state.size) {
                Ok(bridge) => state.bridge = Some(bridge),
                Err(error) => {
                    tracing::warn!("cannot show a video: {error}");
                    return None;
                }
            }
        }
        if state.fresh
            && let Some(bridge) = &mut state.bridge
        {
            match bridge.copy(&state.player) {
                Ok(texture) => {
                    state.texture = Some(texture);
                    state.fresh = false;
                }
                Err(error) => tracing::debug!("cannot copy a video frame: {error}"),
            }
        }
        state.texture.clone()
    }

    fn release(&self, _gpu: &GpuDevice) {
        let mut state = self.lock();
        state.texture = None;
        state.bridge = None;
    }
}

/// One is on screen, one may still be read by the GPU, one is written.
const TEXTURES: usize = 3;

/// A device that the player draws with, on the renderer's GPU, and textures
/// that both have.
struct Bridge {
    gpu: GpuDevice,
    size: (u32, u32),
    context: ID3D11DeviceContext,
    done: ID3D11Query,
    textures: Vec<(IDirect3DSurface, GpuTexture)>,
    next: usize,
}

// SAFETY: Direct3D 11's objects are counted atomically and the device is
// protected against use on several threads at once.
unsafe impl Send for Bridge {}

impl Bridge {
    fn new(gpu: &GpuDevice, size: (u32, u32)) -> Result<Self, GpuTextureError> {
        let luid = gpu
            .adapter_luid()
            .ok_or(GpuTextureError::SharedHandlesUnsupported)?;
        let rejected = |error: windows::core::Error| GpuTextureError::Rejected(error.message());
        let (device, context) = open_device(luid).map_err(rejected)?;
        let mut textures = Vec::with_capacity(TEXTURES);
        for _ in 0..TEXTURES {
            let (surface, handle) = shared_surface(&device, size).map_err(rejected)?;
            let texture = gpu.open_shared_texture(handle.as_handle())?;
            textures.push((surface, texture.with_alpha(TextureAlpha::Opaque)));
        }
        let mut done = None;
        // SAFETY: an initialized description, and an owned output.
        unsafe {
            device.CreateQuery(
                &D3D11_QUERY_DESC {
                    Query: D3D11_QUERY_EVENT,
                    MiscFlags: 0,
                },
                Some(&mut done),
            )
        }
        .map_err(rejected)?;
        Ok(Self {
            gpu: gpu.clone(),
            size,
            context,
            done: done.expect("CreateQuery returned a query"),
            textures,
            next: 0,
        })
    }

    /// Copies the player's newest frame and waits for the GPU to finish it.
    fn copy(&mut self, player: &MediaPlayer) -> windows::core::Result<GpuTexture> {
        let (surface, texture) = &self.textures[self.next];
        player.CopyFrameToVideoSurface(surface)?;
        // SAFETY: objects of one device, whose multithread protection is on;
        // the answer goes into a `BOOL` of the size that is given.
        unsafe {
            self.context.End(&self.done);
            self.context.Flush();
            let mut done = BOOL(0);
            while !done.as_bool() {
                self.context.GetData(
                    &self.done,
                    Some((&raw mut done).cast()),
                    size_of::<BOOL>() as u32,
                    0,
                )?;
                if !done.as_bool() {
                    std::thread::yield_now();
                }
            }
        }
        self.next = (self.next + 1) % TEXTURES;
        Ok(texture.clone())
    }
}

fn open_device(
    luid: windows::Win32::Foundation::LUID,
) -> windows::core::Result<(ID3D11Device, ID3D11DeviceContext)> {
    let (mut device, mut context) = (None, None);
    // SAFETY: owned outputs, and a live adapter.
    unsafe {
        let factory: IDXGIFactory4 = CreateDXGIFactory1()?;
        let adapter: IDXGIAdapter = factory.EnumAdapterByLuid(luid)?;
        D3D11CreateDevice(
            &adapter,
            D3D_DRIVER_TYPE_UNKNOWN,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )?;
        let device = device.expect("D3D11CreateDevice returned a device");
        // The player copies on its own threads.
        let _ = device
            .cast::<ID3D11Multithread>()?
            .SetMultithreadProtected(true);
        let context = context.expect("D3D11CreateDevice returned a context");
        Ok((device, context))
    }
}

fn shared_surface(
    device: &ID3D11Device,
    (width, height): (u32, u32),
) -> windows::core::Result<(IDirect3DSurface, OwnedHandle)> {
    let shape = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0).cast_unsigned(),
        CPUAccessFlags: 0,
        MiscFlags: (D3D11_RESOURCE_MISC_SHARED.0 | D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0)
            .cast_unsigned(),
    };
    let mut texture: Option<ID3D11Texture2D> = None;
    // SAFETY: an initialized description, owned outputs, and a handle that is
    // owned once.
    unsafe {
        device.CreateTexture2D(&shape, None, Some(&mut texture))?;
        let texture = texture.expect("CreateTexture2D returned a texture");
        let handle = texture.cast::<IDXGIResource1>()?.CreateSharedHandle(
            None,
            (DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE).0,
            PCWSTR::null(),
        )?;
        let handle = OwnedHandle::from_raw_handle(handle.0);
        let surface = CreateDirect3D11SurfaceFromDXGISurface(&texture.cast::<IDXGISurface>()?)?;
        Ok((surface.cast()?, handle))
    }
}
