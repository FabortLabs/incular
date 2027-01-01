//! Actual GStreamer RGBA sample mapping and WGPU uploads. No codec/hardware claim.
use super::*;
use incular_core::{Color, Offset, Rect, Transform};
use incular_rendering::{Canvas, ExternalTexture, ImageSampling, LayerTree};
use incular_wgpu::WgpuRenderer;
use std::{cell::Cell, time::Instant};

thread_local! {
    pub(super) static MAPS: Cell<usize> = const { Cell::new(0) };
    pub(super) static UPLOADS: Cell<usize> = const { Cell::new(0) };
    pub(super) static UPLOAD_BYTES: Cell<usize> = const { Cell::new(0) };
}
fn reset() {
    MAPS.set(0);
    UPLOADS.set(0);
    UPLOAD_BYTES.set(0);
}
fn counts() -> (usize, usize, usize) {
    (MAPS.get(), UPLOADS.get(), UPLOAD_BYTES.get())
}

fn gst() -> Option<&'static Gst> {
    match Gst::get() {
        Ok(gst) => Some(gst),
        Err(e) if std::env::var_os("INCULAR_REQUIRE_GSTREAMER").is_none() => {
            eprintln!("No GStreamer: {e}");
            None
        }
        Err(e) => panic!("Required GStreamer: {e}"),
    }
}
fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(gpu) => Some(gpu),
        Err(e) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer: {e}");
            None
        }
        Err(e) => panic!("Required WGPU: {e}"),
    }
}

/// Construct a genuine GstSample of already decoded RGBA memory, with
/// configurable short buffers for the map/length failure path.
fn sample(gst: &'static Gst, w: u32, h: u32, pixel: [u8; 4], short: bool) -> Frame {
    let mut bytes = vec![0; w as usize * h as usize * 4];
    for p in bytes.as_chunks_mut::<4>().0 {
        *p = pixel;
    }
    if short {
        bytes.truncate(4);
    }
    // SAFETY: system GStreamer C ABI, initialized by Gst::get. GstSample
    // takes references to the supplied caps and buffer; release the
    // constructor's references after sample_new. Frame owns the sample.
    unsafe {
        let lib = libloading::Library::new("libgstreamer-1.0.so.0").unwrap();
        let buffer_new = lib
            .get::<unsafe extern "C" fn(*mut c_void, usize, *mut c_void) -> *mut c_void>(
                b"gst_buffer_new_allocate\0",
            )
            .unwrap();
        let fill = lib
            .get::<unsafe extern "C" fn(*mut c_void, usize, *const c_void, usize) -> usize>(
                b"gst_buffer_fill\0",
            )
            .unwrap();
        let caps_new = lib
            .get::<unsafe extern "C" fn(*const std::ffi::c_char) -> *mut c_void>(
                b"gst_caps_from_string\0",
            )
            .unwrap();
        let sample_new = lib
            .get::<unsafe extern "C" fn(
                *mut c_void,
                *mut c_void,
                *const c_void,
                *mut c_void,
            ) -> *mut c_void>(b"gst_sample_new\0")
            .unwrap();
        let unref = lib
            .get::<unsafe extern "C" fn(*mut c_void)>(b"gst_mini_object_unref\0")
            .unwrap();
        let buffer = buffer_new(null_mut(), bytes.len(), null_mut());
        assert!(!buffer.is_null());
        assert_eq!(
            fill(buffer, 0, bytes.as_ptr().cast(), bytes.len()),
            bytes.len()
        );
        let caps = CString::new(format!(
            "video/x-raw,format=RGBA,width={w},height={h},framerate=30/1"
        ))
        .unwrap();
        let caps = caps_new(caps.as_ptr());
        assert!(!caps.is_null());
        let raw = sample_new(buffer, caps, null(), null_mut());
        unref(buffer);
        unref(caps);
        Frame::new(gst, raw).unwrap()
    }
}

fn publish(frames: &Frames, frame: Frame) {
    frames.lock().newest = Some(frame);
}

fn capture(gpu: &mut WgpuRenderer, texture: &ExternalTexture, sizes: &[f32]) -> Vec<u8> {
    let mut canvas = Canvas::default();
    for (i, &side) in sizes.iter().enumerate() {
        canvas.external_texture(
            texture.latest(),
            Rect::from_origin_size(Offset::new(i as f32 * 96., 0.), Size::new(side, side)),
            ImageSampling::Nearest,
        );
    }
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(192., 96.));
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    gpu.capture_layer_image(&scene).unwrap().rgba8
}

#[test]
#[ignore = "explicit 1080p/4K real sample mapping/upload measurement"]
fn decoded_sample_size_cost() {
    let Some(gst) = gst() else { return };
    let Some(mut gpu) = renderer() else { return };
    for (w, h) in [(1920, 1080), (3840, 2160)] {
        let frames = Frames::default();
        let color = [32, 91, 173, 255];
        publish(&frames, sample(gst, w, h, color, false));
        let ext = external_texture(frames.clone());
        reset();
        let start = Instant::now();
        let image = capture(&mut gpu, &ext, &[64.]);
        assert_eq!(image[0..4], color);
        eprintln!(
            "sample {w}x{h}, one view: {:?}, {} us",
            counts(),
            start.elapsed().as_micros()
        );
        reset();
        let start = Instant::now();
        for i in 0..8 {
            let sides = if i % 2 == 0 { [32., 72.] } else { [64., 48.] };
            let image = capture(&mut gpu, &ext, &sides);
            assert_eq!(image[0..4], color);
            assert_eq!(image[96 * 4..97 * 4], color);
        }
        eprintln!(
            "sample {w}x{h}, 8 two-view alternating captures: {:?}, {} us",
            counts(),
            start.elapsed().as_micros()
        );
        reset();
        let start = Instant::now();
        for i in 0..3 {
            let color = Color::rgba(10 + i, 120, 80, 255);
            let rgba = [color.red, color.green, color.blue, color.alpha];
            publish(&frames, sample(gst, w, h, rgba, false));
            ext.advance();
            let image = capture(&mut gpu, &ext, &[48., 64.]);
            assert_eq!(image[0..4], rgba);
            assert_eq!(image[96 * 4..97 * 4], rgba);
        }
        eprintln!(
            "sample {w}x{h}, 3 new frames two views: {:?}, {} us",
            counts(),
            start.elapsed().as_micros()
        );
    }
}
