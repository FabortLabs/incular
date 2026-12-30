//! What an app does with a capture, with a test's screen in its place.

use incular_platform::{
    PhysicalSize,
    device::{BackgroundWork, DeviceError, install_background},
};
use incular_screen_capture::{self as screen_capture, CaptureOptions, DisplayInfo, TestScreen};
use incular_video::{RgbLayout, VideoFrame};
use pollster::block_on;
use std::{thread, time::Duration};

/// Screenshots are read in the background, where there is no application here.
pub(super) fn run_background_work() {
    install_background(|work| {
        thread::spawn(|| match work {
            BackgroundWork::Future(future) => block_on(future),
            BackgroundWork::Blocking(work) => work(),
            BackgroundWork::Sleep(duration, reply) => {
                thread::sleep(duration);
                reply.send(Ok(()));
            }
        });
    });
}

fn gray(width: u32, height: u32, level: u8) -> VideoFrame {
    let pixels = [level, level, level, 255].repeat((width * height) as usize);
    VideoFrame::from_rgb(RgbLayout::Rgba, PhysicalSize::new(width, height), pixels).unwrap()
}

#[test]
fn whoever_listens_starts_with_what_is_on_the_screen() {
    let test = TestScreen::new();
    let capture = block_on(screen_capture::start()).unwrap().unwrap();
    test.show(gray(2, 2, 0).with_timestamp(Duration::from_secs(1)));
    // Nothing moves any more.
    let mut frames = capture.frames();
    let first = block_on(frames.try_next()).unwrap().unwrap();
    assert_eq!(first.timestamp(), Duration::from_secs(1));

    for time in 2..=4 {
        test.show(gray(2, 2, 0).with_timestamp(Duration::from_secs(time)));
    }
    let newest = block_on(frames.try_next()).unwrap().unwrap();
    assert_eq!(newest.timestamp(), Duration::from_secs(4));
    assert_eq!(frames.lost(), 2);
    let shown = capture.texture().latest().unwrap();
    assert_eq!(shown.timestamp(), Duration::from_secs(4));
}

#[test]
fn the_last_handle_ends_the_capture() {
    let test = TestScreen::new();
    let capture = block_on(screen_capture::start()).unwrap().unwrap();
    assert_eq!(block_on(screen_capture::start()), Err(DeviceError::Busy));

    let (other, texture) = (capture.clone(), capture.texture().clone());
    let mut frames = capture.frames();
    let stopped = capture.stopped();
    test.show(gray(2, 2, 0));
    drop(capture);
    assert!(test.is_captured());
    drop(other);
    assert!(!test.is_captured());

    // The system gets its buffers back, whoever still has the texture.
    assert!(texture.latest().is_none());
    assert!(block_on(frames.try_next()).unwrap().is_some());
    assert!(block_on(frames.try_next()).unwrap().is_none());
    assert_eq!(block_on(stopped), Ok(()));
    assert!(block_on(screen_capture::start()).is_ok());
}

#[test]
fn a_user_who_stops_it_is_no_error() {
    let test = TestScreen::new();
    let capture = block_on(screen_capture::start()).unwrap().unwrap();
    test.show(gray(2, 2, 0));
    let mut frames = capture.frames();
    let stopped = capture.stopped();
    test.stop();
    assert_eq!(block_on(stopped), Ok(()));
    assert_eq!(block_on(capture.stopped()), Ok(()));
    assert!(block_on(frames.try_next()).unwrap().is_some());
    assert!(block_on(frames.try_next()).unwrap().is_none());
    assert!(block_on(capture.frames().try_next()).unwrap().is_none());
    assert!(capture.texture().latest().is_none());

    // The old handle does not end the capture that is started anew.
    let _again = block_on(screen_capture::start()).unwrap().unwrap();
    drop(capture);
    assert!(test.is_captured());
}

#[test]
fn a_failure_reaches_everyone() {
    let test = TestScreen::new();
    let capture = block_on(screen_capture::start()).unwrap().unwrap();
    let mut frames = capture.frames();
    let stopped = capture.stopped();
    test.fail(DeviceError::Unavailable);
    let gone = Err(DeviceError::Unavailable);
    assert_eq!(block_on(stopped), gone);
    assert_eq!(block_on(capture.stopped()), gone);
    assert_eq!(block_on(frames.try_next()).map(drop), gone);
    assert_eq!(block_on(capture.frames().try_next()).map(drop), gone);
}

#[test]
fn options_name_a_display() {
    let left = DisplayInfo::new("1", "Left", PhysicalSize::new(1920, 1080));
    let right = DisplayInfo::new("2", "Right", PhysicalSize::new(1280, 720));
    let test = TestScreen::with_displays([left.clone(), right.clone()]);
    let displays = block_on(screen_capture::displays()).unwrap();
    assert_eq!(displays, [left, right.clone()]);

    let options = CaptureOptions::new()
        .display(right.id())
        .without_pointer()
        .frame_rate(5);
    let capture = block_on(screen_capture::start_with(options.clone())).unwrap();
    assert_eq!(test.options(), Some(options));
    drop(capture);
    assert_eq!(test.options(), None);
    let can = || screen_capture::capabilities().choose_display.is_supported();
    assert!(can());
    {
        let _without = TestScreen::new();
        assert!(!can());
    }
    assert!(can());
    let unplugged = screen_capture::start_with(CaptureOptions::new().display("3"));
    assert_eq!(block_on(unplugged), Err(DeviceError::Unavailable));
}

#[test]
fn a_screenshot_is_the_first_frame() {
    run_background_work();
    let test = TestScreen::new();
    test.show(gray(16, 9, 200));
    let screenshot = block_on(screen_capture::screenshot()).unwrap().unwrap();
    assert!(!test.is_captured());
    assert_eq!(screenshot.size(), PhysicalSize::new(16, 9));
    assert_eq!(screenshot.rgba()[..4], [200, 200, 200, 255]);
    let png = image::load_from_memory(&block_on(screenshot.to_png()).unwrap()).unwrap();
    assert_eq!(png.to_rgba8().as_raw().as_slice(), screenshot.rgba());
}

#[test]
fn a_closed_dialog_is_no_error() {
    run_background_work();
    let _closed = screen_capture::fake(|request| request.cancel());
    assert_eq!(block_on(screen_capture::start()), Ok(None));
    assert_eq!(block_on(screen_capture::screenshot()), Ok(None));
}

#[test]
fn a_refusal_reaches_the_app() {
    run_background_work();
    let _refused = screen_capture::fake(|request| request.fail(DeviceError::NeedsUserGesture));
    let refused = Err(DeviceError::NeedsUserGesture);
    assert_eq!(block_on(screen_capture::start()), refused);
    assert_eq!(
        block_on(screen_capture::screenshot()),
        Err(DeviceError::NeedsUserGesture)
    );
}
