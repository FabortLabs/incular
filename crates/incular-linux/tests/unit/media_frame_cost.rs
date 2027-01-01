//! Actual GStreamer RGBA sample mapping and WGPU uploads. No codec/hardware claim.
use super::*;
use incular_core::{Color, Offset, Rect, Transform};
use incular_rendering::{Canvas, ExternalTexture, ImageSampling, LayerTree};
use incular_wgpu::WgpuRenderer;
use std::time::Instant;

// The production resolver already accepts its real uploader. Count
// successful uploads and bytes at that seam, entirely inside the test
// source. A warm resolve never invokes it. Pixel checks still exercise
// actual GstSample mapping and WGPU; the production source is separately
// exercised by the odd-width capture test below.
#[derive(Clone, Default)]
struct MeasuredFrames {
    frames: Frames,
    uploads: Arc<Mutex<(usize, usize)>>,
}

impl std::ops::Deref for MeasuredFrames {
    type Target = Frames;
    fn deref(&self) -> &Self::Target {
        &self.frames
    }
}

impl MeasuredFrames {
    fn reset(&self) {
        *self.uploads.lock().unwrap() = (0, 0);
    }

    fn counts(&self) -> (usize, usize) {
        *self.uploads.lock().unwrap()
    }
}

impl GpuTextureSource for MeasuredFrames {
    fn texture(&self, gpu: &GpuDevice, _size: PhysicalSize) -> Option<GpuTexture> {
        self.frames
            .lock()
            .resolve_texture(gpu, |gpu, kept, size, pixels| {
                let uploaded = upload_frame(
                    gpu,
                    kept,
                    size,
                    TextureFormat::Rgba8Unorm,
                    size.0 * 4,
                    pixels,
                );
                if uploaded.is_ok() {
                    let mut stats = self.uploads.lock().unwrap();
                    stats.0 += 1;
                    stats.1 += pixels.len();
                }
                uploaded
            })
    }

    fn release(&self, gpu: &GpuDevice) {
        self.frames.release(gpu);
    }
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
    sample_bytes(gst, w, h, &bytes)
}

fn sample_bytes(gst: &'static Gst, w: u32, h: u32, bytes: &[u8]) -> Frame {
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
    drop(frames.lock().publish(frame));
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
        let frames = MeasuredFrames::default();
        let color = [32, 91, 173, 255];
        publish(&frames, sample(gst, w, h, color, false));
        let ext = external_texture(frames.clone());
        frames.reset();
        let start = Instant::now();
        let image = capture(&mut gpu, &ext, &[64.]);
        assert_eq!(image[0..4], color);
        assert_eq!(frames.counts(), (1, w as usize * h as usize * 4));
        eprintln!(
            "sample {w}x{h}, one view (uploads, bytes): {:?}, {} us",
            frames.counts(),
            start.elapsed().as_micros()
        );
        frames.reset();
        let start = Instant::now();
        for i in 0..8 {
            let sides = if i % 2 == 0 { [32., 72.] } else { [64., 48.] };
            let image = capture(&mut gpu, &ext, &sides);
            assert_eq!(image[0..4], color);
            assert_eq!(image[96 * 4..97 * 4], color);
        }
        assert_eq!(frames.counts(), (0, 0));
        eprintln!(
            "sample {w}x{h}, 8 two-view alternating captures (uploads, bytes): {:?}, {} us",
            frames.counts(),
            start.elapsed().as_micros()
        );
        frames.reset();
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
        assert_eq!(frames.counts(), (3, 3 * w as usize * h as usize * 4));
        eprintln!(
            "sample {w}x{h}, 3 new frames two views (uploads, bytes): {:?}, {} us",
            frames.counts(),
            start.elapsed().as_micros()
        );
    }
}

#[test]
fn one_sample_is_uploaded_once_until_publication_seek_or_device_changes() {
    let Some(gst) = gst() else { return };
    let Some(mut gpu) = renderer() else { return };
    let Some(other) = renderer() else { return };
    let context = gpu.shared_context();
    let other_context = other.shared_context();
    let device = context.gpu();
    let device2 = other_context.gpu();
    let frames = MeasuredFrames::default();
    let a = PhysicalSize::new(31, 21);
    let b = PhysicalSize::new(90, 56);
    frames.reset();
    assert!(frames.texture(device, a).is_none());
    assert_eq!(frames.counts(), (0, 0));
    let rgba = [43, 128, 190, 255];
    publish(&frames, sample(gst, 3, 2, rgba, false));
    let first = frames.texture(device, a).unwrap();
    assert_eq!(
        first.texture(),
        frames.texture(device, b).unwrap().texture()
    );
    assert_eq!(frames.counts(), (1, 24));
    // New sample, identical pixels and unspecified/equal timestamp.
    publish(&frames, sample(gst, 3, 2, rgba, false));
    assert_eq!(
        first.texture(),
        frames.texture(device, b).unwrap().texture()
    );
    assert_eq!(frames.counts(), (2, 48));
    // A successful flush invalidates the last upload, without dropping
    // the visible sample until the decoder gives us another.
    frames.lock().invalidate_upload();
    assert!(frames.texture(device, a).is_some());
    assert_eq!(frames.counts(), (3, 72));
    frames.release(device2);
    assert!(frames.texture(device, a).is_some());
    assert_eq!(frames.counts(), (3, 72));
    frames.release(device);
    assert!(frames.texture(device, b).is_some());
    assert_eq!(frames.counts(), (4, 96));
    assert_eq!(frames.texture(device2, a).unwrap().gpu(), device2);
    assert_eq!(frames.counts(), (5, 120));
    assert_eq!(frames.texture(device, b).unwrap().gpu(), device);
    assert_eq!(frames.counts(), (6, 144));
    // Same current sample in two different sized views; no new map/upload.
    let ext = external_texture(frames.clone());
    let pixels = capture(&mut gpu, &ext, &[31., 48.]);
    assert_eq!(pixels[0..4], rgba);
    assert_eq!(pixels[96 * 4..97 * 4], rgba);
    assert_eq!(frames.counts(), (6, 144));
    // A fresh resize/format of the decoded sample needs a new allocation.
    publish(&frames, sample(gst, 5, 3, [5, 9, 203, 255], false));
    ext.advance();
    let pixels = capture(&mut gpu, &ext, &[31., 48.]);
    assert_eq!(pixels[0..4], [5, 9, 203, 255]);
    assert_eq!(pixels[96 * 4..97 * 4], [5, 9, 203, 255]);
    assert_eq!(frames.counts(), (7, 204));
    assert_eq!(frames.texture(device, a).unwrap().texture().size().width, 5);
}

#[test]
fn failed_map_and_upload_retry_and_logical_device_loss() {
    let Some(gst) = gst() else { return };
    let Some(gpu) = renderer() else { return };
    let Some(other) = renderer() else { return };
    let context = gpu.shared_context();
    let device = context.gpu();
    let other_context = other.shared_context();
    let device2 = other_context.gpu();
    let frames = MeasuredFrames::default();
    let size = PhysicalSize::new(7, 9);
    publish(&frames, sample(gst, 3, 2, [10, 20, 30, 255], true));
    frames.reset();
    assert!(frames.texture(device, size).is_none());
    assert!(frames.texture(device, size).is_none());
    assert_eq!(frames.counts(), (0, 0));
    assert!(frames.lock().uploaded_generation.is_none());
    publish(&frames, sample(gst, 3, 2, [30, 40, 50, 255], false));
    // Actual GstSample is successfully mapped, but simulate the host
    // rejecting the upload. The same generation must retry with WGPU.
    let mut rejected = 0;
    let fail = frames.lock().resolve_texture(device, |_, _, _, pixels| {
        assert_eq!(pixels.len(), 24);
        rejected += 1;
        Err(GpuTextureError::Rejected("injected test rejection".into()))
    });
    assert_eq!(rejected, 1);
    assert!(fail.is_none());
    assert!(frames.lock().uploaded_generation.is_none());
    assert_eq!(frames.counts(), (0, 0));
    assert!(frames.texture(device, size).is_some());
    assert_eq!(frames.counts(), (1, 24));
    device.lose();
    assert!(frames.texture(device, size).is_none());
    assert_eq!(frames.counts(), (1, 24));
    assert!(frames.texture(device2, size).is_some());
    assert_eq!(frames.counts(), (2, 48));
}

#[test]
fn odd_width_rgba_stride_and_orientation_remain_exact() {
    let Some(gst) = gst() else { return };
    let Some(mut gpu) = renderer() else { return };
    let colors = [
        [255, 0, 0, 255],
        [0, 255, 0, 255],
        [0, 0, 255, 255],
        [240, 120, 25, 255],
        [90, 30, 200, 255],
        [70, 180, 100, 255],
    ];
    let frames = Frames::default();
    publish(&frames, sample_bytes(gst, 3, 2, colors.as_flattened()));
    let ext = external_texture(frames.clone());
    let mut canvas = Canvas::default();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(3., 2.));
    canvas.external_texture(ext.latest(), bounds, ImageSampling::Nearest);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let a = gpu.capture_layer_image(&scene).unwrap();
    assert_eq!(a.rgba8, colors.as_flattened());
    let (generation, texture) = {
        let state = frames.lock();
        assert_eq!(state.uploaded_generation, Some(state.generation));
        (state.generation, state.texture.as_ref().unwrap().clone())
    };
    assert_eq!(a.rgba8, gpu.capture_layer_image(&scene).unwrap().rgba8);
    let state = frames.lock();
    assert_eq!(state.uploaded_generation, Some(generation));
    assert_eq!(state.texture.as_ref().unwrap().texture(), texture.texture());
}
