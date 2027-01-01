//! Videos and sounds, played by GStreamer.
//!
//! Each player has a thread that owns its pipeline. Opening a stream, seeking
//! and stopping can wait for the network or a sound card there. GStreamer's own
//! threads leave the newest frame for the renderer and tell the rest to that
//! thread.

mod gst;

use std::{
    ffi::{CStr, CString, c_int, c_void},
    os::unix::ffi::OsStrExt as _,
    ptr::{null, null_mut},
    rc::Rc,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, RecvTimeoutError},
    },
    time::Duration,
};

use incular_core::Size;
use incular_host::{MediaEventSender, MediaFile, MediaLink, upload_frame};
use incular_platform::PhysicalSize;
use incular_runtime::UiDispatcher;
use incular_wgpu::{
    GpuDevice, GpuTexture, GpuTextureError, GpuTextureSource, external_texture, wgpu::TextureFormat,
};
use incular_widgets::{
    DurationRange, MediaError, MediaEvent, MediaEvents, MediaKind, MediaPlayerBackend,
    MediaPlayerPlatform, MediaRequest, MediaSource, VideoPicture,
};

use gst::{Frame, Gst, Object, SinkCallbacks};

const POSITION_INTERVAL: Duration = Duration::from_millis(100);

/// Plays this thread's videos and sounds with GStreamer.
pub fn install(dispatcher: UiDispatcher) {
    incular_widgets::internal::install_media_player_platform(Rc::new(GstPlayers { dispatcher }));
}

struct GstPlayers {
    dispatcher: UiDispatcher,
}

enum Address {
    Uri(CString),
    File(CString),
}

impl MediaPlayerPlatform for GstPlayers {
    fn create(
        &self,
        request: &MediaRequest,
        events: MediaEvents,
    ) -> Result<Box<dyn MediaPlayerBackend>, MediaError> {
        let failed = |message: String| MediaError::Playback(message);
        let text = |text: &[u8]| {
            CString::new(text).map_err(|_| failed("a zero byte in the address or a header".into()))
        };
        let mut file = None;
        let address = match &request.source {
            MediaSource::Network(uri) => Address::Uri(text(uri.as_bytes())?),
            MediaSource::File(path) => {
                let path = std::path::absolute(path).map_err(|error| failed(error.to_string()))?;
                Address::File(text(path.as_os_str().as_bytes())?)
            }
            MediaSource::Bytes(bytes) => {
                let bytes = MediaFile::new(bytes).map_err(|error| failed(error.to_string()))?;
                Address::File(text(file.insert(bytes).path().as_os_str().as_bytes())?)
            }
            MediaSource::ContentUri(_) => {
                return Err(failed("content: addresses are for Android only".into()));
            }
        };
        let headers = request
            .http_headers
            .iter()
            .map(|(name, value)| Ok((text(name.as_bytes())?, text(value.as_bytes())?)))
            .collect::<Result<Vec<_>, MediaError>>()?;

        let (link, events) = MediaLink::new(events, self.dispatcher.clone());
        let (orders, inbox) = mpsc::channel();
        let shared = Shared {
            kind: request.kind,
            frames: Frames::default(),
            events,
            notices: orders.clone(),
            headers,
        };
        let frames = shared.frames.clone();
        std::thread::Builder::new()
            .name("incular media".into())
            .spawn(move || run(&address, shared, &inbox))
            .map_err(|error| failed(error.to_string()))?;
        Ok(Box::new(Player {
            orders,
            frames,
            _link: link,
            _file: file,
        }))
    }
}

struct Player {
    orders: mpsc::Sender<Notice>,
    frames: Frames,
    _link: MediaLink,
    /// The pipeline may still have it open when this deletes it.
    _file: Option<MediaFile>,
}

impl Player {
    fn order(&self, order: Notice) {
        // The thread ends early when the video failed.
        let _ = self.orders.send(order);
    }
}

impl MediaPlayerBackend for Player {
    fn picture(&self) -> VideoPicture {
        VideoPicture::Texture(external_texture(self.frames.clone()))
    }

    fn play(&self) {
        self.order(Notice::Play);
    }

    fn pause(&self) {
        self.order(Notice::Pause);
    }

    fn seek_to(&self, position: Duration) {
        self.order(Notice::Seek(position));
    }

    fn set_looping(&self, looping: bool) {
        self.order(Notice::Loop(looping));
    }

    fn set_volume(&self, volume: f32) {
        self.order(Notice::Volume(volume));
    }

    fn set_playback_speed(&self, speed: f32) {
        self.order(Notice::Speed(speed));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.order(Notice::Stop);
    }
}

/// What the thread of a player hears, from the controller and the pipeline.
enum Notice {
    Play,
    Pause,
    Seek(Duration),
    Loop(bool),
    Volume(f32),
    Speed(f32),
    Stop,
    /// The pipeline opened the video or finished a seek.
    Settled,
    Buffering(c_int),
    Ended,
    Failed(String),
}

/// What GStreamer's threads use. It outlives the pipeline.
struct Shared {
    kind: MediaKind,
    frames: Frames,
    events: MediaEventSender,
    notices: mpsc::Sender<Notice>,
    headers: Vec<(CString, CString)>,
}

fn run(address: &Address, shared: Shared, inbox: &mpsc::Receiver<Notice>) {
    let events = shared.events.clone();
    let failed = |message| events.send(MediaEvent::Failed(message));
    let playback = match Gst::get().and_then(|gst| Pipeline::open(gst, address, shared)) {
        Ok(pipeline) => Playback::new(pipeline, events.clone()),
        Err(message) => return failed(message),
    };
    if let Err(message) = playback.run(inbox) {
        failed(message);
    }
}

/// Of the good plugins, and not worth failing for: turns pictures upright, and
/// keeps the pitch of the sound at other speeds.
const VIDEO_FILTER: (&CStr, &CStr) = (c"video-filter", c"videoflip");
const AUDIO_FILTER: (&CStr, &CStr) = (c"audio-filter", c"scaletempo");

/// A `playbin` whose frames go to [`Shared`].
struct Pipeline {
    gst: &'static Gst,
    playbin: Object,
    /// Lent to the callbacks, which end with the pipeline.
    shared: *mut Shared,
    live: bool,
}

impl Pipeline {
    fn open(gst: &'static Gst, address: &Address, shared: Shared) -> Result<Self, String> {
        let uri = match address {
            Address::Uri(uri) => uri.clone(),
            Address::File(path) => gst.file_uri(path)?,
        };
        let kind = shared.kind;
        let missing = |plugin: &str| format!("GStreamer has no `{plugin}`; install its plugins");
        let playbin = gst
            .element(c"playbin")
            .ok_or_else(|| missing("playbin of the base plugins"))?;
        let mut pipeline = Self {
            gst,
            playbin,
            shared: Box::into_raw(Box::new(shared)),
            live: false,
        };
        if kind == MediaKind::Video {
            pipeline.show_frames()?;
        }
        // A volume of its own, and no interlacing. Not the subtitles, which
        // are up to the application.
        let (flags, filters) = match kind {
            MediaKind::Video => (
                c"video+audio+soft-volume+deinterlace",
                [VIDEO_FILTER, AUDIO_FILTER].as_slice(),
            ),
            MediaKind::Audio => (c"audio+soft-volume", [AUDIO_FILTER].as_slice()),
        };
        gst.set(playbin, c"flags", flags);
        for (property, plugin) in filters {
            let Some(filter) = gst.element(plugin) else {
                continue;
            };
            if gst.has_property(filter, c"video-direction") {
                gst.set(filter, c"video-direction", c"auto");
            }
            gst.set_pointer(playbin, property, filter);
            // SAFETY: as for the sink.
            unsafe { (gst.gst_object_unref)(filter) };
        }
        gst.set_string(playbin, c"uri", &uri);
        // SAFETY: the handlers have the types of the signal and the bus, and
        // `shared` outlives them as above.
        unsafe {
            (gst.g_signal_connect_data)(
                playbin,
                c"source-setup".as_ptr(),
                on_source as *const c_void,
                pipeline.shared.cast(),
                null(),
                0,
            );
            let bus = (gst.gst_element_get_bus)(playbin);
            (gst.gst_bus_set_sync_handler)(bus, Some(on_message), pipeline.shared.cast(), null());
            (gst.gst_object_unref)(bus);
        }
        // A failure tells why on the bus.
        pipeline.live = pipeline.set_state(gst::STATE_PAUSED) == gst::STATE_CHANGE_NO_PREROLL;
        Ok(pipeline)
    }

    /// Leaves decoded frames in [`Shared`].
    fn show_frames(&self) -> Result<(), String> {
        let gst = self.gst;
        let sink = gst
            .element(c"appsink")
            .ok_or_else(|| "GStreamer has no `appsink`; install its base plugins".to_owned())?;
        gst.set(
            sink,
            c"caps",
            c"video/x-raw,format=RGBA,pixel-aspect-ratio=1/1",
        );
        // A late renderer gets the newest frame, not a queue of old ones.
        gst.set(sink, c"max-buffers", c"1");
        gst.set(sink, c"drop", c"true");
        let mut callbacks = SinkCallbacks {
            ended: None,
            preroll: Some(on_preroll),
            sample: Some(on_sample),
            reserved: [null_mut(); 4],
        };
        // SAFETY: the callbacks are copied, and `shared` lives until the
        // pipeline stopped, whose threads are the only ones to call them.
        unsafe {
            (gst.gst_app_sink_set_callbacks)(sink, &mut callbacks, self.shared.cast(), null());
        }
        gst.set_pointer(self.playbin, c"video-sink", sink);
        // SAFETY: `playbin` has its own reference now.
        unsafe { (gst.gst_object_unref)(sink) };
        Ok(())
    }

    fn set_state(&self, state: c_int) -> c_int {
        // SAFETY: a live element.
        unsafe { (self.gst.gst_element_set_state)(self.playbin, state) }
    }

    fn seek(&self, position: Duration, speed: f32) -> bool {
        let position = i64::try_from(position.as_nanos()).unwrap_or(i64::MAX);
        // SAFETY: a live element.
        let moved = unsafe {
            (self.gst.gst_element_seek)(
                self.playbin,
                speed.into(),
                gst::FORMAT_TIME,
                gst::SEEK_FLUSH_ACCURATE,
                gst::SEEK_TYPE_SET,
                position,
                gst::SEEK_TYPE_NONE,
                -1,
            ) != 0
        };
        if moved {
            // A flushing seek invalidates freshness even while the previous
            // sample remains visible until the next preroll. Do not discard
            // a frame that arrived concurrently with the seek.
            // SAFETY: the Shared lives until this pipeline stops.
            unsafe { &*self.shared }.frames.lock().invalidate_upload();
        }
        moved
    }

    fn position(&self) -> Option<Duration> {
        let mut time = 0;
        // SAFETY: a live element, and a place for the time.
        let known = unsafe {
            (self.gst.gst_element_query_position)(self.playbin, gst::FORMAT_TIME, &mut time)
        };
        (known != 0).then(|| nanoseconds(time))
    }

    /// Zero for streams without an end.
    fn duration(&self) -> Duration {
        let mut time = 0;
        // SAFETY: as above.
        let known = unsafe {
            (self.gst.gst_element_query_duration)(self.playbin, gst::FORMAT_TIME, &mut time)
        };
        if known == 0 {
            Duration::ZERO
        } else {
            nanoseconds(time)
        }
    }

    /// What is loaded, for sources that load: not files.
    fn buffered(&self, duration: Duration) -> Option<DurationRange> {
        let (mut start, mut end) = (-1, -1);
        // SAFETY: the query is ours, and freed once.
        unsafe {
            let query = (self.gst.gst_query_new_buffering)(gst::FORMAT_PERCENT);
            if (self.gst.gst_element_query)(self.playbin, query) != 0 {
                (self.gst.gst_query_parse_buffering_range)(
                    query,
                    null_mut(),
                    &mut start,
                    &mut end,
                    null_mut(),
                );
            }
            (self.gst.gst_mini_object_unref)(query);
        }
        #[expect(clippy::cast_precision_loss, reason = "a part of a million")]
        let time = |part: i64| duration.mul_f64((part as f64 / gst::PERCENT_MAX as f64).min(1.));
        (start >= 0 && end > start).then(|| DurationRange {
            start: time(start),
            end: time(end),
        })
    }

    fn size(&self) -> Size {
        // SAFETY: freed in `drop`, and only read by everyone.
        unsafe { &*self.shared }.frames.lock().size
    }
}

impl Drop for Pipeline {
    fn drop(&mut self) {
        // Waits for GStreamer's threads, so nothing calls back afterwards.
        self.set_state(gst::STATE_NULL);
        // SAFETY: made in `open`, and used no more.
        unsafe {
            (self.gst.gst_object_unref)(self.playbin);
            drop(Box::from_raw(self.shared));
        }
    }
}

fn nanoseconds(time: i64) -> Duration {
    Duration::from_nanos(u64::try_from(time).unwrap_or(0))
}

/// What a player is at.
struct Playback {
    pipeline: Pipeline,
    events: MediaEventSender,
    ready: bool,
    playing: bool,
    buffering: bool,
    ended: bool,
    looping: bool,
    speed: f32,
    /// Whether a seek is under way, and where to go after it.
    seeking: bool,
    next_seek: Option<Duration>,
    position: Duration,
    duration: Duration,
    buffered: Option<DurationRange>,
}

impl Playback {
    fn new(pipeline: Pipeline, events: MediaEventSender) -> Self {
        Self {
            pipeline,
            events,
            ready: false,
            playing: false,
            buffering: false,
            ended: false,
            looping: false,
            speed: 1.,
            seeking: false,
            next_seek: None,
            position: Duration::ZERO,
            duration: Duration::ZERO,
            buffered: None,
        }
    }

    fn run(mut self, inbox: &mpsc::Receiver<Notice>) -> Result<(), String> {
        if self.pipeline.live {
            self.become_ready();
        }
        loop {
            // A paused player that loaded all it wants has nothing to tell.
            let notice = if self.ready && (self.playing || self.buffering) {
                inbox.recv_timeout(POSITION_INTERVAL)
            } else {
                inbox.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match notice {
                Ok(Notice::Stop) | Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Ok(Notice::Failed(message)) => return Err(message),
                Ok(notice) => self.receive(notice),
                Err(RecvTimeoutError::Timeout) => self.report_progress(),
            }
        }
    }

    fn receive(&mut self, notice: Notice) {
        match notice {
            Notice::Play => {
                self.playing = true;
                if self.ended {
                    self.seek(Duration::ZERO);
                }
                self.apply_state();
            }
            Notice::Pause => {
                self.playing = false;
                self.apply_state();
            }
            Notice::Seek(position) => self.seek(position),
            Notice::Loop(looping) => self.looping = looping,
            Notice::Volume(volume) => {
                let pipeline = &self.pipeline;
                let volume = volume.into();
                pipeline.gst.set_double(pipeline.playbin, c"volume", volume);
            }
            #[expect(clippy::float_cmp, reason = "the same number again")]
            Notice::Speed(speed) => {
                if speed != self.speed {
                    self.speed = speed;
                    // The pipeline changes it with a seek only.
                    let position = self.pipeline.position().unwrap_or(self.position);
                    self.seek(position);
                }
            }
            Notice::Settled => self.settle(),
            Notice::Buffering(percent) => self.buffer(percent),
            Notice::Ended => {
                if self.looping {
                    self.seek(Duration::ZERO);
                } else {
                    self.ended = true;
                    self.playing = false;
                    self.apply_state();
                    self.events.send(MediaEvent::Completed);
                }
            }
            Notice::Stop | Notice::Failed(_) => unreachable!("handled by `run`"),
        }
    }

    fn apply_state(&self) {
        let runs = self.playing && !(self.buffering && !self.pipeline.live);
        let state = if runs {
            gst::STATE_PLAYING
        } else {
            gst::STATE_PAUSED
        };
        // A failure tells why on the bus.
        let _ = self.pipeline.set_state(state);
    }

    fn seek(&mut self, position: Duration) {
        self.ended = false;
        // Dragging a bar asks faster than pictures can follow.
        if self.seeking {
            self.next_seek = Some(position);
            return;
        }
        self.seeking = self.pipeline.seek(position, self.speed);
        if !self.seeking {
            // A stream that cannot go there stays where it is.
            self.report_progress();
        }
    }

    fn settle(&mut self) {
        if !self.ready {
            self.become_ready();
        }
        if std::mem::take(&mut self.seeking) {
            if let Some(next) = self.next_seek.take() {
                self.seek(next);
            } else {
                self.report_progress();
            }
        }
    }

    fn become_ready(&mut self) {
        self.ready = true;
        self.duration = self.pipeline.duration();
        self.events.send(MediaEvent::Initialized {
            duration: self.duration,
            size: self.pipeline.size(),
        });
        self.report_progress();
    }

    fn buffer(&mut self, percent: c_int) {
        let buffering = percent < 100;
        if buffering != self.buffering {
            self.buffering = buffering;
            self.events.send(MediaEvent::Buffering(buffering));
            if self.ready {
                self.apply_state();
            }
        }
    }

    fn report_progress(&mut self) {
        if !self.seeking
            && let Some(position) = self.pipeline.position()
            && position != self.position
        {
            self.position = position;
            self.events.send(MediaEvent::Position(position));
        }
        if self.duration.is_zero() {
            return;
        }
        let all = DurationRange {
            start: Duration::ZERO,
            end: self.duration,
        };
        let buffered = self.pipeline.buffered(self.duration).unwrap_or(all);
        if self.buffered != Some(buffered) {
            self.buffered = Some(buffered);
            self.events.send(MediaEvent::Buffered(vec![buffered]));
        }
    }
}

/// # Safety
///
/// `shared` is a [`Shared`] that lives as long as the pipeline.
unsafe extern "C" fn on_preroll(sink: Object, shared: *mut c_void) -> c_int {
    // SAFETY: guaranteed by the caller, which is the streaming thread of `sink`.
    unsafe {
        let shared = &*shared.cast::<Shared>();
        shared.show(|gst| (gst.gst_app_sink_pull_preroll)(sink))
    }
}

/// # Safety
///
/// As [`on_preroll`].
unsafe extern "C" fn on_sample(sink: Object, shared: *mut c_void) -> c_int {
    // SAFETY: as above.
    unsafe {
        let shared = &*shared.cast::<Shared>();
        shared.show(|gst| (gst.gst_app_sink_pull_sample)(sink))
    }
}

impl Shared {
    /// Puts a frame up for the renderer. Returns `GST_FLOW_OK`.
    fn show(&self, pull: impl FnOnce(&'static Gst) -> *mut c_void) -> c_int {
        let Ok(gst) = Gst::get() else { return 0 };
        if let Some(frame) = Frame::new(gst, pull(gst)) {
            let (old, resized) = self.frames.lock().publish(frame);
            drop(old);
            // The first size arrives here before the video is ready, whose
            // event has it too.
            if let Some(size) = resized {
                self.events.send(MediaEvent::Resized(size));
            }
            self.events.send(MediaEvent::Frame);
        }
        0
    }
}

/// Tells the source of a network video its headers.
///
/// # Safety
///
/// As [`on_preroll`], and `source` is alive.
unsafe extern "C" fn on_source(_playbin: Object, source: Object, shared: *mut c_void) {
    // SAFETY: guaranteed by the caller.
    let shared = unsafe { &*shared.cast::<Shared>() };
    if !shared.headers.is_empty()
        && let Ok(gst) = Gst::get()
    {
        gst.set_headers(source, &shared.headers);
    }
}

/// Takes the pipeline's messages on whatever thread sends them.
///
/// # Safety
///
/// As [`on_preroll`], and `message` is alive and handed over.
unsafe extern "C" fn on_message(
    _bus: Object,
    message: *mut gst::Message,
    shared: *mut c_void,
) -> c_int {
    const DROP: c_int = 0;
    let Ok(gst) = Gst::get() else { return DROP };
    // SAFETY: guaranteed by the caller. A handler that drops a message frees it.
    unsafe {
        let shared = &*shared.cast::<Shared>();
        let notice = match (*message).kind {
            gst::MESSAGE_EOS => Some(Notice::Ended),
            gst::MESSAGE_ERROR => Some(Notice::Failed(gst.error_text(message))),
            gst::MESSAGE_ASYNC_DONE => Some(Notice::Settled),
            gst::MESSAGE_BUFFERING => {
                let mut percent = 0;
                (gst.gst_message_parse_buffering)(message, &mut percent);
                Some(Notice::Buffering(percent))
            }
            _ => None,
        };
        (gst.gst_mini_object_unref)(message.cast());
        if let Some(notice) = notice {
            // The player may be stopping.
            let _ = shared.notices.send(notice);
        }
    }
    DROP
}

/// The frames of one player, shared by GStreamer's and the rendering thread.
#[derive(Clone, Default)]
struct Frames(Arc<Mutex<FrameState>>);

#[derive(Default)]
struct FrameState {
    newest: Option<Frame>,
    size: Size,
    texture: Option<GpuTexture>,
    // Publication, not timestamp or pixel identity: even equal-looking
    // samples can be new decoder buffers.
    generation: u64,
    uploaded_generation: Option<u64>,
}

impl FrameState {
    fn publish(&mut self, frame: Frame) -> (Option<Frame>, Option<Size>) {
        #[expect(clippy::cast_precision_loss, reason = "sizes are small")]
        let size = Size::new(frame.width as f32, frame.height as f32);
        self.generation = self
            .generation
            .checked_add(1)
            .expect("video sample generations exhausted");
        let old = self.newest.replace(frame);
        (
            old,
            (std::mem::replace(&mut self.size, size) != size).then_some(size),
        )
    }
    fn invalidate_upload(&mut self) {
        self.uploaded_generation = None;
    }
}

impl Frames {
    fn lock(&self) -> MutexGuard<'_, FrameState> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl FrameState {
    fn resolve_texture(
        &mut self,
        gpu: &GpuDevice,
        upload: impl FnOnce(
            &GpuDevice,
            Option<GpuTexture>,
            (u32, u32),
            &[u8],
        ) -> Result<GpuTexture, GpuTextureError>,
    ) -> Option<GpuTexture> {
        if gpu.is_lost() {
            if self
                .texture
                .as_ref()
                .is_some_and(|texture| texture.gpu() == gpu)
            {
                self.texture = None;
                self.invalidate_upload();
            }
            return None;
        }
        if self.uploaded_generation == Some(self.generation)
            && let Some(texture) = self.texture.as_ref().filter(|texture| texture.gpu() == gpu)
        {
            return Some(texture.clone());
        }
        let kept = self.texture.take().filter(|old| old.gpu() == gpu);
        self.invalidate_upload();
        let Some(frame) = &self.newest else {
            self.texture = kept;
            return self.texture.clone();
        };
        #[cfg(test)]
        frame_cost::MAPS.set(frame_cost::MAPS.get() + 1);
        let uploaded = frame.read(|pixels| {
            let uploaded = upload(gpu, kept, (frame.width, frame.height), pixels);
            #[cfg(test)]
            if uploaded.is_ok() {
                frame_cost::UPLOAD_BYTES.set(frame_cost::UPLOAD_BYTES.get() + pixels.len());
                frame_cost::UPLOADS.set(frame_cost::UPLOADS.get() + 1);
            }
            uploaded
        });
        match uploaded {
            Some(Ok(texture)) => {
                self.texture = Some(texture);
                self.uploaded_generation = Some(self.generation);
            }
            Some(Err(error)) => tracing::warn!("cannot show a video frame: {error}"),
            None => tracing::warn!("cannot read a video frame"),
        }
        self.texture.clone()
    }
}

impl GpuTextureSource for Frames {
    fn texture(&self, gpu: &GpuDevice, _size: PhysicalSize) -> Option<GpuTexture> {
        self.lock().resolve_texture(gpu, |gpu, kept, size, pixels| {
            upload_frame(
                gpu,
                kept,
                size,
                TextureFormat::Rgba8Unorm,
                size.0 * 4,
                pixels,
            )
        })
    }

    fn release(&self, gpu: &GpuDevice) {
        let mut state = self.lock();
        if state
            .texture
            .as_ref()
            .is_some_and(|texture| texture.gpu() == gpu)
        {
            state.texture = None;
            state.invalidate_upload();
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/media_frame_cost.rs"]
mod frame_cost;
