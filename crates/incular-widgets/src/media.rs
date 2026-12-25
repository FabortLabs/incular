//! Sound and pictures over time: what [`VideoPlayerController`] and
//! [`AudioPlayer`] have in common.
//!
//! The player itself is the system's own. A host shell installs it as the
//! thread's [`MediaPlayerPlatform`]; an application may install another, for a
//! format or a system without one.
//!
//! [`VideoPlayerController`]: crate::VideoPlayerController
//! [`AudioPlayer`]: crate::AudioPlayer

use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    fmt,
    future::Future,
    path::PathBuf,
    pin::Pin,
    rc::{Rc, Weak},
    sync::Arc,
    task::{Context, Poll},
    time::Duration,
};

use futures_channel::oneshot;
use incular_core::{Size, ValueNotifier};
use incular_platform::AppLifecycleState;
use incular_rendering::ExternalTexture;

use crate::{Texture, TextureRegistration, TextureRegistry, Widget};

/// Where a video or a sound comes from.
#[derive(Clone, Eq, PartialEq)]
pub enum MediaSource {
    /// An `http:`, `https:` or streaming address. Android and iOS refuse plain
    /// `http:` unless `[network]` in `Incular.toml` allows it.
    Network(String),
    /// A file on the device; a web page has none.
    File(PathBuf),
    /// The contents of such a file, for example from `include_bytes!` or an
    /// asset bundle.
    Bytes(Arc<[u8]>),
    /// Android only: a `content:` address, as a file picker returns.
    ContentUri(String),
}

impl fmt::Debug for MediaSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Network(url) => formatter.debug_tuple("Network").field(url).finish(),
            Self::File(path) => formatter.debug_tuple("File").field(path).finish(),
            Self::Bytes(bytes) => write!(formatter, "Bytes({} bytes)", bytes.len()),
            Self::ContentUri(uri) => formatter.debug_tuple("ContentUri").field(uri).finish(),
        }
    }
}

/// What to play of a [`MediaSource`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaKind {
    Video,
    /// The sound alone. Pictures in the source, such as an album's cover, are
    /// not decoded.
    Audio,
}

/// How a network stream is packaged, for addresses that don't tell. Only
/// Android asks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MediaFormat {
    Dash,
    Hls,
    SmoothStreaming,
    Other,
}

/// Flutter's `VideoPlayerOptions`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MediaOptions {
    /// Leaves other apps' sound playing.
    pub mix_with_others: bool,
    /// Goes on when the app leaves the screen. Playback pauses otherwise, and
    /// resumes on return.
    pub allow_background_playback: bool,
}

/// What [`MediaPlayerPlatform::create`] is to open.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaRequest {
    pub kind: MediaKind,
    pub source: MediaSource,
    pub http_headers: BTreeMap<String, String>,
    pub format_hint: Option<MediaFormat>,
    pub options: MediaOptions,
}

/// Why a video or a sound does not play.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum MediaError {
    /// No player is installed.
    #[error(
        "there is no media player; turn on incular's `media` feature or install one with \
         set_media_player_platform"
    )]
    Unsupported,
    /// The controller was disposed of before the source was ready.
    #[error("the media player was disposed of")]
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
pub struct MediaPlayerValue {
    /// The length; zero before the video is ready, and for live streams that
    /// have none.
    pub duration: Duration,
    /// The picture's size in pixels, upright. Zero for a sound.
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
    pub error: Option<MediaError>,
}

impl Default for MediaPlayerValue {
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

impl MediaPlayerValue {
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
pub trait MediaPlayerPlatform {
    /// Opens a video. The player reports to `events`, on this thread, and
    /// [`MediaEvent::Initialized`] first.
    ///
    /// # Errors
    ///
    /// The video cannot be opened at all. What goes wrong later is a
    /// [`MediaEvent::Failed`].
    fn create(
        &self,
        request: &MediaRequest,
        events: MediaEvents,
    ) -> Result<Box<dyn MediaPlayerBackend>, MediaError>;
}

/// One player. Dropping it stops and frees it.
pub trait MediaPlayerBackend {
    /// Where the picture is. Not asked for a [`MediaKind::Audio`].
    fn picture(&self) -> VideoPicture;
    fn play(&self);
    fn pause(&self);
    /// Reports a [`MediaEvent::Position`] when it is done.
    fn seek_to(&self, position: Duration);
    fn set_looping(&self, looping: bool);
    /// From 0 to 1.
    fn set_volume(&self, volume: f32);
    fn set_playback_speed(&self, speed: f32);
}

/// How a player's picture gets into the widget tree.
#[derive(Clone)]
pub enum VideoPicture {
    /// GPU frames, each announced with [`MediaEvent::Frame`].
    Texture(ExternalTexture),
    /// A widget that shows the picture by itself, such as a native view.
    Widget(Widget),
}

/// What a player reports.
#[derive(Clone, Debug, PartialEq)]
pub enum MediaEvent {
    /// The video can play.
    Initialized {
        duration: Duration,
        size: Size,
    },
    /// The picture's size changed, as streams do.
    Resized(Size),
    /// There is a new frame of the texture.
    Frame,
    /// [`MediaPlayerBackend::picture`] is another one now.
    PictureChanged,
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
pub struct MediaEvents(Weak<PlayerState>);

impl MediaEvents {
    /// Reports `event`. Does nothing once the controller is gone.
    pub fn send(&self, event: MediaEvent) {
        if let Some(state) = self.0.upgrade() {
            state.receive(event);
        }
    }
}

impl fmt::Debug for MediaEvents {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MediaEvents")
            .finish_non_exhaustive()
    }
}

thread_local! {
    static PLATFORM: RefCell<Option<Rc<dyn MediaPlayerPlatform>>> = const { RefCell::new(None) };
    /// Whether the app runs, so that a missing platform stays missing.
    static STARTED: Cell<bool> = const { Cell::new(false) };
    /// Controllers initialized before that, without a platform yet.
    static WAITING: RefCell<Vec<Weak<PlayerState>>> = const { RefCell::new(Vec::new()) };
    /// Controllers that pause while the app is away.
    static LIVE: RefCell<Vec<Weak<PlayerState>>> = const { RefCell::new(Vec::new()) };
}

fn open_waiting() {
    for state in WAITING.take().iter().filter_map(Weak::upgrade) {
        state.open();
    }
}

/// Uses `platform` for every video of this thread initialized from now on, in
/// place of the system's player.
pub fn set_media_player_platform(platform: Rc<dyn MediaPlayerPlatform>) {
    PLATFORM.set(Some(platform));
    open_waiting();
}

/// The system's player, unless the application installed its own already.
#[doc(hidden)]
pub fn install_media_player_platform(platform: Rc<dyn MediaPlayerPlatform>) {
    PLATFORM.with_borrow_mut(|installed| {
        installed.get_or_insert(platform);
    });
    open_waiting();
}

/// Pauses videos as the app leaves the screen, and resumes them. The first
/// call says that the app runs.
#[doc(hidden)]
pub fn media_players_follow_app_lifecycle(state: AppLifecycleState) {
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

type Ready = oneshot::Sender<Result<(), MediaError>>;

pub(crate) struct PlayerState {
    request: RefCell<MediaRequest>,
    pub(crate) value: ValueNotifier<MediaPlayerValue>,
    /// What [`VideoPlayer`](crate::VideoPlayer) shows. Apart from `value`, which changes with
    /// every position, so that playing does not rebuild the widget.
    pub(crate) picture: ValueNotifier<Option<Picture>>,
    textures: TextureRegistry,
    texture: RefCell<Option<TextureRegistration>>,
    backend: RefCell<Option<Rc<dyn MediaPlayerBackend>>>,
    ready: RefCell<Vec<Ready>>,
    /// Whether `initialize` was called.
    opened: Cell<bool>,
    disposed: Cell<bool>,
    /// Paused by the app leaving the screen.
    resumes: Cell<bool>,
}

/// [`VideoPicture`] as the widget compares it.
#[derive(Clone)]
pub(crate) struct Picture {
    generation: u64,
    pub(crate) widget: Widget,
}

impl PartialEq for Picture {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation
    }
}

impl PlayerState {
    pub(crate) fn new(kind: MediaKind, source: MediaSource) -> Rc<Self> {
        Rc::new(Self {
            request: RefCell::new(MediaRequest {
                kind,
                source,
                http_headers: BTreeMap::new(),
                format_hint: None,
                options: MediaOptions::default(),
            }),
            value: ValueNotifier::new(MediaPlayerValue::default()),
            picture: ValueNotifier::new(None),
            textures: TextureRegistry::new(),
            texture: RefCell::default(),
            backend: RefCell::default(),
            ready: RefCell::default(),
            opened: Cell::new(false),
            disposed: Cell::new(false),
            resumes: Cell::new(false),
        })
    }

    pub(crate) fn configure(&self, change: impl FnOnce(&mut MediaRequest)) {
        change(&mut self.request.borrow_mut());
    }

    pub(crate) fn source(&self) -> MediaSource {
        self.request.borrow().source.clone()
    }

    /// Plays what was not opened yet, too.
    pub(crate) fn open_and_play(self: &Rc<Self>) {
        if !self.opened.get() {
            // The value tells the result as well.
            drop(self.initialize());
        }
        self.play();
    }

    pub(crate) fn pause_for_good(&self) {
        self.resumes.set(false);
        self.pause();
    }

    fn change(&self, change: impl FnOnce(&mut MediaPlayerValue)) {
        let mut value = self.value.value_untracked();
        change(&mut value);
        self.value.set_value(value);
    }

    fn backend(&self) -> Option<Rc<dyn MediaPlayerBackend>> {
        self.backend.borrow().clone()
    }

    fn is_ready(&self) -> bool {
        self.value.value_untracked().is_initialized
    }

    fn answer(&self, result: &Result<(), MediaError>) {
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

    fn fail(&self, error: MediaError) {
        self.change(|value| {
            value.is_playing = false;
            value.is_buffering = false;
            value.error = Some(error.clone());
        });
        self.answer(&Err(error));
    }

    fn receive(&self, event: MediaEvent) {
        if self.disposed.get() {
            return;
        }
        match event {
            MediaEvent::Initialized { duration, size } => {
                self.change(|value| {
                    value.duration = duration;
                    value.size = size;
                    value.is_initialized = true;
                    value.error = None;
                });
                self.apply_settings();
                self.answer(&Ok(()));
            }
            MediaEvent::Resized(size) => self.change(|value| value.size = size),
            MediaEvent::Frame => {
                if let Some(texture) = &*self.texture.borrow() {
                    texture.mark_frame_available();
                }
            }
            MediaEvent::PictureChanged => {
                if let Some(backend) = self.backend() {
                    drop(self.texture.take());
                    self.show(backend.picture());
                }
            }
            MediaEvent::Position(position) => self.change(|value| value.position = position),
            MediaEvent::Buffered(buffered) => self.change(|value| value.buffered = buffered),
            MediaEvent::Buffering(buffering) => {
                self.change(|value| value.is_buffering = buffering);
            }
            MediaEvent::Playing(playing) => self.change(|value| {
                value.is_playing = playing;
                value.is_completed &= !playing;
            }),
            MediaEvent::Completed => self.change(|value| {
                value.position = value.duration;
                value.is_playing = false;
                value.is_completed = true;
            }),
            MediaEvent::Failed(message) => self.fail(MediaError::Playback(message)),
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
            .ok_or(MediaError::Unsupported)
            .and_then(|platform| platform.create(&request, MediaEvents(Rc::downgrade(self))));
        let backend = match created {
            Ok(backend) => backend,
            Err(error) => return self.fail(error),
        };
        if request.kind == MediaKind::Video {
            self.show(backend.picture());
        }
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

    pub(crate) fn initialize(self: &Rc<Self>) -> MediaInitialization {
        let (ready, receiver) = oneshot::channel();
        let initialization = MediaInitialization(receiver);
        let state = self;
        let value = state.value.value_untracked();
        if state.disposed.get() {
            let _ = ready.send(Err(MediaError::Disposed));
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

    pub(crate) fn seek_to(&self, position: Duration) {
        if !self.is_ready() {
            return;
        }
        let duration = self.value.value_untracked().duration;
        let position = if duration.is_zero() {
            position
        } else {
            position.min(duration)
        };
        self.change(|value| {
            value.position = position;
            value.is_completed = false;
        });
        if let Some(backend) = self.backend() {
            backend.seek_to(position);
        }
    }

    pub(crate) fn set_looping(&self, looping: bool) {
        self.change(|value| value.is_looping = looping);
        if let Some(backend) = self.backend() {
            backend.set_looping(looping);
        }
    }

    pub(crate) fn set_volume(&self, volume: f32) {
        let volume = volume.clamp(0., 1.);
        self.change(|value| value.volume = volume);
        if let Some(backend) = self.backend() {
            backend.set_volume(volume);
        }
    }

    pub(crate) fn set_playback_speed(&self, speed: f32) {
        if !(speed.is_finite() && speed > 0.) {
            return;
        }
        self.change(|value| value.playback_speed = speed);
        // Some players start with it, so a paused one hears of it in `play`.
        if self.value.value_untracked().is_playing
            && let Some(backend) = self.backend()
        {
            backend.set_playback_speed(speed);
        }
    }

    pub(crate) fn dispose(&self) {
        if self.disposed.replace(true) {
            return;
        }
        self.picture.set_value(None);
        drop(self.texture.take());
        drop(self.backend.take());
        self.change(|value| {
            value.is_playing = false;
            value.is_buffering = false;
        });
        self.answer(&Err(MediaError::Disposed));
    }
}

impl Drop for PlayerState {
    fn drop(&mut self) {
        self.answer(&Err(MediaError::Disposed));
    }
}

/// The end of loading: see
/// [`VideoPlayerController::initialize`](crate::VideoPlayerController::initialize).
#[derive(Debug)]
pub struct MediaInitialization(oneshot::Receiver<Result<(), MediaError>>);

impl Future for MediaInitialization {
    type Output = Result<(), MediaError>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        Pin::new(&mut self.0)
            .poll(context)
            .map(|result| result.unwrap_or(Err(MediaError::Disposed)))
    }
}

/// Everything a video's controller and a sound's player do alike.
macro_rules! player_methods {
    ($player:ident, $noun:literal) => {
        impl $player {
            /// Headers of the requests for a network source. Takes effect in
            /// [`Self::initialize`], as the next two do. A web page cannot
            /// send any.
            #[must_use]
            pub fn http_headers<K: Into<String>, V: Into<String>>(
                self,
                headers: impl IntoIterator<Item = (K, V)>,
            ) -> Self {
                let headers = headers
                    .into_iter()
                    .map(|(name, value)| (name.into(), value.into()))
                    .collect();
                self.0.configure(|request| request.http_headers = headers);
                self
            }

            /// Tells how a network stream is packaged when its address
            /// doesn't.
            #[must_use]
            pub fn format_hint(self, format: $crate::MediaFormat) -> Self {
                self.0
                    .configure(|request| request.format_hint = Some(format));
                self
            }

            #[doc = concat!("Sets how the ", $noun, " shares the device with other apps.")]
            #[must_use]
            pub fn options(self, options: $crate::MediaOptions) -> Self {
                self.0.configure(|request| request.options = options);
                self
            }

            /// Starts loading, whether or not the returned future is awaited.
            /// It ends when playback can start or loading failed;
            /// [`Self::value`] tells the same. A second call waits for the
            /// first.
            pub fn initialize(&self) -> $crate::MediaInitialization {
                self.0.initialize()
            }

            /// The state now; a build that reads it runs again when it
            /// changes, about ten times a second during playback.
            #[must_use]
            pub fn value(&self) -> $crate::MediaPlayerValue {
                self.0.value.value()
            }

            /// The notifier behind [`Self::value`], to add listeners to.
            #[must_use]
            pub fn notifier(&self) -> &::incular_core::ValueNotifier<$crate::MediaPlayerValue> {
                &self.0.value
            }

            /// Plays, from the start if the end was reached. Loads first when
            /// that was not asked for yet, and plays as soon as it can.
            pub fn play(&self) {
                self.0.open_and_play();
            }

            pub fn pause(&self) {
                self.0.pause_for_good();
            }

            /// Goes to `position`, or the end if that is earlier.
            pub fn seek_to(&self, position: ::std::time::Duration) {
                self.0.seek_to(position);
            }

            /// Starts over at the end instead of stopping.
            pub fn set_looping(&self, looping: bool) {
                self.0.set_looping(looping);
            }

            /// The player's own volume, from 0 to 1.
            pub fn set_volume(&self, volume: f32) {
                self.0.set_volume(volume);
            }

            /// How fast to play; 1 is normal. Speeds that are not positive are
            /// ignored.
            pub fn set_playback_speed(&self, speed: f32) {
                self.0.set_playback_speed(speed);
            }

            /// Stops for good and frees the player. Dropping the last clone
            /// does it too.
            pub fn dispose(&self) {
                self.0.dispose();
            }
        }

        impl ::std::fmt::Debug for $player {
            fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                formatter
                    .debug_struct(stringify!($player))
                    .field("source", &self.0.source())
                    .field("value", &self.0.value.value_untracked())
                    .finish()
            }
        }

        impl PartialEq for $player {
            fn eq(&self, other: &Self) -> bool {
                ::std::rc::Rc::ptr_eq(&self.0, &other.0)
            }
        }

        impl $crate::Listenable for $player {
            fn track(&self) {
                self.0.value.track();
            }
        }
    };
}
pub(crate) use player_methods;
