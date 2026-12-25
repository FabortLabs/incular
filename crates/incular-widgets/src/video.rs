//! Flutter's `video_player`: a controller, the widget that shows its picture,
//! and a bar to seek with.
//!
//! The player itself is the system's own. A host shell installs it as the
//! thread's [`VideoPlayerPlatform`]; an application may install another, for a
//! format or a system without one.

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fmt,
    future::Future,
    path::PathBuf,
    pin::Pin,
    rc::{Rc, Weak},
    task::{Context, Poll},
    time::Duration,
};

use futures_channel::oneshot;
use incular_config::{Alignment, EdgeInsets, StackFit};
use incular_core::{Color, Size, ValueNotifier};
use incular_platform::AppLifecycleState;
use incular_rendering::ExternalTexture;

use crate::{
    Builder, ColoredBox, FractionallySizedBox, GestureDetector, HitTestBehavior, LayoutBuilder,
    Listenable, Padding, SizedBox, Stack, Texture, TextureRegistration, TextureRegistry, Widget,
};

/// Where a video comes from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VideoSource {
    /// An `http:`, `https:` or streaming address. Android and iOS refuse plain
    /// `http:` unless `[network]` in `Incular.toml` allows it.
    Network(String),
    /// A file on the device.
    File(PathBuf),
    /// Android only: a `content:` address, as a file picker returns.
    ContentUri(String),
}

/// How a network video is packaged, for addresses that don't tell. Only
/// Android asks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VideoFormat {
    Dash,
    Hls,
    SmoothStreaming,
    Other,
}

/// Flutter's `VideoPlayerOptions`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct VideoPlayerOptions {
    /// Leaves other apps' sound playing.
    pub mix_with_others: bool,
    /// Goes on when the app leaves the screen. Playback pauses otherwise, and
    /// resumes on return.
    pub allow_background_playback: bool,
}

/// What [`VideoPlayerPlatform::create`] is to open.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VideoPlayerRequest {
    pub source: VideoSource,
    pub http_headers: BTreeMap<String, String>,
    pub format_hint: Option<VideoFormat>,
    pub options: VideoPlayerOptions,
}

/// Why a video does not play.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum VideoPlayerError {
    /// No player is installed.
    #[error(
        "this platform has no video player; turn on incular's `video` feature on Android, iOS or \
         macOS, or install one with set_video_player_platform"
    )]
    Unsupported,
    /// The controller was disposed of before the video was ready.
    #[error("the video player was disposed of")]
    Disposed,
    /// What the player said: an address it cannot reach, a format it does not
    /// know.
    #[error("{0}")]
    Playback(String),
}

/// A part of a video's time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DurationRange {
    pub start: Duration,
    pub end: Duration,
}

/// Flutter's `VideoPlayerValue`: all a player reports.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoPlayerValue {
    /// The length; zero before the video is ready, and for live streams that
    /// have none.
    pub duration: Duration,
    /// The picture's size in pixels, upright.
    pub size: Size,
    pub position: Duration,
    /// The loaded parts.
    pub buffered: Vec<DurationRange>,
    pub is_initialized: bool,
    pub is_playing: bool,
    pub is_looping: bool,
    /// Whether playback waits for data.
    pub is_buffering: bool,
    pub is_completed: bool,
    /// From 0 to 1.
    pub volume: f32,
    pub playback_speed: f32,
    pub error: Option<VideoPlayerError>,
}

impl Default for VideoPlayerValue {
    fn default() -> Self {
        Self {
            duration: Duration::ZERO,
            size: Size::ZERO,
            position: Duration::ZERO,
            buffered: Vec::new(),
            is_initialized: false,
            is_playing: false,
            is_looping: false,
            is_buffering: false,
            is_completed: false,
            volume: 1.,
            playback_speed: 1.,
            error: None,
        }
    }
}

impl VideoPlayerValue {
    #[must_use]
    pub const fn has_error(&self) -> bool {
        self.error.is_some()
    }

    /// Width over height, or 1 while the size is unknown.
    #[must_use]
    pub fn aspect_ratio(&self) -> f32 {
        let ratio = self.size.width / self.size.height;
        if self.is_initialized && ratio.is_finite() && ratio > 0. {
            ratio
        } else {
            1.
        }
    }
}

/// Makes players: Flutter's `VideoPlayerPlatform`.
pub trait VideoPlayerPlatform {
    /// Opens a video. The player reports to `events`, on this thread, and
    /// [`VideoEvent::Initialized`] first.
    ///
    /// # Errors
    ///
    /// The video cannot be opened at all. What goes wrong later is a
    /// [`VideoEvent::Failed`].
    fn create(
        &self,
        request: &VideoPlayerRequest,
        events: VideoEvents,
    ) -> Result<Box<dyn VideoPlayerBackend>, VideoPlayerError>;
}

/// One player. Dropping it stops and frees it.
pub trait VideoPlayerBackend {
    /// Where the picture is.
    fn picture(&self) -> VideoPicture;
    fn play(&self);
    fn pause(&self);
    /// Reports a [`VideoEvent::Position`] when it is done.
    fn seek_to(&self, position: Duration);
    fn set_looping(&self, looping: bool);
    /// From 0 to 1.
    fn set_volume(&self, volume: f32);
    fn set_playback_speed(&self, speed: f32);
}

/// How a player's picture gets into the widget tree.
#[derive(Clone)]
pub enum VideoPicture {
    /// GPU frames, each announced with [`VideoEvent::Frame`].
    Texture(ExternalTexture),
    /// A widget that shows the picture by itself, such as a native view.
    Widget(Widget),
}

/// What a player reports.
#[derive(Clone, Debug, PartialEq)]
pub enum VideoEvent {
    /// The video can play.
    Initialized {
        duration: Duration,
        size: Size,
    },
    /// The picture's size changed, as streams do.
    Resized(Size),
    /// There is a new frame of the texture.
    Frame,
    /// Where playback is. Send it about ten times a second while playing.
    Position(Duration),
    Buffered(Vec<DurationRange>),
    Buffering(bool),
    /// Playback started or stopped by itself, for example for a phone call.
    Playing(bool),
    /// The end was reached; not sent while looping.
    Completed,
    Failed(String),
}

/// Takes one player's events to its controller.
#[derive(Clone)]
pub struct VideoEvents(Weak<ControllerState>);

impl VideoEvents {
    /// Reports `event`. Does nothing once the controller is gone.
    pub fn send(&self, event: VideoEvent) {
        if let Some(state) = self.0.upgrade() {
            state.receive(event);
        }
    }
}

impl fmt::Debug for VideoEvents {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("VideoEvents")
            .finish_non_exhaustive()
    }
}

thread_local! {
    static PLATFORM: RefCell<Option<Rc<dyn VideoPlayerPlatform>>> = const { RefCell::new(None) };
    /// Whether the app runs, so that a missing platform stays missing.
    static STARTED: Cell<bool> = const { Cell::new(false) };
    /// Controllers initialized before that, without a platform yet.
    static WAITING: RefCell<Vec<Weak<ControllerState>>> = const { RefCell::new(Vec::new()) };
    /// Controllers that pause while the app is away.
    static LIVE: RefCell<Vec<Weak<ControllerState>>> = const { RefCell::new(Vec::new()) };
}

fn open_waiting() {
    for state in WAITING.take().iter().filter_map(Weak::upgrade) {
        state.open();
    }
}

/// Uses `platform` for every video of this thread initialized from now on, in
/// place of the system's player.
pub fn set_video_player_platform(platform: Rc<dyn VideoPlayerPlatform>) {
    PLATFORM.set(Some(platform));
    open_waiting();
}

/// The system's player, unless the application installed its own already.
#[doc(hidden)]
pub fn install_video_player_platform(platform: Rc<dyn VideoPlayerPlatform>) {
    PLATFORM.with_borrow_mut(|installed| {
        installed.get_or_insert(platform);
    });
    open_waiting();
}

/// Pauses videos as the app leaves the screen, and resumes them. The first
/// call says that the app runs.
#[doc(hidden)]
pub fn video_players_follow_app_lifecycle(state: AppLifecycleState) {
    STARTED.set(true);
    open_waiting();
    let live: Vec<_> = LIVE.with_borrow_mut(|live| {
        live.retain(|state| state.strong_count() > 0);
        live.iter().filter_map(Weak::upgrade).collect()
    });
    for controller in live {
        match state {
            AppLifecycleState::Paused => {
                let playing = controller.value.value_untracked().is_playing;
                if playing {
                    controller.resumes.set(true);
                    controller.pause();
                }
            }
            AppLifecycleState::Resumed if controller.resumes.replace(false) => controller.play(),
            _ => {}
        }
    }
}

type Ready = oneshot::Sender<Result<(), VideoPlayerError>>;

struct ControllerState {
    request: RefCell<VideoPlayerRequest>,
    value: ValueNotifier<VideoPlayerValue>,
    /// What [`VideoPlayer`] shows. Apart from `value`, which changes with
    /// every position, so that playing does not rebuild the widget.
    picture: ValueNotifier<Option<Picture>>,
    textures: TextureRegistry,
    texture: RefCell<Option<TextureRegistration>>,
    backend: RefCell<Option<Rc<dyn VideoPlayerBackend>>>,
    ready: RefCell<Vec<Ready>>,
    /// Whether `initialize` was called.
    opened: Cell<bool>,
    disposed: Cell<bool>,
    /// Paused by the app leaving the screen.
    resumes: Cell<bool>,
}

/// [`VideoPicture`] as the widget compares it.
#[derive(Clone)]
struct Picture {
    generation: u64,
    widget: Widget,
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation
    }
}

impl ControllerState {
    fn change(&self, change: impl FnOnce(&mut VideoPlayerValue)) {
        let mut value = self.value.value_untracked();
        change(&mut value);
        self.value.set_value(value);
    }

    fn backend(&self) -> Option<Rc<dyn VideoPlayerBackend>> {
        self.backend.borrow().clone()
    }

    fn is_ready(&self) -> bool {
        self.value.value_untracked().is_initialized
    }

    fn answer(&self, result: &Result<(), VideoPlayerError>) {
        for ready in self.ready.take() {
            // The caller may have dropped the future.
            let _ = ready.send(result.clone());
        }
    }

    fn play(&self) {
        if self.disposed.get() {
            return;
        }
        self.change(|value| {
            value.is_playing = true;
            // Playing from the end starts again.
            if value.is_completed {
                value.is_completed = false;
                value.position = Duration::ZERO;
            }
        });
        if self.is_ready()
            && let Some(backend) = self.backend()
        {
            // Setting a speed starts some players, so it waits for this.
            backend.play();
            backend.set_playback_speed(self.value.value_untracked().playback_speed);
        }
    }

    fn pause(&self) {
        self.change(|value| value.is_playing = false);
        if self.is_ready()
            && let Some(backend) = self.backend()
        {
            backend.pause();
        }
    }

    fn fail(&self, error: VideoPlayerError) {
        self.change(|value| {
            value.is_playing = false;
            value.is_buffering = false;
            value.error = Some(error.clone());
        });
        self.answer(&Err(error));
    }

    fn receive(&self, event: VideoEvent) {
        if self.disposed.get() {
            return;
        }
        match event {
            VideoEvent::Initialized { duration, size } => {
                self.change(|value| {
                    value.duration = duration;
                    value.size = size;
                    value.is_initialized = true;
                    value.error = None;
                });
                self.apply_settings();
                self.answer(&Ok(()));
            }
            VideoEvent::Resized(size) => self.change(|value| value.size = size),
            VideoEvent::Frame => {
                if let Some(texture) = &*self.texture.borrow() {
                    texture.mark_frame_available();
                }
            }
            VideoEvent::Position(position) => self.change(|value| value.position = position),
            VideoEvent::Buffered(buffered) => self.change(|value| value.buffered = buffered),
            VideoEvent::Buffering(buffering) => {
                self.change(|value| value.is_buffering = buffering);
            }
            VideoEvent::Playing(playing) => self.change(|value| {
                value.is_playing = playing;
                value.is_completed &= !playing;
            }),
            VideoEvent::Completed => self.change(|value| {
                value.position = value.duration;
                value.is_playing = false;
                value.is_completed = true;
            }),
            VideoEvent::Failed(message) => self.fail(VideoPlayerError::Playback(message)),
        }
    }

    /// Hands a new player what was asked of the controller before.
    fn apply_settings(&self) {
        let Some(backend) = self.backend() else {
            return;
        };
        let value = self.value.value_untracked();
        backend.set_looping(value.is_looping);
        backend.set_volume(value.volume);
        if value.is_playing {
            backend.play();
            backend.set_playback_speed(value.playback_speed);
        }
    }

    /// Makes the player, or waits for a platform to make it with.
    fn open(self: &Rc<Self>) {
        if self.disposed.get() {
            return;
        }
        let platform = PLATFORM.with_borrow(Clone::clone);
        if platform.is_none() && !STARTED.get() {
            WAITING.with_borrow_mut(|waiting| waiting.push(Rc::downgrade(self)));
            return;
        }
        let request = self.request.borrow().clone();
        let created = platform
            .ok_or(VideoPlayerError::Unsupported)
            .and_then(|platform| platform.create(&request, VideoEvents(Rc::downgrade(self))));
        let backend = match created {
            Ok(backend) => backend,
            Err(error) => return self.fail(error),
        };
        self.show(backend.picture());
        self.backend.replace(Some(backend.into()));
        if !request.options.allow_background_playback {
            LIVE.with_borrow_mut(|live| {
                let this = Rc::downgrade(self);
                live.retain(|live| live.strong_count() > 0 && !live.ptr_eq(&this));
                live.push(this);
            });
        }
        // A player may be ready at once, before it was in place.
        if self.is_ready() {
            self.apply_settings();
        }
    }

    fn show(&self, picture: VideoPicture) {
        let widget = match picture {
            VideoPicture::Texture(texture) => {
                let registration = self
                    .textures
                    .register(0)
                    .expect("a controller registers one texture");
                registration.set_external_texture(texture);
                self.texture.replace(Some(registration));
                self.textures.scope(Texture::new(0))
            }
            VideoPicture::Widget(widget) => widget,
        };
        let generation = self
            .picture
            .value_untracked()
            .map_or(0, |picture: Picture| picture.generation + 1);
        self.picture.set_value(Some(Picture { generation, widget }));
    }
}

impl Drop for ControllerState {
    fn drop(&mut self) {
        self.answer(&Err(VideoPlayerError::Disposed));
    }
}

/// Flutter's `VideoPlayerController`: one video and its playback.
///
/// ```ignore
/// let video = VideoPlayerController::network_url("https://example.com/bee.mp4");
/// video.set_looping(true);
/// video.initialize();
/// video.play();
/// let widget = AspectRatio::new(video.value().aspect_ratio(), VideoPlayer::new(&video));
/// ```
///
/// Clones share the video. It stops when the last clone is dropped, or with
/// [`Self::dispose`].
#[derive(Clone)]
pub struct VideoPlayerController(Rc<ControllerState>);

impl VideoPlayerController {
    /// A controller for `source`. Nothing is loaded before
    /// [`Self::initialize`].
    #[must_use]
    pub fn new(source: VideoSource) -> Self {
        Self(Rc::new(ControllerState {
            request: RefCell::new(VideoPlayerRequest {
                source,
                http_headers: BTreeMap::new(),
                format_hint: None,
                options: VideoPlayerOptions::default(),
            }),
            value: ValueNotifier::new(VideoPlayerValue::default()),
            picture: ValueNotifier::new(None),
            textures: TextureRegistry::new(),
            texture: RefCell::default(),
            backend: RefCell::default(),
            ready: RefCell::default(),
            opened: Cell::new(false),
            disposed: Cell::new(false),
            resumes: Cell::new(false),
        }))
    }

    /// Flutter's `VideoPlayerController.networkUrl`.
    #[must_use]
    pub fn network_url(url: impl Into<String>) -> Self {
        Self::new(VideoSource::Network(url.into()))
    }

    /// Flutter's `VideoPlayerController.file`.
    #[must_use]
    pub fn file(path: impl Into<PathBuf>) -> Self {
        Self::new(VideoSource::File(path.into()))
    }

    /// Flutter's `VideoPlayerController.contentUri`, for Android.
    #[must_use]
    pub fn content_uri(uri: impl Into<String>) -> Self {
        Self::new(VideoSource::ContentUri(uri.into()))
    }

    /// Headers of the requests for a network video. Takes effect in
    /// [`Self::initialize`], as the next two do.
    #[must_use]
    pub fn http_headers<K: Into<String>, V: Into<String>>(
        self,
        headers: impl IntoIterator<Item = (K, V)>,
    ) -> Self {
        self.0.request.borrow_mut().http_headers = headers
            .into_iter()
            .map(|(name, value)| (name.into(), value.into()))
            .collect();
        self
    }

    /// Tells how a network video is packaged when its address doesn't.
    #[must_use]
    pub fn format_hint(self, format: VideoFormat) -> Self {
        self.0.request.borrow_mut().format_hint = Some(format);
        self
    }

    /// Sets how the video shares the device with other apps.
    #[must_use]
    pub fn options(self, options: VideoPlayerOptions) -> Self {
        self.0.request.borrow_mut().options = options;
        self
    }

    /// Starts loading, whether or not the returned future is awaited. It ends
    /// when the first frame is ready or loading failed; [`Self::value`] tells
    /// the same. A second call waits for the first.
    pub fn initialize(&self) -> VideoInitialization {
        let (ready, receiver) = oneshot::channel();
        let initialization = VideoInitialization(receiver);
        let state = &self.0;
        let value = state.value.value_untracked();
        if state.disposed.get() {
            let _ = ready.send(Err(VideoPlayerError::Disposed));
            return initialization;
        }
        if value.is_initialized {
            let _ = ready.send(Ok(()));
            return initialization;
        }
        state.ready.borrow_mut().push(ready);
        if state.opened.replace(true) && !value.has_error() {
            return initialization;
        }
        // A failed player is replaced.
        drop(state.texture.take());
        drop(state.backend.take());
        state.change(|value| value.error = None);
        state.open();
        initialization
    }

    /// The state now; a build that reads it runs again when it changes, about
    /// ten times a second while the video plays.
    #[must_use]
    pub fn value(&self) -> VideoPlayerValue {
        self.0.value.value()
    }

    /// The notifier behind [`Self::value`], to add listeners to.
    #[must_use]
    pub fn notifier(&self) -> &ValueNotifier<VideoPlayerValue> {
        &self.0.value
    }

    /// Plays, from the start if the end was reached. Before the video is ready
    /// it plays as soon as it can.
    pub fn play(&self) {
        self.0.play();
    }

    pub fn pause(&self) {
        self.0.resumes.set(false);
        self.0.pause();
    }

    /// Goes to `position`, or the end if that is earlier.
    pub fn seek_to(&self, position: Duration) {
        if !self.0.is_ready() {
            return;
        }
        let duration = self.0.value.value_untracked().duration;
        let position = if duration.is_zero() {
            position
        } else {
            position.min(duration)
        };
        self.0.change(|value| {
            value.position = position;
            value.is_completed = false;
        });
        if let Some(backend) = self.0.backend() {
            backend.seek_to(position);
        }
    }

    /// Starts over at the end instead of stopping.
    pub fn set_looping(&self, looping: bool) {
        self.0.change(|value| value.is_looping = looping);
        if let Some(backend) = self.0.backend() {
            backend.set_looping(looping);
        }
    }

    /// The video's own volume, from 0 to 1.
    pub fn set_volume(&self, volume: f32) {
        let volume = volume.clamp(0., 1.);
        self.0.change(|value| value.volume = volume);
        if let Some(backend) = self.0.backend() {
            backend.set_volume(volume);
        }
    }

    /// How fast to play; 1 is normal. Speeds that are not positive are
    /// ignored.
    pub fn set_playback_speed(&self, speed: f32) {
        if !(speed.is_finite() && speed > 0.) {
            return;
        }
        self.0.change(|value| value.playback_speed = speed);
        // Some players start with it, so a paused one hears of it in `play`.
        if self.0.value.value_untracked().is_playing
            && let Some(backend) = self.0.backend()
        {
            backend.set_playback_speed(speed);
        }
    }

    /// Stops for good and frees the player. Dropping the last clone does it
    /// too, but a mounted [`VideoPlayer`] is one.
    pub fn dispose(&self) {
        if self.0.disposed.replace(true) {
            return;
        }
        self.0.picture.set_value(None);
        drop(self.0.texture.take());
        drop(self.0.backend.take());
        self.0.change(|value| {
            value.is_playing = false;
            value.is_buffering = false;
        });
        self.0.answer(&Err(VideoPlayerError::Disposed));
    }
}

impl fmt::Debug for VideoPlayerController {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("VideoPlayerController")
            .field("source", &self.0.request.borrow().source)
            .field("value", &self.0.value.value_untracked())
            .finish()
    }
}

impl PartialEq for VideoPlayerController {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Listenable for VideoPlayerController {
    fn track(&self) {
        self.0.value.track();
    }
}

/// The end of [`VideoPlayerController::initialize`].
#[derive(Debug)]
pub struct VideoInitialization(oneshot::Receiver<Result<(), VideoPlayerError>>);

impl Future for VideoInitialization {
    type Output = Result<(), VideoPlayerError>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0)
            .poll(context)
            .map(|result| result.unwrap_or(Err(VideoPlayerError::Disposed)))
    }
}

/// Flutter's `VideoPlayer`: shows a controller's picture, stretched to the
/// space it gets. Put it in an [`AspectRatio`](crate::AspectRatio) of
/// [`VideoPlayerValue::aspect_ratio`]. Empty until the video is ready.
#[derive(Clone, Debug)]
pub struct VideoPlayer {
    controller: VideoPlayerController,
}

impl VideoPlayer {
    #[must_use]
    pub fn new(controller: &VideoPlayerController) -> Self {
        Self {
            controller: controller.clone(),
        }
    }
}

impl From<VideoPlayer> for Widget {
    fn from(video: VideoPlayer) -> Self {
        Builder::new(move |_| {
            video
                .controller
                .0
                .picture
                .value()
                .map_or_else(|| SizedBox::expand().into(), |picture| picture.widget)
        })
        .into()
    }
}

/// Flutter's `VideoProgressColors`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VideoProgressColors {
    pub played: Color,
    pub buffered: Color,
    pub background: Color,
}

impl Default for VideoProgressColors {
    fn default() -> Self {
        Self {
            played: Color::rgba(255, 0, 0, 178),
            buffered: Color::rgba(50, 50, 200, 51),
            background: Color::rgba(200, 200, 200, 127),
        }
    }
}

/// Flutter's `VideoProgressIndicator`: a thin bar with the played and the
/// loaded part of a video. With [`Self::allow_scrubbing`], a tap or a drag on
/// it seeks.
#[derive(Clone, Debug)]
pub struct VideoProgressIndicator {
    controller: VideoPlayerController,
    colors: VideoProgressColors,
    allow_scrubbing: bool,
    padding: EdgeInsets,
}

impl VideoProgressIndicator {
    #[must_use]
    pub fn new(controller: &VideoPlayerController) -> Self {
        Self {
            controller: controller.clone(),
            colors: VideoProgressColors::default(),
            allow_scrubbing: false,
            padding: EdgeInsets::only(0., 5., 0., 0.),
        }
    }

    #[must_use]
    pub const fn colors(mut self, colors: VideoProgressColors) -> Self {
        self.colors = colors;
        self
    }

    /// Lets the user seek; `false` by default.
    #[must_use]
    pub const fn allow_scrubbing(mut self, allow: bool) -> Self {
        self.allow_scrubbing = allow;
        self
    }

    /// The space around the bar, which takes taps too. 5 above by default.
    #[must_use]
    pub const fn padding(mut self, padding: EdgeInsets) -> Self {
        self.padding = padding;
        self
    }
}

/// The height of Material's `LinearProgressIndicator`, which Flutter uses.
const PROGRESS_HEIGHT: f32 = 4.;

impl From<VideoProgressIndicator> for Widget {
    fn from(indicator: VideoProgressIndicator) -> Self {
        let VideoProgressIndicator {
            controller,
            colors,
            allow_scrubbing,
            padding,
        } = indicator;
        let video = controller.clone();
        let bar = Builder::new(move |_| {
            let value = video.value();
            let part = |end: Duration| {
                if value.duration.is_zero() {
                    0.
                } else {
                    end.div_duration_f32(value.duration).min(1.)
                }
            };
            let loaded = value.buffered.iter().map(|range| range.end).max();
            let filled = |width: f32, color: Color| {
                FractionallySizedBox::builder()
                    .width_factor(width)
                    .alignment(Alignment::CENTER_LEFT)
                    .child(ColoredBox::new(color, SizedBox::expand()))
                    .build()
            };
            SizedBox::new()
                .height(PROGRESS_HEIGHT)
                .child(
                    Stack::new([
                        Widget::from(ColoredBox::new(colors.background, SizedBox::expand())),
                        filled(part(loaded.unwrap_or_default()), colors.buffered).into(),
                        filled(part(value.position), colors.played).into(),
                    ])
                    .fit(StackFit::Expand),
                )
                .into()
        });
        let bar = Padding::new(padding, bar);
        if allow_scrubbing {
            scrubber(controller, bar.into())
        } else {
            bar.into()
        }
    }
}

/// Flutter's `VideoScrubber`: taps and drags across `child` seek.
fn scrubber(controller: VideoPlayerController, child: Widget) -> Widget {
    let resume = Rc::new(Cell::new(false));
    LayoutBuilder::new(move |_, constraints| {
        let width = constraints.max_width();
        let seek = {
            let controller = controller.clone();
            Rc::new(move |x: f32| {
                let value = controller.0.value.value_untracked();
                if value.is_initialized && width > 0. {
                    let part = f64::from((x / width).clamp(0., 1.));
                    controller.seek_to(value.duration.mul_f64(part));
                }
            })
        };
        let started = (controller.clone(), resume.clone());
        let ended = (controller.clone(), resume.clone());
        let tapped = seek.clone();
        GestureDetector::new(child.clone())
            .behavior(HitTestBehavior::Opaque)
            .on_tap_down(move |details| tapped(details.local_position.x))
            .on_horizontal_drag_start(move |_| {
                let (controller, resume) = &started;
                let value = controller.0.value.value_untracked();
                resume.set(value.is_initialized && value.is_playing);
                if resume.get() {
                    controller.pause();
                }
            })
            .on_horizontal_drag_update(move |details| seek(details.local_position.x))
            .on_horizontal_drag_end(move |_| {
                let (controller, resume) = &ended;
                let value = controller.0.value.value_untracked();
                if resume.take() && value.position != value.duration {
                    controller.play();
                }
            })
            .into()
    })
    .into()
}
