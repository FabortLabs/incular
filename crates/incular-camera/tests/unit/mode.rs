//! Which of a webcam's modes the app gets.

use crate::{
    CameraOptions,
    mode::{Mode, closest},
};
use incular_platform::PhysicalSize;

const RAW: bool = false;
const JPEG: bool = true;

fn mode(width: u32, height: u32, frame_rate: f32, is_compressed: bool) -> Mode<()> {
    Mode {
        size: PhysicalSize::new(width, height),
        frame_rate,
        is_compressed,
        format: (),
    }
}

#[track_caller]
fn takes(options: &CameraOptions, modes: &[Mode<()>], index: usize) {
    let taken = closest(modes.iter().copied(), options).unwrap();
    assert_eq!(taken, modes[index]);
}

#[test]
fn a_usb_webcam_films_fluently() {
    // USB 2 has no room for more without compression.
    let modes = [
        mode(640, 480, 30., RAW),
        mode(1280, 720, 10., RAW),
        mode(640, 480, 30., JPEG),
        mode(1280, 720, 29.97, JPEG),
        mode(1920, 1080, 30., JPEG),
    ];
    let options = CameraOptions::new();
    takes(&options, &modes, 3);
    takes(&options.clone().size(640, 480), &modes, 0);
    takes(&options.clone().size(4096, 2160), &modes, 4);
    // Without the compressed ones, fluent goes before large.
    takes(&options, &modes[..2], 0);
}

#[test]
fn ties_go_to_the_mode_that_needs_no_decoding() {
    let modes = [
        mode(1280, 720, 30., JPEG),
        mode(1280, 720, 60., RAW),
        mode(1280, 960, 30., RAW),
    ];
    takes(&CameraOptions::new(), &modes, 1);
    assert_eq!(closest::<()>([], &CameraOptions::new()), None);
}
