//! What a view shows of a texture, on actual WGPU output, and what a frame
//! costs.
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use incular_config::Constraints;
use incular_core::Size;
use incular_platform::{
    PhysicalSize,
    device::{UiWork, install_ui_thread},
};
use incular_runtime::{FrameStats, Runtime};
use incular_video::{
    FramePlanes, PixelPlane, RgbLayout, Rotation, VideoFrame, VideoTexture, VideoView, YuvColor,
    YuvLayout, YuvMatrix, YuvRange,
};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{BoxFit, RepaintBoundary, Widget};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering::Relaxed},
    mpsc,
};

const R: [u8; 4] = [255, 0, 0, 255];
const G: [u8; 4] = [0, 255, 0, 255];
const B: [u8; 4] = [0, 0, 255, 255];
const W: [u8; 4] = [255; 4];
const NONE: [u8; 4] = [0; 4];

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for video readback: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

/// An application of one view, whose UI thread is the test's.
struct App {
    runtime: Runtime,
    renderer: WgpuRenderer,
    work: mpsc::Receiver<UiWork>,
    size: (u32, u32),
}

impl App {
    fn new(size: (u32, u32), view: VideoView) -> Option<Self> {
        let renderer = renderer()?;
        let (sender, work) = mpsc::channel();
        install_ui_thread(move |work| {
            let _ = sender.send(work);
        });
        Some(Self {
            runtime: Runtime::new(RepaintBoundary::new(view).into()).unwrap(),
            renderer,
            work,
            size,
        })
    }

    /// Runs what waits for the UI thread, and says how much that was.
    fn run_work(&self) -> usize {
        self.work.try_iter().map(|work| work()).count()
    }

    /// Runs a frame and expects these pixels.
    #[track_caller]
    fn shows(&mut self, expected: &[[u8; 4]]) -> FrameStats {
        self.run_work();
        let (width, height) = self.size;
        let size = Size::new(width as f32, height as f32);
        let (_, stats) = self.runtime.run_frame(Constraints::tight(size)).unwrap();
        let root = self.runtime.tree().root().unwrap();
        let image = self
            .runtime
            .tree_mut()
            .record_repaint_boundary_for_image(root, 1.)
            .unwrap();
        let captured = self.renderer.capture_layer_image(&image).unwrap();
        assert_eq!(captured.rgba8.as_chunks::<4>().0, expected);
        stats
    }

    fn update(&mut self, view: VideoView) {
        let root = self.runtime.tree().root().unwrap();
        let widget: Widget = RepaintBoundary::new(view).into();
        self.runtime.schedule_update(root, widget).unwrap();
    }
}

fn frame(width: u32, pixels: &[[u8; 4]]) -> VideoFrame {
    let size = PhysicalSize::new(width, pixels.len() as u32 / width);
    VideoFrame::from_rgb(RgbLayout::Rgba, size, pixels.as_flattened()).unwrap()
}

#[test]
fn frames_repaint_without_a_build_or_layout() {
    let texture = VideoTexture::new();
    let Some(mut app) = App::new((2, 2), VideoView::new(&texture)) else {
        return;
    };
    app.shows(&[NONE; 4]);
    texture.show(frame(2, &[R, G, B, W]));
    app.shows(&[R, G, B, W]);
    assert!(!app.runtime.frame_requested());

    // From another thread, faster than the screen.
    let camera = texture.clone();
    std::thread::spawn(move || {
        camera.show(frame(2, &[R; 4]));
        camera.show(frame(2, &[G; 4]));
    })
    .join()
    .unwrap();
    assert!(!app.runtime.frame_requested());
    assert_eq!(app.run_work(), 1, "one word for both");
    assert!(app.runtime.frame_requested());
    let stats = app.shows(&[G; 4]);
    assert_eq!(stats.rebuilt_elements, 0);
    assert_eq!(stats.laid_out_render_objects, 0);

    // The same view again, then nothing.
    app.update(VideoView::new(&texture));
    app.shows(&[G; 4]);
    texture.clear();
    app.shows(&[NONE; 4]);
}

#[test]
fn a_picture_is_upright_whole_and_mirrored_on_request() {
    let texture = VideoTexture::new();
    let Some(mut app) = App::new((2, 4), VideoView::new(&texture)) else {
        return;
    };
    // Stored on its side, with a column that is not part of it.
    let stored = frame(3, &[R, B, W, G, W, W])
        .with_crop(0, 0, PhysicalSize::new(2, 2))
        .unwrap()
        .with_rotation(Rotation::Quarter);
    texture.show(stored);
    app.shows(&[NONE, NONE, G, R, W, B, NONE, NONE]);
    app.update(VideoView::new(&texture).mirrored(true));
    app.shows(&[NONE, NONE, R, G, B, W, NONE, NONE]);

    // A new shape is laid out anew.
    let sharp = VideoView::new(&texture).filter_quality(incular_rendering::FilterQuality::None);
    app.update(sharp.clone());
    texture.show(frame(1, &[R, B]));
    app.shows(&[R, R, R, R, B, B, B, B]);
    app.update(sharp.fit(BoxFit::Cover));
    texture.show(frame(4, &[R, G, B, W]));
    app.shows(&[G, B, G, B, G, B, G, B]);
}

#[test]
fn yuv_frames_have_the_colors_that_reading_gives() {
    let texture = VideoTexture::new();
    let Some(mut app) = App::new((2, 2), VideoView::new(&texture)) else {
        return;
    };
    for color in [
        YuvColor::default(),
        YuvColor {
            matrix: YuvMatrix::Bt601,
            range: YuvRange::Full,
        },
    ] {
        let size = PhysicalSize::new(2, 2);
        let samples = [60, 60, 60, 60, 128, 128];
        let frame = VideoFrame::from_yuv(YuvLayout::Nv12, size, samples)
            .unwrap()
            .with_color(color);
        let read = pollster::block_on(frame.read()).unwrap().to_rgba();
        texture.show(frame);
        app.shows(read.as_chunks::<4>().0);
    }
}

/// A buffer of a producer that has few.
struct Lent(Vec<u8>, Arc<AtomicU32>);

impl FramePlanes for Lent {
    fn plane(&self, _index: usize) -> PixelPlane<'_> {
        PixelPlane {
            data: &self.0,
            stride: 4,
        }
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        self.1.fetch_sub(1, Relaxed);
    }
}

#[test]
fn a_texture_keeps_at_most_two_buffers() {
    let texture = VideoTexture::new();
    let Some(mut app) = App::new((1, 1), VideoView::new(&texture)) else {
        return;
    };
    let lent = Arc::new(AtomicU32::new(0));
    let show = |color: [u8; 4]| {
        lent.fetch_add(1, Relaxed);
        let buffer = Lent(color.to_vec(), lent.clone());
        let size = PhysicalSize::new(1, 1);
        texture.show(VideoFrame::from_planes(RgbLayout::Rgba, size, buffer).unwrap());
    };
    for color in [R, G, B] {
        show(W);
        show(color);
        assert!(lent.load(Relaxed) <= 2);
        app.shows(&[color]);
        assert_eq!(lent.load(Relaxed), 1);
    }
    assert!(texture.latest().is_some());

    // Without a view, frames cost nothing more.
    drop(app.runtime);
    show(R);
    app.work.try_iter().for_each(|work| work());
    show(G);
    assert_eq!(app.work.try_iter().count(), 0);
    assert!(lent.load(Relaxed) <= 2);
    texture.clear();
    assert_eq!(lent.load(Relaxed), 0);
}
