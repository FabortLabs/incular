//! Videos and sounds on iOS and macOS, played by `AVPlayer`.
//!
//! A timer on the main run loop asks the player for its state and its newest
//! frame, instead of a dozen observers that each tell a part of it. The frames
//! are `IOSurface`s, which the renderer shows without copying.

use block2::RcBlock;
use incular_core::Size;
use incular_platform::PhysicalSize;
use incular_wgpu::{
    GpuDevice, GpuTexture, GpuTextureError, GpuTextureSource, TextureAlpha, external_texture,
    wgpu::TextureFormat,
};
use incular_widgets::{
    DurationRange, MediaError, MediaEvent, MediaEvents, MediaKind, MediaPlayerBackend,
    MediaPlayerPlatform, MediaRequest, MediaSource, VideoPicture,
};
use objc2::{AnyThread, MainThreadMarker, rc::Retained, runtime::AnyObject};
use objc2_av_foundation::{
    AVMediaTypeVideo, AVMutableVideoComposition, AVPlayer, AVPlayerActionAtItemEnd, AVPlayerItem,
    AVPlayerItemStatus, AVPlayerItemVideoOutput, AVPlayerTimeControlStatus, AVURLAsset,
    NSValueAVFoundationExtensions,
};
use objc2_core_foundation::{CFString, CGAffineTransform};
use objc2_core_media::CMTime;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferGetIOSurface, CVPixelBufferGetWidth,
    CVPixelBufferLockBaseAddress, CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferPixelFormatTypeKey,
    kCVPixelFormatType_32BGRA, kCVReturnSuccess,
};
use objc2_foundation::{
    NSDictionary, NSNumber, NSRunLoop, NSRunLoopCommonModes, NSString, NSTimer, NSURL,
};
use std::{
    cell::{Cell, RefCell},
    rc::{Rc, Weak},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, Instant},
};

/// Plays this thread's videos and sounds with `AVPlayer`. `wake` is called after the
/// events of a player, which may have changed what a window shows.
pub fn install_media_player(wake: impl Fn() + 'static) {
    incular_widgets::internal::install_media_player_platform(Rc::new(AvPlayers {
        wake: Rc::new(wake),
    }));
}

struct AvPlayers {
    wake: Rc<dyn Fn()>,
}

impl MediaPlayerPlatform for AvPlayers {
    fn create(
        &self,
        request: &MediaRequest,
        events: MediaEvents,
    ) -> Result<Box<dyn MediaPlayerBackend>, MediaError> {
        let failed = |message: &str| MediaError::Playback(message.into());
        let main =
            MainThreadMarker::new().ok_or_else(|| failed("videos play on the main thread only"))?;
        let mut file = None;
        let file_url = |path: &std::path::Path| {
            NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
        };
        let url = match &request.source {
            MediaSource::Network(url) => {
                NSURL::URLWithString(&NSString::from_str(url)).ok_or_else(|| failed("not a URL"))?
            }
            MediaSource::File(path) => file_url(path),
            MediaSource::Bytes(bytes) => {
                let bytes = super::MediaFile::new(bytes)
                    .map_err(|error| MediaError::Playback(error.to_string()))?;
                file_url(file.insert(bytes).path())
            }
            MediaSource::ContentUri(_) => {
                return Err(failed("content: addresses are for Android only"));
            }
        };
        #[cfg(target_os = "ios")]
        audio_session::play_aloud(request.options.mix_with_others);

        // SAFETY: called on the main thread with live objects; the dictionaries
        // hold the types that AVFoundation documents for their keys.
        let (player, item, output) = unsafe {
            let headers = request.http_headers.iter();
            let (names, values): (Vec<_>, Vec<_>) = headers
                .map(|(name, value)| (NSString::from_str(name), NSString::from_str(value)))
                .unzip();
            let names: Vec<&NSString> = names.iter().map(|name| &**name).collect();
            let headers = NSDictionary::from_retained_objects(&names, &values);
            // No public name, but what every app with headers uses.
            let key = NSString::from_str("AVURLAssetHTTPHeaderFieldsKey");
            let options = (!names.is_empty()).then(|| {
                NSDictionary::from_retained_objects(&[&*key], &[headers.into_super().into_super()])
            });
            let asset = AVURLAsset::URLAssetWithURL_options(&url, options.as_deref());
            let item = AVPlayerItem::playerItemWithAsset(&asset, main);

            let format: Retained<AnyObject> = NSNumber::new_u32(kCVPixelFormatType_32BGRA)
                .into_super()
                .into_super()
                .into_super();
            let surface: Retained<AnyObject> = NSDictionary::<NSString, AnyObject>::new()
                .into_super()
                .into_super();
            let attributes = NSDictionary::from_retained_objects(
                &[
                    cf_string(kCVPixelBufferPixelFormatTypeKey),
                    cf_string(kCVPixelBufferIOSurfacePropertiesKey),
                ],
                &[format, surface],
            );
            let output = AVPlayerItemVideoOutput::initWithPixelBufferAttributes(
                AVPlayerItemVideoOutput::alloc(),
                Some(&attributes),
            );
            let player = AVPlayer::playerWithPlayerItem(Some(&item), main);
            player.setActionAtItemEnd(AVPlayerActionAtItemEnd::Pause);
            (player, item, output)
        };
        let state = Rc::new(PlayerState {
            kind: request.kind,
            _file: file,
            player,
            item,
            output,
            events,
            wake: self.wake.clone(),
            frames: Frames::default(),
            timer: RefCell::default(),
            busy_until: Cell::new(Instant::now()),
            awaits_frame: Cell::new(None),
            told: RefCell::default(),
            looping: Cell::new(false),
            playing: Cell::new(false),
            speed: Cell::new(1.),
            ended: Cell::new(false),
        });
        state.watch();
        Ok(Box::new(Player(state)))
    }
}

/// Core Foundation strings are Foundation ones.
fn cf_string(string: &'static CFString) -> &'static NSString {
    // SAFETY: `CFString` and `NSString` are toll-free bridged.
    unsafe { &*std::ptr::from_ref(string).cast::<NSString>() }
}

/// What the controller was told, to tell it changes only.
#[derive(Default)]
struct Told {
    ready: bool,
    failed: bool,
    buffering: bool,
    size: Size,
    position: Duration,
    position_at: Option<Instant>,
    buffered: Vec<DurationRange>,
}

struct PlayerState {
    kind: MediaKind,
    /// Deleted after the player.
    _file: Option<super::MediaFile>,
    player: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
    output: Retained<AVPlayerItemVideoOutput>,
    events: MediaEvents,
    wake: Rc<dyn Fn()>,
    frames: Frames,
    timer: RefCell<Option<Retained<NSTimer>>>,
    /// A paused player is watched until here, for the frame of a seek and for
    /// what is still loading.
    busy_until: Cell<Instant>,
    /// Since when a paused player owes the frame of its position, and how often
    /// it was asked again.
    awaits_frame: Cell<Option<(Instant, u32)>>,
    told: RefCell<Told>,
    looping: Cell<bool>,
    playing: Cell<bool>,
    speed: Cell<f32>,
    /// Played to the end, and not moved since.
    ended: Cell<bool>,
}

/// Twice as often as most screens refresh, so a frame is not late by one.
const WATCH_INTERVAL: f64 = 1. / 120.;
const POSITION_INTERVAL: Duration = Duration::from_millis(100);
const BUSY: Duration = Duration::from_secs(5);
/// How long to wait for the first frame before asking again, and how often.
const RETRY: Duration = Duration::from_millis(500);
const RETRIES: u32 = 5;

impl PlayerState {
    /// Looks at the player until it is idle.
    fn watch(self: &Rc<Self>) {
        self.busy_until.set(Instant::now() + BUSY);
        if self.timer.borrow().is_some() {
            return;
        }
        let state = Rc::downgrade(self);
        let block = RcBlock::new(move |timer: std::ptr::NonNull<NSTimer>| {
            if !Weak::upgrade(&state).is_some_and(|state| state.look()) {
                // SAFETY: the timer passes itself.
                unsafe { timer.as_ref() }.invalidate();
            }
        });
        // SAFETY: the block and the timer stay on the main run loop.
        let timer = unsafe {
            let timer = NSTimer::timerWithTimeInterval_repeats_block(WATCH_INTERVAL, true, &block);
            NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
            timer
        };
        self.timer.replace(Some(timer));
    }

    /// Tells what changed. Returns whether to look again.
    fn look(self: &Rc<Self>) -> bool {
        let events = self.changes();
        if !events.is_empty() {
            self.busy_until.set(Instant::now() + BUSY);
        }
        let any = !events.is_empty();
        for event in events {
            // Listeners may do anything, also drop this player.
            self.events.send(event);
        }
        if any {
            (self.wake)();
        }
        let idle = !self.playing.get()
            && self.told.borrow().ready
            && self.awaits_frame.get().is_none()
            && Instant::now() > self.busy_until.get();
        if idle || self.told.borrow().failed {
            self.timer.replace(None);
            return false;
        }
        true
    }

    fn changes(&self) -> Vec<MediaEvent> {
        let mut events = Vec::new();
        let mut told = self.told.borrow_mut();
        let told = &mut *told;
        // SAFETY: every object is used on the main thread only.
        unsafe {
            if self.item.status() == AVPlayerItemStatus::Failed {
                if !told.failed {
                    told.failed = true;
                    let reason = self.item.error();
                    events.push(MediaEvent::Failed(reason.map_or_else(
                        || "unknown error".to_owned(),
                        |error| error.localizedDescription().to_string(),
                    )));
                }
                return events;
            }
            if self.item.status() != AVPlayerItemStatus::ReadyToPlay {
                return events;
            }
            let size = self.item.presentationSize();
            #[expect(clippy::cast_possible_truncation, reason = "sizes are small")]
            let size = match self.kind {
                MediaKind::Video => Size::new(size.width as f32, size.height as f32),
                MediaKind::Audio => Size::ZERO,
            };
            if !told.ready {
                told.ready = true;
                told.size = size;
                if self.kind == MediaKind::Video {
                    self.turn_upright();
                    // An output that was added earlier may never give a frame.
                    self.item.addOutput(&self.output);
                    self.await_frame(size);
                }
                events.push(MediaEvent::Initialized {
                    duration: duration(self.item.duration()),
                    size,
                });
            } else if size != told.size {
                told.size = size;
                events.push(MediaEvent::Resized(size));
            }

            if let Some(buffer) = self.new_frame() {
                self.frames.lock().newest = Some(buffer);
                self.awaits_frame.set(None);
                events.push(MediaEvent::Frame);
            } else if let Some((since, asked)) = self.awaits_frame.get()
                && since.elapsed() > RETRY * (asked + 1)
            {
                // A seek makes a paused player decode once more.
                self.awaits_frame
                    .set((asked < RETRIES).then_some((since, asked + 1)));
                if asked < RETRIES {
                    self.seek(duration(self.player.currentTime()));
                } else {
                    tracing::warn!("a video of {size:?} has no picture to show");
                }
            }

            let position = duration(self.player.currentTime());
            let playing = self.player.rate() != 0.;
            if self.playing.get() && !playing {
                let length = duration(self.item.duration());
                // The last frame ends there, a little early at times.
                if !length.is_zero() && position + POSITION_INTERVAL >= length {
                    if self.looping.get() {
                        self.seek(Duration::ZERO);
                        // `play` would go back to the normal speed.
                        self.player.setRate(self.speed.get());
                    } else {
                        self.playing.set(false);
                        self.ended.set(true);
                        events.push(MediaEvent::Completed);
                    }
                } else {
                    // A phone call, or headphones that were pulled out.
                    self.playing.set(false);
                    events.push(MediaEvent::Playing(false));
                }
            } else if position != told.position
                && (!playing
                    || told
                        .position_at
                        .is_none_or(|at| at.elapsed() >= POSITION_INTERVAL))
            {
                told.position = position;
                told.position_at = Some(Instant::now());
                events.push(MediaEvent::Position(position));
            }

            let buffering = self.player.timeControlStatus()
                == AVPlayerTimeControlStatus::WaitingToPlayAtSpecifiedRate;
            if buffering != told.buffering {
                told.buffering = buffering;
                events.push(MediaEvent::Buffering(buffering));
            }
            let loaded = self.item.loadedTimeRanges();
            let loaded: Vec<_> = loaded
                .iter()
                .map(|range| {
                    let range = range.CMTimeRangeValue();
                    let start = duration(range.start);
                    DurationRange {
                        start,
                        end: start + duration(range.duration),
                    }
                })
                .collect();
            if loaded != told.buffered {
                told.buffered.clone_from(&loaded);
                events.push(MediaEvent::Buffered(loaded));
            }
        }
        events
    }

    /// Starts to wait for the frame of a paused player's position. Sound alone
    /// has none.
    fn await_frame(&self, size: Size) {
        if size.width > 0. && size.height > 0. {
            self.awaits_frame.set(Some((Instant::now(), 0)));
        }
    }

    /// # Safety
    ///
    /// Main thread only.
    unsafe fn new_frame(&self) -> Option<Buffer> {
        // SAFETY: guaranteed by the caller.
        unsafe {
            let copy = |time| {
                self.output
                    .copyPixelBufferForItemTime_itemTimeForDisplay(time, std::ptr::null_mut())
                    .map(Buffer)
            };
            let time = self.output.itemTimeForHostTime(media_time());
            if self.output.hasNewPixelBufferForItemTime(time) {
                return copy(time);
            }
            // The clock of the output may stand still while the player is
            // paused, so ask for the position itself.
            let paused = !self.playing.get() && self.awaits_frame.get().is_some();
            paused.then(|| copy(self.item.currentTime())).flatten()
        }
    }

    /// The output gives frames as they were filmed, and phones film sideways.
    /// A composition turns them.
    ///
    /// # Safety
    ///
    /// Main thread only, with a ready item, whose tracks are loaded.
    #[expect(
        deprecated,
        reason = "the replacements only add waiting for what is loaded already"
    )]
    unsafe fn turn_upright(&self) {
        // SAFETY: guaranteed by the caller.
        unsafe {
            let asset = self.item.asset();
            let Some(video) = AVMediaTypeVideo else {
                return;
            };
            let tracks = asset.tracksWithMediaType(video);
            let turned = tracks
                .iter()
                .any(|track| track.preferredTransform() != IDENTITY);
            if turned {
                let upright =
                    AVMutableVideoComposition::videoCompositionWithPropertiesOfAsset(&asset);
                self.item.setVideoComposition(Some(&upright));
            }
        }
    }

    fn seek(&self, position: Duration) {
        self.ended.set(false);
        // SAFETY: main thread only.
        unsafe {
            let time = CMTime::with_seconds(position.as_secs_f64(), 1000);
            let exactly = CMTime::with_seconds(0., 1000);
            self.player
                .seekToTime_toleranceBefore_toleranceAfter(time, exactly, exactly);
        }
    }
}

const IDENTITY: CGAffineTransform = CGAffineTransform {
    a: 1.,
    b: 0.,
    c: 0.,
    d: 1.,
    tx: 0.,
    ty: 0.,
};

/// Zero for times that are not a number of seconds, as a live stream's length.
fn duration(time: CMTime) -> Duration {
    // SAFETY: reads the struct.
    Duration::try_from_secs_f64(unsafe { time.seconds() }).unwrap_or(Duration::ZERO)
}

/// The clock that frames are timed by.
fn media_time() -> f64 {
    #[link(name = "QuartzCore", kind = "framework")]
    unsafe extern "C" {
        safe fn CACurrentMediaTime() -> f64;
    }
    CACurrentMediaTime()
}

struct Player(Rc<PlayerState>);

// SAFETY of the calls below: a controller stays on the thread that made it,
// which `create` checked to be the main thread.
impl MediaPlayerBackend for Player {
    fn picture(&self) -> VideoPicture {
        VideoPicture::Texture(external_texture(self.0.frames.clone()))
    }

    fn play(&self) {
        let ended = duration(unsafe { self.0.item.duration() });
        let position = duration(unsafe { self.0.player.currentTime() });
        // The player may have stopped a little early.
        if self.0.ended.get() || !ended.is_zero() && position >= ended {
            self.0.seek(Duration::ZERO);
        }
        unsafe { self.0.player.play() };
        self.0.playing.set(true);
        self.0.watch();
    }

    fn pause(&self) {
        self.0.playing.set(false);
        unsafe { self.0.player.pause() };
        self.0.watch();
    }

    fn seek_to(&self, position: Duration) {
        self.0.seek(position);
        self.0.watch();
    }

    fn set_looping(&self, looping: bool) {
        self.0.looping.set(looping);
    }

    fn set_volume(&self, volume: f32) {
        unsafe { self.0.player.setVolume(volume) };
    }

    /// Setting a rate plays, and is only asked for while playing.
    fn set_playback_speed(&self, speed: f32) {
        self.0.speed.set(speed);
        unsafe { self.0.player.setRate(speed) };
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        if let Some(timer) = self.0.timer.take() {
            timer.invalidate();
        }
        // SAFETY: as above.
        unsafe {
            self.0.player.pause();
            self.0.player.replaceCurrentItemWithPlayerItem(None);
        }
    }
}

struct Buffer(Retained<CVPixelBuffer>);

// SAFETY: Core Video's buffers may be used and let go of on any thread; this
// one is only read.
unsafe impl Send for Buffer {}

/// The frames of one player, shared by the UI and the rendering thread.
#[derive(Clone, Default)]
struct Frames(Arc<Mutex<FrameState>>);

#[derive(Default)]
struct FrameState {
    newest: Option<Buffer>,
    /// The one `texture` shows.
    shown: Option<Buffer>,
    texture: Option<GpuTexture>,
    /// `texture`, if it holds a copy.
    copied: Option<GpuTexture>,
}

impl Frames {
    fn lock(&self) -> MutexGuard<'_, FrameState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl GpuTextureSource for Frames {
    fn texture(&self, gpu: &GpuDevice, _size: PhysicalSize) -> Option<GpuTexture> {
        let mut state = self.lock();
        if state.texture.as_ref().is_some_and(|old| old.gpu() != gpu) {
            state.texture = None;
        }
        if let Some(newest) = state.newest.take() {
            state.texture = None;
            if let Some(old) = state.shown.replace(newest) {
                // Commands that read the old frame were submitted before this,
                // and the decoder writes into it once it is let go of.
                gpu.queue().on_submitted_work_done(move || drop(old));
            }
        }
        if state.texture.is_none() {
            let kept = state.copied.take();
            let shown = open_frame(gpu, &state.shown.as_ref()?.0, kept);
            match shown {
                Ok((texture, is_copy)) => {
                    // Written again for the next frame, unlike a surface.
                    state.copied = is_copy.then(|| texture.clone());
                    state.texture = Some(texture);
                }
                Err(error) => tracing::warn!("cannot show a video frame: {error}"),
            }
        }
        state.texture.clone()
    }

    fn release(&self, _gpu: &GpuDevice) {
        let mut state = self.lock();
        state.texture = None;
        state.copied = None;
    }
}

/// Shows the surface of a buffer, or a copy of its pixels where the GPU cannot
/// use it, as in the iOS simulator. Tells whether it is a copy.
fn open_frame(
    gpu: &GpuDevice,
    buffer: &CVPixelBuffer,
    kept: Option<GpuTexture>,
) -> Result<(GpuTexture, bool), GpuTextureError> {
    if let Some(surface) = CVPixelBufferGetIOSurface(Some(buffer))
        && let Ok(texture) = gpu.open_io_surface(&surface)
    {
        return Ok((texture.with_alpha(TextureAlpha::Opaque), false));
    }
    if kept.is_none() {
        tracing::info!("the GPU cannot use the frames of a video, so they are copied");
    }
    let refused = || GpuTextureError::Rejected("the frame has no pixels".into());
    let (width, height) = (
        CVPixelBufferGetWidth(buffer),
        CVPixelBufferGetHeight(buffer),
    );
    let stride = CVPixelBufferGetBytesPerRow(buffer);
    let small = |length: usize| u32::try_from(length).map_err(|_| refused());
    let read_only = CVPixelBufferLockFlags::ReadOnly;
    // SAFETY: the pixels are read between a lock that succeeded and its
    // unlock, and are `height` rows of `stride` bytes.
    unsafe {
        if CVPixelBufferLockBaseAddress(buffer, read_only) != kCVReturnSuccess {
            return Err(refused());
        }
        let pixels = CVPixelBufferGetBaseAddress(buffer).cast::<u8>();
        let texture = if pixels.is_null() {
            Err(refused())
        } else {
            let pixels = std::slice::from_raw_parts(pixels, stride * height);
            small(width).and_then(|width| {
                super::upload_frame(
                    gpu,
                    kept,
                    (width, small(height)?),
                    TextureFormat::Bgra8Unorm,
                    small(stride)?,
                    pixels,
                )
            })
        };
        CVPixelBufferUnlockBaseAddress(buffer, read_only);
        texture.map(|texture| (texture, true))
    }
}

#[cfg(target_os = "ios")]
mod audio_session {
    use objc2::{class, msg_send, runtime::AnyObject};
    use objc2_foundation::{NSError, NSString};

    /// Without this the ring switch silences videos. Mixing leaves the sound
    /// of other apps alone.
    pub(super) fn play_aloud(mix: bool) {
        const MIX_WITH_OTHERS: usize = 1;
        // An open microphone would go deaf in any other category, and this one
        // ignores the switch as well. `incular-audio` puts it back.
        let recording = NSString::from_str("AVAudioSessionCategoryPlayAndRecord");
        // SAFETY: the signatures are `AVAudioSession`'s.
        let now: objc2::rc::Retained<NSString> = unsafe {
            let session: *mut AnyObject = msg_send![class!(AVAudioSession), sharedInstance];
            msg_send![session, category]
        };
        if now == recording {
            return;
        }
        let category = NSString::from_str("AVAudioSessionCategoryPlayback");
        let options = if mix { MIX_WITH_OTHERS } else { 0 };
        // SAFETY: the signatures are `AVAudioSession`'s; the constant's value
        // is its name.
        let failed: Result<(), objc2::rc::Retained<NSError>> = unsafe {
            let session: *mut AnyObject = msg_send![class!(AVAudioSession), sharedInstance];
            msg_send![session, setCategory: &*category, withOptions: options, error: _]
        };
        if let Err(error) = failed {
            tracing::warn!("cannot set up the audio session: {error}");
        }
    }
}
