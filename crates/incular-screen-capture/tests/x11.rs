//! Captures a real X server, where there is one, such as Xvfb:
//! `xvfb-run -s "-screen 0 1280x720x24" cargo nextest run -p incular-tests ...`.
#![cfg(target_os = "linux")]

use super::screen_capture::run_background_work;
use incular_platform::device::DeviceError;
use incular_screen_capture::{self as screen_capture, CaptureOptions, DisplayInfo, ScreenCapture};
use incular_video::VideoFrame;
use pollster::block_on;
use std::{sync::mpsc, thread, time::Duration};
use x11rb::{
    connection::{Connection as _, RequestConnection as _},
    protocol::{
        shape::{self, ConnectionExt as _},
        xproto::{
            ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, Window, WindowClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

/// A square in one color, over everything else at the top left.
struct Square {
    connection: RustConnection,
    root: Window,
    window: Window,
}

const SIDE: u16 = 64;

impl Square {
    /// `None` without an X server that tells what changes on it.
    fn new() -> Option<Self> {
        if std::env::var_os("WAYLAND_DISPLAY").is_some() {
            return None;
        }
        let (connection, screen) = RustConnection::connect(None).ok()?;
        // Without it frames never stop coming.
        connection.extension_information("DAMAGE").ok()??;
        let screen = &connection.setup().roots[screen];
        let (root, visual) = (screen.root, screen.root_visual);
        let window = connection.generate_id().unwrap();
        let traits = CreateWindowAux::new().override_redirect(1);
        connection
            .create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                window,
                root,
                0,
                0,
                SIDE,
                SIDE,
                0,
                WindowClass::INPUT_OUTPUT,
                visual,
                &traits,
            )
            .unwrap();
        // Clicks go through it.
        let _ = connection.shape_rectangles(
            shape::SO::SET,
            shape::SK::INPUT,
            x11rb::protocol::xproto::ClipOrdering::UNSORTED,
            window,
            0,
            0,
            &[],
        );
        let this = Self {
            connection,
            root,
            window,
        };
        this.paint(0);
        this.connection.map_window(this.window).unwrap();
        this.connection.sync().unwrap();
        Some(this)
    }

    fn paint(&self, rgb: u32) {
        let color = ChangeWindowAttributesAux::new().background_pixel(rgb);
        self.connection
            .change_window_attributes(self.window, &color)
            .unwrap();
        self.connection
            .clear_area(false, self.window, 0, 0, 0, 0)
            .unwrap();
        self.connection.sync().unwrap();
    }

    fn point_at(&self, x: i16, y: i16) {
        self.connection
            .warp_pointer(x11rb::NONE, self.root, 0, 0, 0, 0, x, y)
            .unwrap();
        self.connection.sync().unwrap();
    }
}

fn main_display() -> DisplayInfo {
    let displays = block_on(screen_capture::displays()).unwrap();
    displays.into_iter().next().expect("a server has a screen")
}

/// The colors of the square in a frame, from the top left.
fn square(frame: &VideoFrame) -> Vec<[u8; 3]> {
    let pixels = block_on(frame.read()).unwrap();
    let width = pixels.size().width as usize;
    let rgba = pixels.to_rgba();
    let rows = rgba.chunks(width * 4).take(SIDE.into());
    rows.flat_map(|row| row.chunks(4).take(SIDE.into()))
        .map(|pixel| [pixel[0], pixel[1], pixel[2]])
        .collect()
}

/// The frames of a capture, for a test that also waits for none.
struct Frames(mpsc::Receiver<VideoFrame>);

impl Frames {
    fn of(capture: &ScreenCapture) -> Self {
        let mut frames = capture.frames();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            while let Ok(Some(frame)) = block_on(frames.try_next()) {
                if sender.send(frame).is_err() {
                    break;
                }
            }
        });
        Self(receiver)
    }

    /// The last that comes before nothing does for a while.
    fn settled(&self) -> Option<VideoFrame> {
        let pause = Duration::from_millis(300);
        std::iter::from_fn(|| self.0.recv_timeout(pause).ok()).last()
    }

    fn have_ended(&self) -> bool {
        let ended = self.0.recv_timeout(Duration::from_secs(5));
        matches!(ended, Err(mpsc::RecvTimeoutError::Disconnected))
    }
}

/// One test, because they would paint over each other at the same time.
#[test]
fn an_x_server_is_captured() {
    let Some(shown) = Square::new() else {
        eprintln!("Not tested: no X server");
        return;
    };
    run_background_work();
    frames_follow_the_screen(&shown);
    the_pointer_is_drawn_unless_it_is_left_out(&shown);
    a_screenshot_of_a_display_needs_no_dialog(&shown);
}

fn frames_follow_the_screen(shown: &Square) {
    shown.paint(0xff_8000);
    let display = main_display();
    let options = CaptureOptions::new()
        .display(display.id())
        .without_pointer();
    let capture = block_on(screen_capture::start_with(options)).unwrap();
    let capture = capture.expect("there is no dialog");
    let frames = Frames::of(&capture);
    let first = frames.settled().unwrap();
    assert_eq!(first.size(), display.size());
    assert!(square(&first).iter().all(|pixel| *pixel == [255, 128, 0]));

    // Nothing moves, so nothing comes.
    assert!(frames.settled().is_none());

    shown.paint(0x00_00ff);
    let second = frames.settled().unwrap();
    assert!(square(&second).iter().all(|pixel| *pixel == [0, 0, 255]));
    assert!(second.timestamp() > first.timestamp());
    // The memory of the first is not used while it is held.
    assert!(square(&first).iter().all(|pixel| *pixel == [255, 128, 0]));

    drop(capture);
    assert!(frames.have_ended());
    assert!(square(&second).iter().all(|pixel| *pixel == [0, 0, 255]));
}

fn the_pointer_is_drawn_unless_it_is_left_out(shown: &Square) {
    shown.paint(0x80_8080);
    shown.point_at(20, 20);
    let display = main_display();
    let marked = |options: CaptureOptions| {
        let capture = block_on(screen_capture::start_with(options.display(display.id())));
        let frame = Frames::of(&capture.unwrap().unwrap()).0.recv().unwrap();
        let pixels = square(&frame);
        pixels
            .iter()
            .filter(|pixel| **pixel != [128, 128, 128])
            .count()
    };
    assert!(marked(CaptureOptions::new()) > 0);
    assert_eq!(marked(CaptureOptions::new().without_pointer()), 0);

    // It moves although the screen does not change.
    let options = CaptureOptions::new().display(display.id());
    let capture = block_on(screen_capture::start_with(options)).unwrap();
    let capture = capture.unwrap();
    let frames = Frames::of(&capture);
    assert!(frames.settled().is_some());
    shown.point_at(30, 30);
    assert!(frames.settled().is_some());
}

fn a_screenshot_of_a_display_needs_no_dialog(shown: &Square) {
    shown.paint(0x12_3456);
    let display = main_display();
    let options = CaptureOptions::new()
        .display(display.id())
        .without_pointer();
    let screenshot = block_on(screen_capture::screenshot_with(options));
    let screenshot = screenshot.unwrap().unwrap();
    assert_eq!(screenshot.size(), display.size());
    assert_eq!(screenshot.rgba()[..4], [0x12, 0x34, 0x56, 255]);

    let unplugged = CaptureOptions::new().display("no such display");
    assert_eq!(
        block_on(screen_capture::start_with(unplugged)),
        Err(DeviceError::Unavailable)
    );
}
