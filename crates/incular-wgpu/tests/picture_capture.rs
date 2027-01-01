//! Real GPU export regression, independent of any presented native window.
#![cfg(not(target_arch = "wasm32"))]

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Canvas, LayerImageScene, PictureCaptureError};
use incular_runtime::Runtime;
use incular_wgpu::{CapturedFrame, PictureCapture, WgpuRenderer};
use incular_widgets::{GlobalKey, RepaintBoundary, Widget};

fn decode(bytes: &[u8]) -> CapturedFrame {
    let decoded = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .unwrap()
        .into_rgba8();
    CapturedFrame {
        width: decoded.width(),
        height: decoded.height(),
        rgba8: decoded.into_raw(),
    }
}

#[test]
fn png_round_trip_is_exact_even_with_fractional_alpha() {
    let frame = CapturedFrame {
        width: 2,
        height: 1,
        rgba8: vec![1, 127, 250, 33, 20, 30, 40, 0],
    };
    let png = pollster::block_on(frame.clone().encode_png_async()).unwrap();
    assert_eq!(decode(&png), frame);
    let invalid = CapturedFrame {
        width: 2,
        height: 1,
        rgba8: vec![0; 7],
    };
    assert_eq!(
        pollster::block_on(invalid.encode_png_async()),
        Err(PictureCaptureError::InvalidDimensions)
    );
}

#[test]
fn recording_validates_extents_and_canvas_state_before_gpu_work() {
    for ratio in [
        0.,
        -1.,
        f64::NAN,
        f64::INFINITY,
        f64::MIN_POSITIVE,
        f64::MAX,
    ] {
        assert!(matches!(
            LayerImageScene::from_display_list(Default::default(), Size::new(3., 4.), ratio),
            Err(PictureCaptureError::InvalidDimensions)
        ));
    }
    for size in [
        Size::ZERO,
        Size {
            width: -1.,
            height: 3.,
        },
        Size {
            width: f32::INFINITY,
            height: 3.,
        },
    ] {
        assert!(matches!(
            LayerImageScene::from_display_list(Default::default(), size, 1.),
            Err(PictureCaptureError::InvalidDimensions)
        ));
    }
    let mut canvas = Canvas::default();
    canvas.save();
    assert!(matches!(
        LayerImageScene::from_display_list(canvas.finish(), Size::new(2., 2.), 1.),
        Err(PictureCaptureError::InvalidRecording)
    ));
    let mut raw = incular_rendering::DisplayList::default();
    raw.push(incular_rendering::PaintCommand::PopTransform);
    assert!(matches!(
        LayerImageScene::from_display_list(raw, Size::new(2., 2.), 1.),
        Err(PictureCaptureError::InvalidRecording)
    ));
    let scene =
        LayerImageScene::from_display_list(Default::default(), Size::new(8.1, 4.2), 1.5).unwrap();
    assert_eq!(scene.physical_size(), (13, 7));
}

#[test]
fn runtime_records_only_a_painted_keyed_boundary() {
    let key = GlobalKey::new();
    let widget = Widget::from(RepaintBoundary::new(Widget::box_(
        Size::new(4., 3.),
        Color::WHITE,
    )))
    .with_key(key);
    let mut runtime = Runtime::new(widget).unwrap();
    assert!(matches!(
        runtime.record_repaint_boundary_image(key, 1.),
        Err(PictureCaptureError::BoundaryUnavailable)
    ));
    runtime
        .run_frame(Constraints::tight(Size::new(4., 3.)))
        .unwrap();
    let scene = runtime.record_repaint_boundary_image(key, 2.).unwrap();
    assert_eq!(scene.logical_size(), Size::new(4., 3.));
    assert_eq!(scene.physical_size(), (8, 6));
    let deferred = runtime.dispatcher().record_repaint_boundary_image(key, 1.5);
    runtime.process_runtime_work();
    assert_eq!(
        pollster::block_on(deferred).unwrap().physical_size(),
        (6, 5)
    );
    assert!(matches!(
        runtime.record_repaint_boundary_image(GlobalKey::new(), 1.),
        Err(PictureCaptureError::BoundaryUnavailable)
    ));
    assert!(matches!(
        runtime.record_repaint_boundary_image(key, -1.),
        Err(PictureCaptureError::InvalidDimensions)
    ));
}

#[test]
fn asynchronous_gpu_export_matches_existing_raster_path_and_png() {
    pollster::block_on(async {
        let mut renderer = match WgpuRenderer::new_headless().await {
            Ok(renderer) => renderer,
            Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
                eprintln!("No GPU renderer for picture export: {error}");
                return;
            }
            Err(error) => panic!("Required GPU renderer unavailable: {error}"),
        };
        let mut capture = PictureCapture::with_shared_context(renderer.shared_context())
            .await
            .unwrap();
        let mut canvas = Canvas::default();
        canvas.rect(
            Rect::from_origin_size(Offset::new(1., 1.), Size::new(2., 2.)),
            Color::rgba(255, 0, 0, 128),
        );
        let list = canvas.finish();
        let scene =
            LayerImageScene::from_display_list(list.clone(), Size::new(8.5, 4.5), 2.).unwrap();
        let synchronous = renderer.capture_layer_image(&scene).unwrap();
        let direct_async = renderer.capture_layer_image_async(&scene).await.unwrap();
        assert_eq!(direct_async, synchronous);
        let image = capture
            .capture_display_list(list, Size::new(8.5, 4.5), 2.)
            .await
            .unwrap();
        assert_eq!(image, synchronous);
        assert_eq!((image.width, image.height), (17, 9));
        assert_eq!(&image.rgba8[..4], &[0, 0, 0, 0]);
        let at = ((3 * 17 + 3) * 4) as usize;
        assert_eq!(&image.rgba8[at..at + 4], &[255, 0, 0, 128]);
        assert_eq!(
            decode(&image.clone().encode_png_async().await.unwrap()),
            image
        );

        // A live GPU producer cannot be reproduced by an export-only renderer.
        struct FakeTexture;
        impl incular_rendering::ExternalTextureBackend for FakeTexture {
            fn has_frame(&self) -> bool {
                true
            }
            fn hold(
                self: std::sync::Arc<Self>,
            ) -> std::sync::Arc<dyn incular_rendering::ExternalTextureBackend> {
                self
            }
        }
        let producer = incular_rendering::ExternalTexture::new(std::sync::Arc::new(FakeTexture));
        let mut canvas = Canvas::default();
        canvas.external_texture(
            producer.latest(),
            Rect::from_origin_size(Offset::ZERO, Size::new(2., 2.)),
            Default::default(),
        );
        assert_eq!(
            capture
                .capture_display_list(canvas.finish(), Size::new(2., 2.), 1.)
                .await,
            Err(PictureCaptureError::UnsupportedContent)
        );
        let key = GlobalKey::new();
        let widget = Widget::from(RepaintBoundary::new(Widget::box_(
            Size::new(3., 2.),
            Color::rgba(0, 255, 0, 255),
        )))
        .with_key(key);
        let view = incular_widgets::ColoredBox::new(
            Color::rgba(0, 0, 255, 255),
            incular_widgets::Padding::new(incular_config::EdgeInsets::all(6.), widget),
        );
        let mut runtime = Runtime::new(view.into()).unwrap();
        runtime
            .run_frame(Constraints::tight(Size::new(15., 14.)))
            .unwrap();
        let scene = runtime.record_repaint_boundary_image(key, 1.).unwrap();
        drop(runtime); // the immutable recording is independent of the live tree
        let image = capture.capture(scene).await.unwrap();
        assert_eq!((image.width, image.height), (3, 2));
        assert!(
            image
                .rgba8
                .chunks_exact(4)
                .all(|pixel| pixel == [0, 255, 0, 255])
        );
    });
}

#[test]
fn native_presentation_surface_is_explicitly_not_part_of_picture_export() {
    let key = GlobalKey::new();
    let controller = incular_widgets::PlatformViewController::new(
        "native-example",
        Vec::new(),
        incular_config::TextDirection::Ltr,
    );
    let widget = Widget::from(RepaintBoundary::new(
        incular_widgets::PlatformViewSurface::new(controller),
    ))
    .with_key(key);
    let mut runtime = Runtime::new(widget).unwrap();
    runtime
        .run_frame(Constraints::tight(Size::new(8., 8.)))
        .unwrap();
    assert!(matches!(
        runtime.record_repaint_boundary_image(key, 1.),
        Err(PictureCaptureError::UnsupportedContent)
    ));
}
