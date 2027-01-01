//! What an app does with a camera, with a test's camera in its place.

use incular_camera::{self as camera, CameraInfo, CameraOptions, Facing, TestCamera};
use incular_platform::{
    PhysicalSize,
    device::{BackgroundWork, DeviceError, install_background},
};
use incular_video::{RgbLayout, VideoFrame};
use pollster::block_on;
use std::{thread, time::Duration};

/// Photos are made in the background, where there is no application here.
fn run_background_work() {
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

/// A frame of one gray for each column.
fn columns(height: u32, grays: &[u8]) -> VideoFrame {
    let row = grays.iter().flat_map(|gray| [*gray, *gray, *gray, 255]);
    let row: Vec<u8> = row.collect();
    let size = PhysicalSize::new(grays.len() as u32, height);
    VideoFrame::from_rgb(RgbLayout::Rgba, size, row.repeat(height as usize)).unwrap()
}

#[test]
fn the_newest_frame_reaches_the_preview_and_the_reader() {
    let test = TestCamera::new();
    let camera = block_on(camera::open()).unwrap();
    let mut frames = camera.frames();
    for time in 1..=3 {
        test.show(columns(2, &[0; 2]).with_timestamp(Duration::from_secs(time)));
    }
    let newest = Duration::from_secs(3);
    assert_eq!(camera.texture().latest().unwrap().timestamp(), newest);
    let read = block_on(frames.try_next()).unwrap().unwrap();
    assert_eq!(read.timestamp(), newest);
    assert_eq!(frames.lost(), 2);
}

#[test]
fn the_last_handle_turns_the_camera_off() {
    let test = TestCamera::new();
    let camera = block_on(camera::open()).unwrap();
    assert_eq!(block_on(camera::open()), Err(DeviceError::Busy));

    let (other, texture) = (camera.clone(), camera.texture().clone());
    let mut frames = camera.frames();
    let stopped = camera.stopped();
    test.show(columns(2, &[0; 2]));
    drop(camera);
    assert!(test.is_open());
    drop(other);
    assert!(!test.is_open());

    // The driver gets its buffers back, whoever still has the texture.
    assert!(texture.latest().is_none());
    assert!(block_on(frames.try_next()).unwrap().is_some());
    assert!(block_on(frames.try_next()).unwrap().is_none());
    assert_eq!(block_on(stopped), Ok(()));
    assert!(block_on(camera::open()).is_ok());
}

#[test]
fn a_pulled_plug_reaches_everyone() {
    let test = TestCamera::new();
    let camera = block_on(camera::open()).unwrap();
    let mut frames = camera.frames();
    let stopped = camera.stopped();
    test.fail(DeviceError::Unavailable);
    let gone = Err(DeviceError::Unavailable);
    assert_eq!(block_on(stopped), gone);
    assert_eq!(block_on(camera.stopped()), gone);
    assert_eq!(block_on(frames.try_next()).map(drop), gone);
    assert_eq!(block_on(camera.frames().try_next()).map(drop), gone);

    // The old handle does not close the camera that is opened anew.
    let _again = block_on(camera::open()).unwrap();
    drop(camera);
    assert!(test.is_open());
}

#[test]
fn options_find_the_camera() {
    let front = CameraInfo::new("7", "Selfie").with_facing(Facing::Front);
    let _test = TestCamera::with_info(front.clone());
    assert_eq!(
        block_on(camera::cameras()).unwrap(),
        std::slice::from_ref(&front)
    );
    let open = |options| block_on(camera::open_with(options)).map(|camera| camera.info().clone());
    assert_eq!(open(CameraOptions::new()), Ok(front.clone()));
    assert_eq!(open(CameraOptions::new().front()), Ok(front.clone()));
    assert_eq!(open(CameraOptions::new().camera("7")), Ok(front));
    let none = Err(DeviceError::Unavailable);
    assert_eq!(open(CameraOptions::new().back()), none);
    assert_eq!(open(CameraOptions::new().camera("8")), none);
}

#[test]
fn a_webcam_that_does_not_tell_faces_either_way() {
    let _test = TestCamera::new();
    assert!(block_on(camera::open_with(CameraOptions::new().front())).is_ok());
    assert!(block_on(camera::open_with(CameraOptions::new().back())).is_ok());
}

#[test]
fn a_photo_is_an_upright_jpeg_of_the_next_frame() {
    run_background_work();
    let test = TestCamera::new();
    let camera = block_on(camera::open()).unwrap();
    test.show(columns(16, &[128; 32]));
    let photo = camera.photo();
    let mut sideways = [0; 32];
    sideways[16..].fill(255);
    test.show(columns(16, &sideways).with_rotation(incular_video::Rotation::Quarter));
    let photo = block_on(photo).unwrap();
    let image = image::load_from_memory(photo.jpeg()).unwrap().into_luma8();
    assert_eq!(image.dimensions(), (16, 32));
    assert!(image.get_pixel(8, 2).0[0] < 20 && image.get_pixel(8, 30).0[0] > 235);

    let late = camera.photo();
    drop(camera);
    assert_eq!(block_on(late), Err(DeviceError::Stopped));
}

#[test]
fn zoom_cuts_the_middle_out_of_frames_and_photos() {
    run_background_work();
    let test = TestCamera::new();
    let camera = block_on(camera::open()).unwrap();
    assert_eq!(camera.zoom_range(), 1.0..=4.0);
    block_on(camera.set_zoom(2.)).unwrap();
    let photo = camera.photo();
    test.show(columns(16, &[0; 32]));
    let middle = (8, 4, PhysicalSize::new(16, 8));
    assert_eq!(camera.texture().latest().unwrap().crop(), middle);
    let photo = image::load_from_memory(block_on(photo).unwrap().jpeg()).unwrap();
    assert_eq!((photo.width(), photo.height()), (16, 8));

    // Too far is as far as it goes.
    block_on(camera.set_zoom(100.)).unwrap();
    test.show(columns(16, &[0; 32]));
    let most = camera.texture().latest().unwrap().size();
    assert_eq!(most, PhysicalSize::new(8, 4));
    block_on(camera.set_zoom(f32::NAN)).unwrap();
    test.show(columns(16, &[0; 32]));
    let whole = camera.texture().latest().unwrap().size();
    assert_eq!(whole, PhysicalSize::new(32, 16));
}

#[test]
fn the_torch_belongs_to_the_open_camera() {
    let test = TestCamera::new();
    let camera = block_on(camera::open()).unwrap();
    assert!(camera.has_torch());
    block_on(camera.set_torch(true)).unwrap();
    assert!(test.is_torch_on());
    drop(camera);
    assert!(!test.is_torch_on());
}

#[test]
fn a_refusal_reaches_the_app() {
    let _busy = camera::fake(|request| request.fail(DeviceError::Busy));
    assert_eq!(block_on(camera::open()), Err(DeviceError::Busy));
    assert_eq!(block_on(camera::cameras()), Err(DeviceError::Busy));
}
