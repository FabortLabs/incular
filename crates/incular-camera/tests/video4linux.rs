//! Films with a real `/dev/video*`, if there is one that this user may open.
//! CI makes one with the kernel's `vivid` driver.
#![cfg(target_os = "linux")]

use incular_camera::{self as camera, CameraOptions};
use incular_platform::{
    PhysicalSize,
    device::{BackgroundWork, DeviceError, install_background},
};
use pollster::block_on;
use std::{env, thread, time::Duration};

#[test]
fn a_real_camera_films_until_it_is_dropped() {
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
    let cameras = block_on(camera::cameras()).unwrap();
    println!("cameras: {cameras:?}");
    let wanted = PhysicalSize::new(640, 480);
    let options = CameraOptions::new().size(640, 480);
    let camera = match block_on(camera::open_with(options.clone())) {
        Ok(camera) => camera,
        Err(error @ (DeviceError::Unavailable | DeviceError::PermissionDenied { .. }))
            if env::var_os("INCULAR_REQUIRE_CAMERA").is_none() =>
        {
            println!("no camera to film with: {error}");
            return;
        }
        Err(error) => panic!("cannot open {cameras:?}: {error}"),
    };
    assert_eq!(camera.info(), &cameras[0]);

    let mut frames = camera.frames();
    let mut last = Duration::ZERO;
    // More than the driver has buffers, so they do come back.
    for _ in 0..20 {
        let frame = block_on(frames.try_next()).unwrap().expect("it films");
        assert_eq!(frame.size(), wanted);
        assert!(frame.timestamp() > last);
        last = frame.timestamp();
        let pixels = block_on(frame.read()).unwrap().to_rgba();
        assert_eq!(pixels.len(), 640 * 480 * 4);
        assert!(pixels.iter().any(|sample| *sample != pixels[0]));
    }
    let photo = block_on(camera.photo()).unwrap();
    let photo = image::load_from_memory(photo.jpeg()).unwrap();
    assert_eq!((photo.width(), photo.height()), (640, 480));

    // Again at once, while the first one is still ending and one of its frames
    // is kept.
    let kept = block_on(frames.try_next()).unwrap().expect("it films");
    drop(camera);
    let camera = block_on(camera::open_with(options)).unwrap();
    assert!(block_on(camera.frames().try_next()).unwrap().is_some());
    assert_eq!(block_on(kept.read()).unwrap().to_luma().len(), 640 * 480);
}
