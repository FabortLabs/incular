//! `VideoPlayerController`, `VideoPlayer`, `VideoProgressIndicator` and
//! `AudioPlayer` over a
//! player that only writes down what it is told.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    task::{Context, Poll, Waker},
    time::Duration,
};

use incular_config::Constraints;
use incular_core::{Color, Offset, PointerDeviceKind, PointerPhase, Rect, Size, time::Instant};
use incular_gestures::RawPointerEvent;
use incular_platform::AppLifecycleState;
use incular_rendering::PaintCommand;
use incular_runtime::{Application, Runtime};
use incular_widgets::{
    AudioPlayer, Builder, ColoredBox, Column, DurationRange, MediaError, MediaEvent, MediaEvents,
    MediaKind, MediaOptions, MediaPlayerBackend, MediaPlayerPlatform, MediaRequest, MediaSource,
    SizedBox, VideoPicture, VideoPlayer, VideoPlayerController, VideoProgressIndicator, Widget,
    set_media_player_platform,
};

const URL: &str = "https://example.com/bee.mp4";
const PICTURE: Color = Color::rgba(1, 2, 3, 255);

#[derive(Default)]
struct Log {
    calls: RefCell<Vec<String>>,
    requests: RefCell<Vec<MediaRequest>>,
    events: RefCell<Option<MediaEvents>>,
    fail: Cell<bool>,
    pictures: Cell<u32>,
}

impl Log {
    fn call(&self, call: impl Into<String>) {
        self.calls.borrow_mut().push(call.into());
    }

    fn take(&self) -> Vec<String> {
        self.calls.take()
    }

    fn send(&self, event: MediaEvent) {
        let events = self.events.borrow().clone();
        events.expect("a player was created").send(event);
    }

    fn ready(&self) {
        self.send(MediaEvent::Initialized {
            duration: Duration::from_secs(10),
            size: Size::new(160., 90.),
        });
    }
}

struct Platform(Rc<Log>);

impl MediaPlayerPlatform for Platform {
    fn create(
        &self,
        request: &MediaRequest,
        events: MediaEvents,
    ) -> Result<Box<dyn MediaPlayerBackend>, MediaError> {
        self.0.requests.borrow_mut().push(request.clone());
        if self.0.fail.get() {
            return Err(MediaError::Playback("no".into()));
        }
        self.0.events.replace(Some(events));
        Ok(Box::new(Player(self.0.clone())))
    }
}

struct Player(Rc<Log>);

impl MediaPlayerBackend for Player {
    fn picture(&self) -> VideoPicture {
        self.0.pictures.set(self.0.pictures.get() + 1);
        VideoPicture::Widget(ColoredBox::new(PICTURE, SizedBox::expand()).into())
    }

    fn play(&self) {
        self.0.call("play");
    }

    fn pause(&self) {
        self.0.call("pause");
    }

    fn seek_to(&self, position: Duration) {
        self.0.call(format!("seek {}", position.as_millis()));
    }

    fn set_looping(&self, looping: bool) {
        self.0.call(format!("looping {looping}"));
    }

    fn set_volume(&self, volume: f32) {
        self.0.call(format!("volume {volume}"));
    }

    fn set_playback_speed(&self, speed: f32) {
        self.0.call(format!("speed {speed}"));
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.0.call("drop");
    }
}

fn install() -> Rc<Log> {
    let log = Rc::new(Log::default());
    set_media_player_platform(Rc::new(Platform(log.clone())));
    log
}

/// A video that is ready, and nothing in the log yet.
fn ready_video() -> (Rc<Log>, VideoPlayerController) {
    let log = install();
    let video = VideoPlayerController::network_url(URL);
    drop(video.initialize());
    log.ready();
    log.take();
    (log, video)
}

fn poll(future: &mut (impl Future + Unpin)) -> bool {
    let mut context = Context::from_waker(Waker::noop());
    matches!(
        std::pin::Pin::new(future).poll(&mut context),
        Poll::Ready(_)
    )
}

#[test]
fn what_is_asked_before_a_video_is_ready_happens_then() {
    let log = install();
    let video = VideoPlayerController::network_url(URL)
        .http_headers([("Referer", "https://example.com/")])
        .options(MediaOptions {
            mix_with_others: true,
            ..MediaOptions::default()
        });
    video.set_looping(true);
    video.set_volume(3.);
    video.set_playback_speed(1.5);
    let mut ready = video.initialize();
    video.play();
    assert!(!poll(&mut ready));
    let request = log.requests.borrow()[0].clone();
    assert_eq!(request.source, MediaSource::Network(URL.into()));
    assert_eq!(request.http_headers["Referer"], "https://example.com/");
    assert!(request.options.mix_with_others);
    log.take();
    log.ready();
    assert!(poll(&mut ready));
    assert_eq!(
        log.take(),
        ["looping true", "volume 1", "play", "speed 1.5"]
    );
    let value = video.value();
    assert!(value.is_initialized && value.is_playing);
    assert_eq!(value.duration, Duration::from_secs(10));
    assert!((value.aspect_ratio() - 16. / 9.).abs() < 1e-4);
    assert!(poll(&mut video.initialize()));
    assert_eq!(log.requests.borrow().len(), 1);
}

#[test]
fn a_paused_video_hears_of_its_speed_when_it_plays() {
    let (log, video) = ready_video();
    video.set_playback_speed(2.);
    video.set_playback_speed(0.);
    assert!(log.take().is_empty());
    video.play();
    assert_eq!(log.take(), ["play", "speed 2"]);
}

#[test]
fn the_end_stops_playback_and_play_starts_over() {
    let (log, video) = ready_video();
    video.play();
    log.send(MediaEvent::Position(Duration::from_secs(9)));
    log.send(MediaEvent::Completed);
    let value = video.value();
    assert!(value.is_completed && !value.is_playing);
    assert_eq!(value.position, value.duration);
    video.play();
    assert!(!video.value().is_completed);
    assert_eq!(video.value().position, Duration::ZERO);
}

#[test]
fn seeking_stays_within_the_video() {
    let (log, video) = ready_video();
    video.seek_to(Duration::from_secs(99));
    assert_eq!(log.take(), ["seek 10000"]);
    assert_eq!(video.value().position, Duration::from_secs(10));
}

#[test]
fn failures_reach_the_value_and_the_future_and_can_be_retried() {
    let log = install();
    log.fail.set(true);
    let video = VideoPlayerController::file("/missing.mp4");
    let mut failed = video.initialize();
    assert!(poll(&mut failed));
    assert_eq!(video.value().error, Some(MediaError::Playback("no".into())));
    log.fail.set(false);
    let mut ready = video.initialize();
    assert!(!video.value().has_error());
    log.send(MediaEvent::Failed("broken file".into()));
    assert!(poll(&mut ready));
    assert!(video.value().has_error());
    // The broken player goes before its successor comes.
    log.take();
    drop(video.initialize());
    assert_eq!(log.take(), ["drop"]);
    log.ready();
    assert!(video.value().is_initialized && !video.value().has_error());
}

#[test]
fn the_player_goes_with_the_last_controller_or_on_dispose() {
    let (log, video) = ready_video();
    let shown = VideoPlayer::new(&video);
    drop(video);
    assert!(log.take().is_empty());
    drop(shown);
    assert_eq!(log.take(), ["drop"]);

    let (log, video) = ready_video();
    video.dispose();
    assert_eq!(log.take(), ["drop"]);
    video.play();
    log.send(MediaEvent::Playing(true));
    assert!(!video.value().is_playing);
    assert!(poll(&mut video.initialize()));
    assert!(log.take().is_empty());
}

#[test]
fn videos_pause_while_the_app_is_away() {
    let mut application = Application::new(|_| SizedBox::expand().into()).unwrap();
    let (log, video) = ready_video();
    let background = VideoPlayerController::network_url(URL).options(MediaOptions {
        allow_background_playback: true,
        ..MediaOptions::default()
    });
    drop(background.initialize());
    log.ready();
    video.play();
    background.play();
    log.take();
    application.handle_app_lifecycle(AppLifecycleState::Resumed);
    application.handle_app_lifecycle(AppLifecycleState::Paused);
    assert_eq!(log.take(), ["pause"]);
    assert!(!video.value().is_playing && background.value().is_playing);
    application.handle_app_lifecycle(AppLifecycleState::Resumed);
    assert_eq!(log.take(), ["play", "speed 1"]);

    // One the user paused stays paused.
    video.pause();
    application.handle_app_lifecycle(AppLifecycleState::Paused);
    application.handle_app_lifecycle(AppLifecycleState::Resumed);
    assert!(!video.value().is_playing);
}

const SIZE: Size = Size {
    width: 200.,
    height: 60.,
};

fn boxes(runtime: &mut Runtime) -> Vec<(Rect, Color)> {
    let (list, _) = runtime.run_frame(Constraints::tight(SIZE)).unwrap();
    list.expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { rect, color, .. } => Some((*rect, *color)),
            _ => None,
        })
        .collect()
}

#[test]
fn playing_does_not_rebuild_the_picture() {
    let log = install();
    let video = VideoPlayerController::network_url(URL);
    let builds = Rc::new(Cell::new(0));
    let widget: Widget = Builder::new({
        let (video, builds) = (video.clone(), builds.clone());
        move |_| {
            builds.set(builds.get() + 1);
            VideoPlayer::new(&video).into()
        }
    })
    .into();
    let mut runtime = Runtime::new(widget).unwrap();
    assert!(boxes(&mut runtime).is_empty());
    drop(video.initialize());
    log.ready();
    video.play();
    assert_eq!(boxes(&mut runtime).last().unwrap().1, PICTURE);
    log.send(MediaEvent::Position(Duration::from_secs(1)));
    assert!(!runtime.frame_requested());
    assert_eq!(builds.get(), 1);
    video.dispose();
    assert!(boxes(&mut runtime).is_empty());
}

#[test]
fn the_progress_bar_shows_and_sets_the_position() {
    let (log, video) = ready_video();
    log.send(MediaEvent::Buffered(vec![DurationRange {
        start: Duration::ZERO,
        end: Duration::from_secs(5),
    }]));
    log.send(MediaEvent::Position(Duration::from_millis(2500)));
    let bar = VideoProgressIndicator::new(&video).allow_scrubbing(true);
    let mut runtime = Runtime::new(Column::new([Widget::from(bar)]).into()).unwrap();
    let bars = boxes(&mut runtime);
    let widths: Vec<_> = bars.iter().map(|(rect, _)| rect.size.width).collect();
    assert_eq!(widths, [200., 100., 50.]);
    assert!(bars.iter().all(|(rect, _)| rect.size.height == 4.));
    video.play();
    log.take();

    let started = Instant::now();
    let mut touch = |ms, phase, x| {
        let _ = runtime.handle_raw_pointer_event(RawPointerEvent::new(
            1,
            0,
            PointerDeviceKind::Touch,
            u32::from(phase != PointerPhase::Up),
            Offset::new(x, 7.),
            phase,
            started + Duration::from_millis(ms),
        ));
    };
    touch(0, PointerPhase::Down, 50.);
    touch(20, PointerPhase::Move, 100.);
    touch(40, PointerPhase::Move, 150.);
    touch(60, PointerPhase::Up, 150.);
    let calls = log.take();
    assert!(calls.contains(&"pause".to_owned()), "{calls:?}");
    assert!(calls.contains(&"seek 7500".to_owned()), "{calls:?}");
    assert_eq!(calls.last().unwrap(), "speed 1", "{calls:?}");
}

#[test]
fn a_video_waits_for_the_app_to_bring_a_player() {
    let early = VideoPlayerController::network_url(URL);
    let mut ready = early.initialize();
    assert!(!poll(&mut ready));
    let log = install();
    assert_eq!(log.requests.borrow().len(), 1);
    log.ready();
    assert!(poll(&mut ready));
}

#[test]
fn a_running_app_without_a_player_says_so() {
    let mut application = Application::new(|_| SizedBox::expand().into()).unwrap();
    let video = VideoPlayerController::network_url(URL);
    drop(video.initialize());
    assert!(!video.value().has_error());
    application.handle_app_lifecycle(AppLifecycleState::Resumed);
    assert_eq!(video.value().error, Some(MediaError::Unsupported));
}

#[test]
fn a_sound_loads_when_it_plays_and_has_no_picture() {
    let log = install();
    let sound = AudioPlayer::bytes([1, 2, 3]);
    assert!(log.requests.borrow().is_empty());
    sound.play();
    {
        let requests = log.requests.borrow();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].kind, MediaKind::Audio);
        assert_eq!(requests[0].source, MediaSource::Bytes([1, 2, 3].into()));
        assert!(requests[0].options.allow_background_playback);
    }
    log.ready();
    let calls = log.take();
    assert!(calls.contains(&"play".to_owned()), "{calls:?}");
    assert_eq!(log.pictures.get(), 0);

    sound.stop();
    let calls = log.take();
    assert_eq!(calls, ["pause", "seek 0"]);
    sound.restart();
    let calls = log.take();
    assert_eq!(calls[..2], ["seek 0", "play"], "{calls:?}");
}
