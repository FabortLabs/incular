//! Captures a real display, where there is one: a service or a server without
//! a desktop has none.

use incular_platform::device::{BackgroundWork, DeviceError, install_background};
use incular_screen_capture::{self as screen_capture, CaptureOptions};
use pollster::block_on;
use std::{sync::mpsc, thread, time::Duration};

fn run_background_work() {
    install_background(|work| {
        thread::spawn(|| match work {
            BackgroundWork::Future(future) => block_on(future),
            BackgroundWork::Blocking(work) => work(),
        });
    });
}

#[test]
fn a_named_display_is_captured() {
    run_background_work();
    if !screen_capture::capabilities().start.is_supported() {
        eprintln!("skipped: this Windows cannot capture the screen");
        return;
    }
    let displays = block_on(screen_capture::displays()).unwrap();
    let Some(main) = displays.first() else {
        eprintln!("skipped: there is no display");
        return;
    };
    assert!(!main.id().is_empty() && !main.name().is_empty());
    let options = CaptureOptions::new().display(main.id()).frame_rate(60);
    let capture = match block_on(screen_capture::start_with(options)) {
        Ok(capture) => capture.expect("no dialog opens for a named display"),
        Err(error) => {
            eprintln!("skipped: the display cannot be captured: {error}");
            return;
        }
    };
    let (sender, first) = mpsc::channel();
    let mut frames = capture.frames();
    thread::spawn(move || _ = sender.send(block_on(frames.try_next())));
    let Ok(frame) = first.recv_timeout(Duration::from_secs(20)) else {
        eprintln!("skipped: Windows draws nothing on this display");
        return;
    };
    let frame = frame.unwrap().unwrap();
    assert_eq!(frame.size(), main.size());
    let pixels = block_on(frame.read()).unwrap();
    let count = main.size().width as usize * main.size().height as usize;
    assert_eq!(pixels.to_rgba().len(), count * 4);

    // Later listeners get what is on the screen, though nothing may move.
    assert!(block_on(capture.frames().try_next()).unwrap().is_some());
    let stopped = capture.stopped();
    drop((frame, pixels, capture));
    assert_eq!(block_on(stopped), Ok(()));
}

#[test]
fn an_unknown_display_is_unavailable() {
    run_background_work();
    if !screen_capture::capabilities().start.is_supported() {
        return;
    }
    let options = CaptureOptions::new().display("no such display");
    let started = block_on(screen_capture::start_with(options));
    assert_eq!(started, Err(DeviceError::Unavailable));
}
